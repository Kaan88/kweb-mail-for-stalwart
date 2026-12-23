package ovh.kweb.mail.ui.calendar

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import ovh.kweb.mail.R

/** The question before a repeating event is changed, in the style of [DeleteDialog]. [onEdit] gets whether only this one is changed. */
@Composable
internal fun EditScopeDialog(ask: EditAsk, onEdit: (onlyThisOne: Boolean) -> Unit, onDismiss: () -> Unit) {
    val one = ask == EditAsk.ONE_OR_ALL
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.occ_edit_title)) },
        text = { Text(stringResource(if (one) R.string.occ_edit_text else R.string.occ_edit_invitation_text)) },
        confirmButton = {
            Column(horizontalAlignment = Alignment.End) {
                if (one) TextButton(onClick = { onEdit(true) }) { Text(stringResource(R.string.occ_edit_this_one)) }
                TextButton(onClick = { onEdit(false) }) { Text(stringResource(R.string.occ_edit_all)) }
                TextButton(onClick = onDismiss) { Text(stringResource(R.string.cancel)) }
            }
        },
    )
}

/** What is locked in the form of one occurrence: its value as text. */
@Composable
internal fun lockedText(field: LockedField, values: LockedValues): String {
    val words = rememberWords()
    return when (field) {
        LockedField.CALENDAR -> values.calendar
        LockedField.ALL_DAY -> stringResource(if (values.allDay) R.string.occ_yes else R.string.occ_no)
        LockedField.REPEAT -> values.repeat?.let { EventWording.repeat(it, rememberLocale(), words) } ?: words.repeats
        LockedField.REMINDERS ->
            if (values.alerts.isEmpty()) stringResource(R.string.cal_reminder_none) else values.alerts.joinToString("\n") { EventWording.reminder(it, words) }
    }
}

/** A row the user can read but not change, with the reason under it. */
@Composable
internal fun LockedRow(shape: Shape, label: String, field: LockedField, values: LockedValues) {
    val colors = MaterialTheme.colorScheme
    Column(
        Modifier
            .fillMaxWidth()
            .clip(shape)
            .background(colors.surfaceContainerLow)
            .heightIn(min = 56.dp)
            .padding(horizontal = 20.dp, vertical = 10.dp)
            .semantics(mergeDescendants = true) {},
        verticalArrangement = Arrangement.spacedBy(2.dp, Alignment.CenterVertically),
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Text(label, style = MaterialTheme.typography.bodyLarge)
            Text(
                lockedText(field, values),
                modifier = Modifier.weight(1f),
                textAlign = TextAlign.End,
                color = colors.onSurfaceVariant,
                style = MaterialTheme.typography.bodyLarge,
            )
        }
        Text(stringResource(field.reason), color = colors.onSurfaceVariant, style = MaterialTheme.typography.bodySmall)
    }
}
