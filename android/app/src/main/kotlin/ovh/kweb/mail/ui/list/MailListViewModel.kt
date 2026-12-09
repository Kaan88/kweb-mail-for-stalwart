package ovh.kweb.mail.ui.list

import ovh.kweb.mail.accounts.AccountSession
import android.app.Application
import android.util.Log
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import ovh.kweb.mail.R
import ovh.kweb.mail.background.Background
import ovh.kweb.mail.background.CheckScheduler
import ovh.kweb.mail.background.DeliveryMode
import ovh.kweb.mail.ui.MailActions
import ovh.kweb.mail.ui.SessionState
import ovh.kweb.mail.ui.UiMessage
import ovh.kweb.mail.ui.UiPrefs
import ovh.kweb.mail.ui.folders.SpamRules
import ovh.kweb.mail.ui.compose.DraftLauncher
import ovh.kweb.mail.ui.compose.Outbox
import ovh.kweb.mail.ui.compose.SendRules
import ovh.kweb.mail.ui.mailextras.CoreMailExtrasBackend
import ovh.kweb.mail.ui.mailextras.LabelStore
import uniffi.kweb_core.Action
import uniffi.kweb_core.ConnectionStatus
import uniffi.kweb_core.DraftKind
import uniffi.kweb_core.ListFilter
import uniffi.kweb_core.Mailbox
import uniffi.kweb_core.PendingSend
import uniffi.kweb_core.ThreadRow
import uniffi.kweb_core.Exception as CoreException

data class MailListState(
    val username: String = "",
    val mailboxes: List<Mailbox> = emptyList(),
    /** The folder the user picked; null means the Inbox. */
    val selectedId: String? = null,
    /** The label shown like a folder (its mail from every folder); null: a folder is shown. [current] is then the Inbox, only for the rules that need a folder. */
    val selectedLabelId: String? = null,
    /** The folder shown: [selectedId] if it exists, else the Inbox. Null before the first sync. */
    val current: Mailbox? = null,
    /** The folders the user keeps showing with the folders below them (kept in the core, per account). */
    val subfolderIds: Set<String> = emptySet(),
    /** The folders the rows come from: [current] alone, or it and its subfolders (see [SubfolderRules.scope]). */
    val scope: List<String> = emptyList(),
    val filter: ListFilter = ListFilter.ALL,
    val rows: List<ThreadRow> = emptyList(),
    /** How many rows the cache is asked for. Grows by a page when the user nears the end. */
    val limit: Int = MailListViewModel.PAGE,
    /** The cache has been read at least once for the current folder and filter. */
    val loaded: Boolean = false,
    /** The cache knows the mailboxes, so a first sync has happened. */
    val synced: Boolean = false,
    /** Why the first sync could not finish, in the core's words ([FirstSyncRules]); null while it runs or once it is done. */
    val firstSyncFailure: String? = null,
    val refreshing: Boolean = false,
    /** Older mail is being fetched from the server. */
    val loadingOlder: Boolean = false,
    /** Fetching older mail failed or found nothing more; no more tries until the folder changes or a refresh. */
    val olderStopped: Boolean = false,
    /** Consecutive pages of older mail that added no row to this list (a filter that matches little). */
    val emptyPages: Int = 0,
    /** [MailListViewModel.MAX_EMPTY_PAGES] empty pages in a row: the screen offers "Load older mail" instead of going on. */
    val olderPaused: Boolean = false,
    /** Counts folder and filter changes, so an answer to an older question can be told from a current one. */
    val generation: Int = 0,
    /** Bumped when an action failed, so a swiped row comes back. */
    val swipeEpoch: Int = 0,
    /** A draft the server refused to send; the list offers to open it. */
    val failedDraftId: String? = null,
    /** Messages held back to be sent later (the drawer's Scheduled entry shows only when there are some); null: not read yet. */
    val scheduled: Int? = null,
    /** The list was opened by a Home tile (and no folder or filter was chosen since): Back goes straight to Home. */
    val fromHome: Boolean = false,
    /** Messages that are held back or wait for a connection to be sent. */
    val waiting: Int = 0,
    /** The message just sent whose Undo is still on offer; cleared by a timer when the core lets it go. */
    val holding: PendingSend? = null,
    /** The conversations chosen for an action (their thread ids, see [SelectionRules]); empty when nothing is being chosen. */
    val selection: Set<String> = emptySet(),
    /** The rows are single messages (conversation view off, or a label's list), so a row is known by its message id ([SelectionRules.key]). */
    val byMessage: Boolean = false,
)

/** What the screen shows once, as a snackbar. */
sealed interface ListEvent {
    data class Message(val textRes: Int) : ListEvent

    /** [messageIds] were taken out of [mailboxId]; undoing moves them back. [count]: how many conversations (one Undo for a batch). */
    data class Undo(
        val textRes: Int,
        val messageIds: List<String>,
        val mailboxId: String,
        val count: Int = 1,
        /** In a list of a folder and its subfolders: the folder each message was shown in; undoing puts each back there. */
        val homes: Map<String, String> = emptyMap(),
    ) : ListEvent

