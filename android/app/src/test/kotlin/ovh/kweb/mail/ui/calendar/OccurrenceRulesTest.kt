package ovh.kweb.mail.ui.calendar

import java.time.LocalDate
import java.time.LocalTime
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.kweb_core.Calendar
import uniffi.kweb_core.EventDetail
import uniffi.kweb_core.EventInput
import uniffi.kweb_core.Frequency
import uniffi.kweb_core.Participant
import uniffi.kweb_core.RepeatRule

private val weekly = RepeatRule(Frequency.WEEKLY, 1u, listOf("tu"), "2026-11-30", null)

internal fun occurrence(
    repeat: RepeatRule? = weekly,
    complex: Boolean = false,
    task: Boolean = false,
    allDay: Boolean = false,
    alerts: List<UInt> = listOf(10u, 60u),
    participants: List<Participant> = emptyList(),
    myStatus: String? = null,
) = EventDetail(
    "e1",
    EventInput(
        "cal1", "Series", "Room 1", "", if (allDay) "2026-10-20T00:00:00" else "2026-10-20T10:00:00", "Europe/Berlin",
        if (allDay) 86_400u else 3600u, allDay, task, repeat, alerts,
    ),
    false, participants, myStatus, complex, true,
)

class OccurrenceRulesTest {
    private val rid = "2026-10-20T10:00:00"
    private val me = Participant("Alice", "alice@example.org", "accepted", false, true)
    private val boss = Participant("Boss", "boss@example.org", "accepted", true, false)

    @Test fun anOccurrenceOfARepeatingEventAsksWhichOnesToChange() {
        assertEquals(EditAsk.ONE_OR_ALL, OccurrenceRules.editAsk(occurrence(), rid))
        // Also a rule the app cannot show, and the user's own meeting.
        assertEquals(EditAsk.ONE_OR_ALL, OccurrenceRules.editAsk(occurrence(repeat = null, complex = true), rid))
        val organiser = listOf(me.copy(isOrganizer = true), boss.copy(isOrganizer = false))
        assertEquals(EditAsk.ONE_OR_ALL, OccurrenceRules.editAsk(occurrence(participants = organiser, myStatus = "accepted"), rid))
    }

    @Test fun whatDoesNotRepeatOrWasNotOpenedAsAnOccurrenceAsksNothing() {
        assertEquals(EditAsk.NONE, OccurrenceRules.editAsk(occurrence(repeat = null), rid))
        assertEquals(EditAsk.NONE, OccurrenceRules.editAsk(occurrence(repeat = null), null))
        assertEquals(EditAsk.NONE, OccurrenceRules.editAsk(occurrence(), null))
        assertEquals(EditAsk.NONE, OccurrenceRules.editAsk(occurrence(task = true), rid))
    }

    @Test fun anInvitationDoesNotOfferOnlyThisOne() {
        assertEquals(EditAsk.ALL_ONLY, OccurrenceRules.editAsk(occurrence(participants = listOf(boss, me), myStatus = "accepted"), rid))
    }

    @Test fun theFormHasTheOccurrenceAndNoRuleToCheck() {
        // The rule ended before the day this occurrence is moved to: that is not this form's to complain about.
        val moved = OccurrenceRules.form(occurrence()).withStart(date = LocalDate.of(2027, 1, 5))
        assertEquals("Series", moved.title)
        assertNull(moved.repeat)
        assertTrue(moved.repeatLocked)
        assertEquals(emptyList<Problem>(), EventForms.problems(moved))
        assertEquals(listOf(10, 60), moved.alerts)
        assertEquals("2027-01-05T10:00:00", EventForms.toInput(moved).start)
    }

    @Test fun theLockedRowsShowTheSeries() {
        val calendars = listOf(Calendar("cal1", "Work", null, true, true, true), Calendar("cal2", "Home", null, false, true, true))
        assertEquals(LockedValues("Work", false, weekly, listOf(10, 60)), OccurrenceRules.lockedValues(occurrence(), calendars))
        val unknown = OccurrenceRules.lockedValues(occurrence(complex = true, allDay = true, alerts = emptyList()), emptyList())
        assertEquals(LockedValues("", true, null, emptyList()), unknown)
        assertEquals(LockedField.entries.size, LockedField.entries.map { it.reason }.distinct().size)
    }

    @Test fun onlyTitleTimeLengthPlaceAndNotesCanBeChanged() {
        val opened = OccurrenceRules.form(occurrence())
        val tried = opened.copy(
            calendarId = "cal2", isTask = true, allDay = true, zone = "Asia/Tokyo", repeat = RepeatForm(Frequency.DAILY), repeatLocked = false, alerts = listOf(5),
            title = "New", location = "Room 2", description = "Notes",
            startDate = LocalDate.of(2026, 10, 21), startTime = LocalTime.of(12, 0), endDate = LocalDate.of(2026, 10, 21), endTime = LocalTime.of(14, 0),
        )
        val kept = OccurrenceRules.keepLocked(opened, tried)
        assertEquals(
            opened.copy(title = "New", location = "Room 2", description = "Notes", startDate = tried.startDate, startTime = tried.startTime, endDate = tried.endDate, endTime = tried.endTime),
            kept,
        )
        // What is sent differs from what was opened only there, so the core never sees a change of the series.
        val (before, after) = EventForms.toInput(opened) to EventForms.toInput(kept)
        assertEquals(before, after.copy(title = before.title, location = before.location, description = before.description, start = before.start, durationSecs = before.durationSecs))
    }
}
