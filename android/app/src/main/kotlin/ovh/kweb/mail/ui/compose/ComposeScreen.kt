package ovh.kweb.mail.ui.compose

import android.app.Application
import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.activity.compose.LocalActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material.icons.filled.ArrowDropDown
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.AlertDialogDefaults
import androidx.compose.material3.AssistChip
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.material3.SuggestionChip
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.isShiftPressed
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.OffsetMapping
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.input.TransformedText
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.ViewModelProvider.AndroidViewModelFactory.Companion.APPLICATION_KEY
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.lifecycle.viewmodel.initializer
import androidx.lifecycle.viewmodel.viewModelFactory
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import java.util.Locale
import kotlinx.coroutines.launch
import ovh.kweb.mail.R
import ovh.kweb.mail.ui.UiPrefs
import ovh.kweb.mail.ui.accounts.LocalAccountSession
import ovh.kweb.mail.ui.assistant.AssistantRules
import ovh.kweb.mail.ui.assistant.AssistantSheet
import ovh.kweb.mail.ui.assistant.AssistantViewModel
import ovh.kweb.mail.ui.assistant.DraftText
import ovh.kweb.mail.ui.assistant.RewriteTarget
import ovh.kweb.mail.ui.assistant.Span
import ovh.kweb.mail.ui.crypto.PassphraseDialog
import ovh.kweb.mail.ui.sending.SendLaterMenu
import ovh.kweb.mail.ui.thread.FileNames
import ovh.kweb.mail.ui.thread.SizeFormat
import ovh.kweb.mail.ui.thread.ThreadRules
import uniffi.kweb_core.Address
import uniffi.kweb_core.AiTask
import uniffi.kweb_core.FormatKind
import uniffi.kweb_core.RewriteStyle

/** The styles kept for the next word, saved over a rotation by name (a link is never one of them). */
private val PendingStylesSaver = androidx.compose.runtime.saveable.Saver<Set<FormatKind>, ArrayList<String>>(
    save = { ArrayList(FormatRules.styleNames(it)) },
    restore = { FormatRules.stylesNamed(it) },
)

/** The words a link is being added to, and the address to start the dialog with. */
private data class LinkTarget(val start: Int, val end: Int, val initial: String)

/**
 * Writing a message: the draft with [draftId] from the core. [onLeave] goes back, [onSent] goes
 * back to where it was written from; the app's sending bar shows the core's hold-back with Undo there.
 */