    /** A swipe changed read or star of messages, or moved them; [undo] (the opposite, or the move back) is what the Undo button does. */
    data class UndoActions(val textRes: Int, val undo: List<Action>) : ListEvent

    /** A refusal in the core's own words, or any text that is not one of the app's strings. */
    data class Text(val message: UiMessage) : ListEvent

    /** [messageIds] were reported as spam ([wasSpam] true) or taken back; undoing does the opposite. */
    data class UndoSpam(
        val textRes: Int,
        val messageIds: List<String>,
        val wasSpam: Boolean,
        val fromId: String?,
        val fromRole: String?,
        /** In a label's list the mail comes from any folder: the folder each message was reported from (Inbox mail is left out; the core's undo is right for it). */
        val homes: Map<String, String> = emptyMap(),
    ) : ListEvent

    /** Open the compose screen on this draft (a new one, an answer, or one taken back by Undo). */
    data class OpenDraft(val draftId: String) : ListEvent
}

/** The conversations of one folder from the local cache, and the things a row can do. */
class MailListViewModel(app: Application, private val session: AccountSession) : AndroidViewModel(app) {
    private val stateFlow = MutableStateFlow(MailListState())
    private val reloads = Channel<Unit>(Channel.CONFLATED)
    private val eventChannel = Channel<ListEvent>(Channel.BUFFERED)
    private var startingDraft = false
    private var holdJob: Job? = null
    private var scheduledJob: Job? = null

    val state: StateFlow<MailListState> get() = stateFlow

    val events: Flow<ListEvent> get() = eventChannel.receiveAsFlow()

    /** The user's labels (for the drawer) and the labels of the rows on screen. */
    val labels = LabelStore(
        viewModelScope,
        Dispatchers.IO,
        CoreMailExtrasBackend { session.core },
        onError = { eventChannel.trySend(ListEvent.Text(it)) },
    )

    /** Kept here so that the place in the list survives a visit to the calendar or to a thread. */
    val listState = androidx.compose.foundation.lazy.LazyListState()

    init {
        // One loader, so that a burst of changes costs one read and loads never overlap.
        viewModelScope.launch { reloads.receiveAsFlow().collect { load() } }
        viewModelScope.launch { session.cacheChanges.collect { reload() } }
        viewModelScope.launch { Outbox.sent(session.record.id).collect { hold(it) } }
        // Before the first sync: whether it is running or why it could not finish.
        viewModelScope.launch {
            combine(session.status, stateFlow.map { it.synced }.distinctUntilChanged()) { status, synced -> status to synced }.collect { (status, synced) ->
                val google = session.settings.deliveryMode == DeliveryMode.Google
                stateFlow.update { it.copy(firstSyncFailure = FirstSyncRules.failure(it.firstSyncFailure, status, synced, google)) }
            }
        }
        viewModelScope.launch {
            SessionState.signedIn.collect { signedIn ->
                when (signedIn) {
                    true -> reload()
                    false -> {
                        holdJob?.cancel()
                        labels.reset()
                        stateFlow.value = MailListState()
                        listState.requestScrollToItem(0)
                    }
                    null -> Unit
                }
            }
        }
    }

    fun reload() {
        reloads.trySend(Unit)
    }

    /** Shows the Inbox without a filter (a tap on a notification). */
    fun showInbox() = selectFolder(null)

    fun selectFolder(mailboxId: String?) {
        stateFlow.update { it.fresh(selectedId = mailboxId, filter = ListFilter.ALL).copy(fromHome = false) }
        listState.requestScrollToItem(0)
        reload()
    }

    private val sharedFlow = MutableStateFlow<Boolean?>(null)

    /** Whether other users share anything with this account: null until the server was asked (then the drawer keeps the entry). */
    val sharedPresent: StateFlow<Boolean?> get() = sharedFlow

    /** Asks the server whether anything is shared with this account (when the drawer opens, at most once in a while). */
    fun refreshShared() {
        val now = System.currentTimeMillis()
        if (now - sharedAskedAt < SHARED_ASK_EVERY_MILLIS) return
        sharedAskedAt = now
        viewModelScope.launch {
            val any = withContext(Dispatchers.IO) { runCatching { session.core.sharedAccounts().isNotEmpty() }.getOrNull() } ?: return@launch
            sharedFlow.value = any
        }
    }

    private var sharedAskedAt = 0L

    /** Counts the held messages (asks the server): called when the drawer opens. A failed read leaves the old number. */
    fun refreshScheduled() {
        scheduledJob?.cancel()
        scheduledJob = viewModelScope.launch {
            val count = withContext(Dispatchers.IO) { runCatching { session.core.scheduledSends().size }.getOrNull() } ?: return@launch
            stateFlow.update { if (it.scheduled == count) it else it.copy(scheduled = count) }
        }
    }

