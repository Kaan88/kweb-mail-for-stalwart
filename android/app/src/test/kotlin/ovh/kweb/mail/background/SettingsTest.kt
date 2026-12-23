package ovh.kweb.mail.background

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** A map standing in for SharedPreferences. */
internal class MapValues : KeyValues {
    val map = mutableMapOf<String, Any>()
    override fun getBoolean(key: String, default: Boolean) = map[key] as Boolean? ?: default
    override fun putBoolean(key: String, value: Boolean) { map[key] = value }
    override fun putString(key: String, value: String) { map[key] = value }
    override fun putLong(key: String, value: Long) { map[key] = value }
    override fun getLong(key: String, default: Long) = map[key] as Long? ?: default
    override fun getString(key: String) = map[key] as String?
    override fun putLongAndString(longKey: String, long: Long, stringKey: String, string: String?) {
        map[longKey] = long
        if (string == null) map.remove(stringKey) else map[stringKey] = string
    }
    override fun remove(vararg keys: String) { keys.forEach { map.remove(it) } }
}

class SettingsTest {
    private val settings = Settings(MapValues())

    @Test
    fun theSettingsOfARemovedAccountWriteNothingBack() {
        val values = MapValues()
        val removed = Settings(values)
        removed.pushSetup = true
        values.map.clear() // the file was deleted with the account
        removed.retire()
        // A pass or a registration that was still running reports in.
        removed.recordCheck(5, null)
        removed.pushTries = 2
        removed.recordPushRegistration("subtype", "sender", "token", 1, 1)
        assertTrue("nothing of the account comes back", values.map.isEmpty())
    }

    @Test
    fun allSwitchesAreOnByDefault() {
        assertTrue(settings.mailEnabled)
        assertTrue(settings.remindersEnabled)
        assertTrue(settings.removeWhenReadElsewhere)
        assertTrue(settings.birthdaysEnabled)
    }

    @Test
    fun birthdaysFromContactsStayOffForTheAccountThatSwitchedThemOff() {
        val other = Settings(MapValues())
        settings.birthdaysEnabled = false
        assertFalse(settings.birthdaysEnabled)
        assertTrue(other.birthdaysEnabled)
    }

    @Test
    fun switchesKeepWhatWasSetAndTickTheChangeCounter() {
        val before = settings.changes.value
        settings.mailEnabled = false
        assertFalse(settings.mailEnabled)
        assertTrue(settings.changes.value > before)
    }

    @Test
    fun nothingIsRecordedAtFirst() {
        assertNull(settings.lastCheck)
        assertNull(ServiceLog(MapValues()).lastStartFailure)
    }

    @Test
    fun aCheckRecordsItsTimeAndResult() {
        settings.recordCheck(100L, null)
        assertEquals(CheckRecord(100L, null), settings.lastCheck)
        settings.recordCheck(200L, "offline")
        assertEquals(CheckRecord(200L, "offline"), settings.lastCheck)
    }

    @Test
    fun removingAnAccountClearsItsBookkeepingButNotItsSwitches() {
        settings.mailEnabled = false
        settings.recordCheck(1L, null)
        settings.clearBookkeeping()
        assertNull(settings.lastCheck)
        assertFalse(settings.mailEnabled)
    }

    @Test
    fun twoAccountsKeepTheirOwnSwitchesAndChecks() {
        val other = Settings(MapValues())
        settings.mailEnabled = false
        settings.recordCheck(7L, "offline")
        assertTrue(other.mailEnabled)
        assertNull(other.lastCheck)
    }

    @Test
    fun theSwitchesOfAnOlderInstallCanBeTakenOver() {
        val old = Settings(MapValues())
        old.mailEnabled = false
        old.remindersEnabled = false
        val fresh = Settings(MapValues())
        fresh.takeSwitchesFrom(old)
        assertFalse(fresh.mailEnabled)
        assertFalse(fresh.remindersEnabled)
        assertTrue(fresh.removeWhenReadElsewhere)
    }

    @Test
    fun theServiceLogRecordsClearsAndTicks() {
        val log = ServiceLog(MapValues())
        val before = log.changes.value
        log.recordStartFailure(5L, "not allowed")
        assertEquals(StartFailure(5L, "not allowed"), log.lastStartFailure)
        assertTrue(log.changes.value > before)
        log.clearStartFailure()
        assertNull(log.lastStartFailure)
    }

    @Test
    fun deliveryModeDefaultsToTheConnectionAndKeepsWhatWasSet() {
        assertEquals(DeliveryMode.Connection, settings.deliveryMode)
        settings.deliveryMode = DeliveryMode.Google
        assertEquals(DeliveryMode.Google, settings.deliveryMode)
    }

    @Test
    fun theRegistrationIsKeptAndCleared() {
        settings.recordPushRegistration("wp:s", "K", "tok", 5L, 3L)
        settings.pushTries = 2
        settings.pushSetup = true
        assertEquals("wp:s", settings.pushSubtype)
        assertEquals("tok", settings.pushToken)
        assertEquals(5L, settings.pushTokenAt)
        assertEquals(3L, settings.pushAppVersion)
        assertEquals(2, settings.pushTries)
        settings.recordFallback(FallbackReason.NotVerified, 9L, "E")
        settings.clearPushRegistration()
        assertNull(settings.pushToken)
        assertNull(settings.pushSubtype)
        assertFalse(settings.pushSetup)
        assertEquals(0, settings.pushTries)
        // The reason survives the clean-up, for the Delivery check.
        assertEquals(PushFallback(FallbackReason.NotVerified, 9L, "E"), settings.pushFallback)
        settings.clearFallback()
        assertNull(settings.pushFallback)
    }

    @Test
    fun theAdminAnswerIsRememberedPerAccountAndGoneWithTheKey() {
        val other = Settings(MapValues())
        assertFalse(settings.adminKeyAccepted)
        settings.rememberAdminAccess(true, true)
        assertTrue(settings.adminKeyAccepted)
        assertTrue(settings.adminMayDashboard)
        assertFalse("another account does not see it", other.adminKeyAccepted)
        val ticks = settings.changes.value
        settings.rememberAdminAccess(true, true)
        assertEquals("the same answer is not a change", ticks, settings.changes.value)
        settings.rememberAdminAccess(false, true)
        assertFalse(settings.adminKeyAccepted)
        assertFalse("no key, no dashboard", settings.adminMayDashboard)
    }
}
