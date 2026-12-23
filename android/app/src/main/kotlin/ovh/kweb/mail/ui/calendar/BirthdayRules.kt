package ovh.kweb.mail.ui.calendar

import java.time.LocalDate
import java.time.MonthDay
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import java.util.Locale
import uniffi.kweb_core.AgendaBirthday
import uniffi.kweb_core.Birthday

/**
 * The contacts' birthdays in the agenda. They belong to a day's heading ([AgendaRules.Row.Header]) and are never an entry: they
 * cannot be chosen, changed or deleted. A birthday is a plain date, so no time zone is involved in placing it.
 */
object BirthdayRules {
    /** The birthdays of [window] from [ask] (the core's cache), or none, without asking, when they are switched off. */
    fun read(enabled: Boolean, window: AgendaWindow.Window, ask: (from: String, to: String) -> List<AgendaBirthday>): List<AgendaBirthday> =
        if (enabled) ask(window.from.toString(), window.to.toString()) else emptyList()

    /** [rows] with each day's birthdays in its heading; a day that has only birthdays gets a heading of its own, in its place. */
    fun addTo(rows: List<AgendaRules.Row>, birthdays: List<AgendaBirthday>): List<AgendaRules.Row> {
        if (birthdays.isEmpty()) return rows
        val left = birthdays.groupByTo(sortedMapOf()) { LocalDate.parse(it.date) }
        val out = ArrayList<AgendaRules.Row>(rows.size + left.size)
        for (row in rows) {
            if (row !is AgendaRules.Row.Header) {
                out += row
                continue
            }
            while (left.isNotEmpty() && left.firstKey().isBefore(row.date)) {
                val date = left.firstKey()
                out += AgendaRules.Row.Header(date, left.remove(date).orEmpty())
            }
            out += row.copy(birthdays = left.remove(row.date).orEmpty())
        }
        left.forEach { (date, list) -> out += AgendaRules.Row.Header(date, list) }
        return out
    }

    /** The days of [birthdays], for the dots of the month grid. */
    fun dates(birthdays: List<AgendaBirthday>): Set<LocalDate> = birthdays.mapTo(HashSet()) { LocalDate.parse(it.date) }

    /** "15 April 1990" as [locale] writes it, or "15 April" when the year is not known. */
    fun fullDate(birthday: Birthday, locale: Locale): String {
        val year = birthday.year
        val day = MonthDay.of(birthday.month.toInt(), birthday.day.toInt())
        return if (year == null) {
            DateTimeFormatter.ofPattern("d MMMM", locale).format(day)
        } else {
            DateTimeFormatter.ofLocalizedDate(FormatStyle.LONG).withLocale(locale).format(day.atYear(year))
        }
    }
}