    /** Shows [mailboxId] (null: the Inbox) with [filter] at once (the Home tile's tap). */
    fun show(mailboxId: String?, filter: ListFilter) {
        stateFlow.update { it.fresh(selectedId = mailboxId, filter = filter).copy(fromHome = true) }
        listState.requestScrollToItem(0)
        reload()
    }

    /** Shows the mail that carries [labelId] in this list, as a folder (same top bar, chips, selection and Compose). */
    fun selectLabel(labelId: String) {
        labelAsk = true
        stateFlow.update { it.fresh(selectedId = null, filter = ListFilter.ALL).copy(selectedLabelId = labelId, fromHome = false) }
        listState.requestScrollToItem(0)
        reload()
    }

    fun selectFilter(filter: ListFilter) {
        if (stateFlow.value.filter == filter) return
        stateFlow.update { it.fresh(selectedId = it.selectedId, filter = filter).copy(selectedLabelId = it.selectedLabelId, fromHome = false) }
        listState.requestScrollToItem(0)
        reload()
    }

    /** "Try again" under a first sync that could not finish: the failure goes until the next try says otherwise. */
    fun retryFirstSync() {
        stateFlow.update { it.copy(firstSyncFailure = null) }
        refresh()
    }

    /** Pull to refresh: ask the live connection for a pass, or queue a check when it is not up. */
    fun refresh() {
        if (stateFlow.value.refreshing) return
        labelAsk = true
        stateFlow.update { it.copy(refreshing = true, olderStopped = false, emptyPages = 0, olderPaused = false) }
        viewModelScope.launch {
            withContext(Dispatchers.IO) { pokeOrCheck() }
            reload()
            // The core says nothing when a pass is done; the cache ticks if it found something.
            delay(REFRESH_INDICATOR_MILLIS)
            stateFlow.update { it.copy(refreshing = false) }
        }
    }

    /**
     * The list is near its end: show more of the cache, or fetch older mail from the server. After
     * [MAX_EMPTY_PAGES] fetched pages in a row that add no row it stops until [loadOlderNow] or [userScrolled].
     */
    fun loadMore() {
        val s = stateFlow.value
        if (s.current == null || !s.loaded || s.loadingOlder) return
        if (s.rows.size >= s.limit) {
            stateFlow.update { it.copy(limit = it.limit + PAGE) }
            reload()
            return
        }
        // A label's mail is a list the server gave once: there is no older mail to fetch for it.
        if (s.selectedLabelId != null) return
        if (s.olderStopped || s.olderPaused) return
        fetchOlder(s)
    }

    /**
     * A conversation is open and the user stepped past the last loaded one. Reads another page of the cache, else fetches older
     * mail from the server, and returns when that is done: true when the list has more rows now. Nothing is tried again when the
     * list is stopped or paused (it ends there). The list's own state is the one that changes, so the screen under the thread
     * shows the same rows.
     */
    suspend fun loadMoreForSwipe(): Boolean {
        val before = stateFlow.value
        if (before.current == null || !before.loaded) return false
        if (before.rows.size >= before.limit) {
            stateFlow.update { it.copy(limit = it.limit + PAGE) }
            val asked = stateFlow.value
            val read = try {
                withContext(Dispatchers.IO) { read(asked) }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.w(Background.TAG, "reading more of the cache failed", e)
                null
            }
            if (read != null && stateFlow.value.sameQuestion(asked)) {
                stateFlow.update { it.withRead(read) }
                if (read.rows.size > before.rows.size) return true
            }
        }
        val now = stateFlow.value
        if (!now.sameQuestion(before.copy(limit = now.limit)) || now.current == null || now.selectedLabelId != null) return false
        if (!now.loadingOlder && !now.olderStopped && !now.olderPaused) fetchOlder(now)
        // fetchOlder marks the list as loading at once; its end is the end of this wait.
        stateFlow.first { !it.loadingOlder }
        return stateFlow.value.rows.size > before.rows.size
    }

    /** The user tapped "Load older mail". */
    fun loadOlderNow() {
        stateFlow.update { it.copy(emptyPages = 0, olderPaused = false) }
        val s = stateFlow.value
        if (s.current != null && s.selectedLabelId == null && s.loaded && !s.loadingOlder && !s.olderStopped) fetchOlder(s)
    }

    /** The user moved the list: automatic fetching may go on. */
    fun userScrolled() {
        if (stateFlow.value.olderPaused || stateFlow.value.emptyPages > 0) {
            stateFlow.update { it.copy(emptyPages = 0, olderPaused = false) }
        }
    }

