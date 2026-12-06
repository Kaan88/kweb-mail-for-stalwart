package ovh.kweb.mail.card

import android.hardware.usb.UsbConstants
import android.hardware.usb.UsbDevice
import android.hardware.usb.UsbDeviceConnection
import android.hardware.usb.UsbEndpoint
import android.hardware.usb.UsbInterface
import android.nfc.tech.IsoDep
import uniffi.kweb_core.CardTransport
import uniffi.kweb_core.CardTransportException

/*
 * The radio and wire layer of a security key, kept as thin as it can be: each class only moves one command APDU to
 * the card and gives back the whole answer. Chaining, GET RESPONSE and everything OpenPGP are in the core
 * (`core/src/crypto/card`). Nothing here logs or keeps what passes through (the PIN is in VERIFY).
 */

/** NFC: Android's IsoDep already frames ISO 14443-4; the core sends short APDUs only. */
class IsoDepTransport(private val tag: IsoDep) : CardTransport {
    override fun transmit(apdu: ByteArray): ByteArray = try {
        if (!tag.isConnected) {
            tag.connect()
            tag.timeout = 5_000
        }
        tag.transceive(apdu)
    } catch (e: Throwable) {
        throw CardTransportException.Lost("nfc")
    }

    fun close() = try {
        tag.close()
    } catch (_: Exception) {
    }
}

/**
 * The CCID message format (USB smart card class, revision 1.1) for one reader slot at the APDU exchange level, as
 * YubiKey and Nitrokey report. Pure, so it is tested on the JVM.
 */
object Ccid {
    const val POWER_ON: Byte = 0x62
    const val XFR_BLOCK: Byte = 0x6F
    const val DATA_BLOCK: Byte = 0x80.toByte()
    const val HEADER = 10
    const val MAX_DATA = 4096

    fun message(type: Byte, seq: Int, data: ByteArray = ByteArray(0)): ByteArray {
        val out = ByteArray(HEADER + data.size)
        out[0] = type
        val n = data.size
        out[1] = n.toByte(); out[2] = (n shr 8).toByte(); out[3] = (n shr 16).toByte(); out[4] = (n shr 24).toByte()
        out[5] = 0 // slot
        out[6] = seq.toByte()
        // bBWI / bPowerSelect (0: automatic), wLevelParameter: 0 (one APDU per block)
        data.copyInto(out, HEADER)
        return out
    }

    sealed interface Answer {
        data class Data(val data: ByteArray) : Answer
        /** The reader asks for more time: read again. */
        data object Wait : Answer
        data class Failed(val error: Int) : Answer
    }

    /** Reads one complete reader-to-host message (header and its whole data) from [bytes]. */
    fun parse(bytes: ByteArray, seq: Int): Answer {
        if (bytes.size < HEADER || bytes[0] != DATA_BLOCK) return Answer.Failed(-1)
        if (bytes[6] != seq.toByte()) return Answer.Failed(-2)
        val status = bytes[7].toInt() and 0xFF
        when (status and 0xC0) {
            0x80 -> return Answer.Wait
            0x40 -> return Answer.Failed(bytes[8].toInt() and 0xFF)
        }
        return Answer.Data(bytes.copyOfRange(HEADER, HEADER + length(bytes)))
    }

    fun length(header: ByteArray): Int =
        (header[1].toInt() and 0xFF) or ((header[2].toInt() and 0xFF) shl 8) or ((header[3].toInt() and 0xFF) shl 16) or ((header[4].toInt() and 0xFF) shl 24)

    /** One exchange over [out] and [read] (one USB packet per call). */
    fun exchange(type: Byte, seq: Int, data: ByteArray, out: (ByteArray) -> Unit, read: () -> ByteArray): ByteArray {
        out(message(type, seq, data))
        repeat(200) {
            var got = read()
            if (got.size >= HEADER) {
                // An answer is at most one short APDU's worth; a reader claiming more is not believed.
                if (length(got) !in 0..MAX_DATA) throw CardTransportException.Lost("usb")
                val total = HEADER + length(got)
                while (got.size < total) {
                    val more = read()
                    if (more.isEmpty()) throw CardTransportException.Lost("usb")
                    got += more
                }
            }
            when (val a = parse(got, seq)) {
                is Answer.Data -> return a.data
                Answer.Wait -> {}
                is Answer.Failed -> throw CardTransportException.Lost("usb")
            }
        }
        throw CardTransportException.Lost("usb")
    }
}

/** USB: a CCID reader (the security key itself) over its bulk endpoints. */
class CcidTransport private constructor(
    private val connection: UsbDeviceConnection,
    private val intf: UsbInterface,
    private val outEp: UsbEndpoint,
    private val inEp: UsbEndpoint,
) : CardTransport {
    private var seq = 0
    private var powered = false

    private fun out(bytes: ByteArray) {
        if (connection.bulkTransfer(outEp, bytes, bytes.size, 5_000) != bytes.size) throw CardTransportException.Lost("usb")
    }

    private fun read(): ByteArray {
        val buf = ByteArray(inEp.maxPacketSize.coerceAtLeast(64))
        val n = connection.bulkTransfer(inEp, buf, buf.size, 30_000)
        if (n < 0) throw CardTransportException.Lost("usb")
        return buf.copyOf(n)
    }

    @Synchronized
    override fun transmit(apdu: ByteArray): ByteArray = try {
        if (!powered) {
            Ccid.exchange(Ccid.POWER_ON, seq++ and 0xFF, ByteArray(0), ::out, ::read)
            powered = true
        }
        Ccid.exchange(Ccid.XFR_BLOCK, seq++ and 0xFF, apdu, ::out, ::read)
    } catch (e: CardTransportException) {
        throw e
    } catch (e: Throwable) {
        // Anything else the USB stack throws is a lost card, never a crash.
        throw CardTransportException.Lost("usb")
    }

    fun close() {
        connection.releaseInterface(intf)
        connection.close()
    }

    companion object {
        /** The smart card interface of [device], if it has one. */
        fun ccidInterface(device: UsbDevice): UsbInterface? =
            (0 until device.interfaceCount).map(device::getInterface).firstOrNull { it.interfaceClass == UsbConstants.USB_CLASS_CSCID }

        fun open(device: UsbDevice, connection: UsbDeviceConnection): CcidTransport? {
            val intf = ccidInterface(device) ?: return null
            val eps = (0 until intf.endpointCount).map(intf::getEndpoint).filter { it.type == UsbConstants.USB_ENDPOINT_XFER_BULK }
            val outEp = eps.firstOrNull { it.direction == UsbConstants.USB_DIR_OUT } ?: return null
            val inEp = eps.firstOrNull { it.direction == UsbConstants.USB_DIR_IN } ?: return null
            if (!connection.claimInterface(intf, true)) return null
            return CcidTransport(connection, intf, outEp, inEp)
        }
    }
}
