package ovh.kweb.mail.ui.assistant.chat

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import ovh.kweb.mail.ui.assistant.markdown.MarkdownText
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Edit
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.semantics.heading
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.produceState
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import ovh.kweb.mail.ui.assistant.rememberCopy
import ovh.kweb.mail.ui.assistant.markdown.Markdown
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import java.time.ZoneId
import ovh.kweb.mail.R
import ovh.kweb.mail.ui.calendar.NoticeBar
import ovh.kweb.mail.ui.calendar.rememberLocale
import ovh.kweb.mail.ui.list.Groups
import uniffi.kweb_core.AiAbout
import uniffi.kweb_core.AiChange
import uniffi.kweb_core.AiLink
import uniffi.kweb_core.AiMessageRef
import uniffi.kweb_core.AiStep

@Composable
internal fun rememberChatWords(): ChatWords {
    val resources = LocalResources.current
    return remember(resources) { ResourceChatWords(resources) }
}

/** The user's own message: a bubble in the primary container at the end of the line. */
@Composable
internal fun MineBubble(text: String) {
    val colors = MaterialTheme.colorScheme
    Row(Modifier.fillMaxWidth().padding(start = 48.dp), horizontalArrangement = Arrangement.End) {
        Text(
            text,
            modifier = Modifier
                .clip(RoundedCornerShape(20.dp))
                .background(colors.primaryContainer)
                .padding(horizontal = 16.dp, vertical = 10.dp),
            color = colors.onPrimaryContainer,
            style = MaterialTheme.typography.bodyLarge,
        )
    }
}

