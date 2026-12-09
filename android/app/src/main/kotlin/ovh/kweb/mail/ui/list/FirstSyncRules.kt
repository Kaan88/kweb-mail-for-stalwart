package ovh.kweb.mail.ui.list

import uniffi.kweb_core.ConnectionStatus

/**
 * What the empty list says before the first sync has brought the folders: that it is running, or why it could not
 * finish. Without this the list said "The first sync is running" for ever when the phone was offline after the sign-in
 * (outside UI audit, 2026-12-10).
 */
object FirstSyncRules {
    /**
     * The core's reason while no live connection was started yet (`Core::status`, a moment after the sign-in or in an
     * account whose news comes through Google): nothing has failed then.
     */
    const val NOT_STARTED = "not started"

    /**
     * The failure to show after [status], given the one shown so far ([previous]). The live loop goes from "offline" to
     * "connecting" for every new try, so a failure stays until a try gets through (live) or fails again with a new reason;
     * [google]: the account has no connection of its own, its status says nothing about the sync. Null once [synced].
     */
    fun failure(previous: String?, status: ConnectionStatus, synced: Boolean, google: Boolean): String? = when {
        synced || google -> null
        status is ConnectionStatus.Offline -> if (status.reason == NOT_STARTED) previous else status.reason.trim().ifEmpty { previous.orEmpty() }
        status is ConnectionStatus.Live -> null
        else -> previous
    }
}
