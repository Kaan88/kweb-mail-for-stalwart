package ovh.kweb.mail.ui.calendar

import java.time.LocalDate
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import ovh.kweb.mail.ui.calendar.CalendarSelectionRules.BatchGuestNotice
import ovh.kweb.mail.ui.calendar.CalendarSelectionRules.Role
import ovh.kweb.mail.ui.calendar.CalendarSelectionRules.RoleInfo
import ovh.kweb.mail.ui.calendar.CalendarSelectionRules.RoleKey
import ovh.kweb.mail.ui.calendar.CalendarSelectionRules.Scope
import uniffi.kweb_core.DeleteTarget
import uniffi.kweb_core.EventDeletion
import uniffi.kweb_core.Occurrence
import uniffi.kweb_core.UpdateGuest

class CalendarSelectionRulesTest {
    private val boss = UpdateGuest("Boss", "boss@x.org")
    private val carol = UpdateGuest("Carol", "carol@x.org")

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
        val roles = mapOf(
            RoleKey("mine") to RoleInfo(Role.ORGANISER, listOf(boss)),
            RoleKey("theirs") to RoleInfo(Role.GUEST),
        )
        val s = CalendarSelectionRules.summary(chosen, roles)
        assertEquals(
            CalendarSelectionRules.Summary(total = 5, repeating = 1, organiser = 1, guest = 1, tasks = 1, unknown = 0, guests = listOf(boss)),
            s,
        )
        assertTrue(CalendarSelectionRules.mustAsk(s, confirmSetting = false))
        // Plain entries are asked about only when the setting says so.
        val plain = CalendarSelectionRules.summary(listOf(entry("a"), entry("b", task = true)), emptyMap())
        assertFalse(CalendarSelectionRules.mustAsk(plain, confirmSetting = false))
        assertTrue(CalendarSelectionRules.mustAsk(plain, confirmSetting = true))
        // A guest-only entry does not need a question of its own.
        assertFalse(CalendarSelectionRules.mustAsk(CalendarSelectionRules.summary(listOf(entry("theirs")), roles), false))
    }

    @Test fun onlyTheEntriesThatAreMineCarryAgreedGuestAddresses() {
        val chosen = listOf(entry("plain"), entry("mine", status = "accepted"), entry("theirs", status = "needs-action"))
        val roles = mapOf(
            RoleKey("mine") to RoleInfo(Role.ORGANISER, listOf(boss)),
            RoleKey("theirs") to RoleInfo(Role.GUEST),
        )
        val items = CalendarSelectionRules.deletions(chosen, roles, Scope.ALL)
        assertEquals(
            listOf(
                EventDeletion("plain", null, emptyList()),
                EventDeletion("mine", null, listOf("boss@x.org")),
                EventDeletion("theirs", null, emptyList()),
            ),
            items,
        )
    }

    @Test fun aSeriesGoesOnceOrOnlyTheChosenRepeats() {
        val one = entry("s", recurrence = "2026-12-01T09:00:00", repeats = true, at = 1)
        val two = entry("s", recurrence = "2026-12-02T09:00:00", repeats = true, at = 2)
        val other = entry("p")
        val chosen = listOf(one, two, other)
        assertEquals(
            listOf(EventDeletion("s", null, emptyList()), EventDeletion("p", null, emptyList())),
            CalendarSelectionRules.deletions(chosen, emptyMap(), Scope.ALL),
        )
        assertEquals(
            listOf(
                EventDeletion("s", "2026-12-01T09:00:00", emptyList()),
                EventDeletion("s", "2026-12-02T09:00:00", emptyList()),
                EventDeletion("p", null, emptyList()),
            ),
            CalendarSelectionRules.deletions(chosen, emptyMap(), Scope.THIS_ONE),
        )
    }

    @Test fun aSeriesChosenSeveralTimesIsCountedOnce() {
        val one = entry("s", recurrence = "2026-12-01T09:00:00", repeats = true, status = "accepted", at = 1)
        val two = entry("s", recurrence = "2026-12-02T09:00:00", repeats = true, status = "accepted", at = 2)
        val s = CalendarSelectionRules.summary(listOf(one, two), mapOf(RoleKey("s") to RoleInfo(Role.ORGANISER, listOf(boss))))
        assertEquals(listOf(1, 1, 1, 0), listOf(s.total, s.repeating, s.organiser, s.tasks))
        assertEquals(1, CalendarSelectionRules.distinctEvents(listOf(one, two)).size)
    }

    @Test fun anEntryWhoseGuestsCouldNotBeLookedUpIsLeftAlone() {
        val chosen = listOf(entry("ok"), entry("unsure", status = "accepted"))
        val roles = mapOf(RoleKey("unsure") to RoleInfo(Role.UNKNOWN))
        assertEquals(listOf(EventDeletion("ok", null, emptyList())), CalendarSelectionRules.deletions(chosen, roles, Scope.ALL))
        assertEquals(1, CalendarSelectionRules.summary(chosen, roles).unknown)
    }

    @Test fun onlyAParticipantNeedsItsGuestsLookedUpAndRepeatingTargetsIncludeOccurrences() {
        assertFalse(CalendarSelectionRules.needsRole(entry("a")))
        assertTrue(CalendarSelectionRules.needsRole(entry("a", status = "accepted")))
        val chosen = listOf(
            entry("plain"),
            entry("single", status = "accepted"),
            entry("series", recurrence = "2020-05-10T10:00:00", repeats = true, status = "accepted", at = 1),
            entry("series", recurrence = "2099-05-10T10:00:00", repeats = true, status = "accepted", at = 2),
        )
        assertEquals(
            listOf(
                DeleteTarget("single", null),
                DeleteTarget("series", null),
                DeleteTarget("series", "2020-05-10T10:00:00"),
                DeleteTarget("series", "2099-05-10T10:00:00"),
            ),
            CalendarSelectionRules.roleTargets(chosen),
        )
    }

    @Test fun pastOrganiserMeetingDoesNotAskOrNotifyGuests() {
        val past = entry("past", status = "accepted")
        val live = entry("live", status = "accepted")
        val roles = mapOf(
            RoleKey("past") to RoleInfo(Role.ORGANISER_PAST),
            RoleKey("live") to RoleInfo(Role.ORGANISER, listOf(boss)),
        )
        val pastOnly = CalendarSelectionRules.summary(listOf(past), roles)
        assertEquals(0, pastOnly.organiser)
        assertEquals(1, pastOnly.organiserPast)
        assertFalse(CalendarSelectionRules.mustAsk(pastOnly, confirmSetting = false))
        val both = CalendarSelectionRules.summary(listOf(past, live), roles)
        assertEquals(1, both.organiser)
        assertEquals(1, both.organiserPast)
        assertTrue(CalendarSelectionRules.mustAsk(both, confirmSetting = false))
        assertEquals(
            listOf(EventDeletion("past", null, emptyList()), EventDeletion("live", null, listOf("boss@x.org"))),
            CalendarSelectionRules.deletions(listOf(past, live), roles, Scope.ALL),
        )
        assertEquals(
            BatchGuestNotice.Told(organiserCount = 1, guests = listOf(boss), pastCount = 1),
            CalendarSelectionRules.batchGuestNotice(both, both),
        )
    }

    @Test fun pastOccurrenceOfRunningSeriesDistinguishesChosenFromWholeSeries() {
        val pastOcc = entry("s", recurrence = "2020-05-10T10:00:00", repeats = true, status = "accepted", at = 1)
        val futureOcc = entry("s", recurrence = "2099-05-10T10:00:00", repeats = true, status = "accepted", at = 2)
        val otherLive = entry("m", status = "accepted", at = 3)
        val roles = mapOf(
            RoleKey("s", null) to RoleInfo(Role.ORGANISER, listOf(boss)),
            RoleKey("s", "2020-05-10T10:00:00") to RoleInfo(Role.ORGANISER_PAST),
            RoleKey("s", "2099-05-10T10:00:00") to RoleInfo(Role.ORGANISER, listOf(boss)),
            RoleKey("m", null) to RoleInfo(Role.ORGANISER, listOf(carol)),
        )

        // 1. Only a past occurrence of a running series: whole series tells Boss, chosen tells nobody.
        val sAll = CalendarSelectionRules.summary(listOf(pastOcc), roles, Scope.ALL)
        val sOne = CalendarSelectionRules.summary(listOf(pastOcc), roles, Scope.THIS_ONE)
        assertEquals(
            BatchGuestNotice.SeriesOnly(seriesOrganiserCount = 1, seriesGuests = listOf(boss), chosenPastCount = 1),
            CalendarSelectionRules.batchGuestNotice(sAll, sOne),
        )
        assertEquals(
            listOf(EventDeletion("s", "2020-05-10T10:00:00", emptyList())),
            CalendarSelectionRules.deletions(listOf(pastOcc), roles, Scope.THIS_ONE),
        )
        assertEquals(
            listOf(EventDeletion("s", null, listOf("boss@x.org"))),
            CalendarSelectionRules.deletions(listOf(pastOcc), roles, Scope.ALL),
        )

        // 2. Both a past and a future occurrence of the same running series: same guest told, plus past note for chosen.
        val bothAll = CalendarSelectionRules.summary(listOf(pastOcc, futureOcc), roles, Scope.ALL)
        val bothOne = CalendarSelectionRules.summary(listOf(pastOcc, futureOcc), roles, Scope.THIS_ONE)
        assertEquals(
            BatchGuestNotice.Told(organiserCount = 1, guests = listOf(boss), pastCount = 1, pastOnlyInChosen = true),
            CalendarSelectionRules.batchGuestNotice(bothAll, bothOne),
        )

        // 3. Past occurrence of one live series + another live meeting: ByScope names each choice's guests.
        val mixedAll = CalendarSelectionRules.summary(listOf(pastOcc, otherLive), roles, Scope.ALL)
        val mixedOne = CalendarSelectionRules.summary(listOf(pastOcc, otherLive), roles, Scope.THIS_ONE)
        assertEquals(
            BatchGuestNotice.ByScope(
                chosenOrganiserCount = 1,
                chosenGuests = listOf(carol),
                chosenPastCount = 1,
                seriesOrganiserCount = 2,
                seriesGuests = listOf(boss, carol),
                seriesPastCount = 0,
            ),
            CalendarSelectionRules.batchGuestNotice(mixedAll, mixedOne),
        )
    }
}
