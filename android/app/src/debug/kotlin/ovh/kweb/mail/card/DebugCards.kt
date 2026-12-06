package ovh.kweb.mail.card

import android.content.Context
import java.io.DataInputStream
import java.io.DataOutputStream
import java.io.File
import java.net.Socket
import uniffi.kweb_core.CardTransport
import uniffi.kweb_core.CardTransportException

/**
 * Debug builds only (this source set is not in release or F-Droid builds): a security key reached over TCP, the card
 * simulator of `dev/cardsim`, through `adb reverse`. On when `files/card_sim.txt` holds `host:port`.
 */
object DebugCards {
    fun transport(context: Context): CardTransport? {
        val addr = try {
            File(context.filesDir, "card_sim.txt").takeIf { it.isFile }?.readText()?.trim()?.takeIf { it.isNotEmpty() }
        } catch (_: Exception) {
            null
        } ?: return null
        val host = addr.substringBeforeLast(':')
        val port = addr.substringAfterLast(':').toIntOrNull() ?: return null
        return TcpCard(host, port)
    }

    /** Extra S/MIME trust anchors for tests (`files/smime_anchors.pem`), debug builds only. */
    fun extraAnchors(context: Context): List<ByteArray> = try {
        val f = File(context.filesDir, "smime_anchors.pem")
        if (!f.isFile) emptyList() else f.inputStream().use { input ->
            java.security.cert.CertificateFactory.getInstance("X.509").generateCertificates(input).map { it.encoded }
        }
    } catch (_: Exception) {
        emptyList()
    }

    private class TcpCard(private val host: String, private val port: Int) : CardTransport, java.io.Closeable {
        @Synchronized
        override fun close() {
            try { socket?.close() } catch (_: Exception) {}
            socket = null
        }

        private var socket: Socket? = null

        @Synchronized
        override fun transmit(apdu: ByteArray): ByteArray = try {
            val s = socket ?: Socket(host, port).also {
                socket = it
                // A new connection is a card put to the reader: power it up.
                frame(it, ByteArray(0))
            }
            frame(s, apdu)
        } catch (e: Exception) {
            socket = null
            throw CardTransportException.Lost("simulator")
        }

        private fun frame(s: Socket, bytes: ByteArray): ByteArray {
            val out = DataOutputStream(s.getOutputStream())
            out.writeInt(bytes.size)
            out.write(bytes)
            out.flush()
            val input = DataInputStream(s.getInputStream())
            val answer = ByteArray(input.readInt())
            input.readFully(answer)
            return answer
        }
    }
}
