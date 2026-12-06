package ovh.kweb.mail.background

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assert.assertNotEquals
import org.junit.Test
import ovh.kweb.mail.accounts.record
import uniffi.kweb_core.Notice
import uniffi.kweb_core.NoticeKind
import uniffi.kweb_core.NoticeThing

class NoticeRulesTest {
    private fun notice(id: String, at: Long = 0L, thing: NoticeThing = NoticeThing.EVENT) =
        Notice(id, NoticeKind.EVENT_ADDED, thing, "Ann", "Lunch", null, null, false, at)

    @Test
    fun everyNoticeOfEveryAccountHasItsOwnTagUnderOneId() {
        val a = record("a1")
        val b = record("b2")
        assertNotEquals(NoticeRules.tag(a, notice("ce:1")), NoticeRules.tag(a, notice("ce:2")))
        assertNotEquals(NoticeRules.tag(a, notice("ce:1")), NoticeRules.tag(b, notice("ce:1")))
        assertEquals(NoticeRules.tag(a, notice("ce:1")), NoticeRules.tag(a, notice("ce:1")))
    }

    @Test
    fun onlyTheNewestFewArePostedAndNewestFirst() {
        val many = (1..25).map { notice("ce:$it", at = it.toLong()) }
        val shown = NoticeRules.newest(many)
        assertEquals(NoticeRules.MOST, shown.size)
        assertEquals("ce:25", shown.first().id)
        assertEquals("ce:16", shown.last().id)
    }

    @Test
    fun whatIsBeyondTheNewestIsCountedForOneSummary() {
        assertEquals(15, NoticeRules.rest((1..25).map { notice("ce:$it") }))
        assertEquals(0, NoticeRules.rest((1..3).map { notice("ce:$it") }))
        assertNotEquals(NoticeRules.restTag(record("a1")), NoticeRules.tag(record("a1"), notice("sh:more")))
    }

    @Test
    fun theSummaryOpensWhereTheRestBelong() {
        val events = (1..12).map { notice("ce:$it", at = it.toLong()) }
        assertEquals(Notifier.OPEN_CALENDAR, NoticeRules.restOpens(events))
        val shares = (1..12).map { notice("sh:$it", at = it.toLong(), thing = NoticeThing.CALENDAR) }
        assertEquals(Notifier.OPEN_SHARED, NoticeRules.restOpens(shares))
        // The two oldest (the rest) are an event and a share: the account opens.
        val mixed = listOf(notice("ce:old", at = 0L), notice("sh:old", at = 1L, thing = NoticeThing.MAILBOX)) +
            (2..11).map { notice("ce:$it", at = it.toLong()) }
        assertEquals(NoticeRules.OPEN_ACCOUNT, NoticeRules.restOpens(mixed))
    }

    @Test
    fun noticesAreNotHandledWhenTheyCannotReachTheScreen() {
        assertTrue(NoticeRules.canShow(appEnabled = true, channelImportance = 3, gone = false))
        assertTrue(NoticeRules.canShow(appEnabled = true, channelImportance = null, gone = false))
        assertFalse(NoticeRules.canShow(appEnabled = false, channelImportance = 3, gone = false))
        assertFalse(NoticeRules.canShow(appEnabled = true, channelImportance = NoticeRules.IMPORTANCE_NONE, gone = false))
        assertFalse(NoticeRules.canShow(appEnabled = true, channelImportance = 3, gone = true))
    }

    @Test
    fun anAccountsNoticesAreItsOwnIncludingTheLegacyAccount() {
        val legacy = record("a1", legacy = true)
        val other = record("b2")
        val n = notice("ce:1")
        assertTrue(NotificationKeys.owns(legacy, NoticeRules.tag(legacy, n), NoticeRules.ID))
        assertTrue(NotificationKeys.owns(legacy, NoticeRules.restTag(legacy), NoticeRules.ID))
        assertTrue(NotificationKeys.owns(other, NoticeRules.tag(other, n), NoticeRules.ID))
        assertFalse(NotificationKeys.owns(other, NoticeRules.tag(legacy, n), NoticeRules.ID))
        assertFalse(NotificationKeys.owns(legacy, NoticeRules.tag(other, n), NoticeRules.ID))
        // "a1" must not own the notices of an account "a10".
        assertFalse(NotificationKeys.owns(legacy, NoticeRules.tag(record("a10"), n), NoticeRules.ID))
    }

    @Test
    fun aTapOnAnEventOpensTheAgendaAndOnAShareSharedWithMe() {
        assertEquals(Notifier.OPEN_CALENDAR, NoticeRules.opens(notice("ce:1")))
        assertEquals(Notifier.OPEN_SHARED, NoticeRules.opens(notice("sh:1", thing = NoticeThing.CALENDAR)))
        assertEquals(Notifier.OPEN_SHARED, NoticeRules.opens(notice("sh:2", thing = NoticeThing.OTHER)))
    }
}
