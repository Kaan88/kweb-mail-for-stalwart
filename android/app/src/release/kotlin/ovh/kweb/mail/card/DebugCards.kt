package ovh.kweb.mail.card

import android.content.Context
import uniffi.kweb_core.CardTransport

/** Release and F-Droid builds: no simulated security key, ever (the debug source set has the TCP one). */
object DebugCards {
    @Suppress("UNUSED_PARAMETER")
    fun transport(context: Context): CardTransport? = null

    @Suppress("UNUSED_PARAMETER")
    fun extraAnchors(context: Context): List<ByteArray> = emptyList()
}
