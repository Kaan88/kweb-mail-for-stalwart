package ovh.kweb.mail.ui.calendar

import ovh.kweb.mail.accounts.AccountSession
import android.app.Application
import android.util.Log
import android.os.Bundle
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.SavedStateHandle
import androidx.lifecycle.viewModelScope
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.ZoneId
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import ovh.kweb.mail.R
import ovh.kweb.mail.background.Background
import uniffi.kweb_core.Calendar
import uniffi.kweb_core.UpdateGuest
import uniffi.kweb_core.Exception as CoreException

enum class EditPhase { LOADING, READY, FAILED, MISSING, READ_ONLY, NO_CALENDAR }

data class EditState(
    val phase: EditPhase = EditPhase.LOADING,
    val form: EventForm? = null,
    /** The form as it was when it was opened, to tell whether the user changed anything. */
    val initial: EventForm? = null,
    /** The menu of calendars. */
    val calendars: List<Calendar> = emptyList(),
    val creating: Boolean = true,
    val saving: Boolean = false,
    val error: CalendarMessage? = null,
    /** The guests an update goes to, while the user is asked whether to send it; null when not asking. */
    val confirmGuests: List<UpdateGuest>? = null,
    /** Only one occurrence of a repeating event is changed: what the form shows of the series, locked. Null otherwise. */
    val locked: LockedValues? = null,
) {
    val dirty: Boolean get() = form != initial
}

/** The form for a new entry ([eventId] null) or for changing one. */
class EditEventViewModel(
    app: Application, private val session: AccountSession,
    private val eventId: String?,
    private val startHint: String?,
    /** The owner's account when the entry is in a calendar shared with the user; null for the user's own. */
    account: String? = null,
    /** What a NEW entry starts with (see [EventPrefill]); an entry that is being changed ignores it. */
    private val prefill: EventPrefill? = null,
    /** A new start for an entry that is being changed ("YYYY-MM-DDTHH:MM:SS"): the form opens with it and counts as changed. */
    private val startAt: String? = null,
    /** A place for an entry that is being changed: the form opens with it and counts as changed. */
    private val place: String? = null,
    /** The screen's saved state: a changed form is kept in it when Android ends the process (see [EventFormState]). */
    saved: SavedStateHandle? = null,
    /** The occurrence that alone is changed (the user's own calendars only); null: the entry itself. */
    recurrenceId: String? = null,
) : AndroidViewModel(app) {
    private val stateFlow = MutableStateFlow(EditState(creating = eventId == null))
    private val onlyOccurrence = recurrenceId.takeIf { account == null && eventId != null }
    private val backend = onlyOccurrence?.let { OccurrenceFormBackend({ session.core }, it) { EventForms.toInput(stateFlow.value.initial!!) } }
        ?: eventFormBackend({ session.core }, account)
    private val saver = EventSaver(backend)
    private val doneChannel = Channel<Unit>(Channel.BUFFERED)
    private var loadJob: Job? = null

    /** A changed form kept when the process ended, put back by the first read instead of the one it makes. */
    private var restored: Pair<EventForm, EventForm?>? = EventFormState.read(saved?.get<Bundle>(FORM_KEY)?.getString(FORM_KEY))

    init {
        saved?.setSavedStateProvider(FORM_KEY) {
            val now = stateFlow.value
            val text = now.form?.takeIf { now.phase == EditPhase.READY }?.let { EventFormState.write(it, now.initial) }
            Bundle().apply { if (text != null) putString(FORM_KEY, text) }
        }
    }

    val state: StateFlow<EditState> get() = stateFlow

    /** Sent once the entry is saved: the screen goes back without asking about changes. */
    val saved: Flow<Unit> get() = doneChannel.receiveAsFlow()

    /** Reads the entry. Does nothing while a read runs, and never replaces a form that is open. */
    fun load() {
        if (loadJob?.isActive == true) return
        if (stateFlow.value.let { it.phase == EditPhase.READY || it.phase == EditPhase.READ_ONLY }) return
        stateFlow.update { it.copy(phase = EditPhase.LOADING) }
        loadJob = viewModelScope.launch {
            try {
                val zone = ZoneId.systemDefault()
                val (all, detail) = withContext(Dispatchers.IO) {
                    backend.calendars() to eventId?.let { backend.event(it) }
                }
                val menu = FormChoices.calendars(all, detail?.input?.calendarId)
                val loadedForm = when {
                    detail == null -> null
                    onlyOccurrence != null -> OccurrenceRules.form(detail)
                    else -> EventForms.fromInput(detail.input, detail.hasComplexRepeat)
                }
                val form = if (detail != null && loadedForm != null) {
                    EventPrefills.moveTo(loadedForm, startAt).let { f -> if (place.isNullOrBlank()) f else f.copy(location = place.trim()) }
                } else {
                    val calendar = FormChoices.defaultCalendar(menu)
                    if (calendar == null) {
                        stateFlow.update { it.copy(phase = EditPhase.NO_CALENDAR) }
                        return@launch
                    }
                    val day = startHint?.let { runCatching { LocalDate.parse(it) }.getOrNull() } ?: LocalDate.now(zone)
                    val blank = EventForms.blank(calendar.id, day, LocalDateTime.now(zone), zone)
                    // Only a new entry: what the server has for an existing one is never overwritten from here.
                    if (prefill != null) EventPrefills.apply(blank, prefill) else blank
                }
                val readOnly = detail != null && !detail.mayWrite
                // The form the user had changed before Android ended the process comes back as it was, with what it was opened with.
                val back = restored?.takeIf { !readOnly }
                restored = null
                stateFlow.update {
                    it.copy(
                        phase = if (readOnly) EditPhase.READ_ONLY else EditPhase.READY,
                        form = back?.first ?: form,
                        // What the form was opened with is the way it was loaded, except a start the caller asked for: that is a change.
                        initial = if (back != null) back.second ?: back.first else loadedForm ?: form,
                        calendars = menu,
                        locked = detail?.takeIf { onlyOccurrence != null }?.let { d -> OccurrenceRules.lockedValues(d, menu) },
                    )
                }
            } catch (e: CancellationException) {
                throw e
            } catch (e: CoreException.Invalid) {
                Log.w(Background.TAG, "the entry to edit is gone: ${e.msg}")
                stateFlow.update { it.copy(phase = EditPhase.MISSING) }
            } catch (e: Exception) {
                Log.w(Background.TAG, "opening the form failed: ${e.javaClass.simpleName}")
                stateFlow.update { it.copy(phase = EditPhase.FAILED) }
            }
        }
    }

    /**
     * Changes the form; the error shown is about the form as it was, so it goes. Nothing changes while a save runs: the
     * save sends the form as it was when Save was tapped, and the screen closes after it, so a change then would be lost.
     */
    fun edit(change: (EventForm) -> EventForm) = stateFlow.update { state ->
        val changed = ovh.kweb.mail.ui.FormEdits.changed(state.saving, state.form) { form ->
            val next = change(form)
            if (state.locked != null && state.initial != null) OccurrenceRules.keepLocked(state.initial, next) else next
        }
        if (changed === state.form) state else state.copy(form = changed, error = null)
    }

    /** The "All day" switch: an entry without a zone that becomes timed gets the phone's. */
    fun setAllDay(on: Boolean) = edit { it.withAllDay(on, ZoneId.systemDefault().id) }

    fun dismissError() = stateFlow.update { it.copy(error = null) }

    /** Saves. A change to a meeting the user organises first asks, naming who is told (see [confirmSave]). */
    fun save() = startSave(agreed = null)

    /** The user agreed to send the update: saves and tells the guests. */
    fun confirmSave() {
        val agreed = stateFlow.value.confirmGuests ?: return
        stateFlow.update { it.copy(confirmGuests = null) }
        startSave(agreed = agreed)
    }

    fun cancelConfirm() = stateFlow.update { it.copy(confirmGuests = null) }

    private fun startSave(agreed: List<UpdateGuest>?) {
        val state = stateFlow.value
        val form = state.form ?: return
        if (state.saving) return
        val problems = EventForms.problems(form, hasCalendar = state.calendars.any { it.id == form.calendarId })
        if (problems.isNotEmpty()) {
            stateFlow.update { it.copy(error = CalendarMessage.Res(CalendarMessage.problem(problems.first()))) }
            return
        }
        stateFlow.update { it.copy(saving = true, error = null) }
        viewModelScope.launch {
            try {
                val input = EventForms.toInput(form)
                val outcome = withContext(Dispatchers.IO) { saver.save(eventId, input, state.dirty, agreed) }
                if (outcome is SaveOutcome.Ask) {
                    stateFlow.update { it.copy(saving = false, confirmGuests = outcome.guests) }
                    return@launch
                }
                doneChannel.send(Unit)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.w(Background.TAG, "saving an entry failed: ${e.javaClass.simpleName}")
                stateFlow.update { it.copy(saving = false, error = CalendarMessage.of(e, R.string.cal_save_failed)) }
            }
        }
    }
}