/** The assistant's text: plain, selectable. A stopped answer says so under what came. */
@Composable
internal fun TheirsText(item: ChatItem.Theirs) {
    val colors = MaterialTheme.colorScheme
    Column(Modifier.fillMaxWidth().padding(horizontal = 4.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        if (item.text.isNotEmpty()) {
            MarkdownText(item.text, color = colors.onSurface)
            // Copy gives the words without the marks, once the answer is complete; they are made off the main thread.
            if (!item.streaming) {
                val plain by produceState("", item.text) { value = withContext(Dispatchers.Default) { Markdown.plain(item.text) } }
                val copy = rememberCopy(plain)
                TextButton(onClick = copy.action, enabled = plain.isNotEmpty()) {
                    Text(stringResource(if (copy.done) R.string.assistant_copied else R.string.assistant_copy))
                }
            }
        }
        if (item.stopped) {
            Text(stringResource(R.string.chat_stopped), color = colors.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
        }
    }
}

/** The tools used in a row, as one group. [active]: the last one is being used now. */
@Composable
internal fun StepsGroup(lines: List<AiStep>, active: Boolean, words: ChatWords) {
    val colors = MaterialTheme.colorScheme
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(3.dp)) {
        lines.forEachIndexed { index, step ->
            Row(
                Modifier
                    .fillMaxWidth()
                    .clip(Groups.shape(index, lines.size))
                    .background(colors.surfaceContainerLow)
                    .padding(horizontal = 20.dp, vertical = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Text(
                    ChatRules.stepLine(step, words),
                    modifier = Modifier.weight(1f),
                    color = colors.onSurfaceVariant,
                    style = MaterialTheme.typography.bodyMedium,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
                if (active && index == lines.lastIndex) CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp)
            }
        }
    }
}

/** A line that is not the assistant's text: why a run ended, or that this is a new conversation. */
@Composable
internal fun NoteLine(note: ChatNote) {
    val text = when (note) {
        is ChatNote.StepLimit -> pluralStringResource(R.plurals.chat_end_steps, note.steps, note.steps)
        ChatNote.SizeLimit -> stringResource(R.string.chat_end_size)
        ChatNote.ToolsOff -> stringResource(R.string.chat_tools_off)
        ChatNote.Restarted -> stringResource(R.string.chat_restarted)
        ChatNote.NoAnswer -> stringResource(R.string.chat_no_answer)
        is ChatNote.HeldWith -> stringResource(R.string.chat_held_with, note.service, note.model)
    }
    NoticeBar(text, error = false)
}

@Composable
private fun subjectOf(message: AiMessageRef): String = message.subject.ifBlank { stringResource(R.string.chat_no_subject) }

/** Sender and current folder of a message, as one quiet line. */
@Composable
private fun fromLine(message: AiMessageRef): String = when {
    message.from.isBlank() -> message.mailboxName
    message.mailboxName.isBlank() -> message.from
    else -> stringResource(R.string.chat_from_folder, message.from, message.mailboxName)
}

/**
 * Something the user may open: a row that says what it opens, with a tonal button. A reply draft shows its text (no
 * recipients: those come from the app's reply rules when the draft is made). [busy]: a draft is being made.
 */
@Composable
internal fun LinkChip(link: AiLink, shape: Shape, busy: Boolean, onOpen: () -> Unit) {
    val colors = MaterialTheme.colorScheme
    Row(
        Modifier
            .fillMaxWidth()
            .clip(shape)
            .background(colors.surfaceContainerLow)
            .heightIn(min = 56.dp)
            .padding(start = 20.dp, end = 12.dp, top = 10.dp, bottom = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Column(Modifier.weight(1f)) {
            when (link) {
                is AiLink.Message -> {
                    Text(subjectOf(link.message), style = MaterialTheme.typography.bodyLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(fromLine(link.message), color = colors.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
                is AiLink.ReplyDraft -> {
                    Text(
                        stringResource(R.string.chat_reply_to, subjectOf(link.message)),
                        style = MaterialTheme.typography.bodyLarge,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(link.text.trim(), color = colors.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium, maxLines = 4, overflow = TextOverflow.Ellipsis)
                }
            }
        }
        FilledTonalButton(onClick = onOpen, enabled = !busy, shape = CircleShape) {
            Text(stringResource(if (link is AiLink.ReplyDraft) R.string.chat_open_draft else R.string.chat_open_message))
        }
    }
}

/**
 * A suggested change. While it waits it is the full card: what it would do, every message or every field of the
 * entry it would touch, then Approve and Don't. Nothing is done before Approve. Afterwards it is one row that says what
 * happened, with Undo for as long as the chat lives.
 */
@Composable
internal fun ProposalCard(
    card: ChatItem.Card,
    words: ChatWords,
    onApprove: () -> Unit,
    onDecline: () -> Unit,
    onUndo: () -> Unit,
    /** "Accept, and accept the rest in this chat"; null where the card does not offer it. */
    onApproveAll: (() -> Unit)? = null,
    /** A draft card was edited (null: back to the suggestion); nothing is saved before Approve. */
    onEditDraft: (AiChange.SaveDraft?) -> Unit = {},
    /** "Open in Compose" on a saved draft's row. */
    onOpenDraft: (String) -> Unit = {},
) {
    val shown = ChatRules.shown(card)
    when {
        !ChatRules.isOpen(card.state) -> ClosedCard(card, words, onApprove, onDecline, onUndo, onOpenDraft)
        shown is AiChange.SaveDraft && card.proposal.change is AiChange.SaveDraft ->
            DraftCard(card, card.proposal.change as AiChange.SaveDraft, shown, words, onApprove, onDecline, onEditDraft)
        else -> OpenCard(card, words, onApprove, onDecline, onApproveAll)
    }
}

/**
 * A draft the chat suggests, drawn so it cannot be taken for a mail that was sent: a dashed outline, a "Draft — not
 * sent" badge and every part labelled. Edit lets the user take recipients off and change the subject and text on the
 * card; the card then shows the edit, and Approve saves exactly that in Drafts. Nothing is ever sent from here.
 */
@Composable
private fun DraftCard(
    card: ChatItem.Card,
    original: AiChange.SaveDraft,
    shown: AiChange.SaveDraft,
    words: ChatWords,
    onApprove: () -> Unit,
    onDecline: () -> Unit,
    onEdit: (AiChange.SaveDraft?) -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    val applying = card.state == CardState.Applying
    val id = card.proposal.id
    // The edit in progress outlives a rotation; the chat's view model holds what was kept.
    var editing by rememberSaveable(id) { mutableStateOf(false) }
    var removed by rememberSaveable(id) { mutableStateOf("") }
    var subject by rememberSaveable(id) { mutableStateOf("") }
    var text by rememberSaveable(id) { mutableStateOf("") }
    val edit = ChatRules.DraftEdit(removed.split('\n').filter { it.isNotEmpty() }.toSet(), subject, text)
    val outline = colors.tertiary
    Column(
        Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(Groups.OUTER_DP.dp))
            .background(colors.surfaceContainerHigh)
            .drawBehind {
                val stroke = 1.5.dp.toPx()
                drawRoundRect(
                    color = outline,
                    topLeft = Offset(stroke / 2, stroke / 2),
                    size = Size(size.width - stroke, size.height - stroke),
                    cornerRadius = CornerRadius(Groups.OUTER_DP.dp.toPx()),
                    style = Stroke(width = stroke, pathEffect = PathEffect.dashPathEffect(floatArrayOf(8.dp.toPx(), 5.dp.toPx()))),
                )
            }
            .padding(20.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Row(
            Modifier
                .clip(CircleShape)
                .background(colors.tertiaryContainer)
                .padding(start = 10.dp, end = 14.dp, top = 6.dp, bottom = 6.dp)
                .semantics(mergeDescendants = true) { heading() },
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Icon(painterResource(R.drawable.ic_drafts), contentDescription = null, tint = colors.onTertiaryContainer, modifier = Modifier.size(18.dp))
            Text(stringResource(R.string.chat_draft_badge), color = colors.onTertiaryContainer, style = MaterialTheme.typography.labelLarge)
        }
        Text(stringResource(R.string.chat_draft_note), color = colors.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
        ChatRules.warning(card.proposal.copy(change = shown), words)?.let {
            Text(it, color = colors.error, style = MaterialTheme.typography.bodyMedium)
        }
        card.editError?.let {
            Text(
                it.resolve(LocalResources.current),
                color = colors.error,
                style = MaterialTheme.typography.bodyMedium,
                modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
            )
        }
        if (editing) {
            DraftEditor(
                original, edit, words,
                onRemove = { removed = ChatRules.remove(edit, it).removed.joinToString("\n") },
                onPutBack = { removed = "" },
                onSubject = { subject = ChatRules.oneLine(it) },
                onText = { text = it },
            )
            val problem = ChatRules.draftProblem(original, edit)
            problem?.let { Text(stringResource(draftProblemText(it)), color = colors.error, style = MaterialTheme.typography.bodyMedium) }
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                FilledTonalButton(onClick = { editing = false }, shape = CircleShape, modifier = Modifier.weight(1f).height(52.dp)) {
                    Text(stringResource(R.string.chat_draft_cancel), style = MaterialTheme.typography.labelLarge)
                }
                Button(
                    onClick = {
                        onEdit(ChatRules.edited(original, edit))
                        editing = false
                    },
                    enabled = problem == null,
                    shape = CircleShape,
                    modifier = Modifier.weight(1f).height(52.dp),
                ) {
                    Text(stringResource(R.string.chat_draft_done), style = MaterialTheme.typography.labelLarge)
                }
            }
            return@Column
        }
        DraftFields(shown, words)
        if (card.edited != null) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(stringResource(R.string.chat_draft_edited), color = colors.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.weight(1f))
                TextButton(onClick = { onEdit(null) }, enabled = !applying) { Text(stringResource(R.string.chat_draft_reset)) }
            }
        }
        if (applying) LinearProgressIndicator(Modifier.fillMaxWidth())
        OutlinedButton(
            onClick = {
                val start = ChatRules.startEdit(original, shown)
                removed = start.removed.joinToString("\n")
                subject = start.subject
                text = start.text
                editing = true
            },
            enabled = !applying,
            shape = CircleShape,
            modifier = Modifier.fillMaxWidth().height(48.dp),
        ) {
            Icon(Icons.Filled.Edit, contentDescription = null, modifier = Modifier.size(18.dp))
            Text(stringResource(R.string.chat_draft_edit), modifier = Modifier.padding(start = 8.dp), style = MaterialTheme.typography.labelLarge)
        }
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            FilledTonalButton(onClick = onDecline, enabled = !applying, shape = CircleShape, modifier = Modifier.weight(1f).height(52.dp)) {
                Text(stringResource(R.string.chat_decline), style = MaterialTheme.typography.labelLarge)
            }
            Button(onClick = onApprove, enabled = !applying, shape = CircleShape, modifier = Modifier.weight(1f).height(52.dp)) {
                Text(stringResource(R.string.chat_save_draft), style = MaterialTheme.typography.labelLarge)
            }
        }
    }
}

private fun draftProblemText(problem: ChatRules.DraftProblem): Int = when (problem) {
    ChatRules.DraftProblem.NO_TO -> R.string.chat_draft_no_to
    ChatRules.DraftProblem.NO_SUBJECT -> R.string.chat_draft_no_subject
    ChatRules.DraftProblem.SUBJECT_TOO_LONG -> R.string.chat_draft_subject_long
    ChatRules.DraftProblem.NO_TEXT -> R.string.chat_draft_no_text
    ChatRules.DraftProblem.TEXT_TOO_LONG -> R.string.chat_draft_text_long
}

/** One labelled part of a draft card. */
@Composable
private fun DraftLabel(text: Int) {
    Text(stringResource(text), color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.labelMedium)
}

/** The draft as it will be saved: what it answers, To, Cc, the subject, and the message in a box of its own. */
@Composable
private fun DraftFields(draft: AiChange.SaveDraft, words: ChatWords) {
    val colors = MaterialTheme.colorScheme
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        draft.replyTo?.let { message ->
            Column {
                DraftLabel(R.string.chat_detail_answers)
                Text(stringResource(R.string.chat_from_folder, subjectOf(message), message.from), color = colors.onSurface, style = MaterialTheme.typography.bodyLarge)
            }
        }
        if (draft.to.isNotEmpty()) {
            Column {
                DraftLabel(R.string.chat_detail_to)
                draft.to.forEach { Text(ChatRules.recipient(it, words), color = if (it.known) colors.onSurface else colors.error, style = MaterialTheme.typography.bodyLarge) }
            }
        }
        if (draft.cc.isNotEmpty()) {
            Column {
                DraftLabel(R.string.chat_detail_cc)
                draft.cc.forEach { Text(ChatRules.recipient(it, words), color = if (it.known) colors.onSurface else colors.error, style = MaterialTheme.typography.bodyLarge) }
            }
        }
        Column {
            DraftLabel(R.string.chat_detail_subject)
            Text(draft.subject, color = colors.onSurface, style = MaterialTheme.typography.bodyLarge)
        }
        Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
            DraftLabel(R.string.chat_detail_text)
            Text(
                draft.text,
                modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(Groups.INNER_DP.dp)).background(colors.surface).padding(12.dp),
                color = colors.onSurface,
                style = MaterialTheme.typography.bodyLarge,
            )
        }
    }
}

/** The card while it is edited: each recipient with a Remove button, the subject and the message as fields. */
@Composable
private fun DraftEditor(
    original: AiChange.SaveDraft,
    edit: ChatRules.DraftEdit,
    words: ChatWords,
    onRemove: (String) -> Unit,
    onPutBack: () -> Unit,
    onSubject: (String) -> Unit,
    onText: (String) -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    val (to, cc) = ChatRules.kept(original, edit)
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        original.replyTo?.let { message ->
            Column {
                DraftLabel(R.string.chat_detail_answers)
                Text(stringResource(R.string.chat_from_folder, subjectOf(message), message.from), color = colors.onSurface, style = MaterialTheme.typography.bodyLarge)
            }
        }
        listOf(R.string.chat_detail_to to to, R.string.chat_detail_cc to cc).forEach { (label, list) ->
            if (list.isEmpty()) return@forEach
            Column {
                DraftLabel(label)
                list.forEach { r ->
                    val line = ChatRules.recipient(r, words)
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(line, modifier = Modifier.weight(1f), color = if (r.known) colors.onSurface else colors.error, style = MaterialTheme.typography.bodyLarge)
                        IconButton(onClick = { onRemove(r.email) }) {
                            Icon(Icons.Filled.Close, contentDescription = stringResource(R.string.chat_draft_remove, r.email))
                        }
                    }
                }
            }
        }
        // Taken off by mistake: the card's own recipients come back (nobody new).
        if (edit.removed.isNotEmpty()) {
            TextButton(onClick = onPutBack) { Text(stringResource(R.string.chat_draft_put_back)) }
        }
        Text(stringResource(R.string.chat_draft_add_note), color = colors.onSurfaceVariant, style = MaterialTheme.typography.bodySmall)
        OutlinedTextField(
            value = edit.subject,
            onValueChange = onSubject,
            label = { Text(stringResource(R.string.chat_detail_subject)) },
            singleLine = true,
            keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences),
            modifier = Modifier.fillMaxWidth(),
        )
        OutlinedTextField(
            value = edit.text,
            onValueChange = onText,
            label = { Text(stringResource(R.string.chat_detail_text)) },
            minLines = 4,
            keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences),
            modifier = Modifier.fillMaxWidth(),
        )
    }
}