    private fun fetchOlder(asked: MailListState) {
        val mailbox = asked.current ?: return
        stateFlow.update { it.copy(loadingOlder = true) }
        viewModelScope.launch {
            var failed = false
            var more = false
            var read: Read? = null
            try {
                withContext(Dispatchers.IO) {
                    val core = session.core
                    val scope = asked.scope.ifEmpty { listOf(mailbox.id) }
                    more = if (scope.size > 1) core.hasOlderIn(scope) && core.loadOlderIn(scope) else core.hasOlder(mailbox.id) && core.loadOlder(mailbox.id)
                    read = read(asked)
                }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.w(Background.TAG, "loading older mail failed", e)
                failed = true
            }
            // The folder or filter may have changed while the server was asked: that answer is not for this list.
            val current = stateFlow.value
            if (!current.sameQuestion(asked)) return@launch
            val added = (read?.rows?.size ?: asked.rows.size) - asked.rows.size
            val empty = if (added > 0) 0 else current.emptyPages + 1
            read?.let { labels.load(it.rows.flatMap { row -> row.messageIds }) }
            stateFlow.update {
                it.withRead(read).copy(
                    loadingOlder = false,
                    olderStopped = failed || !more,
                    emptyPages = empty,
                    olderPaused = more && !failed && empty >= MAX_EMPTY_PAGES,
                )
            }
            if (failed) eventChannel.send(ListEvent.Message(R.string.list_older_failed))
            reload()
        }
    }

    /** Archive, or Delete (permanent in Trash), with an Undo that moves the messages back. */
    fun archive(row: ThreadRow) = removeFromFolder(row.messageIds, MailActions.archive(row.messageIds), R.string.list_archived, rows = listOf(row))

    fun delete(row: ThreadRow) {
        val inTrash = stateFlow.value.current?.role == "trash"
        removeFromFolder(row.messageIds, MailActions.delete(row.messageIds), if (inTrash) null else R.string.list_deleted, rows = listOf(row))
    }

    /** A swipe: read when the conversation has unread mail, else unread, with an Undo that does the opposite. */
    fun toggleRead(row: ThreadRow) {
        val reads = SelectionRules.marksRead(listOf(row))
        val ids = row.messageIds
        submit(if (reads) MailActions.markRead(ids) else MailActions.markUnread(ids)) {
            eventChannel.send(
                ListEvent.UndoActions(
                    if (reads) R.string.list_marked_read else R.string.list_marked_unread,
                    if (reads) MailActions.markUnread(ids) else MailActions.markRead(ids),
                ),
            )
        }
    }

    /** A swipe: star, or take the star off when the conversation is starred, with an Undo that does the opposite. */
    fun toggleStar(row: ThreadRow) {
        val unstars = SelectionRules.unstars(listOf(row))
        val ids = row.messageIds
        submit(MailActions.setFlagged(ids, !unstars)) {
            eventChannel.send(
                ListEvent.UndoActions(
                    if (unstars) R.string.list_unstarred else R.string.list_starred,
                    MailActions.setFlagged(ids, unstars),
                ),
            )
        }
    }

    /** A swipe that chose a folder: moves the conversation, with an Undo that puts it back where the list showed it. */
    fun moveSwiped(row: ThreadRow, mailboxId: String) =
        removeFromFolder(row.messageIds, MailActions.move(row.messageIds, mailboxId), R.string.list_moved, rows = listOf(row))

    /** Does what an Undo of [event] says (a swipe's read, star or move). */
    fun undoActions(event: ListEvent.UndoActions) = submit(event.undo)

    // ---- Choosing conversations ----

    /** Chooses [threadId], or lets go of it; choosing the first one starts the selection and letting go of the last ends it. */
    fun toggleSelected(threadId: String) {
        stateFlow.update { s ->
            if (s.rows.none { SelectionRules.key(it, s.byMessage) == threadId }) s else s.copy(selection = SelectionRules.toggle(s.selection, threadId))
        }
    }

    fun selectAll() = stateFlow.update { it.copy(selection = SelectionRules.all(it.rows, it.byMessage)) }

    fun clearSelection() = stateFlow.update { if (it.selection.isEmpty()) it else it.copy(selection = emptySet()) }

    /** The chosen rows in the list's order, as they are now. */
    private fun chosen(): List<ThreadRow> = stateFlow.value.let { SelectionRules.rowsOf(it.rows, it.selection, it.byMessage) }

    /** Archives the chosen conversations, with one Undo for all. The selection ends. */
    fun archiveSelected() {
        val rows = chosen()
        clearSelection()
        if (rows.isEmpty()) return
        val ids = SelectionRules.messageIds(rows)
        removeFromFolder(ids, MailActions.archive(ids), R.string.list_archived, rows.size, rows)
    }

    /** Deletes the chosen conversations (permanently in Trash, which the screen asked about), with one Undo for all. */
    fun deleteSelected() {
        val rows = chosen()
        clearSelection()
        if (rows.isEmpty()) return
        val ids = SelectionRules.messageIds(rows)
        val inTrash = stateFlow.value.current?.role == "trash"
        removeFromFolder(ids, MailActions.delete(ids), if (inTrash) null else R.string.list_deleted, rows.size, rows)
    }

