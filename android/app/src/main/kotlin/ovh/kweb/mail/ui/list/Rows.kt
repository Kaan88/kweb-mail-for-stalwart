package ovh.kweb.mail.ui.list

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.togetherWith
import androidx.compose.material.icons.filled.Check
import androidx.compose.runtime.getValue
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Star
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.time.ZoneId
import java.util.Locale
import ovh.kweb.mail.R
import ovh.kweb.mail.ui.mailextras.Highlight
import ovh.kweb.mail.ui.mailextras.RowLabelChips
import uniffi.kweb_core.Mailbox

/** What a row of a mail list draws. Conversations and search results both become one. */
data class RowContent(
    val sender: String,
    val initial: String,
    val subject: String,
    val preview: String,
    val receivedAt: Long,
    val unread: Boolean,
    val flagged: Boolean,
    val hasAttachment: Boolean,
    /** The names of the labels the mail carries (see [RowLabelChips]). */
    val labels: List<String> = emptyList(),
    /** The folder to name on the row, in a list that covers a folder and its subfolders; null elsewhere. */
    val folder: String? = null,
    /** The subject with the search hit marked; used instead of [subject] when there is one. */
    val subjectHighlight: Highlight? = null,
    /** The text around the search hit, marked; used instead of [preview] when there is one. */
    val previewHighlight: Highlight? = null,
    /** A mail finding is about this conversation (Home is off): the small mark beside the time. */
    val attention: Boolean = false,
    /** Whether the user answered, forwarded, or did both to this mail (or any message in the conversation). */
    val replyMark: ReplyMark? = null,
)

/**
 * One row of the mock-up: unread mail on a raised surface with a square avatar, read mail on a
 * quiet one with a round avatar. [shape] is the row's place in its group ([Groups]).
 * [onLongClick] is null where there is no long press.
 *
 * A list whose rows can be chosen gives [onAvatarClick] (a tap on the picture chooses the row) and [selected]: a chosen row has
 * the selected container colour and a check mark in place of the picture.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun MailRow(
    row: RowContent,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    shape: Shape = RoundedCornerShape(Groups.INNER_DP.dp),
    onLongClick: (() -> Unit)? = null,
    selected: Boolean = false,
    onAvatarClick: (() -> Unit)? = null,
) {
    val colors = MaterialTheme.colorScheme
    val longLabel = stringResource(if (onAvatarClick != null) R.string.selection_select else R.string.list_row_actions)
    val haptic = LocalHapticFeedback.current
    // The long press is felt, and says so itself (the foundation's own is switched off, so it is not done twice).
    val longClick: (() -> Unit)? = onLongClick?.let { act -> { haptic.performHapticFeedback(HapticFeedbackType.LongPress); act() } }
    val surface = if (row.unread) colors.surfaceContainerHigh else colors.surfaceContainerLow
    val container by animateColorAsState(if (selected) colors.secondaryContainer else surface, tween(150), label = "row container")
    Row(
        modifier
            .fillMaxWidth()
            .clip(shape)
            .background(container)
            .then(if (onAvatarClick != null) Modifier.semantics { this.selected = selected } else Modifier)
            .combinedClickable(
                onClick = onClick,
                onLongClick = longClick,
                onLongClickLabel = if (longClick != null) longLabel else null,
                hapticFeedbackEnabled = false,
            )
            .padding(horizontal = 16.dp, vertical = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(if (onAvatarClick != null) 12.dp else 14.dp),
    ) {
        if (onAvatarClick == null) {
            Avatar(row.initial, size = 44.dp, strong = row.unread)
        } else {
            // A target of 48 dp around the 44 dp picture; a long press on it is the row's long press.
            Box(
                Modifier
                    .size(48.dp)
                    .clip(CircleShape)
                    .combinedClickable(
                        onClickLabel = stringResource(if (selected) R.string.selection_deselect else R.string.selection_select),
                        onClick = onAvatarClick,
                        onLongClick = longClick,
                        hapticFeedbackEnabled = false,
                    ),
                contentAlignment = Alignment.Center,
            ) {
                AnimatedContent(
                    targetState = selected,
                    transitionSpec = {
                        (fadeIn(tween(160)) + scaleIn(tween(160), initialScale = 0.6f)) togetherWith
                            (fadeOut(tween(90)) + scaleOut(tween(90), targetScale = 0.6f))
                    },
                    label = "row avatar",
                ) { chosen ->
                    if (chosen) CheckAvatar(44.dp) else Avatar(row.initial, size = 44.dp, strong = row.unread)
                }
            }
        }
        RowText(row, Modifier.weight(1f))
    }
}

/** What stands in the place of the letter on a chosen row. */
@Composable
private fun CheckAvatar(size: Dp) {
    val colors = MaterialTheme.colorScheme
    Box(Modifier.size(size).clip(CircleShape).background(colors.primary), contentAlignment = Alignment.Center) {
        Icon(Icons.Filled.Check, contentDescription = null, tint = colors.onPrimary, modifier = Modifier.size(size * 0.55f))
    }
}

