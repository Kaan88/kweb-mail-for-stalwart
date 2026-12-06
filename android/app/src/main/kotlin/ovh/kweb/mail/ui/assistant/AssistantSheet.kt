package ovh.kweb.mail.ui.assistant

import android.content.ClipData
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.selection.SelectionContainer
import ovh.kweb.mail.ui.assistant.markdown.Markdown
import ovh.kweb.mail.ui.assistant.markdown.MarkdownText
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.platform.ClipEntry
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import kotlinx.coroutines.launch
import ovh.kweb.mail.R
import ovh.kweb.mail.ui.assistant.AssistantRules.Kind
import ovh.kweb.mail.ui.calendar.NoticeBar
import ovh.kweb.mail.ui.calendar.rememberLocale
import ovh.kweb.mail.ui.list.Groups
import uniffi.kweb_core.AiFinding
import uniffi.kweb_core.AiTask

/**
 * The sheet of one task: its title, the answer as it streams (selectable), a quiet line naming the model, and what
 * can be done with it. [onReplace] is given only where an answer can replace text (the message being written).
 * Reply ideas and the to-dos and dates found in mail are rows to tap: an idea becomes a reply draft the user sends
 * himself, a finding opens the calendar form the user saves himself. Nothing here sends mail or saves an entry.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun AssistantSheet(session: AssistSession, vm: AssistantViewModel, onReplace: ((String) -> Unit)? = null) {
    ovh.kweb.mail.ui.exp.ExpSheet(
        onDismissRequest = vm::close,
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
        containerColor = MaterialTheme.colorScheme.surfaceContainerLow,
    ) {
        Column(
            Modifier.fillMaxWidth().imePadding().padding(horizontal = 20.dp).padding(bottom = 16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(
                stringResource(
                    when (session.kind) {
                        Kind.SUMMARY -> R.string.assistant_sheet_summary
                        Kind.DRAFT -> R.string.assistant_sheet_draft
                        Kind.REWRITE -> R.string.assistant_sheet_rewrite
                        Kind.IDEAS -> R.string.assistant_reply_ideas
                        Kind.EXTRACT -> R.string.assistant_allow_extract
                        Kind.EXPLAIN -> R.string.assistant_sheet_explain
                    },
                ),
                style = MaterialTheme.typography.titleLarge,
            )
            Body(session, vm, onReplace)
        }
    }
    (session.phase as? AssistPhase.Consent)?.let { ConsentDialog(it, vm) }
}

@Composable
private fun Body(session: AssistSession, vm: AssistantViewModel, onReplace: ((String) -> Unit)?) {
    val colors = MaterialTheme.colorScheme
    val phase = session.phase
    if (phase == AssistPhase.Input) {
        // The wish is the user's own text and not a secret; it survives a rotation.
        var instruction by rememberSaveable(session.id) { mutableStateOf((session.task as? AiTask.DraftReply)?.instruction.orEmpty()) }
        // The presets tapped, kept as names so they survive a rotation.
        var chosenNames by rememberSaveable(session.id) {
            mutableStateOf(ReplyPresetRules.choices((session.task as? AiTask.DraftReply)?.presets.orEmpty()).map { it.name })
        }
        val chosen = chosenNames.mapNotNull { name -> ReplyPresetRules.Choice.entries.firstOrNull { it.name == name } }.toSet()
        val locale = rememberLocale()
        PresetChips(chosen, locale) { choice -> chosenNames = ReplyPresetRules.toggle(chosen, choice).map { it.name } }
        OutlinedTextField(
            value = instruction,
            onValueChange = { instruction = it },
            label = { Text(stringResource(R.string.assistant_instruction)) },
            modifier = Modifier.fillMaxWidth(),
            keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences),
            minLines = 1,
            maxLines = 4,
        )
        Buttons(
            secondary = stringResource(R.string.cancel) to vm::close,
            main = stringResource(R.string.assistant_write_draft) to { vm.start(instruction, ReplyPresetRules.presets(chosen, locale)) },
        )
        return
    }

    val done = phase == AssistPhase.Done
    val ideas = remember(session.ideas) { InsightRules.ideaRows(session.ideas) }
    if (session.text.isNotEmpty() && InsightRules.showsAnswer(session.kind, done, ideas.size)) {
        // A draft or a rewrite goes into a mail as it is, so it is shown as it is; the other answers show their Markdown.
        AnswerText(session.text, streaming = phase == AssistPhase.Running, markdown = session.kind != Kind.DRAFT && session.kind != Kind.REWRITE)
    }
    if (done && session.kind == Kind.IDEAS && ideas.isNotEmpty()) {
        val state by vm.state.collectAsStateWithLifecycle()
        IdeaRows(ideas, draftsAllowed = AssistantRules.isAllowed(state.settings, Kind.DRAFT), enabled = !session.busy, onTap = vm::useIdea)
    }
    if (done && session.kind == Kind.EXTRACT) FindingRows(session.findings, vm::addToCalendar)
    if (phase is AssistPhase.Failed) {
        NoticeBar(phase.message.resolve(LocalResources.current), error = true)
    }
    session.notice?.let { NoticeBar(it.resolve(LocalResources.current), error = true) }
    if (phase == AssistPhase.Stopped) {
        Text(stringResource(R.string.assistant_stopped), color = colors.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
    }
    if (session.model.isNotBlank() && phase != AssistPhase.Checking) {
        Text(
            stringResource(R.string.assistant_model_line, session.model),
            color = colors.onSurfaceVariant,
            style = MaterialTheme.typography.bodySmall,
        )
    }

    when (phase) {
        AssistPhase.Input -> Unit
        AssistPhase.Checking, is AssistPhase.Consent, AssistPhase.Running -> {
            LinearProgressIndicator(Modifier.fillMaxWidth())
            // While the settings are read the task is not running at the service yet: Stop is still the way out.
            Buttons(main = stringResource(R.string.assistant_stop) to (if (phase == AssistPhase.Running) vm::stop else vm::close), mainTonal = true)
        }
        AssistPhase.Done -> when (session.kind) {
            Kind.SUMMARY, Kind.EXPLAIN -> CopyOrClose(session.text, vm)
            // No idea could be read out of the answer: it is shown as it came, to read or copy.
            Kind.IDEAS -> if (ideas.isEmpty()) CopyOrClose(session.text, vm) else Buttons(main = stringResource(R.string.assistant_close) to vm::close, mainTonal = true)
            Kind.EXTRACT -> Buttons(main = stringResource(R.string.assistant_close) to vm::close, mainTonal = true)
            // Opened from the reply being written: the draft goes into that reply. Opened from a mail: a new reply.
            Kind.DRAFT -> if (onReplace != null && session.rewrite != null) {
                Buttons(
                    secondary = stringResource(R.string.cancel) to vm::close,
                    main = stringResource(R.string.assistant_put_in_reply) to { onReplace(session.text) },
                )
            } else {
                Buttons(
                    secondary = stringResource(R.string.assistant_close) to vm::close,
                    main = stringResource(R.string.assistant_use_as_reply) to vm::useAsReply,
                    mainEnabled = !session.busy,
                )
            }
            Kind.REWRITE -> Buttons(
                secondary = stringResource(R.string.cancel) to vm::close,
                main = stringResource(R.string.assistant_replace) to { onReplace?.invoke(session.text) },
                mainEnabled = onReplace != null,
            )
        }
        AssistPhase.Stopped, is AssistPhase.Failed -> Buttons(
            secondary = stringResource(if (session.kind == Kind.REWRITE) R.string.cancel else R.string.assistant_close) to vm::close,
            main = stringResource(if (phase is AssistPhase.Failed) R.string.retry else R.string.assistant_try_again) to vm::retry,
        )
    }
}

/**
 * The ready-made wishes for the draft as chips: what the reply does, then how it sounds and its language. A tap
 * switches one; another of the same group replaces it. They only steer the draft; nothing is sent from here.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun PresetChips(chosen: Set<ReplyPresetRules.Choice>, locale: java.util.Locale, onToggle: (ReplyPresetRules.Choice) -> Unit) {
    val ownLanguage = remember(locale) { ReplyPresetRules.ownLanguageName(locale) }
    val hasLanguage = remember(locale) { ReplyPresetRules.languageName(locale) != null }
    FlowRow(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        for (choice in ReplyPresetRules.Choice.entries) {
            if (choice == ReplyPresetRules.Choice.MY_LANGUAGE && !hasLanguage) continue
            val label = when (choice) {
                ReplyPresetRules.Choice.ACCEPT -> stringResource(R.string.assistant_preset_accept)
                ReplyPresetRules.Choice.DECLINE -> stringResource(R.string.assistant_preset_decline)
                ReplyPresetRules.Choice.ASK_DETAILS -> stringResource(R.string.assistant_preset_ask)
                ReplyPresetRules.Choice.MEETING -> stringResource(R.string.assistant_preset_meeting)
                ReplyPresetRules.Choice.THANKS -> stringResource(R.string.assistant_preset_thanks)
                ReplyPresetRules.Choice.SHORT -> stringResource(R.string.assistant_preset_short)
                ReplyPresetRules.Choice.FORMAL -> stringResource(R.string.assistant_preset_formal)
                ReplyPresetRules.Choice.FRIENDLY -> stringResource(R.string.assistant_preset_friendly)
                ReplyPresetRules.Choice.MY_LANGUAGE -> stringResource(R.string.assistant_preset_language, ownLanguage)
            }
            FilterChip(selected = choice in chosen, onClick = { onToggle(choice) }, label = { Text(label) })
        }
    }
}

/** Under an answer that is only read: Close, and Copy as the main action. */
@Composable
private fun CopyOrClose(text: String, vm: AssistantViewModel) {
    // Copy gives the words without the marks.
    val copy = rememberCopy(remember(text) { Markdown.plain(text) })
    Buttons(
        secondary = stringResource(R.string.assistant_close) to vm::close,
        main = stringResource(if (copy.done) R.string.assistant_copied else R.string.assistant_copy) to copy.action,
    )
}

