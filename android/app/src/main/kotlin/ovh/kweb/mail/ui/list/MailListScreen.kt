package ovh.kweb.mail.ui.list

import ovh.kweb.mail.ui.exp.scaled
import ovh.kweb.mail.ui.exp.ExpRefreshIndicator
import ovh.kweb.mail.ui.exp.Chrome
import ovh.kweb.mail.ui.exp.LocalElementBackdrop
import ovh.kweb.mail.ui.exp.LocalExp
import ovh.kweb.mail.ui.exp.LocalShareId
import ovh.kweb.mail.ui.exp.expPane
import com.kyant.backdrop.backdrops.layerBackdrop
import com.kyant.backdrop.backdrops.rememberLayerBackdrop
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.material3.pulltorefresh.PullToRefreshDefaults
import androidx.compose.material3.pulltorefresh.rememberPullToRefreshState
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.height
import androidx.compose.ui.unit.dp
import android.os.Build
import android.util.Log
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Create
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Edit
import androidx.compose.material.icons.filled.Info
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.KeyboardArrowUp
import androidx.compose.material.icons.filled.Lock
import androidx.compose.material.icons.filled.Menu
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Notifications
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.Share
import androidx.compose.material.icons.filled.Star
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DrawerValue
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExtendedFloatingActionButton
import androidx.compose.material3.AssistChip
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalDrawerSheet
import androidx.compose.material3.ModalNavigationDrawer
import androidx.compose.material3.NavigationDrawerItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.material3.Surface
import androidx.compose.material3.SwipeToDismissBox
import androidx.compose.material3.SwipeToDismissBoxValue
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.material3.rememberDrawerState
import androidx.compose.material3.rememberSwipeToDismissBoxState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.material3.minimumInteractiveComponentSize
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.layout.positionInParent
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onLongClick
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import ovh.kweb.mail.R
import ovh.kweb.mail.background.Background
import ovh.kweb.mail.ui.ActionRules
import ovh.kweb.mail.ui.UiPrefs
import ovh.kweb.mail.ui.accounts.AccountList
import ovh.kweb.mail.ui.accounts.AccountRows
import ovh.kweb.mail.ui.accounts.AccountSheet
import ovh.kweb.mail.ui.accounts.AccountsUi
import ovh.kweb.mail.ui.accounts.LocalAccountSession
import ovh.kweb.mail.ui.accounts.LocalAccountsUi
import ovh.kweb.mail.ui.accounts.SwipeableAvatar
import ovh.kweb.mail.ui.admin.AdminEntry
import ovh.kweb.mail.ui.admin.AdminEntryRules
import ovh.kweb.mail.ui.assistant.chat.ChatRules
import ovh.kweb.mail.ui.attention.AttentionRules
import ovh.kweb.mail.ui.attention.AttentionViewModel
import ovh.kweb.mail.ui.attention.HomeSetting
import ovh.kweb.mail.ui.delivery.NotificationFix
import ovh.kweb.mail.ui.folders.FolderAction
import ovh.kweb.mail.ui.folders.FolderMenu
import ovh.kweb.mail.ui.folders.FolderMenuItem
import ovh.kweb.mail.ui.folders.FolderRules
import ovh.kweb.mail.ui.folders.SpamRules
import ovh.kweb.mail.ui.folders.longPressMenu
import ovh.kweb.mail.ui.AtPress
import ovh.kweb.mail.ui.rememberPressPoint
import ovh.kweb.mail.ui.mailextras.DeleteLabelDialog
import ovh.kweb.mail.ui.mailextras.LabelRules
import ovh.kweb.mail.ui.sharing.LocalOpenShare
import ovh.kweb.mail.ui.sharing.ShareRules
import uniffi.kweb_core.DraftKind
import uniffi.kweb_core.Label
import uniffi.kweb_core.ListFilter
import uniffi.kweb_core.Mailbox
import uniffi.kweb_core.ShareKind
import uniffi.kweb_core.ThreadRow

