package ovh.kweb.mail.ui.calendar

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import ovh.kweb.mail.R
import uniffi.kweb_core.Calendar
import uniffi.kweb_core.EventDetail
import uniffi.kweb_core.EventInput
import uniffi.kweb_core.Occurrence

/** What the screens show of a calendar that is filled from a subscription. */
class SubscribedCalendarsTest {
    private fun detail(mayWrite: Boolean, fromSubscription: Boolean) = EventDetail(
        eventId = "e", input = EventInput("c", "Holiday", "", "", "2026-11-20T09:00:00", "Europe/Istanbul", 3600uL, false, false, null, emptyList()),
        isDone = false, participants = emptyList(), myStatus = null, hasComplexRepeat = false, mayWrite = mayWrite,
        fromSubscription = fromSubscription,
    )

    private fun task(calendar: String) = Occurrence(
        eventId = "t", recurrenceId = null, calendarId = calendar, title = "t", location = "", startsAt = 1, endsAt = 1,
        allDay = false, isTask = true, isDone = false, isRecurring = false, myStatus = null,
    )

    @Test fun theLineIsShownOnlyForAnEntryFromASubscription() {
        assertEquals(R.string.cal_subscribed, SubscribedCalendars.line(detail(mayWrite = false, fromSubscription = true)))
        assertNull(SubscribedCalendars.line(detail(mayWrite = true, fromSubscription = false)))
        // Read-only for another reason: the line would be wrong.
        assertNull(SubscribedCalendars.line(detail(mayWrite = false, fromSubscription = false)))
        assertEquals(R.string.cal_subscribed, SubscribedCalendars.editorLine(true))
        assertEquals(R.string.cal_read_only, SubscribedCalendars.editorLine(false))
    }

    @Test fun aTaskThatCanOnlyBeReadCannotBeTicked() {
        assertTrue(SubscribedCalendars.tickable(task("own"), selecting = false, readOnly = setOf("feed")))
        assertFalse(SubscribedCalendars.tickable(task("feed"), selecting = false, readOnly = setOf("feed")))
        assertFalse(SubscribedCalendars.tickable(task("own"), selecting = true, readOnly = setOf("feed")))
    }

    @Test fun aNewEntryNeverStartsInASubscribedCalendarEvenWhenItIsTheDefault() {
        val feed = Calendar("feed", "Holidays", null, isDefault = true, isVisible = true, mayWrite = false, fromSubscription = true)
        val own = Calendar("own", "Personal", null, isDefault = false, isVisible = true, mayWrite = true)
        val menu = FormChoices.calendars(listOf(feed, own), null)
        assertEquals(listOf("own"), menu.map { it.id })
        assertEquals("own", FormChoices.defaultCalendar(menu)?.id)
    }
}
