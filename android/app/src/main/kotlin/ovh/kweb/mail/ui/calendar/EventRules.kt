package ovh.kweb.mail.ui.calendar

import uniffi.kweb_core.DeleteInfo
import uniffi.kweb_core.DeleteRole
import uniffi.kweb_core.Participant
import uniffi.kweb_core.UpdateGuest

/** Small decisions of the event screen. */
object EventRules {
    /** At most this many guests are named in the question before an update or cancellation is sent; the rest are counted. */
    const val MAX_NAMED_GUESTS = 10

    /** The guests as one line: up to [MAX_NAMED_GUESTS] names, then [more] of how many are left. */
    fun guestNames(guests: List<UpdateGuest>, more: (Int) -> String): String {
        val shown = guests.take(MAX_NAMED_GUESTS).joinToString(", ") {
            if (it.name.isBlank()) it.address else "${it.name.trim()} (${it.address})"
        }
        val rest = guests.size - MAX_NAMED_GUESTS
        return if (rest > 0) "$shown, ${more(rest)}" else shown
    }

    /** The user was invited by someone else and can answer. */
    fun isInvitation(participants: List<Participant>, myStatus: String?): Boolean =
        myStatus != null && participants.any { it.isMe && !it.isOrganizer }

    /** What the delete button asks. */
    enum class DeleteAsk {
        /** One entry that does not repeat. */
        PLAIN,

        /** One occurrence of a repeating event was opened: only this one, or all of them. */
        ONE_OR_ALL,

        /** A repeating event opened without a particular occurrence: it goes with all its repeats. */
        WHOLE_SERIES,
    }

    fun deleteAsk(repeats: Boolean, recurrenceId: String?): DeleteAsk = when {
        !repeats -> DeleteAsk.PLAIN
        recurrenceId != null -> DeleteAsk.ONE_OR_ALL
        else -> DeleteAsk.WHOLE_SERIES
    }

    /** State of looking up who would be told before deleting one event. */
    sealed interface DeleteRoleLookup {
        /** Lookup is running for this opening of the dialog. */
        data object Pending : DeleteRoleLookup

        /** Lookup threw an error. */
        data object Failed : DeleteRoleLookup

        /** The core returned the role and guest lists. */
        data class Ready(val info: DeleteInfo) : DeleteRoleLookup
    }

    /** What the single-event delete dialog says about guests once the lookup is known. */
    sealed interface DeleteGuestNotice {
        data object None : DeleteGuestNotice
        data object Past : DeleteGuestNotice
        data class Told(val guests: List<UpdateGuest>) : DeleteGuestNotice
        data class SeriesOnly(val seriesGuests: List<UpdateGuest>) : DeleteGuestNotice
        data class ToldByScope(val occurrenceGuests: List<UpdateGuest>, val seriesGuests: List<UpdateGuest>) : DeleteGuestNotice
    }

    /** What the single-event delete dialog shows and whether its delete buttons are usable. */
    sealed interface DeleteDialogPlan {
        /** Checking who is invited; delete buttons are disabled. */
        data object Checking : DeleteDialogPlan

        /** Lookup failed or returned UNKNOWN; offers Try again and deletes nothing. */
        data object CouldNotCheck : DeleteDialogPlan

        /** Lookup succeeded with known roles; delete buttons are enabled. */
        data class Ready(val notice: DeleteGuestNotice, val guestsChanged: Boolean = false) : DeleteDialogPlan
    }

    /** Decides the dialog state for [ask] given [lookup]. */
    fun deleteDialogPlan(
        ask: DeleteAsk,
        lookup: DeleteRoleLookup,
        guestsChanged: Boolean = false,
    ): DeleteDialogPlan = when (lookup) {
        DeleteRoleLookup.Pending -> DeleteDialogPlan.Checking
        DeleteRoleLookup.Failed -> DeleteDialogPlan.CouldNotCheck
        is DeleteRoleLookup.Ready -> {
            val info = lookup.info
            val unknown = info.role == DeleteRole.UNKNOWN ||
                (ask == DeleteAsk.ONE_OR_ALL && (info.occurrenceRole == null || info.occurrenceRole == DeleteRole.UNKNOWN))
            if (unknown) {
                DeleteDialogPlan.CouldNotCheck
            } else {
                val notice = when {
                    info.role == DeleteRole.ORGANISER_PAST -> DeleteGuestNotice.Past
                    ask == DeleteAsk.ONE_OR_ALL && info.role == DeleteRole.ORGANISER -> when (info.occurrenceRole) {
                        DeleteRole.ORGANISER -> if (info.guests.map { it.address } == info.occurrenceGuests.map { it.address }) {
                            DeleteGuestNotice.Told(info.guests)
                        } else {
                            DeleteGuestNotice.ToldByScope(info.occurrenceGuests, info.guests)
                        }
                        else -> DeleteGuestNotice.SeriesOnly(info.guests)
                    }
                    info.role == DeleteRole.ORGANISER -> DeleteGuestNotice.Told(info.guests)
                    else -> DeleteGuestNotice.None
                }
                DeleteDialogPlan.Ready(notice, guestsChanged)
            }
        }
    }

    /** The guest addresses the user agreed would be told when deleting [scope]. */
    fun agreedGuests(info: DeleteInfo, scope: DeleteScope): List<String> = when (scope) {
        DeleteScope.ALL -> if (info.role == DeleteRole.ORGANISER) info.guests.map { it.address } else emptyList()
        DeleteScope.THIS_ONE -> if (info.occurrenceRole == DeleteRole.ORGANISER) info.occurrenceGuests.map { it.address } else emptyList()
    }

    /** The organizer first, then the user, then the others by name. */
    fun sorted(participants: List<Participant>): List<Participant> =
        participants.sortedWith(
            compareBy<Participant>({ !it.isOrganizer }, { !it.isMe }, { label(it).lowercase() }),
        )

    /** The name, or the address when there is no name. */
    fun label(participant: Participant): String = participant.name.trim().ifEmpty { participant.email.trim() }
}