@Composable
private fun OpenCard(card: ChatItem.Card, words: ChatWords, onApprove: () -> Unit, onDecline: () -> Unit, onApproveAll: (() -> Unit)?) {
    val colors = MaterialTheme.colorScheme
    val change = card.proposal.change
    val applying = card.state == CardState.Applying
    Column(
        Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(Groups.OUTER_DP.dp))
            .background(colors.surfaceContainerHigh)
            .padding(20.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text(ChatRules.title(change, words), color = colors.onSurface, style = MaterialTheme.typography.titleMedium)
        ChatRules.warning(card.proposal, words)?.let {
            Text(it, color = colors.error, style = MaterialTheme.typography.bodyMedium)
        }
        when {
            change is AiChange.AddEvent -> EventFields(change, words)
            ChatRules.isSetting(change) -> DetailFields(change, words)
            else -> MessageList(ChatRules.messages(change))
        }
        if (applying) LinearProgressIndicator(Modifier.fillMaxWidth())
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            FilledTonalButton(onClick = onDecline, enabled = !applying, shape = CircleShape, modifier = Modifier.weight(1f).height(52.dp)) {
                Text(stringResource(R.string.chat_decline), style = MaterialTheme.typography.labelLarge)
            }
            Button(onClick = onApprove, enabled = !applying && ChatRules.canApprove(change), shape = CircleShape, modifier = Modifier.weight(1f).height(52.dp)) {
                Text(stringResource(R.string.chat_approve), style = MaterialTheme.typography.labelLarge)
            }
        }
        if (onApproveAll != null) {
            TextButton(onClick = onApproveAll, enabled = !applying, modifier = Modifier.align(Alignment.End)) {
                Text(stringResource(R.string.chat_approve_all))
            }
        }
    }
}