/**
 * The letter of a sender. [strong] is the form for what wants attention (unread mail, the open
 * message): a rounded square in the primary colour. Otherwise a quiet circle.
 */
@Composable
fun Avatar(initial: String, size: Dp = 40.dp, strong: Boolean = false, tone: Int? = null) {
    val colors = MaterialTheme.colorScheme
    // An account's letter takes one of the theme's three accent pairs (see AccountRows.tone); a sender's stays quiet.
    // The shown account (strong) wears the solid colour, the others the quiet container pair.
    val fill = when {
        tone == null -> if (strong) colors.primary else colors.secondaryContainer
        strong -> when (tone) { 0 -> colors.primary; 1 -> colors.secondary; else -> colors.tertiary }
        else -> when (tone) { 0 -> colors.primaryContainer; 1 -> colors.secondaryContainer; else -> colors.tertiaryContainer }
    }
    val ink = when {
        tone == null -> if (strong) colors.onPrimary else colors.onSecondaryContainer
        strong -> when (tone) { 0 -> colors.onPrimary; 1 -> colors.onSecondary; else -> colors.onTertiary }
        else -> when (tone) { 0 -> colors.onPrimaryContainer; 1 -> colors.onSecondaryContainer; else -> colors.onTertiaryContainer }
    }
    Box(
        Modifier
            .size(size)
            .clip(if (strong) RoundedCornerShape(size * 0.375f) else CircleShape)
            .background(fill),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            initial,
            color = ink,
            fontWeight = FontWeight.Bold,
            fontSize = (size.value * 0.38f).sp,
        )
    }
}

@Composable
private fun RowText(row: RowContent, modifier: Modifier) {
    val weight = if (row.unread) FontWeight.Bold else FontWeight.Normal
    val muted = MaterialTheme.colorScheme.onSurfaceVariant
    // Drawn in onSurface whatever surface the list sits on (a search screen has none, so the default would be black).
    val ink = MaterialTheme.colorScheme.onSurface
    val time = rowTimeText(row.receivedAt)
    // What was found is drawn in the primary colour and bold, in the subject and in the text.
    val found = SpanStyle(color = MaterialTheme.colorScheme.primary, fontWeight = FontWeight.Bold)
    // The user's choice of lines under the subject (0 to 3).
    val previewLines = ovh.kweb.mail.ui.UiPrefs(LocalContext.current).previewLines
    Column(modifier) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            row.replyMark?.let { mark ->
                ReplyMarkIcon(mark, muted)
                Spacer(Modifier.width(4.dp))
            }
            Text(
                row.sender,
                modifier = Modifier.weight(1f),
                color = ink,
                fontWeight = weight,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                style = MaterialTheme.typography.bodyMedium,
            )
            Spacer(Modifier.width(8.dp))
            if (row.attention) {
                ovh.kweb.mail.ui.attention.SparkleMark()
                Spacer(Modifier.width(5.dp))
            }
            Text(
                time,
                color = if (row.unread) MaterialTheme.colorScheme.primary else muted,
                fontWeight = weight,
                style = MaterialTheme.typography.labelMedium,
                maxLines = 1,
            )
        }
        Row(verticalAlignment = Alignment.CenterVertically) {
            val subjectHighlight = row.subjectHighlight
            if (subjectHighlight != null) {
                Text(
                    subjectHighlight.annotated(found),
                    modifier = Modifier.weight(1f),
                    color = ink,
                    fontWeight = weight,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    style = MaterialTheme.typography.bodyMedium,
                )
            } else {
                Text(
                    row.subject.ifEmpty { stringResource(R.string.list_no_subject) },
                    modifier = Modifier.weight(1f),
                    color = ink,
                    fontWeight = weight,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    style = MaterialTheme.typography.bodyMedium,
                )
            }
            if (row.hasAttachment) {
                Spacer(Modifier.width(6.dp))
                Icon(
                    painterResource(R.drawable.ic_attachment),
                    contentDescription = stringResource(R.string.list_has_attachment),
                    modifier = Modifier.size(16.dp),
                    tint = muted,
                )
            }
            if (row.flagged) {
                Spacer(Modifier.width(4.dp))
                Icon(
                    Icons.Filled.Star,
                    contentDescription = stringResource(R.string.list_flagged),
                    modifier = Modifier.size(16.dp),
                    tint = MaterialTheme.colorScheme.primary,
                )
            }
        }
        val previewHighlight = row.previewHighlight
        if (previewHighlight != null) {
            Text(
                previewHighlight.annotated(found),
                color = muted,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
                style = MaterialTheme.typography.bodyMedium,
            )
        } else if (row.preview.isNotEmpty() && previewLines > 0) {
            Text(
                row.preview,
                color = muted,
                maxLines = previewLines,
                overflow = TextOverflow.Ellipsis,
                style = MaterialTheme.typography.bodyMedium,
            )
        }
        row.folder?.let { name ->
            Row(Modifier.padding(top = 2.dp), verticalAlignment = Alignment.CenterVertically) {
                Icon(painterResource(R.drawable.ic_folder), contentDescription = null, modifier = Modifier.size(14.dp), tint = muted)
                Spacer(Modifier.width(4.dp))
                Text(name, color = muted, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.labelMedium)
            }
        }
        RowLabelChips(row.labels)
    }
}