@Composable
fun ComposeScreen(draftId: String, prefillTo: Address?, onLeave: () -> Unit, onSent: () -> Unit) {
    val accountSession = LocalAccountSession.current
    val vm: ComposeViewModel = viewModel(
        key = "compose:$draftId",
        factory = viewModelFactory { initializer { ComposeViewModel(this[APPLICATION_KEY] as Application, accountSession, draftId, prefillTo) } },
    )
    val s = vm.state
    val context = LocalContext.current
    val activity = LocalActivity.current
    val toFocus = remember { FocusRequester() }
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.GetMultipleContents()) { uris: List<Uri> ->
        if (uris.isNotEmpty()) vm.attach(uris)
    }

    LaunchedEffect(vm) { vm.start() }

    // The text field keeps its own value so that the selection is known; the text is rebuilt from the view model, never
    // saved. The selection is saved, so a rotation keeps the cursor where it was (clamped to the text it comes back to).
    var savedSelection by rememberSaveable { mutableStateOf(intArrayOf(0, 0)) }
    var bodyField by remember { mutableStateOf(TextFieldValue(s.body, FormatRules.clampedRange(savedSelection, s.body.length))) }
    LaunchedEffect(bodyField.selection) { savedSelection = intArrayOf(bodyField.selection.start, bodyField.selection.end) }
    // A change made elsewhere (a new sender's signature) reaches the field in the same composition,
    // not an effect later, so no keystroke is applied to the text it replaced; the cursor moves with
    // the text around it.
    var seenBody by remember { mutableStateOf(s.body) }
    if (s.body != seenBody) {
        seenBody = s.body
        if (bodyField.text != s.body) {
            val selection = bodyField.selection
            val old = bodyField.text
            bodyField = TextFieldValue(
                s.body,
                TextRange(FormatRules.moveWith(old, s.body, selection.start), FormatRules.moveWith(old, s.body, selection.end)),
            )
        }
    }

    // Rich text: a style turned on with nothing selected applies to the text typed next, and one
    // turned off at the end of a run stops the run there; a link is asked for in a dialog over
    // exactly the selected words.
    // Both survive a rotation: a style turned on for the next word is still on when the screen comes back.
    var pending by rememberSaveable(stateSaver = PendingStylesSaver) { mutableStateOf(emptySet<FormatKind>()) }
    var pendingOff by rememberSaveable(stateSaver = PendingStylesSaver) { mutableStateOf(emptySet<FormatKind>()) }
    var linkTarget by remember { mutableStateOf<LinkTarget?>(null) }

    // The AI assistant: rewrites the user's own text only; the result is shown in a sheet and replaces on request.
    val assistant: AssistantViewModel = viewModel()
    val assistantState by assistant.state.collectAsStateWithLifecycle()
    val owner = "compose:$draftId"
    val offered = remember(assistantState.settings) { AssistantRules.visible(assistantState.settings) }
    val snackbar = remember { SnackbarHostState() }
    val scope = rememberCoroutineScope()
    val resources = LocalResources.current
    val prefs = remember { UiPrefs(context) }
    var askingLanguage by rememberSaveable { mutableStateOf(false) }
    // Saved templates: the sheet (its list is read when it opens) and the name asked for a selection to keep.
    var templatesOpen by rememberSaveable { mutableStateOf(false) }
    var templateList by remember { mutableStateOf<List<uniffi.kweb_core.ComposeTemplate>?>(null) }
    var templateToSave by rememberSaveable { mutableStateOf<String?>(null) }
    var templateError by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(templatesOpen) { if (templatesOpen) templateList = vm.templates() }

    // Smart completion: a name after a greeting, the rest of a sign-off. Worked out here from the field's text and
    // selection, on the device only, and shown as one chip above the keyboard while the body has the focus.
    val completionOn = remember { prefs.smartCompletion }
    // Saved, so that after a rotation the text field has the keyboard again (and the cursor where it was), not the To field.
    var bodyFocused by rememberSaveable { mutableStateOf(false) }
    val bodyHadFocus = remember { bodyFocused }
    // A style kept for the next word is dropped when the cursor is moved without typing. An IME
    // change that leaves the cursor where it is clears the flag through the text it changed.
    // A cursor moved (not typed) to the end of a run does not continue it: the run's styles are
    // kept off for what is typed or pasted there, until the user turns one on (Gmail continues a
    // run only while the user is typing on from it).
    var typing by remember { mutableStateOf(false) }
    // The first run is the field being set up (a new screen, or the same one after a rotation): it moves nothing, so the
    // styles kept for the next word (saved over the rotation) stay.
    var fieldSetUp by remember { mutableStateOf(false) }
    LaunchedEffect(bodyField.selection, bodyField.text) {
        if (!fieldSetUp) {
            fieldSetUp = true
        } else if (typing) {
            typing = false
        } else {
            pending = emptySet()
            val selection = bodyField.selection
            pendingOff = if (selection.collapsed) FormatRules.endingAt(vm.state.formats, selection.start) else emptySet()
        }
    }

    fun bodySelection(): FormatRules.Sel {
        val range = bodyField.selection
        return FormatRules.Sel(range.start, range.end)
    }

    /** The stretch of the user's own text the selection begins in; the quote is never formatted. */
    fun selectionWithinOwnText(): Pair<Int, Int>? {
        val selection = bodySelection()
        val start = selection.min
        val range = FormatRules.ownRanges(vm.state.body).firstOrNull { start in it.first..(it.last + 1) }
        if (range == null) {
            scope.launch { snackbar.showSnackbar(resources.getString(R.string.compose_format_own_text_only)) }
            return null
        }
        return start to minOf(selection.max, range.last + 1)
    }

    fun toggleKind(kind: FormatKind) {
        val selection = bodySelection()
        if (selection.min == selection.max) {
            // A style turned on (or off) is only kept where the core draws the user's own text, or
            // at the empty place it would begin (an empty message, the empty line under a quote).
            if (!FormatRules.canFormatAt(vm.state.body, selection.min)) {
                scope.launch { snackbar.showSnackbar(resources.getString(R.string.compose_format_own_text_only)) }
                return
            }
            val on = when {
                kind in pendingOff -> false
                kind in pending -> true
                else -> FormatRules.coversBefore(vm.state.formats, kind, selection.min)
            }
            if (on) {
                pending = pending - kind
                // At the end of a run the next word would continue it: this stops that.
                if (FormatRules.coversBefore(vm.state.formats, kind, selection.min)) pendingOff = pendingOff + kind
            } else {
                pendingOff = pendingOff - kind
                pending = pending + kind
            }
            return
        }
        val (from, to) = selectionWithinOwnText() ?: return
        vm.setFormats(FormatRules.toggle(vm.state.formats, kind, from, to))
        pendingOff = emptySet()
    }

    fun openLink() {
        val selection = bodySelection()
        if (selection.min == selection.max) {
            scope.launch { snackbar.showSnackbar(resources.getString(R.string.compose_format_link_select)) }
            return
        }
        val (from, to) = selectionWithinOwnText() ?: return
        val shown = vm.state.body.substring(from, to)
        linkTarget = LinkTarget(from, to, if (FormatRules.isLink(shown)) shown else "")
    }

    fun toggleList(numbered: Boolean) {
        val result = FormatRules.toggleList(vm.state.body, vm.state.formats, bodyField.selection.start, bodyField.selection.end, numbered)
        if (result.text == vm.state.body && result.formats == vm.state.formats) return
        vm.setBodyAndFormats(result.text, result.formats)
        val range = TextRange(result.start, maxOf(result.start, result.end))
        bodyField = TextFieldValue(result.text, range)
        pending = emptySet()
        pendingOff = emptySet()
    }

    fun insertTemplate(template: uniffi.kweb_core.ComposeTemplate) {
        val selection = bodySelection()
        val done = if (vm.state.sending) null else TemplateRules.insert(vm.state.body, vm.state.formats, selection.start, selection.end, template.text)
        templatesOpen = false
        if (done == null) {
            scope.launch { snackbar.showSnackbar(resources.getString(R.string.templates_own_text_only)) }
            return
        }
        vm.setBodyAndFormats(done.body, done.formats)
        bodyField = TextFieldValue(done.body, TextRange(done.cursor))
        pending = emptySet()
        pendingOff = emptySet()
    }

    fun clearFormats() {
        val selection = bodySelection()
        vm.setFormats(FormatRules.clear(vm.state.formats, selection.min, selection.max))
        pending = emptySet()
        pendingOff = emptySet()
    }
    val senderName = s.identities.firstOrNull { it.id == s.identityId }?.name.orEmpty()
    val completion = if (completionOn && bodyFocused && s.ready && !s.sending) {
        CompletionRules.suggest(bodyField.text, bodyField.selection.start, bodyField.selection.end, s.to, senderName)
    } else {
        null
    }
    fun applyCompletion() {
        val suggestion = completion ?: return
        if (vm.state.sending || bodyField.text != vm.state.body) return
        val (text, cursor) = CompletionRules.apply(bodyField.text, suggestion)
        vm.setBody(text)
        bodyField = TextFieldValue(text, TextRange(cursor))
    }
    LifecycleResumeEffect(assistant) {
        assistant.refreshSettings()
        onPauseOrDispose { }
    }
    DisposableEffect(assistant, owner) { onDispose { if (activity?.isChangingConfigurations != true) assistant.release(owner) } }

    fun rewrite(style: RewriteStyle) {
        val selection = bodyField.selection
        val body = vm.state.body
        val span = DraftText.target(body, selection.start, selection.end)
        if (span == null) {
            scope.launch { snackbar.showSnackbar(resources.getString(R.string.assistant_nothing_to_change)) }
            return
        }
        val text = body.substring(span.start, span.end)
        assistant.open(owner, AssistantRules.Kind.REWRITE, AiTask.Rewrite(text, style), RewriteTarget(span, text))
    }

    /**
     * "Draft a reply": the assistant writes a reply to the mail this one answers; the sheet asks for an optional
     * hint first. The draft takes the place of the user's own text (or goes above the quote when there is none).
     */
    fun draftReply(messageId: String) {
        val body = vm.state.body
        val span = DraftText.target(body, 0, 0)
        val target = if (span == null) RewriteTarget(Span(0, 0), "") else RewriteTarget(span, body.substring(span.start, span.end))
        assistant.open(owner, AssistantRules.Kind.DRAFT, AiTask.DraftReply(messageId, "", emptyList()), target)
    }

    /** "Replace" in the sheet: swaps exactly the part that was sent, and offers one Undo. */
    fun replaceWith(answer: String) {
        val target = assistantState.session?.takeIf { it.owner == owner }?.rewrite
        assistant.close()
        val before = vm.state.body
        if (vm.state.sending) {
            scope.launch { snackbar.showSnackbar(resources.getString(R.string.assistant_replace_failed)) }
            return
        }
        val inserted = target?.original?.isEmpty() == true && answer.isNotBlank()
        val done = target?.let {
            if (inserted) {
                DraftText.withAnswer(before, answer).let { body -> DraftText.Replaced(body, answer.trim().length) }
            } else {
                DraftText.apply(before, it.span, it.original, answer)
            }
        }
        if (done == null) {
            scope.launch { snackbar.showSnackbar(resources.getString(R.string.assistant_replace_failed)) }
            return
        }
        vm.setBody(done.body)
        bodyField = TextFieldValue(done.body, TextRange(done.cursor))
        scope.launch {
            val result = snackbar.showSnackbar(
                resources.getString(if (inserted) R.string.assistant_reply_added else R.string.assistant_replaced),
                actionLabel = resources.getString(R.string.assistant_undo),
                duration = SnackbarDuration.Long,
            )
            if (result == SnackbarResult.ActionPerformed) {
                val back = DraftText.undo(vm.state.body, before, done.body)
                if (back == null || vm.state.sending) {
                    snackbar.showSnackbar(resources.getString(R.string.assistant_undo_failed))
                } else {
                    vm.setBody(back)
                    bodyField = TextFieldValue(back, TextRange(minOf(done.cursor, back.length)))
                }
            }
        }
    }

    val focusManager = LocalFocusManager.current
    val keyboard = LocalSoftwareKeyboardController.current
    val leaveNow = {
        focusManager.clearFocus()
        keyboard?.hide()
        onLeave()
    }
    // Leaving the screen for good saves what is left and lets go; a rotation keeps everything.
    DisposableEffect(vm) {
        onDispose {
            if (activity?.isChangingConfigurations != true) {
                keyboard?.hide()
                vm.close()
            }
        }
    }
    // Android may kill the process once the app is in the background: write the draft now.
    LifecycleEventEffect(Lifecycle.Event.ON_STOP) { vm.flush() }
    LaunchedEffect(vm) {
        vm.events.collect { event ->
            focusManager.clearFocus()
            keyboard?.hide()
            when (event) {
                ComposeEvent.Leave -> onLeave()
                ComposeEvent.Sent -> onSent()
            }
        }
    }
    // A new message starts in the To field. An answer is already addressed.
    val ready = s.ready
    LaunchedEffect(ready) {
        if (ready && s.to.isEmpty() && !bodyHadFocus) runCatching { toFocus.requestFocus() }
    }
    BackHandler { if (s.ready) vm.leave() else leaveNow() }
    var confirmDiscard by rememberSaveable { mutableStateOf(false) }
    if (confirmDiscard) {
        AlertDialog(
            onDismissRequest = { confirmDiscard = false },
            title = { Text(stringResource(R.string.compose_discard_title)) },
            text = { Text(stringResource(R.string.compose_discard_text)) },
            confirmButton = { TextButton(onClick = { confirmDiscard = false; vm.discardAndLeave() }) { Text(stringResource(R.string.compose_discard)) } },
            dismissButton = { TextButton(onClick = { confirmDiscard = false }) { Text(stringResource(R.string.compose_discard_keep)) } },
        )
    }

    Scaffold(
        topBar = {
            TopBar(
                title = stringResource(
                    when (s.kind) {
                        ComposeRules.Kind.New -> R.string.compose_title_new
                        ComposeRules.Kind.Reply -> R.string.compose_title_reply
                        ComposeRules.Kind.Forward -> R.string.compose_title_forward
                    },
                ),
                canSend = s.canSend,
                canAttach = s.ready && !s.sending,
                onClose = { if (s.ready) vm.leave() else leaveNow() },
                onAttach = { picker.launch("*/*") },
                onSend = vm::send,
                onSendLater = vm::scheduleSend,
                canAssist = s.ready && !s.sending && AssistantRules.Kind.REWRITE in offered,
                onAssist = ::rewrite,
                onDraftReply = s.sourceMessageId
                    ?.takeIf { s.ready && !s.sending && s.kind == ComposeRules.Kind.Reply && AssistantRules.Kind.DRAFT in offered }
                    ?.let { id -> { draftReply(id) } },
                onAskLanguage = { askingLanguage = true },
                canDiscard = s.ready && !s.sending,
                onDiscard = { if (vm.hasContent) confirmDiscard = true else vm.discardAndLeave() },
            )
        },
        snackbarHost = { SnackbarHost(snackbar) },
        bottomBar = {
            // Docked on the keyboard: the insets are applied once, to the whole bar, with the format toolbar
            // last so that it touches the keyboard, and the quiet status line above it.
            Column(
                Modifier.background(MaterialTheme.colorScheme.background)
                    .windowInsetsPadding(WindowInsets.ime.union(WindowInsets.navigationBars)),
            ) {
                // A slot of fixed height while the body has focus, so the chip coming and going does not move the text.
                if (completionOn && bodyFocused && s.ready) {
                    Box(Modifier.height(48.dp).padding(horizontal = 16.dp), contentAlignment = Alignment.CenterStart) {
                        if (completion != null) {
                            SuggestionChip(
                                onClick = ::applyCompletion,
                                label = { Text(completion.label) },
                                modifier = Modifier.semantics {
                                    contentDescription = resources.getString(R.string.completion_chip_description, completion.label)
                                },
                            )
                        }
                    }
                }
                StatusLine(s)
                // The format toolbar sits above the keyboard while the body is being written. Signed or
                // encrypted mail stays plain text, so the tool is replaced by a line that says so.
                if (bodyFocused && s.ready && !s.sending) {
                    if (s.protection.sign || s.protection.encrypt) {
                        FormatBarHint(onTemplates = { templatesOpen = true })
                    } else {
                        FormatBar(
                            formats = s.formats,
                            selection = bodyField.selection,
                            pending = pending,
                            pendingOff = pendingOff,
                            onToggle = ::toggleKind,
                            onLink = ::openLink,
                            onList = ::toggleList,
                            onClear = ::clearFormats,
                            onTemplates = { templatesOpen = true },
                        )
                    }
                }
            }
        },
        containerColor = MaterialTheme.colorScheme.background,
    ) { padding ->
        when (s.phase) {
            Phase.Loading -> Box(Modifier.padding(padding).fillMaxSize(), contentAlignment = Alignment.Center) { CircularProgressIndicator() }
            Phase.Failed -> Column(
                Modifier.padding(padding).fillMaxSize().padding(32.dp),
                verticalArrangement = Arrangement.Center,
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Text(stringResource(R.string.compose_load_failed), color = MaterialTheme.colorScheme.onSurfaceVariant)
                TextButton(onClick = vm::retry) { Text(stringResource(R.string.retry)) }
            }
            Phase.Missing, Phase.OnItsWay -> Box(Modifier.padding(padding).fillMaxSize()) {
                Text(
                    stringResource(if (s.phase == Phase.OnItsWay) R.string.compose_on_its_way else R.string.compose_missing),
                    Modifier.align(Alignment.Center).padding(32.dp),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                // The app shows no sending bars over Compose; here Undo is what the text speaks of.
                if (s.phase == Phase.OnItsWay) {
                    ovh.kweb.mail.ui.sending.SendingBars(Modifier.align(Alignment.BottomCenter).padding(bottom = 8.dp), only = draftId)
                }
            }
            Phase.Ready -> Column(Modifier.padding(padding).fillMaxSize()) {
                Notices(s, vm)
                Form(s, vm, toFocus, bodyField, restoreBodyFocus = bodyHadFocus, onBodyFocus = { bodyFocused = it }, onEnter = {
                    val selection = bodyField.selection
                    if (vm.state.sending || !selection.collapsed || bodyField.text != vm.state.body) {
                        false
                    } else {
                        FormatRules.enterInList(vm.state.body, vm.state.formats, selection.start)?.let { listed ->
                            vm.setBodyAndFormats(listed.text, listed.formats)
                            bodyField = TextFieldValue(listed.text, TextRange(listed.start))
                            pending = emptySet()
                            pendingOff = emptySet()
                            typing = true
                            true
                        } ?: false
                    }
                }) { incoming ->
                    // A body that is being sent is not edited; the field then keeps what the state has (the selection may move).
                    if (vm.state.sending && incoming.text != vm.state.body) return@Form
                    var value = incoming
                    val before = vm.state.body
                    val beforeSelection = bodySelection()
                    var afterSelection = FormatRules.Sel(value.selection.start, value.selection.end)
                    var known: FormatRules.Edit? = null
                    // A keystroke made on text a change elsewhere has since replaced (the field not yet in
                    // step) is made again on the current text instead of putting the old text back.
                    val old = bodyField.text
                    if (old != before) {
                        val moved = if (value.text == old) null else FormatRules.rebase(old, value.text, before, beforeSelection, afterSelection)
                        afterSelection = moved?.selection ?: FormatRules.Sel(
                            FormatRules.moveWith(old, before, afterSelection.start),
                            FormatRules.moveWith(old, before, afterSelection.end),
                        )
                        known = moved?.edit
                        value = TextFieldValue(moved?.text ?: before, TextRange(afterSelection.start, afterSelection.end))
                    }
                    bodyField = value
                    if (value.text != before) {
                        // The selections place the change, so typing (or replacing) among repeated
                        // letters keeps the formats where they belong.
                        val edit = known ?: FormatRules.change(before, value.text, beforeSelection, afterSelection)
                        vm.setBody(value.text, edit)
                        typing = true
                        // A style kept for the next word is put on it as it is typed, and one turned
                        // off at the end of a run keeps the run where it was.
                        val own = FormatRules.ownRanges(value.text).any { edit.at in it.first..(it.last + 1) }
                        if (own && edit.removed == 0 && edit.inserted > 0) {
                            var formats = vm.state.formats
                            for (kind in pending) formats = FormatRules.insertFormat(formats, edit.at, edit.inserted, kind)
                            for (kind in pendingOff) {
                                formats = FormatRules.removeKind(formats, kind, edit.at, edit.at + edit.inserted)
                            }
                            if (formats != vm.state.formats) vm.setFormats(formats)
                        }
                        // Enter in a list starts the next item; Enter on an empty item ends the list.
                        if (edit.removed == 0 && edit.inserted == 1 && afterSelection.start == afterSelection.end &&
                            afterSelection.start == edit.at + 1
                        ) {
                            FormatRules.continueList(vm.state.body, vm.state.formats, edit.at)?.let { listed ->
                                vm.setBodyAndFormats(listed.text, listed.formats)
                                bodyField = TextFieldValue(listed.text, TextRange(listed.start))
                                pending = emptySet()
                                pendingOff = emptySet()
                            }
                        }
                    }
                }
            }
        }
    }

    assistantState.session?.takeIf { it.owner == owner }?.let { AssistantSheet(it, assistant, onReplace = ::replaceWith) }
    if (templatesOpen) {
        val selection = bodyField.selection
        TemplateSheet(
            templates = templateList,
            canInsert = TemplateRules.canInsert(vm.state.body, selection.start, selection.end),
            canSave = TemplateRules.selectionToSave(vm.state.body, selection.start, selection.end) != null,
            onInsert = ::insertTemplate,
            onSave = {
                templateError = null
                templateToSave = TemplateRules.selectionToSave(vm.state.body, selection.start, selection.end)
                templatesOpen = false
            },
            onDismiss = { templatesOpen = false },
        )
    }
    templateToSave?.let { text ->
        SaveTemplateDialog(
            text = text,
            error = templateError,
            onSave = { name ->
                scope.launch {
                    val problem = vm.addTemplate(name, text)
                    if (problem == null) {
                        templateToSave = null
                        snackbar.showSnackbar(resources.getString(R.string.templates_saved))
                    } else {
                        templateError = problem
                    }
                }
            },
            onDismiss = { templateToSave = null },
        )
    }
    linkTarget?.let { target ->
        LinkDialog(
            initial = target.initial,
            canRemove = FormatRules.linked(vm.state.formats, target.start, target.end),
            onAdd = { url ->
                vm.setFormats(FormatRules.link(vm.state.formats, target.start, target.end, url))
                linkTarget = null
            },
            onRemove = {
                vm.setFormats(FormatRules.unlink(vm.state.formats, target.start, target.end))
                linkTarget = null
            },
            onDismiss = { linkTarget = null },
        )
    }
    s.passphrasePrompt?.let { prompt ->
        PassphraseDialog(
            keyName = prompt.keyName,
            wrong = prompt.wrong,
            onSubmit = vm::submitPassphrase,
            onDismiss = vm::cancelQuestion,
            body = stringResource(R.string.crypto_send_passphrase_body, prompt.keyName),
            confirmLabel = R.string.crypto_send_passphrase_go,
        )
    }
    s.cardPrompt?.let { prompt ->
        ovh.kweb.mail.ui.crypto.CardPrompt(
            title = stringResource(R.string.card_sign_title),
            askPin = true,
            busy = prompt.busy,
            problem = prompt.problem,
            onCard = vm::submitCard,
            onDismiss = { if (!prompt.busy) vm.cancelQuestion() },
        )
    }
    s.lookupFor?.let { address ->
        AlertDialog(
            onDismissRequest = vm::cancelLookup,
            title = { Text(stringResource(R.string.crypto_wkd_title, address)) },
            text = { Text(stringResource(R.string.crypto_wkd_body)) },
            confirmButton = { TextButton(onClick = vm::lookUp) { Text(stringResource(R.string.crypto_wkd_go)) } },
            dismissButton = { TextButton(onClick = vm::cancelLookup) { Text(stringResource(R.string.cancel)) } },
        )
    }
    if (s.confirmPlain != null) {
        AlertDialog(
            onDismissRequest = vm::cancelQuestion,
            title = { Text(stringResource(R.string.crypto_plain_reply_title)) },
            text = { Text(stringResource(R.string.crypto_plain_reply_body)) },
            confirmButton = { TextButton(onClick = vm::confirmPlainSend) { Text(stringResource(R.string.crypto_plain_reply_send)) } },
            dismissButton = { TextButton(onClick = vm::cancelQuestion) { Text(stringResource(R.string.crypto_plain_reply_back)) } },
        )
    }
    if (askingLanguage) {
        TranslateDialog(
            recent = prefs.translateRecent,
            onConfirm = { language ->
                askingLanguage = false
                prefs.translateRecent = TranslateRules.remember(prefs.translateRecent, language)
                rewrite(RewriteStyle.Translate(language))
            },
            onDismiss = { askingLanguage = false },
        )
    }
}