    /** Read when any chosen conversation has unread mail, else unread. */
    fun markSelected() {
        val rows = chosen()
        clearSelection()
        if (rows.isEmpty()) return
        val ids = SelectionRules.messageIds(rows)
        submit(if (SelectionRules.marksRead(rows)) MailActions.markRead(ids) else MailActions.markUnread(ids))
    }

    fun flagSelected() {
        val rows = chosen()
        clearSelection()
        if (rows.isEmpty()) return
        submit(MailActions.setFlagged(SelectionRules.messageIds(rows), !SelectionRules.unstars(rows)))
    }

    fun moveSelected(mailboxId: String) {
        val rows = chosen()
        clearSelection()
        if (rows.isEmpty()) return
        submit(MailActions.move(SelectionRules.messageIds(rows), mailboxId))
    }

    /**
     * Report spam (or, in the Junk folder, "Not spam") for the chosen conversations, with one Undo that does the opposite. The
     * core's refusal (no Junk folder) is shown as it is.
     */
    fun spamSelected() {
        val rows = chosen()
        clearSelection()
        if (rows.isEmpty()) return
        val ids = SelectionRules.messageIds(rows)
        val from = stateFlow.value.current
        val isSpam = !SpamRules.isNotSpamEntry(from?.role)
        val homes = spamHomes(rows)
        reportSpam(ids, isSpam) {
            eventChannel.send(
                ListEvent.UndoSpam(if (isSpam) R.string.spam_reported else R.string.spam_cleared, ids, isSpam, from?.id, from?.role, homes),
            )
        }
    }

    /**
     * The conversation [threadId] was read in the thread pager: if it is not in view in the list, the list scrolls to it, so
     * Back shows where the reader got to. Does nothing for a row that is not loaded. Works while the list is off screen: the
     * position is applied when it comes up.
     */
    fun reveal(threadId: String) {
        val index = stateFlow.value.rows.indexOfFirst { it.newest.threadId == threadId }
        if (index < 0) return
        val shown = listState.layoutInfo.visibleItemsInfo
        if (shown.isNotEmpty() && index >= shown.first().index && index <= shown.last().index) return
        // One row of what comes before it, so it is not pressed against the top.
        listState.requestScrollToItem((index - 1).coerceAtLeast(0))
    }

    fun move(row: ThreadRow, mailboxId: String) = submit(MailActions.move(row.messageIds, mailboxId))

    /**
     * Report spam (or, in the Junk folder, "Not spam") for the whole conversation, with an Undo that does the
     * opposite. The core's refusal (no Junk folder) is shown as it is.
     */
    fun spam(row: ThreadRow) {
        val from = stateFlow.value.current
        val isSpam = !SpamRules.isNotSpamEntry(from?.role)
        val homes = spamHomes(listOf(row))
        reportSpam(row.messageIds, isSpam) {
            eventChannel.send(
                ListEvent.UndoSpam(if (isSpam) R.string.spam_reported else R.string.spam_cleared, row.messageIds, isSpam, from?.id, from?.role, homes),
            )
        }
    }

    /** Puts the mail back where the report was made from (see [SpamRules.undoGoesTo]). */
    fun undoSpam(event: ListEvent.UndoSpam) {
        if (event.homes.isNotEmpty()) {
            // A label's mail: each message goes back to the folder it was reported from (Inbox mail by the core's own undo).
            val rest = event.messageIds.filter { it !in event.homes }
            val moves = event.messageIds.filter { it in event.homes }.groupBy { event.homes.getValue(it) }.flatMap { (folder, ids) -> MailActions.move(ids, folder) }
            if (moves.isNotEmpty()) submit(moves)
            if (rest.isNotEmpty()) reportSpam(rest, !event.wasSpam)
            return
        }
        val to = SpamRules.undoGoesTo(event.wasSpam, event.fromId, event.fromRole)
        if (to == null) reportSpam(event.messageIds, !event.wasSpam) else submit(MailActions.move(event.messageIds, to))
    }

    /** In a label's list: the folder each reported message is in, except Inbox mail (see [ListEvent.UndoSpam.homes]); empty in a folder's list. */
    private fun spamHomes(rows: List<ThreadRow>): Map<String, String> {
        val s = stateFlow.value
        if (s.selectedLabelId == null) return emptyMap()
        val inbox = s.mailboxes.firstOrNull { it.role == "inbox" }?.id
        return rows.flatMap { row -> row.messageIds.mapNotNull { id -> row.newest.mailboxIds.firstOrNull()?.takeIf { it != inbox }?.let { id to it } } }.toMap()
    }

    private fun reportSpam(ids: List<String>, isSpam: Boolean, onDone: suspend () -> Unit = {}) {
        viewModelScope.launch {
            try {
                MailActions.reportSpam(getApplication(), session.core, ids, isSpam)
                reload()
                onDone()
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.w(Background.TAG, "reporting spam failed: ${e.javaClass.simpleName}")
                stateFlow.update { it.copy(swipeEpoch = it.swipeEpoch + 1) }
                reload()
                eventChannel.send(ListEvent.Text(SpamRules.failure(e)))
            }
        }
    }

