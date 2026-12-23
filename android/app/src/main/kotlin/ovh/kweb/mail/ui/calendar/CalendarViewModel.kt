package ovh.kweb.mail.ui.calendar

import ovh.kweb.mail.accounts.AccountSession
import android.app.Application
import android.util.Log
import androidx.compose.foundation.lazy.LazyListState
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import java.time.LocalDate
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
import ovh.kweb.mail.ui.SessionState
import ovh.kweb.mail.ui.UiPrefs
import uniffi.kweb_core.AgendaBirthday
import uniffi.kweb_core.Occurrence
import uniffi.kweb_core.Exception as CoreException

data class AgendaState(
    val zone: ZoneId,
    val today: LocalDate,
    /** The day the week strip and the title are on. */
    val selected: LocalDate,
    val window: AgendaWindow.Window,
    /** Calendar ids in the core's order: a calendar's position gives its colour. */
    val calendarIds: List<String> = emptyList(),
    val entries: List<Occurrence> = emptyList(),
    /** The contacts' birthdays in the window; never among [entries]. */
    val birthdays: List<AgendaBirthday> = emptyList(),
    val rows: List<AgendaRules.Row> = emptyList(),
    /** An answer has come (from the core or from its cache) for the first time. */
    val loaded: Boolean = false,
    val refreshing: Boolean = false,
    /** The last try failed. What was loaded stays on screen. */
    val failed: Boolean = false,
    /** The server could not be reached: the entries are what the phone has. */
    val fromCache: Boolean = false,
    /** Calendars the user may not write to: their entries cannot be chosen. */
    val readOnlyIds: Set<String> = emptySet(),
)

/** Which view of the Calendar tab is shown: the agenda or the open tasks. */
enum class CalendarMode { AGENDA, TASKS }

/** The open tasks of the Tasks view; [entries] are the answer of the last load (a task ticked since stays, ticked, until the next one). */
data class TasksState(
    val loaded: Boolean = false,
    val refreshing: Boolean = false,
    val failed: Boolean = false,
    val entries: List<Occurrence> = emptyList(),
)

/** Something to say after a batch action, with an Undo when there is one. */
class UndoNotice(val text: String, val undo: (() -> Unit)?)

/** The delete dialog: what was chosen, who is on it, and what the dialog must say about it. */
class DeleteRequest(
    val chosen: List<Occurrence>,
    val roles: Map<String, CalendarSelectionRules.Role>,
    val summary: CalendarSelectionRules.Summary,
)

/**
 * The agenda: the entries around the selected week from the core, grouped by day. It lives as long
 * as the activity so that going to a mail and back keeps the week and the place in the list.
 */
class CalendarViewModel(app: Application, private val session: AccountSession) : AndroidViewModel(app) {
    private val stateFlow = MutableStateFlow(initial())
    private val messageChannel = Channel<CalendarMessage>(Channel.BUFFERED)
    private val scrollChannel = Channel<LocalDate>(Channel.BUFFERED)
    private var job: Job? = null
    private var tasksJob: Job? = null
    private val modeFlow = MutableStateFlow(CalendarMode.AGENDA)
    private val tasksFlow = MutableStateFlow(TasksState())
    private val selectionFlow = MutableStateFlow<Set<String>>(emptySet())
    private val deleteFlow = MutableStateFlow<DeleteRequest?>(null)
    private val noticeChannel = Channel<UndoNotice>(Channel.BUFFERED)
    private val busyFlow = MutableStateFlow(false)

    /** A day to scroll to once the answer of the fetch that was started for it is in. */
    private var pendingScroll: LocalDate? = null

    /** Counts loads: an answer that is not from the newest one is dropped. */
    private var generation = 0

    val state: StateFlow<AgendaState> get() = stateFlow

    /** The chip that is on; kept here so that it survives a visit to another screen. */
    val mode: StateFlow<CalendarMode> get() = modeFlow