/** Asks which language to translate into: the recent ones first, then the list, narrowed by what is typed. */
@Composable
private fun TranslateDialog(recent: List<String>, onConfirm: (String) -> Unit, onDismiss: () -> Unit) {
    var query by rememberSaveable { mutableStateOf("") }
    val shown = TranslateRules.filter(query)
    val recentShown = if (query.isBlank()) recent else emptyList()
    val typed = TranslateRules.typed(query)
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.assistant_translate_title)) },
        text = {
            Column {
                OutlinedTextField(
                    value = query,
                    onValueChange = { query = it },
                    label = { Text(stringResource(R.string.assistant_translate_search)) },
                    singleLine = true,
                    keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Words, imeAction = ImeAction.Done),
                    // Done with nothing typed only closes the keyboard: it must not pick the list's first language and send the text.
                    keyboardActions = KeyboardActions(onDone = {
                        if (query.isNotBlank()) (shown.firstOrNull()?.name ?: typed)?.let(onConfirm) else defaultKeyboardAction(ImeAction.Done)
                    }),
                    modifier = Modifier.fillMaxWidth(),
                )
                LazyColumn(Modifier.fillMaxWidth().heightIn(max = 360.dp).padding(top = 8.dp)) {
                    if (recentShown.isNotEmpty()) {
                        item { LanguageHeader(stringResource(R.string.assistant_translate_recent)) }
                        items(recentShown) { name -> LanguageRow(name, null) { onConfirm(name) } }
                        item { LanguageHeader(stringResource(R.string.assistant_translate_all)) }
                    }
                    items(shown) { language -> LanguageRow(language.name, language.native) { onConfirm(language.name) } }
                    // What was typed comes last: a matching language is more likely meant than the free text.
                    if (typed != null) {
                        item { LanguageRow(stringResource(R.string.assistant_translate_into, typed), null) { onConfirm(typed) } }
                    }
                }
            }
        },
        confirmButton = {},
        dismissButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.cancel)) } },
    )
}