@Composable
private fun ReplyMarkIcon(mark: ReplyMark, tint: Color) {
    when (mark) {
        ReplyMark.ANSWERED -> Icon(
            painterResource(R.drawable.ic_reply),
            contentDescription = stringResource(R.string.list_answered),
            modifier = Modifier.size(14.dp),
            tint = tint,
        )
        ReplyMark.FORWARDED -> Icon(
            painterResource(R.drawable.ic_forward),
            contentDescription = stringResource(R.string.list_forwarded),
            modifier = Modifier.size(14.dp),
            tint = tint,
        )
        ReplyMark.BOTH -> {
            val label = stringResource(R.string.list_answered_and_forwarded)
            Row(
                Modifier.semantics(mergeDescendants = true) { contentDescription = label },
                horizontalArrangement = Arrangement.spacedBy(1.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(painterResource(R.drawable.ic_reply), contentDescription = null, modifier = Modifier.size(13.dp), tint = tint)
                Icon(painterResource(R.drawable.ic_forward), contentDescription = null, modifier = Modifier.size(13.dp), tint = tint)
            }
        }
    }
}

@Composable
fun rowTimeText(receivedAt: Long): String {
    val yesterday = stringResource(R.string.list_yesterday)
    return remember(receivedAt, yesterday) {
        RowTime.format(receivedAt, System.currentTimeMillis(), ZoneId.systemDefault(), Locale.getDefault(), yesterday)
    }
}

/** The name of a folder: the system ones in the app's words, the others as the user named them. */
@Composable
fun folderName(mailbox: Mailbox): String = when (mailbox.role) {
    "inbox" -> stringResource(R.string.folder_inbox)
    "drafts" -> stringResource(R.string.folder_drafts)
    "sent" -> stringResource(R.string.folder_sent)
    "archive" -> stringResource(R.string.folder_archive)
    "junk" -> stringResource(R.string.folder_junk)
    "trash" -> stringResource(R.string.folder_trash)
    else -> mailbox.name
}

/** The folders to move to, as a plain list. [exclude] (the folder the mail is in) is left out. */
@Composable
fun MoveDialog(folders: List<FolderEntry>, exclude: String?, onPick: (Mailbox) -> Unit, onDismiss: () -> Unit) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.action_move_title)) },
        text = {
            val listState = rememberLazyListState()
            Column {
                // A line where more is hidden, so a row cut in half reads as "scroll".
                if (listState.canScrollBackward) HorizontalDivider()
                LazyColumn(Modifier.weight(1f, fill = false).heightIn(max = 360.dp), state = listState) {
                    items(folders.filter { it.mailbox.id != exclude }, key = { it.mailbox.id }) { entry ->
                        Row(
                            Modifier
                                .fillMaxWidth()
                                .heightIn(min = 48.dp)
                                .clickable { onPick(entry.mailbox) }
                                .padding(start = (16 * entry.depth).dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(16.dp),
                        ) {
                            // The folder's own picture, as in the drawer.
                            FolderIcon(entry.mailbox.role, Modifier.size(20.dp), MaterialTheme.colorScheme.onSurfaceVariant)
                            Text(folderName(entry.mailbox), style = MaterialTheme.typography.bodyLarge)
                        }
                    }
                }
                if (listState.canScrollForward) HorizontalDivider()
            }
        },
        confirmButton = {},
        dismissButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.cancel)) } },
    )
}

/** The setting "Confirm before deleting": asks about [count] conversations before they go to Trash. */
@Composable
fun ConfirmDeleteDialog(count: Int, onConfirm: () -> Unit, onDismiss: () -> Unit) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(pluralStringResource(R.plurals.delete_confirm_title, count, count)) },
        text = { Text(stringResource(R.string.delete_confirm_text)) },
        confirmButton = { TextButton(onClick = onConfirm) { Text(stringResource(R.string.action_delete), color = MaterialTheme.colorScheme.error) } },
        dismissButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.cancel)) } },
    )
}

/** Asks before a permanent delete (Delete in Trash). */
@Composable
fun DeleteForeverDialog(onConfirm: () -> Unit, onDismiss: () -> Unit) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.delete_forever_title)) },
        text = { Text(stringResource(R.string.delete_forever_text)) },
        confirmButton = { TextButton(onClick = onConfirm) { Text(stringResource(R.string.delete_forever_confirm)) } },
        dismissButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.cancel)) } },
    )
}
