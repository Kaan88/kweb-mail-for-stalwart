package ovh.kweb.mail.ui.calendar

import androidx.annotation.StringRes
import ovh.kweb.mail.R
import uniffi.kweb_core.Calendar
import uniffi.kweb_core.EventDetail
import uniffi.kweb_core.RepeatRule

/** What the Edit button asks. */
enum class EditAsk {
    /** Nothing: the form opens. */
    NONE,

    /** One occurrence of a repeating event was opened: only this one, or all of them. */
    ONE_OR_ALL,

    /** The same, but someone else organises the event: one occurrence cannot be changed, so only all of them is offered. */
    ALL_ONLY,
}

/** What an occurrence cannot have on its own: the form shows it and does not let it be changed. */
enum class LockedField(@StringRes val reason: Int) {
    CALENDAR(R.string.occ_locked_calendar),
    ALL_DAY(R.string.occ_locked_all_day),
    REPEAT(R.string.occ_locked_repeat),

    /** Stalwart takes a reminder of one occurrence without an error and does not keep it. */
    REMINDERS(R.string.occ_locked_reminders),
}

/** The values of the [LockedField]s, for the form's rows. */
data class LockedValues(
    /** Empty when the calendar's name is not known. */
    val calendar: String,
    val allDay: Boolean,
    /** Null for a rule the app cannot put into words. */
    val repeat: RepeatRule?,
    val alerts: List<Int>,
)

/** Changing one occurrence of a repeating event: what is asked first, and what the form lets the user change. */
object OccurrenceRules {
    /** What to ask before the form of [detail] opens. [recurrenceId] is the occurrence that was opened, null for none in particular. */
    fun editAsk(detail: EventDetail, recurrenceId: String?): EditAsk = when {
        recurrenceId == null || detail.input.isTask -> EditAsk.NONE
        detail.input.repeat == null && !detail.hasComplexRepeat -> EditAsk.NONE
        EventRules.isInvitation(detail.participants, detail.myStatus) -> EditAsk.ALL_ONLY
        else -> EditAsk.ONE_OR_ALL
    }

    /** The form of one occurrence. The rule is the series', so it is not in the form and nothing checks it. */
    fun form(detail: EventDetail): EventForm = EventForms.fromInput(detail.input, hasComplexRepeat = true)

    fun lockedValues(detail: EventDetail, calendars: List<Calendar>): LockedValues = LockedValues(
        calendar = calendars.firstOrNull { it.id == detail.input.calendarId }?.name.orEmpty(),
        allDay = detail.input.allDay,
        repeat = detail.input.repeat.takeUnless { detail.hasComplexRepeat },
        alerts = detail.input.alertMinutes.map { it.toInt() },
    )

    /** [changed] with everything an occurrence cannot have on its own as [opened] has it. */
    fun keepLocked(opened: EventForm, changed: EventForm): EventForm = changed.copy(
        calendarId = opened.calendarId,
        isTask = opened.isTask,
        allDay = opened.allDay,
        zone = opened.zone,
        repeat = opened.repeat,
        repeatLocked = opened.repeatLocked,
        alerts = opened.alerts,
    )
}
