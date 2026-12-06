package ovh.kweb.mail.ui.calendar

import java.time.DayOfWeek
import java.time.LocalDate
import java.time.YearMonth
import java.time.ZoneId
import uniffi.kweb_core.Occurrence

/** The jump to a date: the month grid, the days that have entries, and what the agenda loads for a far date. */
object JumpRules {
    /** The days of [entries] (events and tasks with a date; an entry of several days covers each) inside `[from, to)`. */
    fun datesWithEntries(entries: List<Occurrence>, zone: ZoneId, from: LocalDate, to: LocalDate): Set<LocalDate> =
        AgendaRules.group(entries, zone, from, to).map { it.date }.toSet()

    /** The days of [month] as weeks of seven, starting with [first]; a day of another month is null. */
    fun grid(month: YearMonth, first: DayOfWeek): List<List<LocalDate?>> {
        val lead = (month.atDay(1).dayOfWeek.value - first.value + 7) % 7
        val cells = List(lead) { null } + (1..month.lengthOfMonth()).map { month.atDay(it) }
        return cells.chunked(7).map { week -> week + List(7 - week.size) { null } }
    }

    /** The span the core is asked for to dot [month]: the month's days, the end exclusive. */
    fun monthWindow(month: YearMonth) = AgendaWindow.Window(month.atDay(1), month.plusMonths(1).atDay(1))

    /** The window the agenda holds once [date] is jumped to: the current one when it covers the date's week, else one around it. */
    fun windowFor(current: AgendaWindow.Window?, date: LocalDate, first: DayOfWeek): AgendaWindow.Window =
        AgendaWindow.next(current, WeekRules.weekStart(date, first))
}
