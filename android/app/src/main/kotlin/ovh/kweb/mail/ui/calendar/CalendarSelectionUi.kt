package ovh.kweb.mail.ui.calendar

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DatePicker
import androidx.compose.material3.DatePickerDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberDatePickerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import java.time.LocalDate
import ovh.kweb.mail.R

/**
 * The bar of the chosen entries, in the shape and place of the bar of the mail list's selection: close, how many, then Done and
 * Move date (only when every chosen entry is a task), Delete, and "Select all" in the menu.
 */
@Composable
internal fun CalendarSelectionBar(
    count: Int,
    tasksOnly: Boolean,
    marksDone: Boolean,
    moveOffered: Boolean,
    allSelected: Boolean,
    busy: Boolean,
    onClose: () -> Unit,
    onDone: () -> Unit,
    onMove: () -> Unit,
    onDelete: () -> Unit,
    onSelectAll: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    Surface(
        // Top 8 + 52 dp, as high as the title row it replaces, so the list does not jump.
        modifier = Modifier.statusBarsPadding().padding(start = 14.dp, end = 14.dp, top = 8.dp).fillMaxWidth().height(52.dp),
        shape = CircleShape,
        color = colors.secondaryContainer,
        contentColor = colors.onSecondaryContainer,
    ) {
        Box {
        if (busy) androidx.compose.material3.LinearProgressIndicator(Modifier.align(Alignment.BottomCenter).fillMaxWidth().padding(horizontal = 28.dp))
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
            if (tasksOnly) {
                IconButton(onClick = onDone, enabled = !busy) {
                    Icon(
                        Icons.Filled.Check,
                        contentDescription = stringResource(if (marksDone) R.string.cal_task_mark_done_button else R.string.cal_task_mark_open),
                    )
                }
            }
            if (moveOffered) {
                IconButton(onClick = onMove, enabled = !busy) {
                    Icon(painterResource(R.drawable.ic_calendar), contentDescription = stringResource(R.string.cal_sel_move_date))
                }
            }
            IconButton(onClick = onDelete, enabled = !busy) {
                Icon(Icons.Filled.Delete, contentDescription = stringResource(R.string.cal_delete))
            }
            if (!allSelected) {
                var menuOpen by remember { mutableStateOf(false) }
                Box {
                    IconButton(onClick = { menuOpen = true }) {
                        Icon(Icons.Filled.MoreVert, contentDescription = stringResource(R.string.more_options))
                    }
                    DropdownMenu(expanded = menuOpen, onDismissRequest = { menuOpen = false }) {
                        DropdownMenuItem(
                            text = { Text(stringResource(R.string.selection_select_all)) },
                            leadingIcon = { Icon(Icons.Filled.Check, contentDescription = null) },
                            onClick = {
                                menuOpen = false
                                onSelectAll()
                            },
                        )
                    }
                }
            }
        }
        }
    }
}

/**
 * The question before entries are deleted. It says what is special about the chosen ones: repeating entries (their scope is
 * asked once for all of them), guests who are sent a cancellation, and entries the user is only a guest of.
 */
