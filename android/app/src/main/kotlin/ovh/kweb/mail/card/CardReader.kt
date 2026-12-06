package ovh.kweb.mail.card

import android.app.Activity
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.hardware.usb.UsbDevice
import android.hardware.usb.UsbManager
import android.nfc.NfcAdapter
import android.nfc.tech.IsoDep
import android.os.Build
import androidx.core.content.ContextCompat
import java.security.KeyStore
import java.security.cert.X509Certificate
import uniffi.kweb_core.CardTransport

/**
 * Waits for a security key while a card prompt is open: tapped to the phone (NFC reader mode), plugged in (USB CCID,
 * after Android's own permission question), or, in debug builds only, the simulator. The first one found is handed
 * to [onCard] once; [stop] ends the wait and closes what was opened.
 */
class CardReader(private val activity: Activity, private val onCard: (CardTransport) -> Unit) {
    private var done = false
    private var closers = mutableListOf<() -> Unit>()
    private var receiver: BroadcastReceiver? = null

    val nfcAvailable: Boolean get() = NfcAdapter.getDefaultAdapter(activity)?.isEnabled == true

    @Synchronized
    private fun found(t: CardTransport, close: () -> Unit) {
        if (done) {
            close()
            return
        }
        done = true
        closers += close
        onCard(t)
    }

    fun start() {
        DebugCards.transport(activity)?.let { t -> found(t) { (t as? java.io.Closeable)?.close() }; return }
        NfcAdapter.getDefaultAdapter(activity)?.enableReaderMode(
            activity,
            { tag -> IsoDep.get(tag)?.let { iso -> val t = IsoDepTransport(iso); found(t) { t.close() } } },
            NfcAdapter.FLAG_READER_NFC_A or NfcAdapter.FLAG_READER_NFC_B or NfcAdapter.FLAG_READER_SKIP_NDEF_CHECK,
            null,
        )
        val usb = activity.getSystemService(Context.USB_SERVICE) as UsbManager
        val device = usb.deviceList.values.firstOrNull { CcidTransport.ccidInterface(it) != null } ?: return
        if (usb.hasPermission(device)) openUsb(usb, device) else askUsb(usb, device)
    }

    private fun openUsb(usb: UsbManager, device: UsbDevice) {
        val connection = usb.openDevice(device) ?: return
        val t = CcidTransport.open(device, connection) ?: run { connection.close(); return }
        found(t) { t.close() }
    }

    private fun askUsb(usb: UsbManager, device: UsbDevice) {
        val action = "${activity.packageName}.USB_CARD"
        val r = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                if (intent.getBooleanExtra(UsbManager.EXTRA_PERMISSION_GRANTED, false)) openUsb(usb, device)
            }
        }
        receiver = r
        ContextCompat.registerReceiver(activity, r, IntentFilter(action), ContextCompat.RECEIVER_NOT_EXPORTED)
        val flags = if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0
        usb.requestPermission(device, PendingIntent.getBroadcast(activity, 0, Intent(action).setPackage(activity.packageName), flags))
    }

    /** Stops waiting. The card that was found stays open for the call using it; [close] closes it. */
    fun stop() {
        try {
            NfcAdapter.getDefaultAdapter(activity)?.disableReaderMode(activity)
        } catch (_: Exception) {
        }
        receiver?.let { r -> try { activity.unregisterReceiver(r) } catch (_: Exception) {} }
        receiver = null
    }

    fun close() {
        closers.forEach { try { it() } catch (_: Exception) {} }
        closers.clear()
    }
}

/** The phone's certificate authorities (system and the ones the user added), for the core's S/MIME chain check. */
object TrustAnchors {
    /** Hands the phone's authorities to the core (or none). Blocks a moment: off the main thread. */
    fun apply(context: Context, on: Boolean) {
        uniffi.kweb_core.setSmimeTrustAnchors(if (on) load() + DebugCards.extraAnchors(context) else emptyList())
    }

    fun load(): List<ByteArray> = try {
        val store = KeyStore.getInstance("AndroidCAStore").apply { load(null) }
        store.aliases().toList().mapNotNull { (store.getCertificate(it) as? X509Certificate)?.encoded }
    } catch (_: Exception) {
        emptyList()
    }
}