    val tasks: StateFlow<TasksState> get() = tasksFlow

    val messages: Flow<CalendarMessage> get() = messageChannel.receiveAsFlow()

    /** The entries chosen (by [CalendarSelectionRules.key]); empty when nothing is. */
    val selection: StateFlow<Set<String>> get() = selectionFlow

    /** An action of the selection bar is running (looking up guests, deleting, moving, ticking). */
    val busy: StateFlow<Boolean> get() = busyFlow

    /** Set while the delete dialog is up. */
    val deleteRequest: StateFlow<DeleteRequest?> get() = deleteFlow

    /** What a batch action says when it is done, with its Undo. */
    val undoNotices: Flow<UndoNotice> get() = noticeChannel.receiveAsFlow()

    /** Days the list is to scroll to (a tap on the week strip, a week change, the first answer). */
    val scrollTo: Flow<LocalDate> get() = scrollChannel.receiveAsFlow()

    /** Kept here so that the place in the list survives a visit to another screen. */
    val listState = LazyListState()

    init {
        viewModelScope.launch {
            SessionState.signedIn.collect { signedIn ->
                if (signedIn == false) {
                    job?.cancel()
                    tasksJob?.cancel()
                    modeFlow.value = CalendarMode.AGENDA
                    selectionFlow.value = emptySet()
                    deleteFlow.value = null
                    tasksFlow.value = TasksState()
                    generation++
                    pendingScroll = null
                    stateFlow.value = initial()
                    listState.requestScrollToItem(0)
                }
            }
        }
    }

    private fun initial(): AgendaState {
        val zone = ZoneId.systemDefault()
        val today = LocalDate.now(zone)
        return AgendaState(zone, today, today, AgendaWindow.around(weekStart(today)))
    }

    private fun weekStart(date: LocalDate) = WeekRules.weekStart(date, WeekRules.firstDayOfWeek(java.util.Locale.getDefault()))

    /** Reads the window again; the screen shows what it has meanwhile. Called whenever the screen comes up. */
    fun load() {
        val zone = ZoneId.systemDefault()
        val today = LocalDate.now(zone)
        stateFlow.update { it.copy(zone = zone, today = today) }
        fetch(refreshing = false)
        if (modeFlow.value == CalendarMode.TASKS) loadTasks(refreshing = false)
    }

    fun setMode(mode: CalendarMode) {
        if (modeFlow.value != mode) selectionFlow.value = emptySet()
        modeFlow.value = mode
        if (mode == CalendarMode.TASKS) loadTasks(refreshing = false)
    }

    /** One-shot request from outside (the Due today tile, a tasks finding): the next time the Calendar shows, it shows the tasks. */
    fun showTasks() = setMode(CalendarMode.TASKS)

    /** Reads the open tasks of the 60 days around today from the core. The list on screen stays until the answer is in. */
    fun loadTasks(refreshing: Boolean) {
        val zone = ZoneId.systemDefault()
        val today = LocalDate.now(zone)
        if (refreshing) tasksFlow.update { it.copy(refreshing = true) }
        tasksJob?.cancel()
        tasksJob = viewModelScope.launch {
            try {
                val (from, to) = TaskRules.window(today, zone)
                val agenda = withContext(Dispatchers.IO) { session.core.agenda(from, to, zone.id) }
                tasksFlow.value = TasksState(loaded = true, entries = TaskRules.open(agenda.entries))
                pruneSelection()
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.w(Background.TAG, "reading the tasks failed: ${e.javaClass.simpleName}")
                tasksFlow.update { it.copy(refreshing = false, failed = true) }
                if (refreshing) messageChannel.send(CalendarMessage.Res(R.string.cal_tasks_load_failed))
            }
        }
    }

    /** Pull to refresh. */
    fun refresh() {
        stateFlow.update { it.copy(refreshing = true) }
        fetch(refreshing = true)
    }

