package ovh.kweb.mail.ui.calendar

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test
import uniffi.kweb_core.Calendar
import uniffi.kweb_core.EventDetail
import uniffi.kweb_core.EventInput
import uniffi.kweb_core.UpdateGuest
import uniffi.kweb_core.Exception as CoreException

private class FakeEventBackend : EventFormBackend {
    var guests: List<UpdateGuest> = emptyList()
    /** The next [saveTelling] refuses once, and the guests are then [guestsAfter]. */
    var refuseOnce = false
    var guestsAfter: List<UpdateGuest> = emptyList()
    val plain = mutableListOf<String?>()
    val telling = mutableListOf<List<String>>()
    var asked = 0

    override fun calendars(): List<Calendar> = emptyList()
    override fun event(eventId: String): EventDetail = error("not used")
    override fun save(eventId: String?, input: EventInput): String { plain += eventId; return eventId ?: "new" }
    override fun updateGuests(eventId: String, input: EventInput): List<UpdateGuest> { asked++; return guests }
    override fun saveTelling(eventId: String, input: EventInput, told: List<String>): String {
        if (refuseOnce) {
            refuseOnce = false
            guests = guestsAfter
            throw CoreException.Invalid("the guests of this meeting changed")
        }
        telling += told
        return eventId
    }
}

class EventSaverTest {
    private val backend = FakeEventBackend()
    private val saver = EventSaver(backend)
    private val input = EventInput("c", "T", "", "", "2026-11-18T14:30:00", null, 3600u, false, false, null, emptyList())
    private val boss = UpdateGuest("Boss", "boss@x.org")
    private val newcomer = UpdateGuest("New", "new@x.org")

    @Test fun aNewEntryIsSavedAndNobodyIsAsked() {
        assertEquals(SaveOutcome.Saved, saver.save(null, input, dirty = true))
        assertEquals(listOf<String?>(null), backend.plain)
        assertEquals(0, backend.asked)
    }

    @Test fun anUnchangedFormSavesNothing() {
        backend.guests = listOf(boss)
        assertEquals(SaveOutcome.Saved, saver.save("e", input, dirty = false))
        assertTrue(backend.plain.isEmpty() && backend.telling.isEmpty())
    }

    @Test fun aChangeWithGuestsAsksFirstAndSavesNothing() {
        backend.guests = listOf(boss)
        assertEquals(SaveOutcome.Ask(listOf(boss)), saver.save("e", input, dirty = true))
        assertTrue(backend.telling.isEmpty())
    }

    @Test fun agreeingTellsExactlyThoseGuests() {
        assertEquals(SaveOutcome.Saved, saver.save("e", input, dirty = true, agreed = listOf(boss)))
        assertEquals(listOf(listOf("boss@x.org")), backend.telling)
    }

    @Test fun aChangeNobodySeesIsSavedWithoutAList() {
        assertEquals(SaveOutcome.Saved, saver.save("e", input, dirty = true))
        assertEquals(listOf(emptyList<String>()), backend.telling)
    }

    @Test fun guestsAddedAfterTheQuestionAskAgainWithTheNewNames() {
        backend.refuseOnce = true
        backend.guestsAfter = listOf(boss, newcomer)
        assertEquals(SaveOutcome.Ask(listOf(boss, newcomer)), saver.save("e", input, dirty = true, agreed = listOf(boss)))
        assertTrue(backend.telling.isEmpty())
    }

    @Test fun aRefusalThatIsNotAboutTheGuestsIsAnError() {
        backend.refuseOnce = true
        backend.guestsAfter = listOf(boss)
        try {
            saver.save("e", input, dirty = true, agreed = listOf(boss))
            fail("expected the refusal")
        } catch (e: CoreException.Invalid) {
            // shown to the user as a failed save
        }
    }
}
