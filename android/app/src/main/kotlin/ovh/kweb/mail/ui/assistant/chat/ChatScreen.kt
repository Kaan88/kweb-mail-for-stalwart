package ovh.kweb.mail.ui.assistant.chat

import androidx.compose.foundation.gestures.stopScroll
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import kotlinx.coroutines.launch
import ovh.kweb.mail.R
import ovh.kweb.mail.ui.assistant.AssistantRules.ChatGate
import ovh.kweb.mail.ui.calendar.NoticeBar
import ovh.kweb.mail.ui.list.EmptyNote
import ovh.kweb.mail.ui.list.Groups

/**
 * The chat with the assistant ([ovh.kweb.mail.ui.Route.AssistantChat]). [onOpenThread] opens a message the
 * assistant points at, [onOpenDraft] a reply draft in the composer (nothing is sent), [onOpenSettings] the
 * assistant's settings.
 *
 * The assistant only reads; whatever it would change is a card that waits for Approve. The conversation is kept in
 * memory only and ends when the screen is left for good.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ChatScreen(
    onBack: () -> Unit,
    onOpenThread: (threadId: String, messageId: String) -> Unit,
    onOpenDraft: (draftId: String) -> Unit,
    onOpenSettings: () -> Unit,
    onOpenPromptTemplates: () -> Unit,
    /** The conversation this chat is opened about (from the thread screen); null for the plain chat. */
    aboutThreadId: String? = null,
) {
    // The store of this route builds it with (Application, AccountSession).
    val vm: ChatViewModel = viewModel()
    val state by vm.state.collectAsStateWithLifecycle()
    val resources = LocalResources.current
    val context = androidx.compose.ui.platform.LocalContext.current
    val words = rememberChatWords()
    val listState = rememberLazyListState()
    var menuOpen by remember { mutableStateOf(false) }
    var earlierOpen by rememberSaveable { mutableStateOf(false) }
    val history by vm.history.collectAsStateWithLifecycle()
    var promptsOpen by rememberSaveable { mutableStateOf(false) }
    val prompts by vm.prompts.collectAsStateWithLifecycle()
    val promptTemplates by vm.promptTemplates.collectAsStateWithLifecycle()
    val templateError by vm.templateError.collectAsStateWithLifecycle()
    // The text being saved as a template (from the input or an earlier prompt), or null.
    val snackbarHost = remember { androidx.compose.material3.SnackbarHostState() }
    val undoScope = rememberCoroutineScope()
    val deletedText = stringResource(R.string.chat_earlier_deleted)
    val undoText = stringResource(R.string.action_undo)
    var savingText by rememberSaveable { mutableStateOf<String?>(null) }
    // The explanation before automatic changes go on: "" from the menu, the card's id from "Accept, and accept the rest".
    var explaining by rememberSaveable { mutableStateOf<String?>(null) }

    // Coming back from the settings puts this screen into the composition again without resuming the activity.
    LaunchedEffect(vm) { vm.refresh() }
    LaunchedEffect(vm, aboutThreadId) { vm.startAbout(aboutThreadId) }
    LifecycleResumeEffect(vm) {
        vm.refresh()
        onPauseOrDispose { }
    }
    LaunchedEffect(vm) {
        vm.events.collect { event ->
            when (event) {
                is ChatEvent.OpenThread -> onOpenThread(event.threadId, event.messageId)
                is ChatEvent.OpenDraft -> onOpenDraft(event.draftId)
                is ChatEvent.DraftGone -> android.widget.Toast.makeText(context, R.string.chat_draft_gone, android.widget.Toast.LENGTH_LONG).show()
                is ChatEvent.TemplateSaved -> android.widget.Toast.makeText(context, R.string.templates_saved, android.widget.Toast.LENGTH_SHORT).show()
            }
        }
    }

    // Follow what is being written while the user is at the end of the list; a user who scrolled up to read is left
    // alone and is offered "Jump to latest" instead (ChatRules).
    val items = state.items
    val tail = (items.lastOrNull() as? ChatItem.Theirs)?.text?.length ?: 0
    var following by rememberSaveable { mutableStateOf(true) }
    // Our own scrolling to the end is not the user's: it must not count as leaving the end.
    var followScrolling by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    // The row after the last one is the spacer below the list; scrolling to it shows the end of a long answer.
    suspend fun toEnd() {
        followScrolling = true
        try {
            listState.scrollToItem(items.size)
        } finally {
            followScrolling = false
        }
    }
    LaunchedEffect(listState) {
        snapshotFlow { Triple(listState.isScrollInProgress, !listState.canScrollForward, listState.lastScrolledBackward) }
            .collect { (scrolling, atEnd, backward) ->
                if (!followScrolling) following = ChatRules.followAfterScroll(scrolling, atEnd, backward, following)
            }
    }
    // Another conversation (new chat, an earlier one) or a list that got shorter: back to the end.
    var shown by remember { mutableStateOf(items.size) }
    LaunchedEffect(vm.chatEpoch, items.size) {
        if (items.size < shown || items.isEmpty()) following = true
        shown = items.size
    }
    var seenEpoch by rememberSaveable { mutableStateOf(vm.chatEpoch) }
    LaunchedEffect(vm.chatEpoch) {
        if (seenEpoch != vm.chatEpoch) {
            seenEpoch = vm.chatEpoch
            following = true
        }
    }
    // The keyboard changing the height of the list counts too: the end stays in view while following.
    val viewportHeight = listState.layoutInfo.viewportSize.height
    LaunchedEffect(items.size, tail, following, viewportHeight, vm.chatEpoch) {
        if (items.isNotEmpty() && following) toEnd()
    }

    explaining?.let { from ->
        AlertDialog(
            onDismissRequest = { explaining = null },
            title = { Text(stringResource(R.string.chat_auto_title)) },
            text = { Text(stringResource(R.string.chat_auto_text)) },
            confirmButton = {
                TextButton(onClick = {
                    explaining = null
                    if (from.isEmpty()) vm.setAuto(true) else vm.approveAndAuto(from)
                }) { Text(stringResource(R.string.chat_auto_confirm)) }
            },
            dismissButton = { TextButton(onClick = { explaining = null }) { Text(stringResource(R.string.chat_auto_cancel)) } },
        )
    }

    if (promptsOpen) {
        PromptsSheet(
            prompts = prompts,
            templates = promptTemplates,
            input = vm.input,
            onPick = { text -> promptsOpen = false; vm.pickPrompt(text) },
            canAdd = (promptTemplates?.size ?: 0) < PromptTemplateRules.COUNT_MAX,
            onSaveAsTemplate = { text -> vm.clearTemplateError(); savingText = text },
            onManage = { promptsOpen = false; onOpenPromptTemplates() },
            onDismiss = { promptsOpen = false },
        )
    }
    savingText?.let { text ->
        ovh.kweb.mail.ui.settings.TemplateForm(
            initial = uniffi.kweb_core.ComposeTemplate("", PromptTemplateRules.suggestedName(text), PromptTemplateRules.clipped(text)),
            error = templateError,
            textMax = PromptTemplateRules.TEXT_MAX,
            wasCut = PromptTemplateRules.wouldBeCut(text),
            full = !PromptTemplateRules.canAdd(promptTemplates?.size ?: 0),
            countMax = PromptTemplateRules.COUNT_MAX,
            onSave = { t -> vm.saveAsTemplate(t) { kept -> if (kept) savingText = null } },
            onDelete = null,
            onDismiss = { vm.clearTemplateError(); savingText = null },
        )
    }

    if (earlierOpen) {
        EarlierChatsSheet(
            chats = history,
            onOpen = { id -> earlierOpen = false; vm.openEarlier(id) },
            onDelete = { id ->
                earlierOpen = false
                if (vm.deleteEarlier(id)) {
                    undoScope.launch {
                        snackbarHost.currentSnackbarData?.dismiss()
                        val result = try {
                            snackbarHost.showSnackbar(
                                message = deletedText,
                                actionLabel = undoText,
                                duration = androidx.compose.material3.SnackbarDuration.Short,
                            )
                        } catch (e: kotlinx.coroutines.CancellationException) {
                            // The snackbar can no longer answer (the screen left): the delete is made now.
                            vm.commitDelete(id)
                            throw e
                        }
                        // The snackbar's own end decides (also when TalkBack keeps it longer).
                        if (result == androidx.compose.material3.SnackbarResult.ActionPerformed) vm.undoDeleteEarlier(id) else vm.commitDelete(id)
                    }
                }
            },
            onDismiss = { earlierOpen = false },
        )
    }

    Scaffold(
        snackbarHost = { androidx.compose.material3.SnackbarHost(snackbarHost) },
        topBar = {
            TopAppBar(
                title = { Text(stringResource(R.string.chat_title)) },
                navigationIcon = {
                    IconButton(onClick = onBack) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = stringResource(R.string.back))
                    }
                },
                actions = {
                    Box {
                        IconButton(onClick = { menuOpen = true }) {
                            Icon(Icons.Filled.MoreVert, contentDescription = stringResource(R.string.more_options))
                        }
                        DropdownMenu(expanded = menuOpen, onDismissRequest = { menuOpen = false }) {
                            DropdownMenuItem(
                                text = { Text(stringResource(R.string.chat_new)) },
                                leadingIcon = { Icon(Icons.Filled.Add, contentDescription = null) },
                                onClick = {
                                    menuOpen = false
                                    vm.newChat()
                                },
                            )
                            DropdownMenuItem(
                                text = { Text(stringResource(R.string.chat_earlier)) },
                                leadingIcon = { Icon(painterResource(R.drawable.ic_history), contentDescription = null) },
                                onClick = {
                                    menuOpen = false
                                    vm.loadHistory()
                                    earlierOpen = true
                                },
                            )
                            if (state.gate == ChatGate.READY && state.actionsOn) {
                                DropdownMenuItem(
                                    text = { Text(stringResource(if (state.auto) R.string.chat_auto_off else R.string.chat_auto_on)) },
                                    leadingIcon = if (state.auto) ({ Icon(Icons.Filled.Check, contentDescription = null) }) else null,
                                    onClick = {
                                        menuOpen = false
                                        if (state.auto) vm.setAuto(false) else explaining = ""
                                    },
                                )
                            }
                            DropdownMenuItem(
                                text = { Text(stringResource(R.string.chat_settings)) },
                                leadingIcon = { Icon(Icons.Filled.Settings, contentDescription = null) },
                                onClick = {
                                    menuOpen = false
                                    onOpenSettings()
                                },
                            )
                        }
                    }
                },
                colors = TopAppBarDefaults.topAppBarColors(containerColor = MaterialTheme.colorScheme.background),
            )
        },
        containerColor = MaterialTheme.colorScheme.background,
    ) { padding ->
        Column(Modifier.padding(padding).consumeWindowInsets(padding).fillMaxSize().imePadding()) {
            val gate = state.gate
            val openSettings = stringResource(R.string.chat_open_settings) to onOpenSettings
            when {
                state.settingsFailed -> NoticeBar(stringResource(R.string.chat_settings_failed), error = true, action = stringResource(R.string.retry) to vm::refresh)
                gate == ChatGate.OFF -> NoticeBar(stringResource(R.string.chat_gate_off), error = false, action = openSettings)
                gate == ChatGate.CHAT_OFF -> NoticeBar(stringResource(R.string.chat_gate_chat_off), error = false, action = openSettings)
                gate == ChatGate.NOT_AGREED -> NoticeBar(stringResource(R.string.chat_gate_not_agreed), error = false, action = openSettings)
            }

            state.about?.let { about ->
                AboutChip(about, removable = ChatRules.aboutRemovable(state), onRemove = vm::removeAbout)
            }
            if (state.auto) {
                Text(
                    stringResource(R.string.chat_auto_banner),
                    modifier = Modifier.fillMaxWidth().padding(horizontal = 24.dp, vertical = 2.dp),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    style = MaterialTheme.typography.bodySmall,
                )
            }

            Box(Modifier.weight(1f).fillMaxWidth()) {
                when {
                    gate == null && !state.settingsFailed -> CircularProgressIndicator(Modifier.align(Alignment.Center))
                    // The intro scrolls by itself, so that large text does not cut it off above the composer.
                    items.isEmpty() -> Box(Modifier.fillMaxSize().verticalScroll(rememberScrollState()), contentAlignment = Alignment.Center) {
                        EmptyNote(
                            icon = R.drawable.ic_assistant,
                            text = stringResource(R.string.chat_empty_title),
                            hint = if (state.host.isBlank()) stringResource(R.string.chat_empty_text_no_host) else stringResource(R.string.chat_empty_text, state.host),
                        )
                    }
                    else -> LazyColumn(
                        Modifier.fillMaxSize(),
                        state = listState,
                        contentPadding = PaddingValues(horizontal = 12.dp, vertical = 8.dp),
                    ) {
                        itemsIndexed(items) { index, item ->
                            val (place, count) = ChatRules.chipRun(items, index)
                            // Things that belong together sit 3 dp apart; everything else has room around it.
                            if (index > 0) Spacer(Modifier.height(if (place > 0) 3.dp else 12.dp))
                            when (item) {
                                is ChatItem.Mine -> MineBubble(item.text)
                                is ChatItem.Theirs -> TheirsText(item)
                                is ChatItem.Steps -> StepsGroup(item.lines, active = state.running && index == items.lastIndex, words = words)
                                is ChatItem.Chip -> LinkChip(item.link, Groups.shape(place, count), busy = state.draftBusy) { vm.open(item.link) }
                                is ChatItem.Card -> ProposalCard(
                                    item,
                                    words,
                                    onApprove = { vm.approve(item.proposal.id) },
                                    onDecline = { vm.decline(item.proposal.id) },
                                    onUndo = { vm.undo(item.proposal.id) },
                                    onEditDraft = { vm.editDraft(item.proposal.id, it) },
                                    onOpenDraft = vm::openDraft,
                                    onApproveAll = if (state.actionsOn && ChatRules.canAcceptRest(item, state.auto)) {
                                        { explaining = item.proposal.id }
                                    } else {
                                        null
                                    },
                                )
                                is ChatItem.Notice -> NoteLine(item.note)
                            }
                        }
                        // What the list scrolls to, so that the end of a long answer is in view.
                        item { Spacer(Modifier.height(1.dp)) }
                    }
                }
                val canScrollForward by remember { derivedStateOf { listState.canScrollForward } }
                if (ChatRules.jumpOffered(following, canScrollForward, items.size) && !(gate == null && !state.settingsFailed)) {
                    FilledTonalIconButton(
                        onClick = {
                            scope.launch {
                                listState.stopScroll()
                                following = true
                                toEnd()
                            }
                        },
                        modifier = Modifier.align(Alignment.BottomCenter).padding(bottom = 8.dp).size(40.dp),
                    ) {
                        Icon(Icons.Filled.KeyboardArrowDown, contentDescription = stringResource(R.string.chat_jump_latest))
                    }
                }
            }

            state.notice?.let {
                NoticeBar(it.resolve(resources), error = true, action = stringResource(R.string.assistant_dismiss) to vm::dismissNotice)
            }
            if (state.running) LinearProgressIndicator(Modifier.fillMaxWidth())
            InputPill(
                text = vm.input,
                onText = vm::onInput,
                enabled = gate == ChatGate.READY,
                running = state.running,
                canSend = ChatRules.canSend(gate, state.running, vm.input),
                onSend = { following = true; vm.send() },
                onStop = vm::stop,
                onPrompts = { vm.loadPrompts(); promptsOpen = true },
            )
        }
    }
}