    private fun fetch(refreshing: Boolean) {
        val asked = ++generation
        val window = stateFlow.value.window
        val zone = stateFlow.value.zone
        job?.cancel()
        job = viewModelScope.launch {
            try {
                // From the phone alone, so they are there before the server has answered. Not yet for a window that was just
                // changed: its entries are still to come, and the list keeps the old ones until then.
                val birthdays = withContext(Dispatchers.IO) { birthdays(window) }
                if (asked != generation) return@launch
                if (pendingScroll == null) stateFlow.update { it.copy(birthdays = birthdays).withEntries(it.entries) }
                val (calendars, agenda) = withContext(Dispatchers.IO) {
                    val core = session.core
                    val list = try {
                        core.calendars()
                    } catch (e: CancellationException) {
                        throw e
                    } catch (e: Exception) {
                        null
                    }
                    val (from, to) = AgendaWindow.seconds(window, zone)
                    list to core.agenda(from, to, zone.id)
                }
                val calendarIds = calendars?.map { it.id }
                if (asked != generation) return@launch
                val target = pendingScroll ?: stateFlow.value.selected.takeIf { !stateFlow.value.loaded }
                pendingScroll = null
                stateFlow.update {
                    it.copy(
                        calendarIds = calendarIds ?: it.calendarIds,
                        readOnlyIds = calendars?.filter { c -> !c.mayWrite }?.mapTo(HashSet()) { c -> c.id } ?: it.readOnlyIds,
                        loaded = true,
                        refreshing = false,
                        failed = false,
                        fromCache = agenda.fromCache,
                        birthdays = birthdays,
                    ).withEntries(agenda.entries)
                }
                pruneSelection()
                if (target != null) scrollChannel.send(target)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.w(Background.TAG, "reading the agenda failed: ${e.javaClass.simpleName}")
                if (asked != generation) return@launch
                stateFlow.update { it.copy(refreshing = false, failed = true) }
                if (refreshing) messageChannel.send(CalendarMessage.Res(R.string.cal_agenda_failed))
            }
        }
    }

    private fun AgendaState.withEntries(entries: List<Occurrence>): AgendaState =
        copy(
            entries = entries,
            rows = BirthdayRules.addTo(AgendaRules.rows(AgendaRules.group(entries, zone, window.from, window.to), zone), birthdays),
        )

    /** The birthdays of [window] when they are switched on (no network). A failure shows none: the agenda does not hang on them. */
    private fun birthdays(window: AgendaWindow.Window): List<AgendaBirthday> = try {
        BirthdayRules.read(session.settings.birthdaysEnabled, window, session.core::birthdays)
    } catch (e: CoreException) {
        Log.w(Background.TAG, "reading the birthdays failed: ${e.javaClass.simpleName}")
        emptyList()
    }

    /** Selects [date]: the strip and the title follow, the list scrolls to it, and the window grows when the day is near its edge. */
    fun select(date: LocalDate) {
        val before = stateFlow.value
        val window = AgendaWindow.next(before.window, weekStart(date))
        stateFlow.update { it.copy(selected = date, window = window) }
        if (window != before.window) {
            // The new window's entries are not here yet: scrolling now would end at the wrong day.
            pendingScroll = date
            fetch(refreshing = false)
        } else {
            scrollChannel.trySend(date)
        }
    }

    fun goToToday() {
        val zone = ZoneId.systemDefault()
        val today = LocalDate.now(zone)
        stateFlow.update { it.copy(zone = zone, today = today) }
        select(today)
    }

    /** The days of [month] that have entries, asked of the core (the agenda holds only a few weeks); null when it cannot say. */
    suspend fun datesWithEntries(month: java.time.YearMonth): Set<LocalDate>? {
        val zone = stateFlow.value.zone
        val window = JumpRules.monthWindow(month)
        return try {
            val (from, to) = AgendaWindow.seconds(window, zone)
            val (agenda, birthdays) = withContext(Dispatchers.IO) { session.core.agenda(from, to, zone.id) to birthdays(window) }
            // Offline the answer is only what the phone has: say nothing, the dots the agenda holds stay.
            if (agenda.fromCache) null else JumpRules.datesWithEntries(agenda.entries, zone, window.from, window.to) + BirthdayRules.dates(birthdays)
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            null
        }
    }

