package ovh.kweb.mail.ui.calendar

import uniffi.kweb_core.EventInput
import uniffi.kweb_core.UpdateGuest
import uniffi.kweb_core.Exception as CoreException

/** What one try to save an entry came to. */
sealed interface SaveOutcome {
    /** Saved, or nothing to save. */
    data object Saved : SaveOutcome

    /** Not saved: these guests get an update, and the user has to agree first. */
    data class Ask(val guests: List<UpdateGuest>) : SaveOutcome
}

/**
 * The save of the event form: when guests would get an update the user is asked first, and only the guests the user
 * agreed to are told (the core refuses when they are no longer the event's guests). Blocks: run it off the main thread.
 */
class EventSaver(private val backend: EventFormBackend) {
    /**
     * Saves [input] for [eventId] (null: a new entry). [dirty] is whether the form changed: an unchanged one saves
     * nothing. [agreed] is the guests the user agreed to be told, null when not asked yet.
     */
    fun save(eventId: String?, input: EventInput, dirty: Boolean, agreed: List<UpdateGuest>? = null): SaveOutcome {
        if (eventId == null) {
            backend.save(null, input)
            return SaveOutcome.Saved
        }
        if (!dirty) return SaveOutcome.Saved
        if (agreed == null) {
            val guests = backend.updateGuests(eventId, input)
            if (guests.isNotEmpty()) return SaveOutcome.Ask(guests)
            backend.saveTelling(eventId, input, emptyList())
            return SaveOutcome.Saved
        }
        try {
            backend.saveTelling(eventId, input, agreed.map { it.address })
        } catch (e: CoreException.Invalid) {
            // Most likely the guests changed after the question: ask again with the names as they are now.
            val now = backend.updateGuests(eventId, input)
            if (now.isNotEmpty() && now.map { it.address } != agreed.map { it.address }) return SaveOutcome.Ask(now)
            throw e
        }
        return SaveOutcome.Saved
    }
}