    /**
     * "Mark all as read" for a folder from the drawer's menu (and its subfolders when that choice is on). The core marks
     * the cached unread mail through the queue and the rest on the server when it can; the ids it changed are what Undo
     * puts back. Nothing cached to undo (only older mail on the server) says so without an Undo.
     */
    fun markAllRead(folderId: String, withSubfolders: Boolean) {
        viewModelScope.launch {
            try {
                val ids = MarkAllRules.scope(stateFlow.value.mailboxes, folderId, withSubfolders)
                val changed = withContext(Dispatchers.IO) { session.core.markAllRead(ids) }
                if (changed.isNotEmpty() && session.core.status() !is ConnectionStatus.Live) CheckScheduler.checkSoon(getApplication())
                reload()
                eventChannel.send(
                    if (changed.isEmpty()) ListEvent.Message(R.string.list_marked_all_read)
                    else ListEvent.UndoActions(R.string.list_marked_all_read, MailActions.markUnread(changed)),
                )
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.w(Background.TAG, "marking all read failed", e)
                eventChannel.send(ListEvent.Message(R.string.list_action_failed))
            }
        }
    }

    /** The bell of a folder from the drawer's menu. The list reads again when the core has it. */
    /** "Show with subfolders" for a folder, kept in the core; the folder is opened the way it was just set. */
    fun setSubfolders(mailboxId: String, on: Boolean) {
        viewModelScope.launch {
            try {
                withContext(Dispatchers.IO) { session.core.setFolderWithSubfolders(mailboxId, on) }
                selectFolder(mailboxId)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.w(Background.TAG, "keeping the subfolder choice failed: ${e.javaClass.simpleName}")
            }
        }
    }

    fun setNotify(mailboxId: String, notify: Boolean) {
        viewModelScope.launch {
            try {
                withContext(Dispatchers.IO) {
                    val core = session.core
                    core.setMailboxNotify(mailboxId, notify)
                    if (core.status() !is ConnectionStatus.Live) CheckScheduler.checkSoon(getApplication())
                }
                reload()
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.w(Background.TAG, "switching a folder's notifications failed: ${e.javaClass.simpleName}")
                reload()
                eventChannel.send(ListEvent.Text(UiMessage.of(e, R.string.folders_notify_failed)))
            }
        }
    }

    /** Starts a draft of [kind] and has the screen open it. One at a time: a double tap makes one draft. */
    fun startDraft(kind: DraftKind) {
        if (startingDraft) return
        startingDraft = true
        viewModelScope.launch {
            try {
                eventChannel.send(ListEvent.OpenDraft(DraftLauncher.create(session.core, kind)))
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.w(Background.TAG, "starting a draft failed", e)
                eventChannel.send(ListEvent.Message(R.string.compose_start_failed))
            } finally {
                startingDraft = false
            }
        }
    }

    /**
     * [pending] is held back: the list shows "Sending…" with Undo from its state until the core lets
     * it go. A timer here clears it, so a rotation or another event does not take the offer away.
     */
    private fun hold(pending: PendingSend) {
        val left = SendRules.remainingMillis(pending.sendAt, System.currentTimeMillis(), UiPrefs(getApplication()).undoSeconds)
        if (left <= 0) return
        if (stateFlow.value.holding == pending) return
        holdJob?.cancel()
        stateFlow.update { it.copy(holding = pending) }
        holdJob = viewModelScope.launch {
            delay(left)
            stateFlow.update { if (it.holding?.draftId == pending.draftId) it.copy(holding = null) else it }
            reload()
        }
    }

    /** Undo on "Sending…": the core hands the message back as a draft and the screen opens it. */
    fun undoSend(draftId: String) {
        if (stateFlow.value.holding?.draftId == draftId) {
            holdJob?.cancel()
            stateFlow.update { it.copy(holding = null) }
        }
        viewModelScope.launch {
            try {
                withContext(Dispatchers.IO) { session.core.undoSend(draftId) }
                eventChannel.send(ListEvent.OpenDraft(draftId))
            } catch (e: CancellationException) {
                throw e
            } catch (e: CoreException.Invalid) {
                eventChannel.send(ListEvent.Message(R.string.send_undo_too_late))
            } catch (e: Exception) {
                Log.w(Background.TAG, "undoing a send failed", e)
                eventChannel.send(ListEvent.Message(R.string.send_undo_failed))
            }
            reload()
        }
    }

    fun undo(event: ListEvent.Undo) =
        submit(event.messageIds.groupBy { event.homes[it] ?: event.mailboxId }.flatMap { (folder, ids) -> MailActions.move(ids, folder) })