/**
 * The mail list of milestone M3: the conversations of one folder from the cache, with the
 * folders in a drawer, filter chips, swipe actions and a menu on a long press.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun MailListScreen(
    /** [messageId] is set when conversation view is off: the thread screen then shows only that message. */
    onOpenThread: (threadId: String, mailboxId: String, messageId: String?) -> Unit,
    onOpenSearch: () -> Unit,
    onOpenDeliveryCheck: () -> Unit,
    onOpenSettings: () -> Unit,
    onCompose: (draftId: String) -> Unit,
    onOpenShared: () -> Unit,
    onOpenAdminEntry: (AdminEntry) -> Unit = {},
    onOpenFolders: (folderId: String?, action: FolderAction?) -> Unit,
    onOpenLabel: (labelId: String, name: String) -> Unit = { _, _ -> },
    /** Opens the chat with the assistant, from the entry in the drawer. */
    onOpenChat: () -> Unit = {},
    /** Opens the list of messages held back to be sent later (the drawer's Scheduled entry). */
    onOpenScheduled: () -> Unit = {},
    /** Opens one mail of a catch-up result (the conversation and the message). */
    onOpenMail: (threadId: String, messageId: String) -> Unit = { _, _ -> },
    /** Opens the editor filled in from a card of the catch-up's "Find to-dos and dates". */
    onAddToCalendar: (ovh.kweb.mail.ui.calendar.EventPrefill) -> Unit = {},
    bottomBar: @Composable () -> Unit,
    appSnackbar: SnackbarHostState,
    vm: MailListViewModel = viewModel(),
) {
    val state by vm.state.collectAsStateWithLifecycle()
    val listState = vm.listState
    ovh.kweb.mail.ui.ReselectToTop(ovh.kweb.mail.ui.Route.MailList) { listState.animateScrollToItem(0) }
    // With Home off, a conversation a mail finding is about wears a small mark beside its time (with Home on the Unread tile has it).
    val attention: AttentionViewModel = viewModel()
    val found by attention.state.collectAsStateWithLifecycle()
    val homeOn by HomeSetting.enabled.collectAsStateWithLifecycle()
    val marks = remember(found.findings) { AttentionRules.rowMarks(found.findings) }
    LifecycleResumeEffect(attention, homeOn) {
        if (!homeOn) attention.load()
        onPauseOrDispose { }
    }
    val snackbar = remember { SnackbarHostState() }
    val drawerState = rememberDrawerState(DrawerValue.Closed)
    val scope = rememberCoroutineScope()
    val accountId = LocalAccountSession.current.record.id
    val foldPrefs = UiPrefs(LocalContext.current)
    var collapsed by remember(accountId) { mutableStateOf(foldPrefs.collapsedFolders(accountId)) }
    // The target, not the settled value: the drawer is read and scrolled before it slides in.
    val drawerOpen = drawerState.targetValue == DrawerValue.Open
    LaunchedEffect(drawerOpen) {
        if (drawerOpen) {
            vm.refreshScheduled()
            vm.refreshShared()
        }
    }
    val resources = LocalResources.current
    var accountSheet by rememberSaveable { mutableStateOf(false) }
    // The chosen conversations are asked about a folder to move to / a delete forever; one swiped row in Trash is asked about alone.
    var moving by remember { mutableStateOf(false) }
    var deletingChosen by remember { mutableStateOf(false) }
    var deleting by remember { mutableStateOf<ThreadRow?>(null) }
    // Delete asked first (the setting): one swiped row, or the chosen rows. A swiped row that is to be moved waits for the folder.
    var confirmingRow by remember { mutableStateOf<ThreadRow?>(null) }
    var confirmingChosen by remember { mutableStateOf(false) }
    var movingRow by remember { mutableStateOf<ThreadRow?>(null) }
    // What the swipes do, read again when the app comes back from Settings.
    val prefs = UiPrefs(LocalContext.current)
    var swipes by remember { mutableStateOf(SwipeChoices(prefs.swipeRight, prefs.swipeLeft, prefs.confirmDelete)) }
    val selecting = state.selection.isNotEmpty()
    val conversationView = ovh.kweb.mail.ui.UiPrefs(LocalContext.current).conversationView
    // Settings may have changed how the list groups mail while this screen was away.
    LaunchedEffect(conversationView) { vm.reload() }
    val chosenRows = remember(state.rows, state.selection, state.byMessage) { SelectionRules.rowsOf(state.rows, state.selection, state.byMessage) }
    // The label whose Delete was asked for; saved, so a rotation keeps the question.
    var deletingLabelId by rememberSaveable { mutableStateOf<String?>(null) }
    val labels by vm.labels.state.collectAsStateWithLifecycle()
    // A label is shown like a folder; its own chip would be on every row, so rows leave it out.
    val viewedLabel = labels.labels.firstOrNull { it.id == state.selectedLabelId }
    val rowLabels = remember(labels.labels, state.selectedLabelId) { labels.labels.filter { it.id != state.selectedLabelId } }
    val sharedPresent by vm.sharedPresent.collectAsStateWithLifecycle()
    // The label shown was deleted (here or on another device): the list goes back to the Inbox.
    LaunchedEffect(state.selectedLabelId, labels.labelsRead, labels.labels) {
        if (state.selectedLabelId != null && labels.labelsRead && labels.labels.none { it.id == state.selectedLabelId }) vm.selectFolder(null)
    }

    // Coming back from a thread does not resume the activity, so ask for a fresh read here.
    LaunchedEffect(vm) { vm.reload() }
    LifecycleResumeEffect(vm) {
        swipes = SwipeChoices(prefs.swipeRight, prefs.swipeLeft, prefs.confirmDelete)
        vm.reload()
        onPauseOrDispose { }
    }
    // The drawer offers the chat only while the assistant and its chat are switched on: a small read of the
    // settings (local, nothing is sent), when the list comes up and when the app comes back.
    val accountSession = LocalAccountSession.current
    // The admin entry comes from two remembered flags of this account: no call, no key. It follows the settings file.
    val adminTick by accountSession.settings.changes.collectAsState()
    val adminEntry = remember(accountSession, adminTick) {
        AdminEntryRules.entry(accountSession.settings.adminKeyAccepted, accountSession.settings.adminMayDashboard)
    }
    val catchUp: ovh.kweb.mail.ui.catchup.CatchUpViewModel = viewModel()
    val catchUpOffered by catchUp.offered.collectAsStateWithLifecycle()
    LifecycleResumeEffect(catchUp) {
        catchUp.refreshOffered()
        onPauseOrDispose { }
    }
    var chatOffered by remember(accountSession) { mutableStateOf(false) }
    var chatAsked by remember(accountSession) { mutableIntStateOf(0) }
    LifecycleResumeEffect(accountSession) {
        chatAsked++
        onPauseOrDispose { }
    }
    LaunchedEffect(accountSession, chatAsked) {
        chatOffered = try {
            withContext(Dispatchers.IO) { ChatRules.entryShown(accountSession.core.aiSettings()) }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            Log.w(Background.TAG, "reading the assistant settings failed: ${e.javaClass.simpleName}")
            false
        }
    }
    // New mail goes on top. A list keeps its place by row, so without this the reader who was at
    // the top would be left looking at the second row with the new mail hidden above it.
    val topThread = state.rows.firstOrNull()?.newest?.threadId
    LaunchedEffect(topThread) {
        if (listState.firstVisibleItemIndex in 1..2) listState.scrollToItem(0)
    }
    AskForNotificationsOnce()
    // Registered first, so the drawer's (below) is asked first when both are up: Back closes the drawer, then the selection.
    BackHandler(enabled = !selecting && ListRules.backShowsInbox(state.current, state.filter, state.fromHome, state.selectedLabelId != null)) { vm.selectFolder(null) }
    BackHandler(enabled = selecting) { vm.clearSelection() }
    // Leaving for a screen outside the list: the drawer is shut at once (not animated), so it is closed on the way back.
    val leaveDrawer: (() -> Unit) -> Unit = { go ->
        scope.launch(start = kotlinx.coroutines.CoroutineStart.UNDISPATCHED) { drawerState.snapTo(DrawerValue.Closed) }
        go()
    }
    BackHandler(enabled = drawerState.isOpen) { scope.launch { drawerState.close() } }
    // The questions about the chosen rows go with the selection.
    LaunchedEffect(selecting) {
        if (!selecting) {
            moving = false
            deletingChosen = false
            confirmingChosen = false
        }
    }
    LaunchedEffect(vm) {
        vm.events.collect { event ->
            // A newer message replaces the one on screen instead of queueing behind it.
            snackbar.currentSnackbarData?.dismiss()
            launch {
                when (event) {
                    is ListEvent.Message -> snackbar.showSnackbar(resources.getString(event.textRes))
                    is ListEvent.Text -> snackbar.showSnackbar(event.message.resolve(resources))
                    is ListEvent.OpenDraft -> onCompose(event.draftId)
                    is ListEvent.Undo -> {
                        // One Undo for a batch, which says how many.
                        val text = when {
                            event.count <= 1 -> resources.getString(event.textRes)
                            event.textRes == R.string.list_archived -> resources.getQuantityString(R.plurals.list_archived_many, event.count, event.count)
                            else -> resources.getQuantityString(R.plurals.list_deleted_many, event.count, event.count)
                        }
                        val result = snackbar.showSnackbar(
                            text,
                            actionLabel = resources.getString(R.string.action_undo),
                            duration = SnackbarDuration.Long,
                        )
                        if (result == SnackbarResult.ActionPerformed) vm.undo(event)
                    }
                    is ListEvent.UndoActions -> {
                        val result = snackbar.showSnackbar(
                            resources.getString(event.textRes),
                            actionLabel = resources.getString(R.string.action_undo),
                            duration = SnackbarDuration.Long,
                        )
                        if (result == SnackbarResult.ActionPerformed) vm.undoActions(event)
                    }
                    is ListEvent.UndoSpam -> {
                        val result = snackbar.showSnackbar(
                            resources.getString(event.textRes),
                            actionLabel = resources.getString(R.string.action_undo),
                            duration = SnackbarDuration.Long,
                        )
                        if (result == SnackbarResult.ActionPerformed) vm.undoSpam(event)
                    }
                }
            }
        }
    }

    val current = state.current
    val folders = remember(state.mailboxes) { Folders.ordered(state.mailboxes) }
    val drawerFolders = remember(state.mailboxes) { Folders.drawerOrdered(state.mailboxes) }
    val junk = remember(state.mailboxes) { Folders.withRole(state.mailboxes, "junk") }
    val inTrash = current?.role == "trash"

    // Near the end of the list: more of the cache, then older mail from the server.
    val atEnd by remember {
        derivedStateOf {
            val info = listState.layoutInfo
            info.totalItemsCount > 0 && (info.visibleItemsInfo.lastOrNull()?.index ?: -1) >= info.totalItemsCount - NEAR_END
        }
    }
    // Every key that can make loadMore() do something new is here, the limit included: with exactly
    // one page cached, raising it changes nothing else.
    LaunchedEffect(atEnd, state.rows.size, state.limit, state.loadingOlder, state.loaded, state.olderPaused, state.olderStopped) {
        if (atEnd) vm.loadMore()
    }
    // A finger on the list lets automatic fetching go on after it paused.
    LaunchedEffect(listState) {
        snapshotFlow { listState.isScrollInProgress }.collect { if (it) vm.userScrolled() }
    }

    if (accountSheet) AccountSheet(title = stringResource(R.string.accounts_title), onDismiss = { accountSheet = false })

    ovh.kweb.mail.ui.catchup.CatchUpHost(catchUp, onOpenThread = onOpenMail, onAddToCalendar = onAddToCalendar)
    ModalNavigationDrawer(
        drawerState = drawerState,
        // No drawer from the edge while rows are being chosen (an open one can still be swiped shut).
        gesturesEnabled = !selecting || drawerState.isOpen,
        drawerContent = {
            DrawerContent(
                username = state.username,
                folders = drawerFolders,
                currentId = if (state.selectedLabelId != null) null else current?.id,
                selectedLabelId = state.selectedLabelId,
                withSubfolders = state.subfolderIds,
                allFolders = state.mailboxes,
                collapsed = collapsed,
                onToggleCollapsed = { id ->
                    collapsed = if (id in collapsed) collapsed - id else collapsed + id
                    foldPrefs.setCollapsedFolders(accountId, collapsed)
                },
                open = drawerOpen,
                scheduled = state.scheduled ?: 0,
                onScheduled = { leaveDrawer { onOpenScheduled() } },
                onFolder = {
                    scope.launch { drawerState.close() }
                    vm.selectFolder(it)
                },
                onSubfolders = { folder, with ->
                    scope.launch { drawerState.close() }
                    vm.setSubfolders(folder.id, with)
                },
                onMarkAllRead = { folder, with ->
                    scope.launch { drawerState.close() }
                    vm.markAllRead(folder.id, with)
                },
                onFolderMenu = { folder, item ->
                    when (item) {
                        FolderMenuItem.NOTIFY_ON -> {
                            scope.launch { drawerState.close() }
                            vm.setNotify(folder.id, true)
                        }
                        FolderMenuItem.NOTIFY_OFF -> {
                            scope.launch { drawerState.close() }
                            vm.setNotify(folder.id, false)
                        }
                        else -> leaveDrawer { onOpenFolders(folder.id, FolderRules.action(item)) }
                    }
                },
                onManageFolders = { leaveDrawer { onOpenFolders(null, null) } },
                labels = labels.labels,
                onLabel = {
                    scope.launch { drawerState.close() }
                    vm.selectLabel(it.id)
                },
                onDeleteLabel = { deletingLabelId = it.id },
                onShared = { leaveDrawer { onOpenShared() } },
                sharedShown = DrawerRules.sharedEntryShown(sharedPresent),
                adminEntry = adminEntry,
                onAdminEntry = { leaveDrawer { adminEntry?.let(onOpenAdminEntry) } },
                onChat = if (chatOffered) {
                    { leaveDrawer { onOpenChat() } }
                } else {
                    null
                },
                onCatchUp = if (catchUpOffered) {
                    { leaveDrawer { catchUp.start() } }
                } else {
                    null
                },
                onSettings = { leaveDrawer { onOpenSettings() } },
                onAccountChosen = { scope.launch { drawerState.close() } },
            )
        },
    ) {
        val exp = LocalExp.current
        val listBackdrop = rememberLayerBackdrop()
        val overlay = exp.overlay
        CompositionLocalProvider(LocalElementBackdrop provides (if (overlay) listBackdrop else null)) {
        Scaffold(
            topBar = {
                Column(
                    if (overlay) {
                        Modifier.expPane(listBackdrop, RectangleShape, MaterialTheme.colorScheme.background, if (exp.chrome == Chrome.Glass) Chrome.Frost else exp.chrome)
                    } else {
                        Modifier.background(MaterialTheme.colorScheme.background)
                    },
                ) {
                    // The bar of the chosen rows takes the place of the search field, at the same height, so the list does not move.
                    val shownCount = remember { intArrayOf(1) }
                    if (selecting) shownCount[0] = state.selection.size
                    Crossfade(targetState = selecting, animationSpec = tween(150), label = "top bar") { choosing ->
                        if (choosing) {
                            SelectionBar(
                                count = shownCount[0],
                                marksRead = SelectionRules.marksRead(chosenRows),
                                unstars = SelectionRules.unstars(chosenRows),
                                archiveOffered = SelectionRules.archiveOffered(current?.role),
                                spamOffered = SpamRules.offered(current?.role, junk != null),
                                notSpam = SpamRules.isNotSpamEntry(current?.role),
                                inTrash = inTrash,
                                allSelected = SelectionRules.allSelected(state.rows, state.selection, state.byMessage),
                                onClose = vm::clearSelection,
                                onArchive = vm::archiveSelected,
                                onDelete = {
                                    when (ActionRules.deleteAsk(inTrash, swipes.confirmDelete)) {
                                        ActionRules.DeleteAsk.FOREVER -> deletingChosen = true
                                        ActionRules.DeleteAsk.CONFIRM -> confirmingChosen = true
                                        ActionRules.DeleteAsk.NONE -> vm.deleteSelected()
                                    }
                                },
                                onMark = vm::markSelected,
                                onMove = { moving = true },
                                onStar = vm::flagSelected,
                                onSpam = vm::spamSelected,
                                onSelectAll = vm::selectAll,
                            )
                        } else {
                            SearchPill(
                                initial = Sender.initial("", state.username),
                                onSearch = onOpenSearch,
                                onMenu = { scope.launch { drawerState.open() } },
                                onAccount = { accountSheet = true },
                                onAssistant = if (chatOffered) onOpenChat else null,
                                onMarkAllRead = if (state.selectedLabelId == null && current != null &&
                                    MarkAllRules.offered(state.mailboxes, current.id, current.id in state.subfolderIds)
                                ) {
                                    { vm.markAllRead(current.id, current.id in state.subfolderIds) }
                                } else {
                                    null
                                },
                            )
                        }
                    }
                    FilterChips(
                        viewedLabel?.name ?: current?.let { if (SubfolderRules.isCombined(state.scope)) stringResource(R.string.list_with_subfolders, folderName(it)) else folderName(it) },
                        current?.role,
                        isLabel = state.selectedLabelId != null,
                        state.filter,
                        vm::selectFilter,
                        onFolder = { scope.launch { drawerState.open() } },
                    )
                }
            },
            bottomBar = bottomBar,
            snackbarHost = {
                Column {
                    SnackbarHost(snackbar)
                    SnackbarHost(appSnackbar)
                }
            },
            floatingActionButton = {
                // The primary container, a pen and a word, at the bottom right, as in the Inbox figure. Out of the way while choosing.
                AnimatedVisibility(visible = !selecting, enter = fadeIn() + scaleIn(), exit = fadeOut() + scaleOut()) {
                KwebFab(Icons.Filled.Create, stringResource(R.string.compose_button), onClick = { vm.startDraft(DraftKind.New) })
                }
            },
        ) { padding ->
            // In the experiments the list runs under the bars: the room for the top bar is the list's own padding.
            val topRoom = if (overlay) padding.calculateTopPadding() else 0.dp
            val barsShown = state.failedDraftId != null || state.holding != null || state.waiting > 0
            Column(if (overlay) Modifier.padding(bottom = padding.calculateBottomPadding()).fillMaxSize() else Modifier.padding(padding).fillMaxSize()) {
                if (overlay && barsShown) Spacer(Modifier.height(topRoom))
                // A message the server refused comes first, then a quiet count of what is only waiting.
                state.failedDraftId?.let { id -> OutboxBar(failed = true, count = 0, onClick = { onCompose(id) }) }
                // The message held back for Undo has its own bar; the count is of the others.
                state.holding?.let { SendingBar(onUndo = { vm.undoSend(it.draftId) }) }
                val others = state.waiting - if (state.holding != null) 1 else 0
                if (others > 0) OutboxBar(failed = false, count = others, onClick = null)
                val refreshState = rememberPullToRefreshState()
                PullToRefreshBox(
                    isRefreshing = state.refreshing,
                    onRefresh = vm::refresh,
                    state = refreshState,
                    modifier = Modifier.weight(1f).fillMaxWidth(),
                    indicator = {
                        val at = Modifier.align(Alignment.TopCenter).padding(top = if (barsShown) 0.dp else topRoom)
                        if (exp.expressive) {
                            ExpRefreshIndicator(refreshState, state.refreshing, if (barsShown) 0.dp else topRoom)
                        } else {
                            PullToRefreshDefaults.Indicator(state = refreshState, isRefreshing = state.refreshing, modifier = at)
                        }
                    },
                ) {
                    LazyColumn(
                        Modifier.fillMaxSize().then(if (overlay) Modifier.layerBackdrop(listBackdrop) else Modifier),
                        state = listState,
                        contentPadding = PaddingValues(start = 12.dp, end = 12.dp, top = 4.dp + (if (barsShown) 0.dp else topRoom), bottom = if (overlay) 160.dp else 88.dp),
                        verticalArrangement = Arrangement.spacedBy(3.dp),
                    ) {
                        if (state.rows.isEmpty()) {
                            item { EmptyState(state, Modifier.fillParentMaxSize()) }
                        }
                        itemsIndexed(state.rows, key = { _, row -> SelectionRules.key(row, state.byMessage) }) { index, row ->
                            key(state.swipeEpoch) {
                                CompositionLocalProvider(LocalShareId provides row.newest.threadId) {
                                ConversationItem(
                                    row = row,
                                    shape = Groups.shape(index, state.rows.size),
                                    role = current?.role,
                                    labelNames = LabelRules.namesOfAny(row.messageIds, labels.byMessage, rowLabels),
                                    folder = if (current != null && SubfolderRules.isCombined(state.scope)) {
                                        SubfolderRules.rowFolder(row, current.id, state.mailboxes, state.scope)?.let { folderName(it) }
                                    } else {
                                        null
                                    },
                                    attention = AttentionRules.rowMarked(homeOn, marks, row.newest.threadId, row.messageIds),
                                    selecting = selecting,
                                    selected = SelectionRules.key(row, state.byMessage) in state.selection,
                                    onToggleSelect = { vm.toggleSelected(SelectionRules.key(row, state.byMessage)) },
                                    onOpen = {
                                        ovh.kweb.mail.ui.exp.ExpOpening.set(row.newest.threadId, row.newest.subject)
                                        current?.let {
                                            // A label's mail is in any folder: a draft among it opens for editing, as in Drafts.
                                            val rowRole = if (state.selectedLabelId != null) state.mailboxes.firstOrNull { m -> m.id == row.newest.mailboxIds.firstOrNull() }?.role else it.role
                                            if (ListRules.opensCompose(rowRole)) {
                                                vm.startDraft(DraftKind.Existing(row.newest.id))
                                            } else {
                                                // A label's mail is in any folder: open it from the folder it is in.
                                                val from = if (state.selectedLabelId != null) row.newest.mailboxIds.firstOrNull() ?: it.id else SubfolderRules.openFrom(row, it.id, state.mailboxes, state.scope)
                                                onOpenThread(row.newest.threadId, from, if (conversationView) null else row.newest.id)
                                            }
                                        }
                                    },
                                    swipeRight = swipes.right,
                                    swipeLeft = swipes.left,
                                    onSwipe = { action ->
                                        when (action) {
                                            // In a label the archived mail still carries the label, so its row stays (the Undo bar says it was archived).
                                            ActionRules.Swipe.ARCHIVE -> { vm.archive(row); state.selectedLabelId == null }
                                            ActionRules.Swipe.DELETE -> when (ActionRules.deleteAsk(inTrash, swipes.confirmDelete)) {
                                                ActionRules.DeleteAsk.FOREVER -> { deleting = row; false }
                                                ActionRules.DeleteAsk.CONFIRM -> { confirmingRow = row; false }
                                                ActionRules.DeleteAsk.NONE -> { vm.delete(row); true }
                                            }
                                            ActionRules.Swipe.READ -> { vm.toggleRead(row); false }
                                            ActionRules.Swipe.STAR -> { vm.toggleStar(row); false }
                                            ActionRules.Swipe.MOVE -> { movingRow = row; false }
                                            ActionRules.Swipe.NONE -> false
                                        }
                                    },
                                )
                                }
                            }
                        }
                        if (state.olderPaused && !state.loadingOlder) {
                            item {
                                TextButton(onClick = vm::loadOlderNow, modifier = Modifier.fillMaxWidth()) {
                                    Text(stringResource(R.string.list_load_older))
                                }
                            }
                        }
                        if (state.loadingOlder) {
                            item {
                                Box(Modifier.fillMaxWidth().padding(16.dp), contentAlignment = Alignment.Center) {
                                    ovh.kweb.mail.ui.exp.KwebLoading(Modifier.size(32.dp))
                                }
                            }
                        }
                    }
                }
            }
        }
        }
    }

    if (moving) {
        MoveDialog(
            folders = folders,
            // Chosen rows of a combined list sit in different folders: any folder may be the target, the parent included.
            exclude = current?.id?.takeIf { !SubfolderRules.isCombined(state.scope) },
            onPick = {
                moving = false
                vm.moveSelected(it.id)
            },
            onDismiss = { moving = false },
        )
    }
    movingRow?.let { row ->
        MoveDialog(
            folders = folders,
            exclude = current?.id?.takeIf { !SubfolderRules.isCombined(state.scope) },
            onPick = {
                movingRow = null
                vm.moveSwiped(row, it.id)
            },
            onDismiss = { movingRow = null },
        )
    }
    confirmingRow?.let { row ->
        ConfirmDeleteDialog(
            count = 1,
            onConfirm = {
                confirmingRow = null
                vm.delete(row)
            },
            onDismiss = { confirmingRow = null },
        )
    }
    if (confirmingChosen) {
        ConfirmDeleteDialog(
            count = state.selection.size,
            onConfirm = {
                confirmingChosen = false
                vm.deleteSelected()
            },
            onDismiss = { confirmingChosen = false },
        )
    }
    if (deletingChosen) {
        DeleteForeverDialog(
            onConfirm = {
                deletingChosen = false
                vm.deleteSelected()
            },
            onDismiss = { deletingChosen = false },
        )
    }
    deletingLabelId?.let { id ->
        val label = labels.labels.firstOrNull { it.id == id }
        if (label == null) {
            deletingLabelId = null
        } else {
            DeleteLabelDialog(
                name = label.name,
                onConfirm = {
                    deletingLabelId = null
                    vm.labels.delete(id)
                },
                onDismiss = { deletingLabelId = null },
            )
        }
    }
    deleting?.let { row ->
        DeleteForeverDialog(
            onConfirm = {
                deleting = null
                vm.delete(row)
            },
            onDismiss = { deleting = null },
        )
    }
}

