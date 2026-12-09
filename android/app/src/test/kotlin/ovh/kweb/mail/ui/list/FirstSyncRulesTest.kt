package ovh.kweb.mail.ui.list

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import uniffi.kweb_core.ConnectionStatus

class FirstSyncRulesTest {
    private val offline = ConnectionStatus.Offline("connection refused")

    @Test fun aFailedTryIsShownAndStaysWhileTheNextOneConnects() {
        val failed = FirstSyncRules.failure(null, offline, synced = false, google = false)
        assertEquals("connection refused", failed)
        // The loop says "connecting" before every new try: the failure stays until a try gets through.
        assertEquals("connection refused", FirstSyncRules.failure(failed, ConnectionStatus.Connecting, synced = false, google = false))
        assertNull(FirstSyncRules.failure(failed, ConnectionStatus.Live(0), synced = false, google = false))
    }

    @Test fun aConnectionThatWasNotStartedYetIsNoFailure() {
        assertNull(FirstSyncRules.failure(null, ConnectionStatus.Offline(FirstSyncRules.NOT_STARTED), synced = false, google = false))
        assertEquals("x", FirstSyncRules.failure("x", ConnectionStatus.Offline(FirstSyncRules.NOT_STARTED), synced = false, google = false))
    }

    @Test fun aSyncedCacheOrAGoogleAccountShowsNoFailure() {
        assertNull(FirstSyncRules.failure("x", offline, synced = true, google = false))
        assertNull(FirstSyncRules.failure(null, offline, synced = false, google = true))
    }

    @Test fun aNewFailureReplacesTheOldReason() =
        assertEquals("timed out", FirstSyncRules.failure("connection refused", ConnectionStatus.Offline("timed out"), synced = false, google = false))
}