    private fun removeFromFolder(messageIds: List<String>, actions: List<Action>, undoText: Int?, count: Int = 1, rows: List<ThreadRow> = emptyList()) {
        val s = stateFlow.value
        val from = s.current ?: return
        // In a combined list a conversation may be in a subfolder: Undo puts it back there, not into the folder the list is for.
        val homes = if (s.selectedLabelId != null) {
            // A label's mail is in any folder: Undo puts each message back where it was.
            rows.flatMap { row -> row.messageIds.map { it to (row.newest.mailboxIds.firstOrNull() ?: from.id) } }.toMap()
        } else if (SubfolderRules.isCombined(s.scope)) {
            rows.flatMap { row -> row.messageIds.map { it to SubfolderRules.openFrom(row, from.id, s.mailboxes, s.scope) } }.toMap()
        } else {
            emptyMap()
        }
        submit(actions) {
            if (undoText != null) eventChannel.send(ListEvent.Undo(undoText, messageIds, from.id, count, homes))
        }
    }

    private fun submit(actions: List<Action>, onDone: suspend () -> Unit = {}) {
        viewModelScope.launch {
            try {
                MailActions.submit(getApplication(), session.core, actions)
                reload()
                onDone()
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.w(Background.TAG, "action failed", e)
                // The core stops at the first error; some of the actions may have been applied.
                stateFlow.update { it.copy(swipeEpoch = it.swipeEpoch + 1) }
                reload()
                eventChannel.send(ListEvent.Message(R.string.list_action_failed))
            }
        }
    }

    private fun pokeOrCheck() {
        try {
            val core = session.core
            core.poke()
            if (core.status() !is ConnectionStatus.Live) CheckScheduler.checkSoon(getApplication())
        } catch (e: Exception) {
            Log.w(Background.TAG, "refresh failed", e)
        }
    }

    private suspend fun load() {
        val asked = stateFlow.value
        readOutbox()
        try {
            val read = withContext(Dispatchers.IO) { read(asked) }
            // The labels of the rows of this page, in one call; the drawer's list with them.
            labels.refreshLabels()
            if (stateFlow.value.sameQuestion(asked)) labels.load(read.rows.flatMap { it.messageIds })
            // A newer choice is already queued to be read; this answer is about an older one.
            stateFlow.update { if (it.sameQuestion(asked)) it.withRead(read) else it.copy(mailboxes = read.mailboxes, username = read.username) }
        } catch (e: CancellationException) {
            throw e
        } catch (e: CoreException.SignInNeeded) {
            // Signed out under our feet; the session state moves the app to the sign-in screen.
            stateFlow.update { it.copy(loaded = true) }
        } catch (e: Exception) {
            Log.w(Background.TAG, "reading the cache failed", e)
            stateFlow.update { it.copy(loaded = true) }
            eventChannel.send(ListEvent.Message(R.string.list_read_failed))
        }
    }

    /** The drafts the server refused and the messages waiting to go out. A failure only means the bars stay as they were. */
    private suspend fun readOutbox() {
        val outbox = withContext(Dispatchers.IO) {
            try {
                val core = session.core
                val pending = core.pendingSends()
                OutboxRead(ListRules.failedDraft(core.drafts())?.id, ListRules.waiting(pending), ListRules.holding(pending, System.currentTimeMillis()), pending.map { it.draftId }.toSet())
            } catch (e: CoreException) {
                Log.d(Background.TAG, "reading the outbox failed: ${e.javaClass.simpleName}")
                null
            }
        } ?: return
        // A held message the core no longer has (taken back, or gone out) loses its Undo.
        stateFlow.update {
            it.copy(
                failedDraftId = outbox.failedDraftId,
                waiting = outbox.waiting,
                holding = it.holding?.takeIf { held -> held.draftId in outbox.pendingIds },
            )
        }
        // A message sent before the list was on screen (or before a restart of the process) is still held.
        outbox.holding?.let { hold(it) }
    }

    private class OutboxRead(val failedDraftId: String?, val waiting: Int, val holding: PendingSend?, val pendingIds: Set<String>)

    private fun MailListState.sameQuestion(asked: MailListState) =
        selectedId == asked.selectedId && selectedLabelId == asked.selectedLabelId && filter == asked.filter && limit == asked.limit &&
            generation == asked.generation

    /** The state with what was read from the cache; unchanged when [read] is null. */
    private fun MailListState.withRead(read: Read?): MailListState = if (read == null) this else copy(
        username = read.username,
        mailboxes = read.mailboxes,
        current = read.current,
        scope = read.scope,
        subfolderIds = read.subfolderIds,
        rows = read.rows,
        // What was chosen and is not in the list any more (synced away, acted on elsewhere) is dropped.
        selection = SelectionRules.prune(selection, read.rows.map { SelectionRules.key(it, read.byMessage) }),
        byMessage = read.byMessage,
        loaded = true,
        synced = read.mailboxes.isNotEmpty(),
    )

    private class Read(
        val username: String,
        val mailboxes: List<Mailbox>,
        val current: Mailbox?,
        val scope: List<String>,
        val subfolderIds: Set<String>,
        val rows: List<ThreadRow>,
        val byMessage: Boolean,
    )