    fun moveWeek(weeks: Int) = select(WeekRules.shift(stateFlow.value.selected, weeks))

    /** Ticks a task off or on. The box changes at once; when the server refuses it changes back. */
    fun setTaskDone(entry: Occurrence, done: Boolean) {
        replace(entry, done)
        replaceTask(entry, done)
        viewModelScope.launch {
            try {
                withContext(Dispatchers.IO) { session.core.setTaskDone(entry.eventId, done) }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.w(Background.TAG, "marking a task failed: ${e.javaClass.simpleName}")
                replace(entry, !done)
                replaceTask(entry, !done)
                messageChannel.send(CalendarMessage.Res(R.string.cal_task_failed))
            }
        }
    }

    private fun replaceTask(entry: Occurrence, done: Boolean) = tasksFlow.update { state ->
        state.copy(entries = state.entries.map { if (TaskRules.key(it) == TaskRules.key(entry)) it.copy(isDone = done) else it })
    }

    private fun replace(entry: Occurrence, done: Boolean) = stateFlow.update { state ->
        state.withEntries(
            state.entries.map {
                if (it.eventId == entry.eventId && it.recurrenceId == entry.recurrenceId && it.startsAt == entry.startsAt) {
                    it.copy(isDone = done)
                } else {
                    it
                }
            },
        )
    }

    // ---- Choosing entries and acting on them ----

    private fun currentEntries(): List<Occurrence> =
        if (modeFlow.value == CalendarMode.TASKS) tasksFlow.value.entries else stateFlow.value.entries

    private fun chosenNow(): List<Occurrence> = CalendarSelectionRules.chosen(currentEntries(), selectionFlow.value)

    private fun pruneSelection() = selectionFlow.update { CalendarSelectionRules.prune(it, currentEntries()) }

    /** A long press or a tap while entries are chosen: chooses [entry] or lets it go. Entries of a calendar that is read only are not chosen. */
    fun toggleSelect(entry: Occurrence) {
        if (!CalendarSelectionRules.selectable(entry, stateFlow.value.readOnlyIds)) return
        selectionFlow.update { CalendarSelectionRules.toggle(it, entry) }
    }

    fun clearSelection() {
        selectionFlow.value = emptySet()
    }

    /** Chooses every entry that is loaded (the agenda holds a few weeks, the Tasks view 60 days each way) and says how many. */
    fun selectAll() {
        val all = CalendarSelectionRules.all(currentEntries(), stateFlow.value.readOnlyIds)
        selectionFlow.value = all
        say(getApplication<Application>().resources.getQuantityString(R.plurals.cal_sel_all_said, all.size, all.size))
    }

    private fun say(text: String, undo: (() -> Unit)? = null) {
        noticeChannel.trySend(UndoNotice(text, undo))
    }

    private fun plural(id: Int, n: Int): String = getApplication<Application>().resources.getQuantityString(id, n, n)

    /** One line for a whole action: what was done, then what could not be, joined as the user reads them. */
    private fun report(done: String?, notDone: Int, notDoneRes: Int, undo: (() -> Unit)?) {
        val text = listOfNotNull(done, if (notDone > 0) plural(notDoneRes, notDone) else null).joinToString(", ")
        if (text.isNotEmpty()) say(text, undo)
    }

    private fun reloadAll() {
        fetch(refreshing = false)
        if (modeFlow.value == CalendarMode.TASKS) loadTasks(refreshing = false)
    }