@Composable
internal fun DeleteSelectedDialog(request: DeleteRequest, onDelete: (CalendarSelectionRules.Scope) -> Unit, onDismiss: () -> Unit) {
    val s = request.summary
    val notice = CalendarSelectionRules.batchGuestNotice(request.summary, request.chosenSummary)
    val format = EventRules::guestNames
    val title = if (s.total == 1) stringResource(R.string.cal_sel_delete_title_one) else pluralStringResource(R.plurals.cal_sel_delete_title, s.total, s.total)
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(title) },
        text = {
            // A long list of guests scrolls; the buttons stay in view.
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                if (s.repeating > 0) Text(pluralStringResource(R.plurals.cal_sel_delete_repeating, s.repeating, s.repeating))
                when (notice) {
                    is CalendarSelectionRules.BatchGuestNotice.None -> {
                        if (notice.pastCount > 0) {
                            Text(pluralStringResource(R.plurals.cal_sel_delete_guests_past, notice.pastCount, notice.pastCount))
                        }
                    }
                    is CalendarSelectionRules.BatchGuestNotice.Told -> {
                        Text(pluralStringResource(R.plurals.cal_sel_delete_guests, notice.organiserCount, notice.organiserCount, format(notice.guests)))
                        if (notice.pastCount > 0) {
                            val res = if (notice.pastOnlyInChosen) R.plurals.cal_sel_delete_guests_chosen_past else R.plurals.cal_sel_delete_guests_past
                            Text(pluralStringResource(res, notice.pastCount, notice.pastCount))
                        }
                    }
                    is CalendarSelectionRules.BatchGuestNotice.SeriesOnly -> {
                        Text(
                            pluralStringResource(
                                R.plurals.cal_sel_delete_guests_series_only,
                                notice.seriesOrganiserCount,
                                notice.seriesOrganiserCount,
                                format(notice.seriesGuests),
                            ),
                        )
                    }
                    is CalendarSelectionRules.BatchGuestNotice.ByScope -> {
                        if (notice.chosenOrganiserCount > 0) {
                            Text(
                                pluralStringResource(
                                    R.plurals.cal_sel_delete_guests_chosen,
                                    notice.chosenOrganiserCount,
                                    notice.chosenOrganiserCount,
                                    format(notice.chosenGuests),
                                ),
                            )
                        }
                        if (notice.chosenPastCount > 0) {
                            Text(pluralStringResource(R.plurals.cal_sel_delete_guests_chosen_past, notice.chosenPastCount, notice.chosenPastCount))
                        }
                        if (notice.seriesOrganiserCount > 0) {
                            Text(
                                pluralStringResource(
                                    R.plurals.cal_sel_delete_guests_series,
                                    notice.seriesOrganiserCount,
                                    notice.seriesOrganiserCount,
                                    format(notice.seriesGuests),
                                ),
                            )
                        }
                        if (notice.seriesPastCount > 0) {
                            Text(pluralStringResource(R.plurals.cal_sel_delete_guests_past, notice.seriesPastCount, notice.seriesPastCount))
                        }
                    }
                }
                if (s.guest > 0) Text(pluralStringResource(R.plurals.cal_sel_delete_invited, s.guest, s.guest))
                val plain = s.repeating == 0 && notice is CalendarSelectionRules.BatchGuestNotice.None && notice.pastCount == 0 && s.guest == 0
                if (plain) Text(stringResource(R.string.cal_sel_delete_plain))
            }
        },
        confirmButton = {
            if (s.repeating > 0) {
                Column(horizontalAlignment = Alignment.End) {
                    TextButton(onClick = { onDelete(CalendarSelectionRules.Scope.THIS_ONE) }) {
                        Text(stringResource(R.string.cal_sel_delete_chosen), color = MaterialTheme.colorScheme.error)
                    }
                    TextButton(onClick = { onDelete(CalendarSelectionRules.Scope.ALL) }) {
                        Text(stringResource(R.string.cal_sel_delete_series), color = MaterialTheme.colorScheme.error)
                    }
                    TextButton(onClick = onDismiss) { Text(stringResource(R.string.cancel)) }
                }
            } else {
                TextButton(onClick = { onDelete(CalendarSelectionRules.Scope.ALL) }) {
                    Text(stringResource(R.string.action_delete), color = MaterialTheme.colorScheme.error)
                }
            }
        },
        dismissButton = if (s.repeating > 0) null else {
            { TextButton(onClick = onDismiss) { Text(stringResource(R.string.cancel)) } }
        },
    )
}

/** Where the chosen tasks go: today, tomorrow, or a day to pick. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun MoveDateDialog(today: LocalDate, onPick: (LocalDate) -> Unit, onDismiss: () -> Unit) {
    var picking by remember { mutableStateOf(false) }
    if (!picking) {
        AlertDialog(
            onDismissRequest = onDismiss,
            title = { Text(stringResource(R.string.cal_sel_move_title)) },
            text = {
                Column {
                    TextButton(onClick = { onPick(today) }) { Text(stringResource(R.string.cal_today)) }
                    TextButton(onClick = { onPick(today.plusDays(1)) }) { Text(stringResource(R.string.cal_tasks_tomorrow)) }
                    TextButton(onClick = { picking = true }) { Text(stringResource(R.string.cal_sel_move_pick)) }
                }
            },
            confirmButton = {},
            dismissButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.cancel)) } },
        )
    } else {
        val state = rememberDatePickerState(initialSelectedDateMillis = FormChoices.toPickerMillis(today.plusDays(1)))
        DatePickerDialog(
            onDismissRequest = onDismiss,
            confirmButton = {
                TextButton(
                    onClick = {
                        val millis = state.selectedDateMillis
                        if (millis != null) onPick(FormChoices.fromPickerMillis(millis)) else onDismiss()
                    },
                ) { Text(stringResource(R.string.cal_ok)) }
            },
            dismissButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.cancel)) } },
        ) { DatePicker(state) }
    }
}

/** The border of a chosen entry's card. */
internal fun selectedBorder(colors: androidx.compose.material3.ColorScheme): BorderStroke = BorderStroke(2.dp, colors.primary)