/**
 * A line above the list about mail that is on its way out. [failed]: the server refused one, an
 * error container that opens it. Otherwise a quiet bar that says how many are waiting.
 */
@Composable
private fun OutboxBar(failed: Boolean, count: Int, onClick: (() -> Unit)?) {
    val colors = MaterialTheme.colorScheme
    val text = if (failed) stringResource(R.string.outbox_failed) else pluralStringResource(R.plurals.outbox_waiting, count, count)
    Row(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 14.dp, vertical = 4.dp)
            .clip(RoundedCornerShape(14.dp))
            .background(if (failed) colors.errorContainer else colors.surfaceContainerHigh)
            .then(if (onClick != null) Modifier.clickable(onClick = onClick) else Modifier)
            .padding(horizontal = 14.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text,
            modifier = Modifier.weight(1f),
            color = if (failed) colors.onErrorContainer else colors.onSurfaceVariant,
            style = MaterialTheme.typography.labelLarge,
        )
        if (failed) {
            Text(
                stringResource(R.string.outbox_open),
                color = colors.onErrorContainer,
                fontWeight = FontWeight.Bold,
                style = MaterialTheme.typography.labelLarge,
            )
        }
    }
}

/** "Sending…" with Undo, for as long as the core holds the message back. */
@Composable
private fun SendingBar(onUndo: () -> Unit) {
    val colors = MaterialTheme.colorScheme
    Row(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 14.dp, vertical = 4.dp)
            .clip(RoundedCornerShape(14.dp))
            .background(colors.inverseSurface)
            .padding(start = 14.dp, end = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            stringResource(R.string.send_sending),
            modifier = Modifier.weight(1f),
            color = colors.inverseOnSurface,
            style = MaterialTheme.typography.labelLarge,
        )
        TextButton(onClick = onUndo) { Text(stringResource(R.string.action_undo), color = colors.inversePrimary) }
    }
}