    /** Runs an action of the selection bar once at a time: a second tap, or a dialog, meanwhile is ignored. */
    private fun exclusive(block: suspend () -> Unit) {
        if (busyFlow.value || deleteFlow.value != null) return
        busyFlow.value = true
        viewModelScope.launch {
            try {
                block()
            } finally {
                busyFlow.value = false
            }
        }
    }

    /** Ticks the chosen tasks off, or opens them again when every one is done; Undo puts them back as they were. */
    fun markSelectedDone() {
        val chosen = chosenNow()
        if (!CalendarSelectionRules.tasksOnly(chosen)) return
        val done = CalendarSelectionRules.marksDone(chosen)
        val changing = CalendarSelectionRules.toChange(chosen, done)
        if (busyFlow.value || deleteFlow.value != null) return
        clearSelection()
        if (changing.isEmpty()) return
        exclusive {
            val failed = setDoneAll(changing, done)
            val worked = changing.filter { c -> failed.none { it.eventId == c.eventId } }
            val said = if (worked.isEmpty()) null else plural(if (done) R.plurals.cal_sel_done_said else R.plurals.cal_sel_open_said, worked.size)
            report(said, failed.size, R.plurals.cal_sel_not_changed, if (worked.isEmpty()) null else ({ viewModelScope.launch { setDoneAll(worked, !done) }; Unit }))
        }
    }

    /**
     * Sets each task's box at once and the server one call per event (a series ticked in several occurrences is one call);
     * the events the server refused are put back and returned.
     */
    private suspend fun setDoneAll(items: List<Occurrence>, done: Boolean): List<Occurrence> {
        items.forEach { replace(it, done); replaceTask(it, done) }
        val failed = ArrayList<Occurrence>()
        for (item in CalendarSelectionRules.distinctEvents(items)) {
            try {
                withContext(Dispatchers.IO) { session.core.setTaskDone(item.eventId, done) }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.w(Background.TAG, "marking a task failed: ${e.javaClass.simpleName}")
                failed += item
                items.filter { it.eventId == item.eventId }.forEach { replace(it, !done); replaceTask(it, !done) }
            }
        }
        return failed
    }

    /** Moves the due date of the chosen tasks to [date] (as the phone shows it), keeping each one's time of day; Undo puts the old dates back. */
    fun moveSelected(date: LocalDate) {
        val chosen = chosenNow()
        if (!CalendarSelectionRules.moveOffered(chosen)) return
        if (busyFlow.value || deleteFlow.value != null) return
        clearSelection()
        exclusive {
            val moved = ArrayList<Pair<String, String>>()
            var notMoved = 0
            val phone = ZoneId.systemDefault()
            for (task in CalendarSelectionRules.distinctEvents(chosen)) {
                try {
                    withContext(Dispatchers.IO) {
                        val core = session.core
                        val detail = core.event(task.eventId, null)
                        val input = detail.input
                        val start = CalendarSelectionRules.movedStart(input.start, input.timeZone, input.allDay, phone, date)
                        when {
                            start == null -> notMoved++
                            start != input.start -> {
                                core.moveTaskDue(task.eventId, start)
                                moved += task.eventId to input.start
                            }
                        }
                    }
                } catch (e: CancellationException) {
                    throw e
                } catch (e: Exception) {
                    Log.w(Background.TAG, "moving a task failed: ${e.javaClass.simpleName}")
                    notMoved++
                }
            }
            reloadAll()
            val said = if (moved.isEmpty()) null else plural(R.plurals.cal_sel_moved_said, moved.size)
            report(said, notMoved, R.plurals.cal_sel_not_moved, if (moved.isEmpty()) null else ({ viewModelScope.launch { putBackDates(moved) }; Unit }))
        }
    }

    private suspend fun putBackDates(moved: List<Pair<String, String>>) {
        var failed = 0
        for ((id, start) in moved) {
            try {
                withContext(Dispatchers.IO) {
                    val core = session.core
                    core.moveTaskDue(id, start)
                }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.w(Background.TAG, "putting a date back failed: ${e.javaClass.simpleName}")
                failed++
            }
        }
        reloadAll()
        report(null, failed, R.plurals.cal_sel_not_put_back, null)
    }

