package ovh.kweb.mail.ui.calendar

import uniffi.kweb_core.CoreInterface
import uniffi.kweb_core.EventInput
import uniffi.kweb_core.UpdateGuest

/**
 * What the event form asks of the core when it changes only the occurrence [recurrenceId] of a repeating event of the
 * user's own. [before] is the occurrence as the form was opened with it: the core refuses when it is no longer that.
 */
class OccurrenceFormBackend(
    private val core: () -> CoreInterface,
    private val recurrenceId: String,
    private val before: () -> EventInput,
) : EventFormBackend {
    override fun calendars() = core().calendars()
    override fun event(eventId: String) = core().event(eventId, recurrenceId)

    override fun save(eventId: String?, input: EventInput): String =
        saveTelling(requireNotNull(eventId) { "an occurrence belongs to an event" }, input, emptyList())

    override fun updateGuests(eventId: String, input: EventInput): List<UpdateGuest> =
        core().occurrenceUpdateGuests(eventId, recurrenceId, before(), input)

    override fun saveTelling(eventId: String, input: EventInput, told: List<String>): String {
        core().saveOccurrence(eventId, recurrenceId, before(), input, told)
        return eventId
    }
}
