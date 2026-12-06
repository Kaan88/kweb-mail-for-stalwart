package ovh.kweb.mail.ui.calendar

import java.time.DayOfWeek
import java.time.LocalDate
import java.time.YearMonth
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import java.util.Locale
import uniffi.kweb_core.Occurrence

/** The jump to a date: the month grid, the days that have entries, and what the agenda loads for a far date. */
object JumpRules {
    /** The days of [entries] (events and tasks with a date; an entry of several days covers each) inside `[from, to)`. */
    fun datesWithEntries(entries: List<Occurrence>, zone: ZoneId, from: LocalDate, to: LocalDate): Set<LocalDate> =
        AgendaRules.group(entries, zone, from, to).map { it.date }.toSet()

    /** The days that have a heading in the agenda's [rows]: the days with entries inside its window. */
    fun datesOfRows(rows: List<AgendaRules.Row>): Set<LocalDate> =
        rows.filterIsInstance<AgendaRules.Row.Header>().map { it.date }.toSet()

    /** "Thursday, 12 November 2026" in [locale], for screen readers. */
    fun fullDate(date: LocalDate, locale: Locale): String =
        DateTimeFormatter.ofLocalizedDate(FormatStyle.FULL).withLocale(locale).format(date)

    /** The days of [month] as six weeks of seven (so the dialog keeps its height), starting with [first]; a day of another month is null. */
    fun grid(month: YearMonth, first: DayOfWeek): List<List<LocalDate?>> {
        val lead = (month.atDay(1).dayOfWeek.value - first.value + 7) % 7
        val cells = List(lead) { null } + (1..month.lengthOfMonth()).map { month.atDay(it) }
        val weeks = cells.chunked(7).map { week -> week + List(7 - week.size) { null } }
        return weeks + List(6 - weeks.size) { List(7) { null } }
    }

    /** The span the core is asked for to dot [month]: the month's days, the end exclusive. */
    fun monthWindow(month: YearMonth) = AgendaWindow.Window(month.atDay(1), month.plusMonths(1).atDay(1))

    /** The window the agenda holds once [date] is jumped to: the current one when it covers the date's week, else one around it. */
    fun windowFor(current: AgendaWindow.Window?, date: LocalDate, first: DayOfWeek): AgendaWindow.Window =
        AgendaWindow.next(current, WeekRules.weekStart(date, first))
}