private const val FORM_KEY = "kweb.event_form"

/** Putting an [EventPrefill] into the blank form of a new entry. Nothing is saved: the user sees the form and saves it. */
internal object EventPrefills {
    /**
     * [blank] with the title, start, "All day" and "Task" of [prefill]. A timed entry keeps the blank form's length;
     * an all-day one is that one day. A start that cannot be read leaves the blank form's times as they are.
     */
    fun apply(blank: EventForm, prefill: EventPrefill): EventForm {
        val titled = blank.copy(title = prefill.title.trim()).withTask(prefill.isTask)
        val at = runCatching { LocalDateTime.parse(prefill.start.trim()) }.getOrNull() ?: return titled
        return if (prefill.allDay) {
            titled.copy(allDay = true, startDate = at.toLocalDate(), endDate = at.toLocalDate())
        } else {
            val started = titled.withStart(at.toLocalDate(), at.toLocalTime().withSecond(0).withNano(0))
            if (prefill.durationMinutes > 0 && !prefill.isTask) started.withEnd(started.start.plusMinutes(prefill.durationMinutes.toLong()).toLocalDate(), started.start.plusMinutes(prefill.durationMinutes.toLong()).toLocalTime()) else started
        }
    }

    /** [loaded] with the start [startAt] ("YYYY-MM-DDTHH:MM:SS"); the length stays. A start that cannot be read, or an all-day entry, is left alone. */
    fun moveTo(loaded: EventForm, startAt: String?): EventForm {
        val at = startAt?.let { runCatching { LocalDateTime.parse(it.trim()) }.getOrNull() } ?: return loaded
        if (loaded.allDay) return loaded
        return loaded.withStart(at.toLocalDate(), at.toLocalTime().withSecond(0).withNano(0))
    }
}