@Composable
private fun LanguageHeader(text: String) {
    Text(
        text,
        style = MaterialTheme.typography.labelMedium,
        color = MaterialTheme.colorScheme.primary,
        modifier = Modifier.padding(start = 12.dp, top = 12.dp, bottom = 4.dp),
    )
}

@Composable
private fun LanguageRow(name: String, native: String?, onClick: () -> Unit) {
    ListItem(
        headlineContent = { Text(name) },
        supportingContent = native?.let { { Text(it) } },
        colors = ListItemDefaults.colors(containerColor = AlertDialogDefaults.containerColor),
        modifier = Modifier.clickable(onClick = onClick),
    )
}

@Composable
private fun TopBar(
    title: String,
    canSend: Boolean,
    canAttach: Boolean,
    onClose: () -> Unit,
    onAttach: () -> Unit,
    onSend: () -> Unit,
    onSendLater: (Long) -> Unit,
    canAssist: Boolean,
    onAssist: (RewriteStyle) -> Unit,
    onAskLanguage: () -> Unit,
    onDraftReply: (() -> Unit)?,
    canDiscard: Boolean,
    onDiscard: () -> Unit,
) {
    // When the title does not fit beside the buttons (large text, a narrow screen) it takes a line of its own.
    val widthDp = LocalConfiguration.current.screenWidthDp
    val textScale = LocalDensity.current.fontScale
    var stacked by remember(title, widthDp, textScale, canAssist, onDraftReply != null) { mutableStateOf(false) }
    Column(Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.background).statusBarsPadding()) {
    Row(
        Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        IconButton(onClick = onClose) {
            Icon(Icons.Filled.Close, contentDescription = stringResource(R.string.compose_close))
        }
        if (stacked) {
            Spacer(Modifier.weight(1f))
        } else {
            Text(
                title,
                modifier = Modifier.weight(1f).padding(start = 4.dp),
                style = MaterialTheme.typography.titleMedium,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                onTextLayout = { if (it.hasVisualOverflow) stacked = true },
            )
        }
        if (canAssist || onDraftReply != null) AssistMenu(canAssist, onAssist, onAskLanguage, onDraftReply)
        IconButton(onClick = onAttach, enabled = canAttach) {
            Icon(painterResource(R.drawable.ic_attachment), contentDescription = stringResource(R.string.compose_attach))
        }
        // A filled pill with its icon, as the Compose figure has it.
        Button(
            onClick = onSend,
            enabled = canSend,
            shape = CircleShape,
            modifier = Modifier.height(40.dp),
            contentPadding = androidx.compose.foundation.layout.PaddingValues(horizontal = 18.dp),
        ) {
            Text(stringResource(R.string.compose_send), style = MaterialTheme.typography.labelLarge)
        }
        SendLaterMenu(enabled = canSend, onChoose = onSendLater)
        var more by remember { mutableStateOf(false) }
        Box {
            IconButton(onClick = { more = true }, enabled = canDiscard) {
                Icon(Icons.Filled.MoreVert, contentDescription = stringResource(R.string.compose_more))
            }
            DropdownMenu(expanded = more, onDismissRequest = { more = false }) {
                DropdownMenuItem(
                    text = { Text(stringResource(R.string.compose_discard)) },
                    leadingIcon = { Icon(Icons.Filled.Delete, contentDescription = null) },
                    onClick = { more = false; onDiscard() },
                )
            }
        }
    }
    if (stacked) {
        Text(
            title,
            modifier = Modifier.padding(start = 20.dp, end = 20.dp, bottom = 8.dp),
            style = MaterialTheme.typography.titleMedium,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
    }
    }
}