/** The reply ideas as one group of rows. A tap starts a reply; nothing is sent. */
@Composable
private fun IdeaRows(ideas: List<String>, draftsAllowed: Boolean, enabled: Boolean, onTap: (String) -> Unit) {
    Column(Modifier.fillMaxWidth().heightIn(max = 360.dp).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(3.dp)) {
        ideas.forEachIndexed { index, idea ->
            InsightRow(Groups.shape(index, ideas.size), idea, null, enabled) { onTap(idea) }
        }
    }
    Text(
        stringResource(
            when (InsightRules.ideaTap(draftsAllowed)) {
                InsightRules.IdeaTap.WRITE_DRAFT -> R.string.assistant_ideas_hint_draft
                InsightRules.IdeaTap.USE_AS_TEXT -> R.string.assistant_ideas_hint_text
            },
        ),
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        style = MaterialTheme.typography.bodyMedium,
    )
}

/** What was found, as two groups: to-dos and dates. A tap opens the calendar form with it; the user saves it himself. */
@Composable
private fun FindingRows(findings: List<AiFinding>, onTap: (AiFinding) -> Unit) {
    val colors = MaterialTheme.colorScheme
    val locale = rememberLocale()
    val rows = remember(findings, locale) { InsightRules.rows(findings, locale) }
    if (rows.isEmpty) {
        Text(stringResource(R.string.assistant_nothing_found), color = colors.onSurfaceVariant, style = MaterialTheme.typography.bodyLarge)
        return
    }
    Column(Modifier.fillMaxWidth().heightIn(max = 360.dp).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(3.dp)) {
        FindingGroup(R.string.assistant_todos, rows.todos, first = true, onTap = onTap)
        FindingGroup(R.string.assistant_dates, rows.dates, first = rows.todos.isEmpty(), onTap = onTap)
    }
    Text(stringResource(R.string.assistant_findings_hint), color = colors.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
}

@Composable
private fun FindingGroup(titleRes: Int, rows: List<InsightRules.Row>, first: Boolean, onTap: (AiFinding) -> Unit) {
    if (rows.isEmpty()) return
    Text(
        stringResource(titleRes),
        modifier = Modifier.padding(start = 20.dp, top = if (first) 0.dp else 12.dp, bottom = 5.dp).semantics { heading() },
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        style = MaterialTheme.typography.labelLarge,
    )
    rows.forEachIndexed { index, row ->
        InsightRow(Groups.shape(index, rows.size), row.title, row.detail, enabled = true) { onTap(row.finding) }
    }
}

/** One row of a group in the sheet: a line of text, a quiet second line, and a tap. */
@Composable
private fun InsightRow(shape: Shape, title: String, detail: String?, enabled: Boolean, onClick: () -> Unit) {
    val colors = MaterialTheme.colorScheme
    Column(
        Modifier
            .fillMaxWidth()
            .clip(shape)
            .background(colors.surfaceContainerHighest)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .heightIn(min = 56.dp)
            .padding(horizontal = 20.dp, vertical = 10.dp),
        verticalArrangement = Arrangement.Center,
    ) {
        Text(title, color = colors.onSurface, style = MaterialTheme.typography.bodyLarge)
        if (detail != null) Text(detail, color = colors.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
    }
}

/** The answer, selectable, in a box that scrolls and follows the text while it streams. */
@Composable
private fun AnswerText(text: String, streaming: Boolean, markdown: Boolean) {
    val scroll = rememberScrollState()
    // The box grows after the text is laid out: follow the end whenever it grows while the answer arrives.
    LaunchedEffect(scroll.maxValue, streaming) {
        if (streaming) scroll.scrollTo(scroll.maxValue)
    }
    Column(Modifier.fillMaxWidth().heightIn(max = 360.dp).verticalScroll(scroll)) {
        if (markdown) {
            MarkdownText(text)
        } else {
            SelectionContainer {
                Text(text, style = MaterialTheme.typography.bodyLarge)
            }
        }
    }
}

/** Two pills 52 dp high: [secondary] tonal at the start, [main] filled; or [main] alone, full width. */
@Composable
private fun Buttons(
    main: Pair<String, () -> Unit>,
    secondary: Pair<String, () -> Unit>? = null,
    mainEnabled: Boolean = true,
    mainTonal: Boolean = false,
) {
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        if (secondary != null) {
            FilledTonalButton(onClick = secondary.second, shape = CircleShape, modifier = Modifier.weight(1f).height(52.dp)) {
                Text(secondary.first, style = MaterialTheme.typography.labelLarge)
            }
        }
        val modifier = Modifier.weight(1f).height(52.dp)
        if (mainTonal) {
            FilledTonalButton(onClick = main.second, enabled = mainEnabled, shape = CircleShape, modifier = modifier) {
                Text(main.first, style = MaterialTheme.typography.labelLarge)
            }
        } else {
            Button(onClick = main.second, enabled = mainEnabled, shape = CircleShape, modifier = modifier) {
                Text(main.first, style = MaterialTheme.typography.labelLarge)
            }
        }
    }
}

internal class CopyState(val done: Boolean, val action: () -> Unit)

/** Puts [text] on the clipboard; [CopyState.done] turns true afterwards so the button can say so. */
@Composable
internal fun rememberCopy(text: String): CopyState {
    val clipboard = LocalClipboard.current
    val scope = rememberCoroutineScope()
    var done by remember(text) { mutableStateOf(false) }
    return CopyState(done) {
        scope.launch {
            clipboard.setClipEntry(ClipEntry(ClipData.newPlainText("", text)))
            done = true
        }
    }
}

/** The first task for a service and model: what is sent and where, before anything is. */
@Composable
private fun ConsentDialog(phase: AssistPhase.Consent, vm: AssistantViewModel) {
    val resources = LocalResources.current
    val locale = rememberLocale()
    val words = remember(resources) { ResourceAssistantWords(resources) }
    val scope = remember(phase.preview, locale, words) { ConsentRules.scope(phase.preview, words, locale) }
    val host = phase.preview.host
    AlertDialog(
        onDismissRequest = vm::declineConsent,
        title = { Text(stringResource(R.string.assistant_consent_title, host)) },
        text = { Text(stringResource(R.string.assistant_consent_text, scope, host, phase.preview.model)) },
        confirmButton = { TextButton(onClick = vm::confirmConsent) { Text(stringResource(R.string.assistant_consent_send)) } },
        dismissButton = { TextButton(onClick = vm::declineConsent) { Text(stringResource(R.string.cancel)) } },
    )
}