    /**
     * Starts a delete of the chosen entries: asks the core who is on each event, then either goes on or (a repeating entry,
     * guests to be told, or the setting "Confirm before deleting") sets [deleteRequest] for the dialog.
     */
    fun requestDelete() {
        val chosen = chosenNow()
        if (chosen.isEmpty()) return
        exclusive {
            val roles = try {
                withContext(Dispatchers.IO) { rolesOf(chosen) }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.w(Background.TAG, "reading who is invited failed: ${e.javaClass.simpleName}")
                say(getApplication<Application>().getString(R.string.cal_sel_roles_failed))
                return@exclusive
            }
            val summary = CalendarSelectionRules.summary(chosen, roles)
            if (CalendarSelectionRules.mustAsk(summary, UiPrefs(getApplication()).confirmDelete)) {
                deleteFlow.value = DeleteRequest(chosen, roles, summary)
            } else {
                runDelete(chosen, roles, CalendarSelectionRules.Scope.ALL)
            }
        }
    }

    /** The core's answer for each event the user is a participant of (one that could not be asked about is left alone). */
    private fun rolesOf(chosen: List<Occurrence>): Map<String, CalendarSelectionRules.Role> {
        val ids = CalendarSelectionRules.distinctEvents(chosen.filter(CalendarSelectionRules::needsRole)).map { it.eventId }
        if (ids.isEmpty()) return emptyMap()
        return session.core.deleteRoles(ids).associate { it.eventId to CalendarSelectionRules.role(it.role) }
    }

    fun dismissDelete() {
        deleteFlow.value = null
    }

    /** The dialog was answered: delete, a repeating entry in the way [scope] says. */
    fun confirmDelete(scope: CalendarSelectionRules.Scope) {
        val request = deleteFlow.value ?: return
        if (busyFlow.value) return
        deleteFlow.value = null
        exclusive { runDelete(request.chosen, request.roles, scope) }
    }

    private suspend fun runDelete(chosen: List<Occurrence>, roles: Map<String, CalendarSelectionRules.Role>, scope: CalendarSelectionRules.Scope) {
        val items = CalendarSelectionRules.deletions(chosen, roles, scope)
        val skipped = CalendarSelectionRules.summary(chosen, roles).unknown
        clearSelection()
        try {
            val done = if (items.isEmpty()) null else withContext(Dispatchers.IO) { session.core.deleteEvents(items) }
            reloadAll()
            val deleted = done?.deleted?.toInt() ?: 0
            val said = when {
                deleted == 0 -> null
                done!!.undo.isNotEmpty() && done.undo.size < deleted -> plural(R.plurals.cal_sel_deleted_partial, deleted)
                else -> plural(R.plurals.cal_sel_deleted_said, deleted)
            }
            val undo: (() -> Unit)? = done?.undo?.takeIf { it.isNotEmpty() }?.let { snapshots -> { viewModelScope.launch { restore(snapshots) }; Unit } }
            report(said, (done?.notDone?.toInt() ?: 0) + skipped, R.plurals.cal_sel_not_deleted, undo)
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            Log.w(Background.TAG, "deleting entries failed: ${e.javaClass.simpleName}")
            say(plural(R.plurals.cal_sel_not_deleted, items.size))
            reloadAll()
        }
    }

    private suspend fun restore(undo: List<String>) {
        var failed = undo.size
        try {
            failed = withContext(Dispatchers.IO) { session.core.restoreEvents(undo) }.toInt()
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            Log.w(Background.TAG, "putting entries back failed: ${e.javaClass.simpleName}")
        }
        reloadAll()
        report(null, failed, R.plurals.cal_sel_not_put_back, null)
    }
}