/** The Assist button and its menu: how the text of the message is to be changed. */
@Composable
private fun AssistMenu(canRewrite: Boolean, onStyle: (RewriteStyle) -> Unit, onTranslate: () -> Unit, onDraftReply: (() -> Unit)?) {
    var open by remember { mutableStateOf(false) }
    Box {
        IconButton(onClick = { open = true }) {
            Icon(painterResource(R.drawable.ic_assistant), contentDescription = stringResource(R.string.assistant_assist))
        }
        DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
            val choose = { action: () -> Unit ->
                open = false
                action()
            }
            if (onDraftReply != null) {
                DropdownMenuItem(text = { Text(stringResource(R.string.assistant_draft_reply)) }, leadingIcon = { Icon(painterResource(R.drawable.ic_reply), contentDescription = null) }, onClick = { choose(onDraftReply) })
            }
            if (canRewrite) {
                DropdownMenuItem(text = { Text(stringResource(R.string.assistant_improve)) }, leadingIcon = { Icon(painterResource(R.drawable.ic_assistant), contentDescription = null) }, onClick = { choose { onStyle(RewriteStyle.Improve) } })
                DropdownMenuItem(text = { Text(stringResource(R.string.assistant_shorter)) }, leadingIcon = { Icon(painterResource(R.drawable.ic_assistant), contentDescription = null) }, onClick = { choose { onStyle(RewriteStyle.Shorter) } })
                DropdownMenuItem(text = { Text(stringResource(R.string.assistant_formal)) }, leadingIcon = { Icon(painterResource(R.drawable.ic_assistant), contentDescription = null) }, onClick = { choose { onStyle(RewriteStyle.Formal) } })
                DropdownMenuItem(text = { Text(stringResource(R.string.assistant_friendly)) }, leadingIcon = { Icon(painterResource(R.drawable.ic_assistant), contentDescription = null) }, onClick = { choose { onStyle(RewriteStyle.Friendly) } })
                DropdownMenuItem(text = { Text(stringResource(R.string.assistant_fix_spelling)) }, leadingIcon = { Icon(painterResource(R.drawable.ic_assistant), contentDescription = null) }, onClick = { choose { onStyle(RewriteStyle.FixSpelling) } })
                DropdownMenuItem(text = { Text(stringResource(R.string.assistant_translate)) }, leadingIcon = { Icon(painterResource(R.drawable.ic_assistant), contentDescription = null) }, onClick = { choose(onTranslate) })
            }
        }
    }
}

