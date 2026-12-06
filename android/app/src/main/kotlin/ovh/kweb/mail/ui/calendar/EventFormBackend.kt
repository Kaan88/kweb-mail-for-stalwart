package ovh.kweb.mail.ui.calendar

import uniffi.kweb_core.Calendar
import uniffi.kweb_core.Core
import uniffi.kweb_core.EventDetail
import uniffi.kweb_core.EventInput
import uniffi.kweb_core.UpdateGuest

/**
 * What the event form asks of the core: the user's own calendars, or the calendars a user shared (one account).
 * One form, two backends. Every call blocks: run it off the main thread.
 */
interface EventFormBackend {
    fun calendars(): List<Calendar>
    fun event(eventId: String): EventDetail
    fun save(eventId: String?, input: EventInput): String

    /** Who gets an update if this event is saved as [input]: empty unless the user organises it with guests and the change is one they see (the core decides). */
    fun updateGuests(eventId: String, input: EventInput): List<UpdateGuest>

    /** Saves a change to an event; the core tells the guests [told] (addresses the user agreed to; none: nobody) and refuses when the guests are no longer those. */
    fun saveTelling(eventId: String, input: EventInput, told: List<String>): String
}

class CoreEventFormBackend(private val core: () -> Core) : EventFormBackend {
    override fun calendars() = core().calendars()
    override fun event(eventId: String) = core().event(eventId, null)
    override fun save(eventId: String?, input: EventInput) = core().saveEvent(eventId, input)
    override fun updateGuests(eventId: String, input: EventInput) = core().eventUpdateGuests(eventId, input)
    override fun saveTelling(eventId: String, input: EventInput, told: List<String>) = core().saveEventTelling(eventId, input, told)
}

/** The calendars [account] shares. */
class SharedEventFormBackend(private val core: () -> Core, private val account: String) : EventFormBackend {
    override fun calendars() = core().sharedCalendars(account)
    override fun event(eventId: String) = core().sharedEvent(account, eventId, null)
    override fun save(eventId: String?, input: EventInput) = core().sharedSaveEvent(account, eventId, input)
    // Changing a shared event tells nobody, as before.
    override fun updateGuests(eventId: String, input: EventInput): List<UpdateGuest> = emptyList()
    override fun saveTelling(eventId: String, input: EventInput, told: List<String>) = save(eventId, input)
}

/** The backend of the form for [account] (null: the user's own). */
fun eventFormBackend(core: () -> Core, account: String?): EventFormBackend =
    if (account == null) CoreEventFormBackend(core) else SharedEventFormBackend(core, account)
