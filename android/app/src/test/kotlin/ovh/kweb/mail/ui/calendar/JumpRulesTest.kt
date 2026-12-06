package ovh.kweb.mail.ui.calendar

import java.time.DayOfWeek
import java.time.LocalDate
import java.time.YearMonth
import java.time.ZoneOffset
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.kweb_core.Occurrence

class JumpRulesTest {
    private val zone = ZoneOffset.UTC

    private fun entry(date: LocalDate, days: Long = 0, id: String = "e$date") = Occurrence(
        eventId = id,
        recurrenceId = null,
        calendarId = "c",
        title = "t",
        startsAt = date.atTime(10, 0).toEpochSecond(zone),
        endsAt = date.plusDays(days).atTime(11, 0).toEpochSecond(zone),
        allDay = false,
        location = "",
        myStatus = null,
        isTask = false,
        isDone = false,
        isRecurring = false,
    )

    @Test fun datesWithEntriesCoverEveryDayOfALongEntryInsideTheSpan() {
        val a = LocalDate.of(2026, 11, 12)
        val dates = JumpRules.datesWithEntries(listOf(entry(a), entry(a.plusDays(3), days = 1)), zone, a, a.plusDays(5))
        assertEquals(setOf(a, a.plusDays(3), a.plusDays(4)), dates)
    }

    @Test fun datesOutsideTheSpanAreLeftOut() {
        val a = LocalDate.of(2026, 11, 12)
        assertTrue(JumpRules.datesWithEntries(listOf(entry(a.plusDays(9))), zone, a, a.plusDays(5)).isEmpty())
    }

    @Test fun theGridStartsOnTheFirstWeekdayAndPadsWithNull() {
        // November 2026 starts on a Sunday.
        val monday = JumpRules.grid(YearMonth.of(2026, 11), DayOfWeek.MONDAY)
        assertEquals(List(6) { null } + LocalDate.of(2026, 11, 1), monday.first().take(7))
        assertEquals(30, monday.flatten().filterNotNull().size)
        assertTrue(monday.all { it.size == 7 })
        val sunday = JumpRules.grid(YearMonth.of(2026, 11), DayOfWeek.SUNDAY)
        assertEquals(LocalDate.of(2026, 11, 1), sunday.first().first())
        assertEquals(6, sunday.size)
        assertEquals(6, JumpRules.grid(YearMonth.of(2026, 2), DayOfWeek.MONDAY).size)
    }

    @Test fun theMonthWindowEndsOnTheFirstOfTheNextMonth() {
        val w = JumpRules.monthWindow(YearMonth.of(2026, 12))
        assertEquals(LocalDate.of(2026, 12, 1), w.from)
        assertEquals(LocalDate.of(2027, 1, 1), w.to)
    }

    @Test fun aNearDateKeepsTheWindowAndAFarOneLoadsANewOne() {
        val today = LocalDate.of(2026, 11, 12)
        val current = AgendaWindow.around(WeekRules.weekStart(today, DayOfWeek.MONDAY))
        assertEquals(current, JumpRules.windowFor(current, today.plusWeeks(2), DayOfWeek.MONDAY))
        val far = LocalDate.of(2028, 3, 15)
        val window = JumpRules.windowFor(current, far, DayOfWeek.MONDAY)
        assertTrue(window.from <= far && far < window.to)
        assertTrue(window != current)
    }

    @Test fun theJumpScrollsToTheDayOrTheNextOneWithEntries() {
        val d = LocalDate.of(2026, 11, 12)
        val rows = AgendaRules.rows(AgendaRules.group(listOf(entry(d), entry(d.plusDays(5))), zone), zone)
        assertEquals(0, AgendaRules.indexOfDay(rows, d))
        assertEquals(2, AgendaRules.indexOfDay(rows, d.plusDays(2)))
        assertNull(AgendaRules.indexOfDay(rows, d.plusDays(6)))
    }

    @Test fun theDotsComeFromTheAgendasDayHeadings() {
        val d = LocalDate.of(2026, 11, 12)
        val rows = AgendaRules.rows(AgendaRules.group(listOf(entry(d), entry(d.plusDays(3), days = 1)), zone), zone)
        assertEquals(setOf(d, d.plusDays(3), d.plusDays(4)), JumpRules.datesOfRows(rows))
    }

    @Test fun theSpokenDateHasTheYear() {
        assertTrue(JumpRules.fullDate(LocalDate.of(2026, 11, 12), java.util.Locale.US).contains("2026"))
    }
}