/** The rounded "Search mail" field with the account's round avatar at its right end. */
@Composable
private fun SearchPill(
    initial: String,
    onSearch: () -> Unit,
    onMenu: () -> Unit,
    onAccount: () -> Unit,
    onAssistant: (() -> Unit)? = null,
    /** "Mark all as read" for the folder shown; null where it is not offered. */
    onMarkAllRead: (() -> Unit)? = null,
) {
    val exp = LocalExp.current
    Surface(
        modifier = Modifier.statusBarsPadding().padding(horizontal = 14.dp, vertical = 8.dp).fillMaxWidth().height(52.dp),
        shape = CircleShape,
        color = when (exp.chrome) {
            Chrome.Plain -> MaterialTheme.colorScheme.surfaceContainerHigh
            Chrome.Glass -> androidx.compose.ui.graphics.Color.Transparent
            else -> MaterialTheme.colorScheme.surfaceContainerHigh.copy(alpha = 0.7f)
        },
    ) {
        Row(
            Modifier.then(if (exp.chrome == Chrome.Glass) Modifier.expPane(LocalElementBackdrop.current, CircleShape, MaterialTheme.colorScheme.surfaceContainerHigh, Chrome.Glass) else Modifier)
                .padding(start = 4.dp, end = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            IconButton(onClick = onMenu) {
                Icon(
                    Icons.Filled.Menu,
                    contentDescription = stringResource(R.string.list_open_folders),
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            Row(
                Modifier.weight(1f).fillMaxHeight().clip(CircleShape).clickable(onClick = onSearch).padding(start = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    stringResource(R.string.search_hint),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    style = MaterialTheme.typography.bodyLarge,
                )
            }
            // The assistant, one tap from the list (when it is on); the drawer keeps its entry too.
            if (onAssistant != null) {
                IconButton(onClick = onAssistant) {
                    Icon(
                        painterResource(R.drawable.ic_assistant),
                        contentDescription = stringResource(R.string.chat_entry),
                        tint = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
            if (onMarkAllRead != null) {
                var more by remember { mutableStateOf(false) }
                Box {
                    IconButton(onClick = { more = true }) {
                        Icon(
                            Icons.Filled.MoreVert,
                            contentDescription = stringResource(R.string.list_more),
                            tint = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    DropdownMenu(expanded = more, onDismissRequest = { more = false }) {
                        DropdownMenuItem(
                            text = { Text(stringResource(R.string.list_mark_all_read)) },
                            leadingIcon = { Icon(painterResource(R.drawable.ic_mail), contentDescription = null) },
                            onClick = { more = false; onMarkAllRead() },
                        )
                    }
                }
            }
            SwipeableAvatar(LocalAccountsUi.current, onOpen = onAccount, fallbackInitial = initial)
        }
    }
}

@Composable
private fun FilterChips(folderName: String?, folderRole: String?, isLabel: Boolean, filter: ListFilter, onFilter: (ListFilter) -> Unit, onFolder: () -> Unit) {
    Row(
        Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 14.dp, vertical = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        // The folder chip says where the list is and opens the folder drawer; the others filter it, and a second tap on one lifts it.
        AssistChip(
            onClick = onFolder,
            label = { Text(folderName ?: stringResource(R.string.folder_inbox)) },
            shape = RoundedCornerShape(10.dp),
            leadingIcon = {
                if (isLabel) Icon(painterResource(R.drawable.ic_label), contentDescription = null, modifier = Modifier.size(18.dp)) else FolderIcon(folderRole, Modifier.size(18.dp))
            },
            trailingIcon = { Icon(Icons.Filled.KeyboardArrowDown, contentDescription = null, modifier = Modifier.size(18.dp)) },
        )
        for ((value, label) in listOf(
            ListFilter.UNREAD to R.string.filter_unread,
            ListFilter.FLAGGED to R.string.filter_flagged,
            ListFilter.ATTACHMENTS to R.string.filter_files,
        )) {
            Chip(stringResource(label), filter == value) { onFilter(if (filter == value) ListFilter.ALL else value) }
        }
    }
}

@Composable
private fun Chip(label: String, selected: Boolean, onClick: () -> Unit) {
    val source = remember { androidx.compose.foundation.interaction.MutableInteractionSource() }
    val press = ovh.kweb.mail.ui.exp.springPress(source)
    // Expressive: the corners of a chosen chip swell into a pill, with a spring that overshoots.
    val corner by androidx.compose.animation.core.animateFloatAsState(
        if (LocalExp.current.expressive && selected) 20f else 10f,
        androidx.compose.animation.core.spring(dampingRatio = 0.5f, stiffness = 500f),
        label = "chip corner",
    )
    FilterChip(
        selected = selected,
        onClick = onClick,
        modifier = Modifier.scaled(press),
        interactionSource = source,
        label = { Text(label) },
        shape = RoundedCornerShape(corner.coerceAtLeast(0f).dp),
        leadingIcon = if (selected) {
            { Icon(Icons.Filled.Check, contentDescription = null, modifier = Modifier.size(16.dp)) }
        } else {
            null
        },
    )
}

@Composable
private fun DrawerContent(
    username: String,
    folders: List<FolderEntry>,
    currentId: String?,
    /** The label the list shows, if it shows one: its entry is the selected one. */
    selectedLabelId: String?,
    withSubfolders: Set<String>,
    allFolders: List<Mailbox>,
    /** The folders folded up (their subfolders hidden), and the fold or unfold of one. */
    collapsed: Set<String>,
    onToggleCollapsed: (String) -> Unit,
    /** The drawer is open: it then starts at the top (or at the shown folder when that is lower). */
    open: Boolean,
    /** Messages held back to be sent later; the entry shows only above zero. */
    scheduled: Int,
    onScheduled: () -> Unit,
    onFolder: (String) -> Unit,
    onSubfolders: (Mailbox, Boolean) -> Unit,
    onMarkAllRead: (Mailbox, Boolean) -> Unit,
    onFolderMenu: (Mailbox, FolderMenuItem) -> Unit,
    onManageFolders: () -> Unit,
    labels: List<Label>,
    onLabel: (Label) -> Unit,
    onDeleteLabel: (Label) -> Unit,
    onShared: () -> Unit,
    /** The "Shared with me" entry is shown (hidden only when the server said that nothing is shared). */
    sharedShown: Boolean,
    /** The server's admin area, when this account has an accepted key on the phone; null: no entry. */
    adminEntry: AdminEntry?,
    onAdminEntry: () -> Unit,
    /** The chat with the assistant; null while it is not switched on, and then there is no entry. */
    onChat: (() -> Unit)?,
    /** "Summarize mail with AI"; null while the assistant may not summarize, and then there is no entry. */
    onCatchUp: (() -> Unit)?,
    onSettings: () -> Unit,
    onAccountChosen: () -> Unit,
) {
    // The system bars' space is kept outside the scrolling part, so the folders do not run under the clock.
    ModalDrawerSheet(windowInsets = WindowInsets(0, 0, 0, 0)) {
      Box(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.systemBars.only(WindowInsetsSides.Vertical + WindowInsetsSides.Start))) {
        val scroll = rememberScrollState()
        var selectedTop by remember(currentId) { mutableStateOf<Int?>(null) }
        var selectedHeight by remember(currentId) { mutableStateOf(0) }
        val viewport = with(LocalDensity.current) { LocalConfiguration.current.screenHeightDp.dp.roundToPx() }
        // The drawer is kept while closed, so it would open where it was left: back to the top, or to the shown folder.
        LaunchedEffect(open) { if (open) scroll.scrollTo(Folders.scrollTarget(selectedTop, selectedHeight, viewport)) }
        Column(Modifier.verticalScroll(scroll).padding(horizontal = 12.dp, vertical = 16.dp)) {
            DrawerAccountHeader(username, onAccountChosen)
            val openShare = LocalOpenShare.current
            val expandable = remember(folders) { Folders.expandable(folders) }
            val shown = remember(folders, collapsed) { Folders.visible(folders, collapsed) }
            // The system folders, then a line, then the user's own.
            // Under a folded folder the shown folder is stood for by the folded one.
            val highlightId = remember(folders, collapsed, currentId) { Folders.highlighted(folders, collapsed, currentId) }
            LaunchedEffect(highlightId) { if (highlightId == null) selectedTop = null }
            val firstOwn = shown.indexOfFirst { it.depth == 0 && it.mailbox.role !in Folders.ROLE_ORDER }
            shown.forEachIndexed { index, entry ->
                val folder = entry.mailbox
                if (index == firstOwn && index > 0) HorizontalDivider(Modifier.padding(vertical = 8.dp))
                val unread = folder.unreadEmails.toInt()
                val bell = FolderRules.showsDrawerBell(folder)
                var menuOpen by remember { mutableStateOf(false) }
                val shareable = ShareRules.mailboxShareable(folder.role)
                val subfolders = SubfolderRules.offered(allFolders, folder.id)
                val markAll = MarkAllRules.offered(allFolders, folder.id, folder.id in withSubfolders)
                val hasMenu = shareable || subfolders || markAll || FolderRules.menu(folder, withBell = true).isNotEmpty()
                val shareName = folderName(folder)
                val press = rememberPressPoint()
                val canFold = folder.id in expandable
                val folded = folder.id in collapsed
                // The indent is the Box's, so the row and the menu's point share one set of pixels.
                Box(
                    Modifier.padding(start = (16 * entry.depth).dp).then(
                        if (folder.id == highlightId) {
                            Modifier.onGloballyPositioned { selectedTop = it.positionInParent().y.toInt(); selectedHeight = it.size.height }
                        } else {
                            Modifier
                        },
                    ),
                ) {
                    NavigationDrawerItem(
                        label = { Text(folderName(folder), maxLines = 1, overflow = TextOverflow.Ellipsis) },
                        selected = folder.id == highlightId,
                        onClick = { onFolder(folder.id) },
                        modifier = if (hasMenu) Modifier.longPressMenu(stringResource(R.string.folders_options_for, folderName(folder)), press) { menuOpen = true } else Modifier,
                        icon = { FolderIcon(folder.role) },
                        badge = if (unread > 0 || bell || canFold) {
                            {
                                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                                    if (bell) {
                                        Icon(
                                            Icons.Filled.Notifications,
                                            contentDescription = stringResource(R.string.folders_drawer_bell),
                                            modifier = Modifier.size(14.dp),
                                        )
                                    }
                                    if (unread > 0) {
                                        val description = pluralStringResource(R.plurals.unread_count, unread, unread)
                                        Text(unread.toString(), modifier = Modifier.semantics { contentDescription = description })
                                    }
                                    if (canFold) {
                                        val foldLabel = stringResource(if (folded) R.string.folders_unfold else R.string.folders_fold, folderName(folder))
                                        val foldState = stringResource(if (folded) R.string.folders_state_folded else R.string.folders_state_unfolded)
                                        Box(
                                            Modifier
                                                .minimumInteractiveComponentSize()
                                                .clip(CircleShape)
                                                .clickable(role = Role.Button) { onToggleCollapsed(folder.id) }
                                                .semantics {
                                                    contentDescription = foldLabel
                                                    stateDescription = foldState
                                                },
                                            contentAlignment = Alignment.Center,
                                        ) {
                                            Icon(
                                                if (folded) Icons.Filled.KeyboardArrowDown else Icons.Filled.KeyboardArrowUp,
                                                contentDescription = null,
                                                modifier = Modifier.size(20.dp),
                                            )
                                        }
                                    }
                                }
                            }
                        } else {
                            null
                        },
                    )
                    if (hasMenu) AtPress(press) {
                        // One menu, at the finger: the folder entries of the folders feature, and Share (sharing feature) when the folder can be shared.
                        FolderMenu(
                            folder,
                            withBell = true,
                            expanded = menuOpen,
                            onDismiss = { menuOpen = false },
                            extra = if (shareable || subfolders || markAll) {
                                {
                                    if (markAll) {
                                        DropdownMenuItem(
                                            text = { Text(stringResource(R.string.list_mark_all_read)) },
                                            leadingIcon = { Icon(painterResource(R.drawable.ic_mail), contentDescription = null) },
                                            onClick = { menuOpen = false; onMarkAllRead(folder, folder.id in withSubfolders) },
                                        )
                                    }
                                    if (subfolders) {
                                        // A lasting choice per folder: checked, the list of this folder holds its subfolders' mail every time it opens.
                                        val combined = folder.id in withSubfolders
                                        DropdownMenuItem(
                                            text = { Text(stringResource(R.string.list_show_subfolders)) },
                                            trailingIcon = if (combined) {
                                                { Icon(Icons.Filled.Check, contentDescription = stringResource(R.string.list_subfolders_on)) }
                                            } else {
                                                null
                                            },
                                            leadingIcon = { Icon(painterResource(R.drawable.ic_account_tree), contentDescription = null) },
                                            onClick = { menuOpen = false; onSubfolders(folder, !combined) },
                                        )
                                    }
                                    if (shareable) {
                                        DropdownMenuItem(
                                            text = { Text(stringResource(R.string.share_menu)) },
                                            leadingIcon = { Icon(Icons.Filled.Share, contentDescription = null) },
                                            onClick = { menuOpen = false; openShare(ShareKind.MAILBOX, folder.id, shareName) },
                                        )
                                    }
                                }
                            } else {
                                null
                            },
                        ) { onFolderMenu(folder, it) }
                    }
                }
                // Messages held back: an entry right below Drafts, only while there are some.
                if (folder.role == "drafts" && scheduled > 0) {
                    NavigationDrawerItem(
                        label = { Text(stringResource(R.string.scheduled_title)) },
                        selected = false,
                        onClick = onScheduled,
                        icon = { Icon(painterResource(R.drawable.ic_schedule), contentDescription = null) },
                        badge = {
                            val description = pluralStringResource(R.plurals.scheduled_count, scheduled, scheduled)
                            Text(scheduled.toString(), modifier = Modifier.semantics { contentDescription = description })
                        },
                    )
                }
            }
            NavigationDrawerItem(
                label = { Text(stringResource(R.string.folders_manage)) },
                icon = { Icon(Icons.Filled.Edit, contentDescription = null) },
                selected = false,
                onClick = onManageFolders,
            )
            DrawerLabels(labels, selectedLabelId, onLabel, onDeleteLabel)
            HorizontalDivider(Modifier.padding(vertical = 8.dp))
            NavigationDrawerItem(
                label = { Text(stringResource(R.string.settings_title)) },
                icon = { Icon(Icons.Filled.Settings, contentDescription = null) },
                selected = false,
                onClick = onSettings,
            )
            if (onChat != null) {
                NavigationDrawerItem(
                    label = { Text(stringResource(R.string.chat_entry)) },
                    icon = { Icon(painterResource(R.drawable.ic_assistant), contentDescription = null) },
                    selected = false,
                    onClick = onChat,
                )
            }
            if (onCatchUp != null) {
                NavigationDrawerItem(
                    label = { Text(stringResource(R.string.catchup_entry)) },
                    icon = { Icon(painterResource(R.drawable.ic_sparkle), contentDescription = null) },
                    selected = false,
                    onClick = onCatchUp,
                )
            }
            if (sharedShown) {
                NavigationDrawerItem(
                    label = { Text(stringResource(R.string.shared_title)) },
                    icon = { Icon(Icons.Filled.Share, contentDescription = null) },
                    selected = false,
                    onClick = onShared,
                )
            }
            if (adminEntry != null) {
                NavigationDrawerItem(
                    label = { Text(stringResource(AdminEntryRules.label(adminEntry))) },
                    icon = { Icon(if (adminEntry == AdminEntry.Dashboard) Icons.Filled.Info else Icons.Filled.Lock, contentDescription = null) },
                    selected = false,
                    onClick = onAdminEntry,
                )
            }
        }
      }
    }
}

/** The user's labels under the folders; a tap lists the mail with the label, a long press offers Delete. Nothing when there are none. */
/**
 * The head of the drawer: the account that is shown, with a chevron that unfolds the list of accounts (to switch
 * or to add one). Several accounts are named; with one the plain login stays.
 */
@Composable
private fun DrawerAccountHeader(username: String, onChosen: () -> Unit) {
    val ui = LocalAccountsUi.current
    var open by rememberSaveable { mutableStateOf(false) }
    val active = ui.rows.firstOrNull { it.active }
    val colors = MaterialTheme.colorScheme
    Row(
        Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(16.dp))
            .clickable(onClickLabel = stringResource(R.string.accounts_open_switcher)) { open = true }
            .padding(start = 16.dp, end = 12.dp, top = 4.dp, bottom = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Avatar(active?.initial ?: Sender.initial(username, ""), strong = true, tone = active?.tone)
        Column(Modifier.weight(1f)) {
            Text(active?.label ?: username, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
            val second = active?.let { AccountRows.secondLine(it) }
            if (second != null) {
                Text(second, style = MaterialTheme.typography.bodySmall, color = colors.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        Icon(Icons.Filled.KeyboardArrowDown, contentDescription = null, tint = colors.onSurfaceVariant)
    }
    Spacer(Modifier.height(12.dp))
    if (open) {
        // The same sheet as the avatar in the search bar; a choice also shuts the drawer.
        AccountSheet(
            title = stringResource(R.string.accounts_title),
            onDismiss = { open = false },
            ui = AccountsUi(
                rows = ui.rows,
                onSwitch = { onChosen(); ui.onSwitch(it) },
                onAdd = { onChosen(); ui.onAdd() },
                onSettings = ui.onSettings?.let { s -> { onChosen(); s() } },
            ),
        )
    }
}

@Composable
private fun DrawerLabels(labels: List<Label>, selectedId: String?, onLabel: (Label) -> Unit, onDelete: (Label) -> Unit) {
    if (labels.isEmpty()) return
    HorizontalDivider(Modifier.padding(vertical = 8.dp))
    // A small grey heading in capitals, as the agenda's days and the groups of the lists have.
    Text(
        stringResource(R.string.labels_drawer).uppercase(androidx.compose.ui.text.intl.Locale.current.platformLocale),
        modifier = Modifier.padding(start = 16.dp, top = 12.dp, bottom = 8.dp),
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        style = MaterialTheme.typography.labelMedium,
        fontWeight = FontWeight.Bold,
    )
    labels.forEach { label ->
        var menuOpen by remember(label.id) { mutableStateOf(false) }
        val press = rememberPressPoint()
        Box {
            NavigationDrawerItem(
                label = { Text(label.name, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                icon = { Icon(painterResource(R.drawable.ic_label), contentDescription = null) },
                selected = label.id == selectedId,
                onClick = { onLabel(label) },
                modifier = Modifier.longPressMenu(stringResource(R.string.folders_options_for, label.name), press) { menuOpen = true },
            )
            AtPress(press) {
                DropdownMenu(expanded = menuOpen, onDismissRequest = { menuOpen = false }) {
                    DropdownMenuItem(
                        text = { Text(stringResource(R.string.action_delete)) },
                        leadingIcon = { Icon(Icons.Filled.Delete, contentDescription = null) },
                        onClick = { menuOpen = false; onDelete(label) },
                    )
                }
            }
        }
    }
}

/** The picture of a folder in the drawer: its own for the system folders, a plain folder for the rest. */
@Composable
internal fun FolderIcon(role: String?, modifier: Modifier = Modifier, tint: androidx.compose.ui.graphics.Color = androidx.compose.material3.LocalContentColor.current) {
    when (role) {
        "trash" -> Icon(Icons.Filled.Delete, contentDescription = null, modifier = modifier, tint = tint)
        else -> Icon(
            painterResource(
                when (role) {
                    "inbox" -> R.drawable.ic_inbox
                    "drafts" -> R.drawable.ic_drafts
                    "sent" -> R.drawable.ic_sent
                    "archive" -> R.drawable.ic_archive
                    "junk" -> R.drawable.ic_spam
                    else -> R.drawable.ic_folder
                },
            ),
            contentDescription = null,
            modifier = modifier,
            tint = tint,
        )
    }
}

@Composable
private fun EmptyState(state: MailListState, modifier: Modifier) {
    Box(modifier, contentAlignment = Alignment.Center) {
        // Until the first read has finished, "empty" only means "not here yet".
        if (state.loaded) {
            EmptyNote(
                if (state.selectedLabelId != null) R.drawable.ic_label else R.drawable.ic_inbox,
                stringResource(if (state.selectedLabelId != null) R.string.labels_list_empty else R.string.list_empty),
                hint = if (!state.synced && state.selectedLabelId == null) stringResource(R.string.inbox_first_sync) else null,
            )
        }
    }
}

/**
 * One conversation: the row inside a swipe box. What each direction does is the user's choice ([swipeRight], [swipeLeft];
 * Settings, "Swipes and actions"); the swipe is handed to [onSwipe]. A long press or a tap on the picture chooses it
 * ([onToggleSelect]); while rows are chosen ([selecting]) a tap anywhere chooses or lets go, and the swipes are off.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ConversationItem(
    row: ThreadRow,
    shape: Shape,
    role: String?,
    labelNames: List<String>,
    folder: String?,
    attention: Boolean,
    selecting: Boolean,
    selected: Boolean,
    swipeRight: ActionRules.Swipe,
    swipeLeft: ActionRules.Swipe,
    onToggleSelect: () -> Unit,
    onOpen: () -> Unit,
    /** Does the swipe; true when the row is on its way out of the list, false when it stays and must come back. */
    onSwipe: (ActionRules.Swipe) -> Boolean,
) {
    val scope = rememberCoroutineScope()
    val swipe = rememberSwipeToDismissBoxState()
    val done = remember { booleanArrayOf(false) }
    SwipeToDismissBox(
        state = swipe,
        modifier = Modifier.clip(shape),
        enableDismissFromStartToEnd = ActionRules.enabled(swipeRight, role, selecting),
        enableDismissFromEndToStart = ActionRules.enabled(swipeLeft, role, selecting),
        onDismiss = { value ->
            val action = when (value) {
                SwipeToDismissBoxValue.StartToEnd -> swipeRight
                SwipeToDismissBoxValue.EndToStart -> swipeLeft
                SwipeToDismissBoxValue.Settled -> null
            }
            // The box calls this again on every frame while the row slides back, so one swipe is done once.
            if (action != null && !done[0]) {
                done[0] = true
                // What does not take the row out of the list (a star, a question, a folder to choose) lets it come back.
                if (!onSwipe(action)) scope.launch { swipe.reset(); done[0] = false }
            }
        },
        backgroundContent = {
            val toRight = swipe.dismissDirection == SwipeToDismissBoxValue.StartToEnd
            val action = if (toRight) swipeRight else swipeLeft
            val colors = MaterialTheme.colorScheme
            val (container, tint) = when (action) {
                ActionRules.Swipe.DELETE -> colors.errorContainer to colors.onErrorContainer
                ActionRules.Swipe.ARCHIVE -> colors.primaryContainer to colors.onPrimaryContainer
                ActionRules.Swipe.STAR -> colors.tertiaryContainer to colors.onTertiaryContainer
                ActionRules.Swipe.READ, ActionRules.Swipe.MOVE -> colors.secondaryContainer to colors.onSecondaryContainer
                ActionRules.Swipe.NONE -> colors.surfaceContainer to colors.onSurface
            }
            val label = when (action) {
                ActionRules.Swipe.READ -> if (SelectionRules.marksRead(listOf(row))) R.string.action_mark_read else R.string.action_mark_unread
                ActionRules.Swipe.STAR -> if (row.isFlagged) R.string.action_unstar else R.string.action_star
                ActionRules.Swipe.MOVE -> R.string.action_move_title
                ActionRules.Swipe.ARCHIVE -> R.string.action_archive
                ActionRules.Swipe.DELETE -> R.string.action_delete
                ActionRules.Swipe.NONE -> R.string.swipe_none
            }
            // What the swipe will do, in words and in colour, under the row as it moves away.
            Row(
                Modifier
                    .fillMaxSize()
                    .background(container)
                    .padding(horizontal = 20.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp, if (toRight) Alignment.Start else Alignment.End),
            ) {
                when (action) {
                    ActionRules.Swipe.DELETE -> Icon(Icons.Filled.Delete, contentDescription = null, tint = tint)
                    ActionRules.Swipe.STAR -> Icon(Icons.Filled.Star, contentDescription = null, tint = tint)
                    ActionRules.Swipe.ARCHIVE -> Icon(painterResource(R.drawable.ic_archive), contentDescription = null, tint = tint)
                    ActionRules.Swipe.READ -> Icon(painterResource(R.drawable.ic_mail), contentDescription = null, tint = tint)
                    ActionRules.Swipe.MOVE -> Icon(painterResource(R.drawable.ic_folder), contentDescription = null, tint = tint)
                    ActionRules.Swipe.NONE -> Unit
                }
                Text(
                    stringResource(label),
                    color = tint,
                    style = MaterialTheme.typography.labelLarge,
                )
            }
        },
    ) {
        MailRow(
            rowContent(row, role, labelNames, folder).copy(attention = attention),
            onClick = if (SelectionRules.tap(selecting) == SelectionRules.Tap.TOGGLE) onToggleSelect else onOpen,
            shape = shape,
            onLongClick = onToggleSelect,
            selected = selected,
            onAvatarClick = onToggleSelect,
        )
    }
}

/**
 * The bar of the chosen rows, in the shape and place of the search field: close, how many, the actions that matter most, and
 * the rest in the menu. What it does is done to every chosen conversation.
 */
@Composable
private fun SelectionBar(
    count: Int,
    marksRead: Boolean,
    unstars: Boolean,
    archiveOffered: Boolean,
    spamOffered: Boolean,
    notSpam: Boolean,
    inTrash: Boolean,
    allSelected: Boolean,
    onClose: () -> Unit,
    onArchive: () -> Unit,
    onDelete: () -> Unit,
    onMark: () -> Unit,
    onMove: () -> Unit,
    onStar: () -> Unit,
    onSpam: () -> Unit,
    onSelectAll: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    Surface(
        modifier = Modifier.statusBarsPadding().padding(horizontal = 14.dp, vertical = 8.dp).fillMaxWidth().height(52.dp),
        shape = CircleShape,
        color = colors.secondaryContainer,
        contentColor = colors.onSecondaryContainer,
    ) {
        Row(Modifier.padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            IconButton(onClick = onClose) {
                Icon(Icons.Filled.Close, contentDescription = stringResource(R.string.selection_close))
            }
            val description = pluralStringResource(R.plurals.selection_count, count, count)
            Text(
                count.toString(),
                modifier = Modifier.weight(1f).padding(start = 4.dp).semantics { contentDescription = description },
                style = MaterialTheme.typography.titleLarge,
                maxLines = 1,
            )
            if (archiveOffered) {
                IconButton(onClick = onArchive) {
                    Icon(painterResource(R.drawable.ic_archive), contentDescription = stringResource(R.string.action_archive))
                }
            }
            IconButton(onClick = onDelete) {
                Icon(Icons.Filled.Delete, contentDescription = stringResource(if (inTrash) R.string.action_delete_forever else R.string.action_delete))
            }
            IconButton(onClick = onMark) {
                Icon(painterResource(if (marksRead) R.drawable.ic_mail_open else R.drawable.ic_mail), contentDescription = stringResource(if (marksRead) R.string.action_mark_read else R.string.action_mark_unread))
            }
            var menuOpen by remember { mutableStateOf(false) }
            Box {
                IconButton(onClick = { menuOpen = true }) {
                    Icon(Icons.Filled.MoreVert, contentDescription = stringResource(R.string.more_options))
                }
                DropdownMenu(expanded = menuOpen, onDismissRequest = { menuOpen = false }) {
                    MenuItem(R.string.action_move, { Icon(painterResource(R.drawable.ic_folder), contentDescription = null) }) {
                        menuOpen = false
                        onMove()
                    }
                    MenuItem(if (unstars) R.string.action_unstar else R.string.action_star, { Icon(Icons.Filled.Star, contentDescription = null) }) {
                        menuOpen = false
                        onStar()
                    }
                    if (spamOffered) {
                        MenuItem(if (notSpam) R.string.spam_not else R.string.spam_report, { Icon(painterResource(R.drawable.ic_spam), contentDescription = null) }) {
                            menuOpen = false
                            onSpam()
                        }
                    }
                    if (!allSelected) {
                        MenuItem(R.string.selection_select_all, { Icon(Icons.Filled.Check, contentDescription = null) }) {
                            menuOpen = false
                            onSelectAll()
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun MenuItem(textRes: Int, icon: @Composable () -> Unit, onClick: () -> Unit) {
    DropdownMenuItem(text = { Text(stringResource(textRes)) }, leadingIcon = icon, onClick = onClick)
}

/** A conversation as a row. Sent and Drafts show who it went to instead of who sent it. */
@Composable
private fun rowContent(row: ThreadRow, role: String?, labelNames: List<String>, folder: String?): RowContent {
    val newest = row.newest
    val toYou = role == "sent" || role == "drafts"
    val unknown = stringResource(R.string.list_unknown_sender)
    val noRecipients = stringResource(R.string.list_no_recipients)
    val prefix = stringResource(R.string.list_to_prefix)
    val names = if (toYou) {
        SenderLine.recipients(newest.to)?.let { prefix + it } ?: noRecipients
    } else {
        SenderLine.senders(row.senders) ?: unknown
    }
    val initial = if (toYou) {
        newest.to.firstOrNull()?.let { Sender.initial(it.name, it.email) } ?: "?"
    } else {
        Sender.initial(row.senders.firstOrNull().orEmpty(), "")
    }
    return RowContent(
        sender = SenderLine.withCount(names, row.messageIds.size),
        initial = initial,
        subject = newest.subject.trim(),
        preview = Preview.oneLine(newest.preview),
        receivedAt = newest.receivedAt,
        unread = row.unreadCount > 0u,
        flagged = row.isFlagged,
        hasAttachment = row.hasAttachment,
        labels = labelNames,
        folder = folder,
    )
}

/** Asks for the notification permission the first time the list is shown, and never again by itself. */
@Composable
private fun AskForNotificationsOnce() {
    val context = LocalContext.current
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { }
    LaunchedEffect(Unit) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return@LaunchedEffect
        val prefs = UiPrefs(context)
        val granted = ContextCompat.checkSelfPermission(context, NotificationFix.PERMISSION) ==
            android.content.pm.PackageManager.PERMISSION_GRANTED
        if (NotificationFix.shouldAskOnArrival(Build.VERSION.SDK_INT, granted, prefs.notificationPermissionAsked)) {
            prefs.notificationPermissionAsked = true
            launcher.launch(NotificationFix.PERMISSION)
        }
    }
}

/** How many rows from the end the list starts to fetch more. */
private const val NEAR_END = 5

/** What the swipes and the delete question are set to, as read from the preferences. */
private data class SwipeChoices(val right: ActionRules.Swipe, val left: ActionRules.Swipe, val confirmDelete: Boolean)