/** What went wrong, under the top bar where it is seen: error container for a failure, with its way out. */
@Composable
private fun Notices(s: ComposeState, vm: ComposeViewModel) {
    val error = s.error
    if (error != null) {
        Bar(error, if (s.canLeaveAnyway) stringResource(R.string.compose_leave_anyway) to vm::leaveAnyway else null)
    }
    val attachError = s.attachError
    if (attachError != null) Bar(attachError, stringResource(R.string.compose_dismiss) to vm::dismissAttachError)
}

@Composable
private fun Bar(text: String, action: Pair<String, () -> Unit>?) {
    val colors = MaterialTheme.colorScheme
    Row(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 14.dp, vertical = 4.dp)
            .clip(RoundedCornerShape(14.dp))
            .background(colors.errorContainer)
            .padding(start = 14.dp, end = if (action != null) 6.dp else 14.dp, top = 8.dp, bottom = 8.dp)
            .semantics { liveRegion = LiveRegionMode.Polite },
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(text, modifier = Modifier.weight(1f), color = colors.onErrorContainer, style = MaterialTheme.typography.labelLarge)
        if (action != null) {
            TextButton(onClick = action.second) { Text(action.first, color = colors.onErrorContainer) }
        }
    }
}

@Composable
private fun Form(
    s: ComposeState,
    vm: ComposeViewModel,
    toFocus: FocusRequester,
    body: TextFieldValue,
    /** The text had the keyboard before the screen was made again (a rotation): it gets it back. */
    restoreBodyFocus: Boolean,
    onBodyFocus: (Boolean) -> Unit,
    onEnter: () -> Boolean,
    onBody: (TextFieldValue) -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    val subjectFocus = remember { FocusRequester() }
    val bodyFocus = remember { FocusRequester() }
    LaunchedEffect(Unit) { if (restoreBodyFocus) runCatching { bodyFocus.requestFocus() } }
    // The line being written is kept in view: the form scrolls so the cursor stands above the
    // keyboard (and the bars over it) as the text grows, also below the quote.
    val cursorInView = remember { BringIntoViewRequester() }
    var bodyLayout by remember { mutableStateOf<TextLayoutResult?>(null) }
    var bodyHasFocus by remember { mutableStateOf(false) }
    val cursorMargin = with(LocalDensity.current) { 24.dp.toPx() }
    LaunchedEffect(body.selection, body.text, bodyLayout, bodyHasFocus) {
        val layout = bodyLayout ?: return@LaunchedEffect
        if (!bodyHasFocus || layout.layoutInput.text.text != body.text) return@LaunchedEffect
        val cursor = layout.getCursorRect(body.selection.end.coerceIn(0, body.text.length))
        cursorInView.bringIntoView(Rect(cursor.left, cursor.top - cursorMargin, cursor.right, cursor.bottom + cursorMargin))
    }
    // The recipient a tap on its chip opened the address sheet for, and its field.
    var recipientSheet by remember { mutableStateOf<Pair<Field, Address>?>(null) }
    recipientSheet?.let { (field, address) ->
        ovh.kweb.mail.ui.address.AddressSheet(
            address,
            onDismiss = { recipientSheet = null },
            inCompose = true,
            onRemove = { vm.remove(field, address) },
            onSwitch = { vm.replace(field, address, it) },
        )
    }
    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState())) {
        if (s.identities.size > 1) {
            FromField(s.identities, s.identityId, vm::setIdentity, enabled = !s.sending)
            Line()
        }
        for (field in Field.entries) {
            if (field != Field.To && !s.ccBccOpen) continue
            RecipientField(
                label = stringResource(
                    when (field) {
                        Field.To -> R.string.compose_to
                        Field.Cc -> R.string.compose_cc
                        Field.Bcc -> R.string.compose_bcc
                    },
                ),
                addresses = s.addresses(field),
                text = s.text(field),
                marked = field in s.marked,
                suggestions = if (s.suggestionsFor == field) s.suggestions else emptyList(),
                onText = { vm.onText(field, it) },
                onCommit = { vm.commit(field) },
                onRemove = { vm.remove(field, it) },
                onPick = { vm.pick(field, it) },
                onOpen = { if (!s.sending) recipientSheet = field to it },
                onDismissSuggestions = vm::clearSuggestions,
                typoHint = s.typoHints[field]?.suggestedEmail,
                onAcceptTypo = { vm.acceptTypo(field) },
                onDismissTypo = { vm.dismissTypo(field) },
                focusRequester = if (field == Field.To) toFocus else null,
                trailing = if (field == Field.To && !s.ccBccOpen) {
                    { CcBccToggle(vm::openCcBcc) }
                } else {
                    null
                },
            )
            Line()
        }
        Row(
            // A tap on the word goes to the field too; the field takes its own taps first.
            Modifier.fillMaxWidth().pointerInput(Unit) { detectTapGestures { runCatching { subjectFocus.requestFocus() } } }
                .padding(horizontal = 20.dp, vertical = 11.dp).heightIn(min = 26.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                stringResource(R.string.compose_subject),
                modifier = Modifier.width(FieldLabelWidth),
                maxLines = 1,
                softWrap = false,
                color = colors.onSurfaceVariant,
                style = MaterialTheme.typography.bodyLarge,
            )
            BasicTextField(
                value = s.subject,
                onValueChange = vm::setSubject,
                modifier = Modifier.weight(1f).focusRequester(subjectFocus),
                textStyle = MaterialTheme.typography.bodyLarge.copy(color = colors.onSurface),
                singleLine = true,
                cursorBrush = SolidColor(colors.primary),
                keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences, imeAction = ImeAction.Next),
                keyboardActions = KeyboardActions(onNext = { runCatching { bodyFocus.requestFocus() } }),
            )
        }
        Line()
        if (s.canProtect) {
            ProtectionBar(s, vm)
            Line()
        }
        s.attachments.forEach { attachment ->
            val size = remember(attachment.size) { SizeFormat.format(attachment.size.toLong(), Locale.getDefault()) }
            FileCard(attachment.name, size, busy = false, onRemove = { vm.removeAttachment(attachment) })
        }
        s.attaching.forEach { FileCard(it, stringResource(R.string.compose_uploading), busy = true, onRemove = null) }
        val attachableOriginal = ComposeRules.attachableOriginalFiles(
            s.kind,
            s.protection.quotesDecrypted,
            s.originalAttachments,
            s.attachments,
        )
        if (attachableOriginal.isNotEmpty()) {
            Row(Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 6.dp)) {
                AssistChip(
                    onClick = vm::attachOriginalFiles,
                    enabled = !s.sending && !s.attachingOriginal,
                    leadingIcon = {
                        if (s.attachingOriginal) {
                            CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp)
                        } else {
                            Icon(painterResource(R.drawable.ic_attachment), contentDescription = null, modifier = Modifier.size(18.dp))
                        }
                    },
                    label = { Text(pluralStringResource(R.plurals.compose_attach_original, attachableOriginal.size, attachableOriginal.size)) },
                )
            }
        }
        BasicTextField(
            value = body,
            onValueChange = onBody,
            modifier = Modifier.fillMaxWidth().defaultMinSize(minHeight = 320.dp).focusRequester(bodyFocus)
                // Enter from a hardware keyboard arrives as a key, not as typed text: in a list it does what the
                // keyboard's Enter does; elsewhere the field types its own break.
                .onPreviewKeyEvent { event ->
                    (event.key == Key.Enter || event.key == Key.NumPadEnter) && !event.isShiftPressed &&
                        event.type == KeyEventType.KeyDown && onEnter()
                }
                .onFocusChanged {
                    bodyHasFocus = it.isFocused
                    onBodyFocus(it.isFocused)
                }
                .padding(horizontal = 20.dp, vertical = 14.dp).bringIntoViewRequester(cursorInView),
            onTextLayout = { bodyLayout = it },
            textStyle = MaterialTheme.typography.bodyLarge.copy(color = colors.onSurface),
            cursorBrush = SolidColor(colors.primary),
            keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences),
            // The formats are drawn where they are; offsets map one to one, so the selection never moves.
            visualTransformation = VisualTransformation { text ->
                TransformedText(formatAnnotated(text.text, s.formats, colors.primary), OffsetMapping.Identity)
            },
            decorationBox = { inner ->
                Box {
                    if (s.body.isEmpty()) {
                        Text(stringResource(R.string.compose_body_hint), color = colors.onSurfaceVariant, style = MaterialTheme.typography.bodyLarge)
                    }
                    inner()
                }
            },
        )
    }
}

