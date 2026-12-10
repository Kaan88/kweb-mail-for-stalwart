package ovh.kweb.mail.ui.calendar

import java.time.DayOfWeek
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.LocalTime
import java.time.ZoneId
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import uniffi.kweb_core.Frequency

class EventFormStateTest {
    private val blank = EventForms.blank("cal1", LocalDate.of(2026, 12, 10), LocalDateTime.of(2026, 12, 10, 9, 12), ZoneId.of("Europe/Istanbul"))

    @Test fun aChangedFormComesBackWithWhatItWasOpenedWith() {
        val loaded = blank.copy(
            loaded = LoadedTiming(blank.startDate, blank.startTime, blank.endDate, blank.endTime, false, false, "Europe/Istanbul", 3600uL),
            alerts = listOf(15, 60),
        )
        val form = loaded.copy(
            title = "Dentist \"Dr\" ö\nsecond line",
            location = "Room 2",
            description = "Bring the card",
            zone = null,
            repeat = RepeatForm(Frequency.WEEKLY, 2, setOf(DayOfWeek.MONDAY, DayOfWeek.FRIDAY), EndKind.ON_DATE, LocalDate.of(2027, 1, 31), ""),
            repeatLocked = true,
            loadedFloating = true,
        ).withStart(time = LocalTime.of(14, 30, 15))
        val text = EventFormState.write(form, loaded)!!
        assertEquals(form to loaded, EventFormState.read(text))
        // A new entry has no other form it was opened with than the blank one.
        val new = blank.copy(title = "Lunch", isTask = true, allDay = true)
        assertEquals(new to blank, EventFormState.read(EventFormState.write(new, blank)))
    }

    @Test fun anUnchangedOrUnreadableFormIsNotKept() {
        assertNull(EventFormState.write(blank, blank))
        assertNull(EventFormState.write(blank.copy(description = "x".repeat(EventFormState.MAX_CHARS)), blank))
        assertNull(EventFormState.read(null))
        assertNull(EventFormState.read("{\"v\":2}"))
        assertNull(EventFormState.read("{\"v\":1,\"form\":{\"title\":3}}"))
    }
}
