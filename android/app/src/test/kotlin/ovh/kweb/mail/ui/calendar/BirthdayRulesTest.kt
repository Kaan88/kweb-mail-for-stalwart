package ovh.kweb.mail.ui.calendar

import java.time.LocalDate
import java.time.ZoneOffset
import java.util.Locale
import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.kweb_core.AgendaBirthday
import uniffi.kweb_core.Birthday
import uniffi.kweb_core.Occurrence

class BirthdayRulesTest {
    private val zone = ZoneOffset.UTC
    private val day = LocalDate.of(2026, 12, 30)

    private fun birthday(date: LocalDate, id: String = "c$date") = AgendaBirthday(contactId = id, name = "Ann Example", date = date.toString(), age = null)

    private fun entry(date: LocalDate) = Occurrence(
        eventId = "e$date",
        recurrenceId = null,
        calendarId = "c",
        title = "t",
        startsAt = date.atTime(10, 0).toEpochSecond(zone),
        endsAt = date.atTime(11, 0).toEpochSecond(zone),
        allDay = false,
        location = "",
        myStatus = null,
        isTask = false,
        isDone = false,
        isRecurring = false,
    )

    private fun rows(vararg dates: LocalDate) = AgendaRules.rows(AgendaRules.group(dates.map(::entry), zone), zone)

    private fun shape(rows: List<AgendaRules.Row>) = rows.map {
        when (it) {
            is AgendaRules.Row.Header -> "${it.date} ${it.birthdays.map { b -> b.contactId }}"
            is AgendaRules.Row.Entry -> it.occurrence.eventId
        }
    }

    @Test fun birthdaysGoUnderTheirDayAndADayWithoutEntriesGetsAHeadingInItsPlace() {
        val shown = BirthdayRules.addTo(
            rows(day, day.plusDays(3)),
            listOf(
                birthday(day.plusDays(9), "last"), birthday(day.minusDays(1), "first"), birthday(day, "a"), birthday(day, "b"),
                birthday(day.plusDays(2), "new year"),
            ),
        )
        assertEquals(
            listOf(
                "2026-12-29 [first]", "2026-12-30 [a, b]", "e2026-12-30", "2027-01-01 [new year]", "2027-01-02 []", "e2027-01-02",
                "2027-01-08 [last]",
            ),
            shape(shown),
        )
    }

    @Test fun anAgendaWithOnlyBirthdaysIsNotEmpty() =
        assertEquals(listOf("2026-12-30 [a]"), shape(BirthdayRules.addTo(emptyList(), listOf(birthday(day, "a")))))

    @Test fun withoutBirthdaysTheRowsAreAsTheyWere() {
        val rows = rows(day)
        assertSame(rows, BirthdayRules.addTo(rows, emptyList()))
    }

    @Test fun aBirthdayIsNoEntryOfTheListButItsDayHasADotAndCanBeScrolledTo() {
        val shown = BirthdayRules.addTo(rows(day), listOf(birthday(day, "a"), birthday(day.plusDays(4), "b")))
        // What can be chosen, deleted or moved are the entries.
        assertEquals(listOf("e2026-12-30"), shown.filterIsInstance<AgendaRules.Row.Entry>().map { it.occurrence.eventId })
        assertEquals(setOf(day, day.plusDays(4)), JumpRules.datesOfRows(shown))
        assertEquals(setOf(day, day.plusDays(4)), BirthdayRules.dates(listOf(birthday(day), birthday(day.plusDays(4)))))
        assertEquals(2, AgendaRules.indexOfDay(shown, day.plusDays(1)))
    }

    @Test fun theCoreIsAskedForTheWindowsOwnDaysAndNotAtAllWhenSwitchedOff() {
        val window = AgendaWindow.Window(day, day.plusDays(7))
        val asked = ArrayList<Pair<String, String>>()
        val ask = { from: String, to: String -> asked += from to to; listOf(birthday(day)) }
        assertTrue(BirthdayRules.read(false, window, ask).isEmpty())
        assertTrue(asked.isEmpty())
        assertEquals(1, BirthdayRules.read(true, window, ask).size)
        assertEquals(listOf("2026-12-30" to "2027-01-06"), asked)
    }

    @Test fun theDateOnTheContactHasTheYearOnlyWhenItIsKnown() {
        assertEquals("15 April 1990", BirthdayRules.fullDate(Birthday(1990, 4u, 15u), Locale.UK))
        assertEquals("April 15, 1990", BirthdayRules.fullDate(Birthday(1990, 4u, 15u), Locale.US))
        assertEquals("15 April", BirthdayRules.fullDate(Birthday(null, 4u, 15u), Locale.UK))
        assertEquals("29 February", BirthdayRules.fullDate(Birthday(null, 2u, 29u), Locale.UK))
    }
}
