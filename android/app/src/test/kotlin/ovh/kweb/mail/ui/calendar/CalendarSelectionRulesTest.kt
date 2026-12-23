package ovh.kweb.mail.ui.calendar

import java.time.LocalDate
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import ovh.kweb.mail.ui.calendar.CalendarSelectionRules.Role
import ovh.kweb.mail.ui.calendar.CalendarSelectionRules.Scope
import uniffi.kweb_core.EventDeletion
import uniffi.kweb_core.Occurrence

class CalendarSelectionRulesTest {
    private fun entry(
        id: String,
        recurrence: String? = null,
        calendar: String = "c",
        task: Boolean = false,
        done: Boolean = false,
        repeats: Boolean = false,
        status: String? = null,
        at: Long = 100,
    ) = Occurrence(
        eventId = id, recurrenceId = recurrence, calendarId = calendar, title = id, location = "", startsAt = at, endsAt = at,
        allDay = false, isTask = task, isDone = done, isRecurring = repeats, myStatus = status,
    )

    @Test fun readOnlyCalendarsCannotBeChosen() {
        assertTrue(CalendarSelectionRules.selectable(entry("a"), setOf("other")))
        assertFalse(CalendarSelectionRules.selectable(entry("a", calendar = "ro"), setOf("ro")))
        val rows = listOf(entry("a"), entry("b", calendar = "ro"))
        assertEquals(setOf(CalendarSelectionRules.key(rows[0])), CalendarSelectionRules.all(rows, setOf("ro")))
        assertTrue(CalendarSelectionRules.allSelected(rows, CalendarSelectionRules.all(rows, setOf("ro")), setOf("ro")))
    }

    @Test fun choosingToggleAndPrune() {
        val a = entry("a")
        val b = entry("b")
        var chosen = CalendarSelectionRules.toggle(emptySet(), a)
        chosen = CalendarSelectionRules.toggle(chosen, b)
        assertEquals(listOf("a", "b"), CalendarSelectionRules.chosen(listOf(b, a), chosen).map { it.eventId }.sorted())
        assertEquals(emptySet<String>(), CalendarSelectionRules.toggle(CalendarSelectionRules.toggle(emptySet(), a), a))
        // An entry that went away is dropped.
        assertEquals(setOf(CalendarSelectionRules.key(a)), CalendarSelectionRules.prune(chosen, listOf(a)))
    }

    @Test fun tasksOnlyOffersDoneAndMove() {
        val open = entry("t", task = true)
        val done = entry("u", task = true, done = true)
        assertTrue(CalendarSelectionRules.tasksOnly(listOf(open, done)))
        assertFalse(CalendarSelectionRules.tasksOnly(listOf(open, entry("e"))))
        assertFalse(CalendarSelectionRules.tasksOnly(emptyList()))
        // The button ticks while any is open, opens when all are done.
        assertTrue(CalendarSelectionRules.marksDone(listOf(open, done)))
        assertFalse(CalendarSelectionRules.marksDone(listOf(done)))
        assertEquals(listOf("t"), CalendarSelectionRules.toChange(listOf(open, done), true).map { it.eventId })
        assertEquals(listOf("u"), CalendarSelectionRules.toChange(listOf(open, done), false).map { it.eventId })
        // A repeating task is not moved from here.
        assertTrue(CalendarSelectionRules.moveOffered(listOf(open, done)))
        assertFalse(CalendarSelectionRules.moveOffered(listOf(open, entry("r", task = true, repeats = true))))
    }

    @Test fun aMovedDateKeepsTheTimeOfDay() {
        val day = LocalDate.of(2026, 12, 9)
        val phone = java.time.ZoneId.of("Europe/Istanbul")
        // Floating and all-day entries only get the date; a zone the phone shares changes nothing else.
        assertEquals("2026-12-09T17:30:00", CalendarSelectionRules.movedStart("2026-11-18T17:30:00", null, false, phone, day))
        assertEquals("2026-12-09T00:00:00", CalendarSelectionRules.movedStart("2026-11-18T00:00:00", "Europe/Istanbul", true, phone, day))
        assertEquals("2026-12-09T17:30:00", CalendarSelectionRules.movedStart("2026-11-18T17:30:00", "Europe/Istanbul", false, phone, day))
        assertNull(CalendarSelectionRules.movedStart("", null, false, phone, day))
    }

    @Test fun aTaskInAnotherZoneKeepsItsTimeOnThePhone() {
        // 23:30 in Los Angeles is 10:30 the next day on the phone (UTC+3): moving it to the 9th puts it at 10:30 on the 9th
        // there, which is 23:30 on the 8th in Los Angeles.
        val phone = java.time.ZoneId.of("Europe/Istanbul")
        val day = LocalDate.of(2026, 12, 9)
        assertEquals("2026-12-08T23:30:00", CalendarSelectionRules.movedStart("2026-11-18T23:30:00", "America/Los_Angeles", false, phone, day))
    }