/**
 * Sign and Encrypt for this message, and what the keys allow. The words say what is protected (the text and the
 * files) and what is not (the subject and the addresses), and who is told which recipients lack a key.
 */
@Composable
private fun ProtectionBar(s: ComposeState, vm: ComposeViewModel) {
    val colors = MaterialTheme.colorScheme
    val check = s.check
    Column(Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 10.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            androidx.compose.material3.FilterChip(
                selected = s.protection.sign,
                onClick = { vm.setSign(!s.protection.sign) },
                enabled = !s.sending,
                label = { Text(stringResource(R.string.crypto_sign)) },
            )
            androidx.compose.material3.FilterChip(
                selected = s.protection.encrypt,
                onClick = { vm.setEncrypt(!s.protection.encrypt) },
                enabled = !s.sending,
                label = { Text(stringResource(R.string.crypto_encrypt)) },
            )
            val protocol = check?.protocol
            if (protocol != null) {
                Text(
                    stringResource(if (protocol == uniffi.kweb_core.KeyKind.PGP) R.string.crypto_protocol_pgp else R.string.crypto_protocol_smime),
                    color = colors.onSurfaceVariant,
                    style = MaterialTheme.typography.labelMedium,
                )
            }
        }
        if (s.protection.encrypt) {
            Text(stringResource(R.string.crypto_subject_clear), color = colors.onSurfaceVariant, style = MaterialTheme.typography.bodySmall)
            if (s.protection.encrypt && s.bcc.isNotEmpty() && check?.bccHidden == true) {
                Text(stringResource(R.string.crypto_bcc_hidden), color = colors.onSurfaceVariant, style = MaterialTheme.typography.bodySmall)
            }
            Text(stringResource(R.string.crypto_draft_local), color = colors.onSurfaceVariant, style = MaterialTheme.typography.bodySmall)
        }
        if (check != null && !check.ready) {
            Text(check.problem.orEmpty(), color = colors.error, style = MaterialTheme.typography.bodySmall)
        }
        // A key is only looked for when the user asks, one address at a time.
        if (s.protection.encrypt && check != null && !check.ready) {
            check.missing.forEach { address ->
                androidx.compose.material3.TextButton(onClick = { vm.askLookup(address) }, enabled = !s.lookingUp) {
                    Text(stringResource(R.string.crypto_wkd_look) + ": " + address)
                }
            }
        }
        s.lookupNote?.let { Text(it, color = colors.onSurfaceVariant, style = MaterialTheme.typography.bodySmall) }
        check?.warnings?.forEach { Text(it, color = colors.onSurfaceVariant, style = MaterialTheme.typography.bodySmall) }
        if (s.protection.quotesDecrypted && !s.protection.encrypt) {
            Text(stringResource(R.string.crypto_quote_warning), color = colors.error, style = MaterialTheme.typography.bodySmall)
        }
    }
}