/** Every message of the change: subject, then sender and the folder it is in now. Long lists scroll inside the card. */
@Composable
private fun MessageList(messages: List<AiMessageRef>) {
    val colors = MaterialTheme.colorScheme
    val modifier = if (ChatRules.scrollsInside(messages.size)) {
        Modifier.fillMaxWidth().heightIn(max = 280.dp).verticalScroll(rememberScrollState())
    } else {
        Modifier.fillMaxWidth()
    }
    Column(modifier, verticalArrangement = Arrangement.spacedBy(10.dp)) {
        messages.forEach { message ->
            Column {
                Text(subjectOf(message), color = colors.onSurface, style = MaterialTheme.typography.bodyLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(fromLine(message), color = colors.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
    }
}

/** Every field of the entry the card would add, nothing shortened. */
@Composable
private fun EventFields(change: AiChange.AddEvent, words: ChatWords) {
    val colors = MaterialTheme.colorScheme
    val locale = rememberLocale()
    val lines = remember(change, locale, words) {
        ChatRules.eventLines(change.input, change.calendarName, locale, ZoneId.systemDefault().id, words)
    }
    Column(Modifier.fillMaxWidth().heightIn(max = 360.dp).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        lines.forEach { line ->
            Column {
                Text(
                    stringResource(
                        when (line.field) {
                            ChatRules.EventField.TITLE -> R.string.chat_event_title
                            ChatRules.EventField.WHEN -> R.string.chat_event_when
                            ChatRules.EventField.DUE -> R.string.chat_event_due
                            ChatRules.EventField.CALENDAR -> R.string.chat_event_calendar
                            ChatRules.EventField.PLACE -> R.string.chat_event_place
                            ChatRules.EventField.DESCRIPTION -> R.string.chat_event_description
                            ChatRules.EventField.REMINDERS -> R.string.chat_event_reminders
                            ChatRules.EventField.REPEATS -> R.string.chat_event_repeats
                        },
                    ),
                    color = colors.onSurfaceVariant,
                    style = MaterialTheme.typography.labelMedium,
                )
                Text(line.value, color = colors.onSurface, style = MaterialTheme.typography.bodyLarge)
            }
        }
    }
}

/** Every field of a filter, away message, label or folder card, nothing shortened. */
@Composable
private fun DetailFields(change: AiChange, words: ChatWords) {
    val colors = MaterialTheme.colorScheme
    val locale = rememberLocale()
    val lines = remember(change, locale, words) { ChatRules.detailLines(change, words, locale, ZoneId.systemDefault()) }
    if (lines.isEmpty()) return
    // Never a small scroll box: the whole text is read before it is approved (the chat's list scrolls).
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        lines.forEach { line ->
            Column {
                Text(
                    stringResource(
                        when (line.field) {
                            ChatRules.DetailField.NAME -> R.string.chat_detail_name
                            ChatRules.DetailField.STATE -> R.string.chat_detail_state
                            ChatRules.DetailField.NEW_STATE -> R.string.chat_detail_new_state
                            ChatRules.DetailField.ALSO -> R.string.chat_detail_also
                            ChatRules.DetailField.MATCH -> R.string.chat_detail_match
                            ChatRules.DetailField.CONDITION -> R.string.chat_detail_condition
                            ChatRules.DetailField.ACTION -> R.string.chat_detail_action
                            ChatRules.DetailField.STOP -> R.string.chat_detail_stop
                            ChatRules.DetailField.SPAM -> R.string.chat_detail_spam
                            ChatRules.DetailField.PERIOD -> R.string.chat_detail_period
                            ChatRules.DetailField.BEFORE -> R.string.chat_detail_before
                            ChatRules.DetailField.SUBJECT -> R.string.chat_detail_subject
                            ChatRules.DetailField.TEXT -> R.string.chat_detail_text
                            ChatRules.DetailField.FROM -> R.string.chat_detail_from
                            ChatRules.DetailField.UNTIL -> R.string.chat_detail_until
                            ChatRules.DetailField.IN -> R.string.chat_detail_in
                            ChatRules.DetailField.DUE -> R.string.chat_detail_due
                            ChatRules.DetailField.WHICH -> R.string.chat_detail_which
                            ChatRules.DetailField.WHEN -> R.string.chat_detail_when
                            ChatRules.DetailField.PLACE -> R.string.chat_detail_place
                            ChatRules.DetailField.NOTES -> R.string.chat_detail_notes
                            ChatRules.DetailField.SENT_TO -> R.string.chat_detail_sent_to
                            ChatRules.DetailField.ANSWER -> R.string.chat_detail_answer
                            ChatRules.DetailField.SENDER -> R.string.chat_detail_sender
                            ChatRules.DetailField.ANSWERS -> R.string.chat_detail_answers
                            ChatRules.DetailField.TO -> R.string.chat_detail_to
                            ChatRules.DetailField.CC -> R.string.chat_detail_cc
                            ChatRules.DetailField.MAIL -> R.string.chat_detail_mail
                            ChatRules.DetailField.PHONE -> R.string.chat_detail_phone
                            ChatRules.DetailField.POSITION -> R.string.chat_detail_position
                            ChatRules.DetailField.SIGNATURE -> R.string.chat_detail_signature
                            ChatRules.DetailField.SITE -> R.string.chat_detail_site
                        },
                    ),
                    color = colors.onSurfaceVariant,
                    style = MaterialTheme.typography.labelMedium,
                )
                Text(line.value, color = colors.onSurface, style = MaterialTheme.typography.bodyLarge)
            }
        }
    }
}

/**
 * The chip "About: subject" of a chat opened from a conversation. The cross shows only while the first message has not
 * been sent: after that the text has gone to the service and cannot be taken back.
 */
@Composable
internal fun AboutChip(about: AiAbout, removable: Boolean, onRemove: () -> Unit) {
    val colors = MaterialTheme.colorScheme
    Row(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 12.dp, vertical = 4.dp)
            .clip(Groups.shape(0, 1))
            .background(colors.secondaryContainer)
            .heightIn(min = 48.dp)
            .padding(start = 20.dp, end = if (removable) 4.dp else 20.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(
                stringResource(R.string.chat_about, about.subject.ifBlank { stringResource(R.string.chat_about_no_subject) }),
                color = colors.onSecondaryContainer,
                style = MaterialTheme.typography.bodyLarge,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (about.isCut) {
                Text(stringResource(R.string.chat_about_cut), color = colors.onSecondaryContainer, style = MaterialTheme.typography.bodySmall)
            }
        }
        if (removable) {
            IconButton(onClick = onRemove) {
                Icon(Icons.Filled.Close, contentDescription = stringResource(R.string.chat_about_remove), tint = colors.onSecondaryContainer)
            }
        }
    }
}

/** The row a card becomes: what was done (or was not), and Undo or Try again where that is possible. */
@Composable
private fun ClosedCard(card: ChatItem.Card, words: ChatWords, onApprove: () -> Unit, onDecline: () -> Unit, onUndo: () -> Unit, onOpenDraft: (String) -> Unit) {
    val colors = MaterialTheme.colorScheme
    val change = ChatRules.shown(card)
    val state = card.state
    val done = state is CardState.Applied || state == CardState.Undoing || state == CardState.Undone
    val status: String? = when (state) {
        CardState.Undone ->
            stringResource(if (ChatRules.undoneTellsGuests(change)) R.string.chat_undone_guests else R.string.chat_undone)
        CardState.Declined -> stringResource(R.string.chat_declined)
        is CardState.Applied -> state.notice.ifBlank { null } ?: if (state.automatically) stringResource(R.string.chat_done_automatically) else null
        is CardState.Failed -> state.message.resolve(LocalResources.current)
        else -> null
    }
    val draftId = ChatRules.draftToOpen(state)
    val actions: @Composable () -> Unit = {
        if (draftId != null) TextButton(onClick = { onOpenDraft(draftId) }) { Text(stringResource(R.string.chat_open_in_compose)) }
        when {
            state == CardState.Undoing -> Box(Modifier.padding(end = 12.dp)) { CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp) }
            ChatRules.undo(state) != null -> TextButton(onClick = onUndo) { Text(stringResource(R.string.action_undo)) }
            ChatRules.approve(state) != null -> {
                TextButton(onClick = onDecline) { Text(stringResource(R.string.chat_decline)) }
                TextButton(onClick = onApprove) { Text(stringResource(R.string.chat_try_again)) }
            }
        }
    }
    Column(
        Modifier
            .fillMaxWidth()
            .clip(Groups.shape(0, 1))
            .background(colors.surfaceContainerLow)
            .heightIn(min = 56.dp)
            .padding(start = 20.dp, end = 8.dp, top = 8.dp, bottom = 8.dp)
            .semantics { liveRegion = LiveRegionMode.Polite },
    ) {
        Row(Modifier.fillMaxWidth().heightIn(min = 40.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Column(Modifier.weight(1f)) {
                Text(
                    if (done) ChatRules.doneLine(change, words) else ChatRules.title(change, words),
                    color = colors.onSurface,
                    style = MaterialTheme.typography.bodyLarge,
                )
                if (status != null) {
                    Text(status, color = if (state is CardState.Failed) colors.error else colors.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
                }
            }
            // A saved draft has two buttons: they go on a line of their own under the text.
            if (draftId == null) actions()
        }
        if (draftId != null) {
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End), verticalAlignment = Alignment.CenterVertically) { actions() }
        }
    }
}

/** The input at the bottom: a pill to type in and Send, which is Stop while an answer is being written. */
@Composable
internal fun InputPill(
    text: String,
    onText: (String) -> Unit,
    enabled: Boolean,
    running: Boolean,
    canSend: Boolean,
    onSend: () -> Unit,
    onStop: () -> Unit,
    onPrompts: (() -> Unit)? = null,
) {
    val colors = MaterialTheme.colorScheme
    // The cursor goes to the end of text that came from outside (a picked earlier prompt, a message given back).
    var field by remember { mutableStateOf(TextFieldValue(text, TextRange(text.length))) }
    if (field.text != text) field = TextFieldValue(text, TextRange(text.length))
    Row(
        Modifier.fillMaxWidth().padding(start = 12.dp, end = 12.dp, top = 4.dp, bottom = 8.dp),
        verticalAlignment = Alignment.Bottom,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        TextField(
            value = field,
            onValueChange = { field = it; onText(it.text) },
            modifier = Modifier.weight(1f),
            enabled = enabled,
            placeholder = { Text(stringResource(R.string.chat_input)) },
            keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences),
            minLines = 1,
            maxLines = 6,
            leadingIcon = if (onPrompts != null) {
                {
                    IconButton(onClick = onPrompts, enabled = enabled && !running) {
                        Icon(painterResource(R.drawable.ic_history), contentDescription = stringResource(R.string.chat_prompts_open))
                    }
                }
            } else {
                null
            },
            shape = RoundedCornerShape(Groups.OUTER_DP.dp),
            colors = TextFieldDefaults.colors(
                focusedContainerColor = colors.surfaceContainerHigh,
                unfocusedContainerColor = colors.surfaceContainerHigh,
                disabledContainerColor = colors.surfaceContainerLow,
                focusedIndicatorColor = Color.Transparent,
                unfocusedIndicatorColor = Color.Transparent,
                disabledIndicatorColor = Color.Transparent,
            ),
        )
        if (running) {
            FilledTonalIconButton(onClick = onStop, modifier = Modifier.size(56.dp)) {
                Icon(Icons.Filled.Close, contentDescription = stringResource(R.string.chat_stop))
            }
        } else {
            FilledIconButton(onClick = onSend, enabled = canSend, modifier = Modifier.size(56.dp)) {
                Icon(Icons.AutoMirrored.Filled.Send, contentDescription = stringResource(R.string.chat_send))
            }
        }
    }
}