    @Test fun theSummaryCountsWhatTheDialogSays() {
        val chosen = listOf(
            entry("plain"),
            entry("series", recurrence = "2026-12-01T09:00:00", repeats = true),
            entry("mine", status = "accepted"),
            entry("theirs", status = "needs-action"),
            entry("task", task = true),
        )
        val roles = mapOf("mine" to Role.ORGANISER, "theirs" to Role.GUEST)
        val s = CalendarSelectionRules.summary(chosen, roles)
        assertEquals(CalendarSelectionRules.Summary(total = 5, repeating = 1, organiser = 1, guest = 1, tasks = 1, unknown = 0), s)
        assertTrue(CalendarSelectionRules.mustAsk(s, confirmSetting = false))
        // Plain entries are asked about only when the setting says so.
        val plain = CalendarSelectionRules.summary(listOf(entry("a"), entry("b", task = true)), emptyMap())
        assertFalse(CalendarSelectionRules.mustAsk(plain, confirmSetting = false))
        assertTrue(CalendarSelectionRules.mustAsk(plain, confirmSetting = true))
        // A guest-only entry does not need a question of its own.
        assertFalse(CalendarSelectionRules.mustAsk(CalendarSelectionRules.summary(listOf(entry("theirs")), roles), false))
    }

    @Test fun onlyTheEntriesThatAreMineAreMarkedToTellGuests() {
        val chosen = listOf(entry("plain"), entry("mine", status = "accepted"), entry("theirs", status = "needs-action"))
        val roles = mapOf("mine" to Role.ORGANISER, "theirs" to Role.GUEST)
        val items = CalendarSelectionRules.deletions(chosen, roles, Scope.ALL)
        assertEquals(
            listOf(EventDeletion("plain", null, false), EventDeletion("mine", null, true), EventDeletion("theirs", null, false)),
            items,
        )
    }

    @Test fun aSeriesGoesOnceOrOnlyTheChosenRepeats() {
        val one = entry("s", recurrence = "2026-12-01T09:00:00", repeats = true, at = 1)
        val two = entry("s", recurrence = "2026-12-02T09:00:00", repeats = true, at = 2)
        val other = entry("p")
        val chosen = listOf(one, two, other)
        assertEquals(
            listOf(EventDeletion("s", null, false), EventDeletion("p", null, false)),
            CalendarSelectionRules.deletions(chosen, emptyMap(), Scope.ALL),
        )
        assertEquals(
            listOf(
                EventDeletion("s", "2026-12-01T09:00:00", false),
                EventDeletion("s", "2026-12-02T09:00:00", false),
                EventDeletion("p", null, false),
            ),
            CalendarSelectionRules.deletions(chosen, emptyMap(), Scope.THIS_ONE),
        )
    }

    @Test fun aSeriesChosenSeveralTimesIsCountedOnce() {
        val one = entry("s", recurrence = "2026-12-01T09:00:00", repeats = true, status = "accepted", at = 1)
        val two = entry("s", recurrence = "2026-12-02T09:00:00", repeats = true, status = "accepted", at = 2)
        val s = CalendarSelectionRules.summary(listOf(one, two), mapOf("s" to Role.ORGANISER))
        assertEquals(listOf(1, 1, 1, 0), listOf(s.total, s.repeating, s.organiser, s.tasks))
        assertEquals(1, CalendarSelectionRules.distinctEvents(listOf(one, two)).size)
    }

    @Test fun anEntryWhoseGuestsCouldNotBeLookedUpIsLeftAlone() {
        val chosen = listOf(entry("ok"), entry("unsure", status = "accepted"))
        val roles = mapOf("unsure" to Role.UNKNOWN)
        assertEquals(listOf(EventDeletion("ok", null, false)), CalendarSelectionRules.deletions(chosen, roles, Scope.ALL))
        assertEquals(1, CalendarSelectionRules.summary(chosen, roles).unknown)
    }

    @Test fun onlyAParticipantNeedsItsGuestsLookedUp() {
        assertFalse(CalendarSelectionRules.needsRole(entry("a")))
        assertTrue(CalendarSelectionRules.needsRole(entry("a", status = "accepted")))
    }

    @Test fun pastOrganiserMeetingDoesNotAskOrNotifyGuests() {
        val past = entry("past", status = "accepted")
        val live = entry("live", status = "accepted")
        val roles = mapOf("past" to Role.ORGANISER_PAST, "live" to Role.ORGANISER)
        val pastOnly = CalendarSelectionRules.summary(listOf(past), roles)
        assertEquals(0, pastOnly.organiser)
        assertEquals(1, pastOnly.organiserPast)
        assertFalse(CalendarSelectionRules.mustAsk(pastOnly, confirmSetting = false))
        val both = CalendarSelectionRules.summary(listOf(past, live), roles)
        assertEquals(1, both.organiser)
        assertEquals(1, both.organiserPast)
        assertTrue(CalendarSelectionRules.mustAsk(both, confirmSetting = false))
        assertEquals(
            listOf(EventDeletion("past", null, false), EventDeletion("live", null, true)),
            CalendarSelectionRules.deletions(listOf(past, live), roles, Scope.ALL),
        )
    }
}