@Composable
private fun Line() = HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)

/** The From line, only when the account has more than one address to send as. */
@Composable
private fun FromField(identities: List<uniffi.kweb_core.Identity>, selectedId: String, onPick: (String) -> Unit, enabled: Boolean) {
    var open by remember { mutableStateOf(false) }
    val colors = MaterialTheme.colorScheme
    val selected = identities.firstOrNull { it.id == selectedId } ?: identities.first()
    Box {
        Row(
            Modifier.fillMaxWidth().clickable(enabled = enabled) { open = true }.padding(horizontal = 20.dp, vertical = 11.dp).heightIn(min = 26.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(stringResource(R.string.compose_from), Modifier.width(FieldLabelWidth), maxLines = 1, softWrap = false, color = colors.onSurfaceVariant, style = MaterialTheme.typography.bodyLarge)
            Text(
                ThreadRules.fullAddress(Address(selected.name, selected.email)),
                modifier = Modifier.weight(1f),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                style = MaterialTheme.typography.bodyLarge,
            )
            Icon(Icons.Filled.ArrowDropDown, contentDescription = stringResource(R.string.compose_choose_sender), tint = colors.onSurfaceVariant)
        }
        DropdownMenu(expanded = open, onDismissRequest = { open = false }, shape = RoundedCornerShape(20.dp)) {
            identities.forEach { identity ->
                DropdownMenuItem(
                    text = {
                        Column {
                            if (identity.name.isNotBlank()) Text(identity.name, fontWeight = FontWeight.Bold)
                            Text(identity.email, style = MaterialTheme.typography.bodyMedium)
                        }
                    },
                    onClick = {
                        open = false
                        onPick(identity.id)
                    },
                )
            }
        }
    }
}

/** A file on the message: a tile with its kind, the name and the size, and a button to take it off. */
@Composable
private fun FileCard(name: String, detail: String, busy: Boolean, onRemove: (() -> Unit)?) {
    val colors = MaterialTheme.colorScheme
    val kind = remember(name) { FileNames.kind(name) }
    Row(
        Modifier.fillMaxWidth().padding(horizontal = 20.dp).padding(top = 12.dp).clip(RoundedCornerShape(20.dp)).background(colors.surfaceContainerHigh).padding(10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Box(Modifier.size(42.dp).clip(RoundedCornerShape(12.dp)).background(colors.tertiaryContainer), contentAlignment = Alignment.Center) {
            when {
                busy -> CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp, color = colors.onTertiaryContainer)
                kind != null -> Text(kind, color = colors.onTertiaryContainer, fontWeight = FontWeight.Bold, style = MaterialTheme.typography.labelSmall)
                else -> Icon(painterResource(R.drawable.ic_attachment), contentDescription = null, modifier = Modifier.size(20.dp), tint = colors.onTertiaryContainer)
            }
        }
        Column(Modifier.weight(1f)) {
            Text(name.ifBlank { stringResource(R.string.thread_attachment) }, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(detail, color = colors.onSurfaceVariant, style = MaterialTheme.typography.bodySmall)
        }
        if (onRemove != null) {
            val label = stringResource(R.string.compose_remove_attachment, name)
            IconButton(onClick = onRemove) { Icon(Icons.Filled.Close, contentDescription = label) }
        }
    }
}

/** The quiet line under the form: when the draft was last saved. It also sits above the keyboard. */
@Composable
private fun StatusLine(s: ComposeState) {
    val colors = MaterialTheme.colorScheme
    val saved = s.savedAtMillis
    val text = when {
        s.saveFailed -> stringResource(R.string.compose_save_failed)
        saved != null -> {
            val time = remember(saved) {
                DateTimeFormatter.ofLocalizedTime(FormatStyle.SHORT).withLocale(Locale.getDefault())
                    .format(Instant.ofEpochMilli(saved).atZone(ZoneId.systemDefault()))
            }
            stringResource(R.string.compose_draft_saved, time)
        }
        else -> ""
    }
    Row(
        Modifier
            .fillMaxWidth()
            .background(colors.background)
            .padding(horizontal = 20.dp, vertical = 8.dp)
            .heightIn(min = 20.dp)
            .semantics { liveRegion = LiveRegionMode.Polite },
    ) {
        Text(
            text,
            color = if (s.saveFailed) colors.error else colors.onSurfaceVariant,
            style = MaterialTheme.typography.labelMedium,
        )
    }
}