    private fun read(asked: MailListState): Read {
        val core = session.core
        val mailboxes = core.mailboxes()
        val current = mailboxes.firstOrNull { it.id == asked.selectedId } ?: Folders.withRole(mailboxes, "inbox")
        // The choice is the core's, so it holds every time the folder opens. A folder that lost its subfolders meanwhile is just itself.
        val subfolderIds = core.foldersWithSubfolders().toSet()
        val scope = current?.let { SubfolderRules.scope(mailboxes, it.id, it.id in subfolderIds) }.orEmpty()
        // A label's rows are single messages (two of one thread are two rows), as with conversation view off.
        val byMessage = !ovh.kweb.mail.ui.UiPrefs(getApplication()).conversationView || asked.selectedLabelId != null
        val rows = current?.let {
            if (asked.selectedLabelId != null) return@let labelRows(core, asked.selectedLabelId, mailboxes, asked)
            if (byMessage) return@let messageRows(core, scope.ifEmpty { listOf(it.id) }, asked)
            if (scope.size > 1) core.threadsIn(scope, asked.filter, asked.limit.toUInt(), 0u) else core.threads(it.id, asked.filter, asked.limit.toUInt(), 0u)
        }.orEmpty()
        return Read(core.account()?.username.orEmpty(), mailboxes, current, scope, subfolderIds, rows, byMessage)
    }

    /**
     * Conversation view off: one row per message, newest first, from the cache's own message window (the cache is not changed
     * for it). A row of one message acts on that message alone; a filter is applied here.
     */
    private fun messageRows(core: uniffi.kweb_core.Core, scope: List<String>, asked: MailListState): List<ThreadRow> {
        val fetch = if (asked.filter == ListFilter.ALL) asked.limit else MESSAGE_FILTER_WINDOW
        return scope.flatMap { core.messages(it, fetch.toUInt(), 0u) }
            .distinctBy { it.id }
            .filter {
                when (asked.filter) {
                    ListFilter.ALL -> true
                    ListFilter.UNREAD -> it.isUnread
                    ListFilter.FLAGGED -> it.isFlagged
                    ListFilter.ATTACHMENTS -> it.hasAttachment
                }
            }
            .sortedByDescending { it.receivedAt }
            .take(asked.limit)
            .map(::singleRow)
    }

    private fun singleRow(m: uniffi.kweb_core.MessageHeader) = ThreadRow(
        newest = m,
        messageIds = listOf(m.id),
        unreadCount = if (m.isUnread) 1u else 0u,
        isFlagged = m.isFlagged,
        hasAttachment = m.hasAttachment,
        senders = listOf(m.fromName.ifBlank { m.fromEmail }),
    )

    /** The next read of a label asks the server (a pull to refresh, or the label was just chosen); the others read the cache. */
    @Volatile private var labelAsk = false
    private var labelShown: Pair<String, List<String>>? = null

    /**
     * The mail of a label, one row per message, newest first: the server's list when [labelAsk], else the messages last shown
     * read again from the cache (so mail that lost the label, or left for Trash or Spam, drops out). A failed ask keeps the old list.
     */
    private fun labelRows(core: uniffi.kweb_core.Core, labelId: String, mailboxes: List<Mailbox>, asked: MailListState): List<ThreadRow> {
        val extras = ovh.kweb.mail.ui.mailextras.CoreMailExtrasBackend { core }
        var ids = labelShown?.takeIf { it.first == labelId }?.second
        if (ids == null || labelAsk) {
            labelAsk = false
            val fresh = runCatching { extras.labelMessages(labelId, LABEL_WINDOW) }.getOrNull()
            if (fresh != null) ids = fresh.messages.map { it.id }
        }
        ids = ids.orEmpty()
        labelShown = labelId to ids
        val messages = ids.mapNotNull { core.message(it) }
        val carrying = ovh.kweb.mail.ui.mailextras.LabelRules.stillCarrying(
            messages.map { it.id },
            ovh.kweb.mail.ui.mailextras.LabelRules.index(messages.map { it.id }, extras.messageLabels(messages.map { it.id })),
            labelId,
        ).toSet()
        return LabelListRules.rows(messages.filter { it.id in carrying }, mailboxes, asked.filter).take(asked.limit).map(::singleRow)
    }

    private fun MailListState.fresh(selectedId: String?, filter: ListFilter) = copy(
        selectedId = selectedId,
        selectedLabelId = null,
        scope = emptyList(),
        filter = filter,
        rows = emptyList(),
        limit = PAGE,
        loaded = false,
        olderStopped = false,
        emptyPages = 0,
        olderPaused = false,
        loadingOlder = false,
        selection = emptySet(),
        generation = generation + 1,
    )

    companion object {
        const val PAGE = 50
        private const val MESSAGE_FILTER_WINDOW = 2000
        private const val LABEL_WINDOW = 200u
        private const val SHARED_ASK_EVERY_MILLIS = 10 * 60 * 1000L
        const val MAX_EMPTY_PAGES = 2
        private const val REFRESH_INDICATOR_MILLIS = 1_200L
    }
}
