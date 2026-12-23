package ovh.kweb.mail.ui.calendar

import java.lang.reflect.Proxy
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test
import uniffi.kweb_core.CoreInterface
import uniffi.kweb_core.EventInput
import uniffi.kweb_core.UpdateGuest
import uniffi.kweb_core.Exception as CoreException

/** One occurrence saved through the same [EventSaver] as every other entry: asked first, told exactly those. */
class OccurrenceFormBackendTest {
    private val rid = "2026-10-20T10:00:00"
    private val before = EventForms.toInput(OccurrenceRules.form(occurrence()))
    private val after = before.copy(title = "Only this one")
    private val guest = UpdateGuest("Guest", "guest@example.org")
    private val added = UpdateGuest("Added", "added@example.org")

    private val calls = mutableListOf<List<Any?>>()
    private var guests = listOf<UpdateGuest>()

    /** The guests as they are when the core writes; a list that is not told exactly is refused, as the core does. */
    private var guestsAtSave: List<UpdateGuest>? = null

    /** Everything the form should not call. */
    private val nothing = Proxy.newProxyInstance(javaClass.classLoader, arrayOf(CoreInterface::class.java)) { _, method, _ -> error("not expected: ${method.name}") } as CoreInterface

    private val core = object : CoreInterface by nothing {
        override fun event(eventId: String, recurrenceId: String?) = occurrence().also { calls += listOf("event", eventId, recurrenceId) }

        override fun occurrenceUpdateGuests(eventId: String, recurrenceId: String, before: EventInput, after: EventInput) =
            guests.also { calls += listOf("ask", eventId, recurrenceId, before, after) }

        override fun saveOccurrence(eventId: String, recurrenceId: String, before: EventInput, after: EventInput, told: List<String>) {
            calls += listOf("save", eventId, recurrenceId, before, after, told)
            guests = guestsAtSave ?: guests
            if (told != guests.map { it.address }) throw CoreException.Invalid("the guests changed")
        }
    }
    private val backend = OccurrenceFormBackend({ core }, rid) { before }
    private val saver = EventSaver(backend)

    private fun save(agreed: List<UpdateGuest>? = null): SaveOutcome = saver.save("e1", after, dirty = true, agreed = agreed)

    @Test fun theFormReadsTheOccurrenceAndSavesOnlyIt() {
        assertEquals("Series", backend.event("e1").input.title)
        assertEquals(SaveOutcome.Saved, save())
        assertEquals(
            listOf(listOf("event", "e1", rid), listOf("ask", "e1", rid, before, after), listOf("save", "e1", rid, before, after, emptyList<String>())),
            calls,
        )
    }

    @Test fun guestsAreNamedBeforeAnythingIsSaved() {
        guests = listOf(guest)
        assertEquals(SaveOutcome.Ask(listOf(guest)), save())
        assertEquals(listOf<Any?>("ask"), calls.map { it.first() })
        assertEquals(SaveOutcome.Saved, save(agreed = listOf(guest)))
        assertEquals(listOf(guest.address), calls.last().last())
    }

    @Test fun guestsAddedAfterTheQuestionAreAskedAboutAgain() {
        guests = listOf(guest)
        guestsAtSave = listOf(added, guest)
        assertEquals(SaveOutcome.Ask(listOf(added, guest)), save(agreed = listOf(guest)))
    }

    @Test fun aNewEntryIsNeverAnOccurrence() {
        assertThrows(IllegalArgumentException::class.java) { backend.save(null, after) }
        assertEquals(emptyList<Any?>(), calls)
    }
}
