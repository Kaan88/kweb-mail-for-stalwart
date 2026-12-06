package ovh.kweb.mail.ui.calendar

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import kotlinx.coroutines.delay
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowLeft
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material3.Surface
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import java.time.LocalDate
import java.time.YearMonth
import java.util.Locale
import ovh.kweb.mail.R

/**
 * A month grid to jump to any date. A dot marks a day with entries: those the agenda already holds
 * ([known]) at once, and the whole month as soon as the core has answered ([load]).
 */
@Composable
internal fun JumpDialog(
    selected: LocalDate,
    today: LocalDate,
    locale: Locale,
    known: Set<LocalDate>,
    load: suspend (YearMonth) -> Set<LocalDate>?,
    onToday: () -> Unit,
    onPick: (LocalDate) -> Unit,
    onDismiss: () -> Unit,
) {
    var month by rememberSaveable(stateSaver = monthSaver) { mutableStateOf(YearMonth.from(selected)) }
    val answers = remember { mutableMapOf<YearMonth, Set<LocalDate>>() }
    val first = remember(locale) { WeekRules.firstDayOfWeek(locale) }
    // A month already answered is not asked again; a new one waits a moment so that tapping through months asks once.
    val loaded by produceState<Set<LocalDate>?>(answers[month], month) {
        value = answers[month]
        if (value == null) {
            delay(LOAD_DELAY_MS)
            value = load(month)?.also { answers[month] = it }
        }
    }
    val dots = loaded ?: known
    val colors = MaterialTheme.colorScheme
    val paneName = stringResource(R.string.cal_jump_open)
    // Not an AlertDialog: its side margins leave the day cells narrower than 48 dp on a compact screen.
    Dialog(onDismissRequest = onDismiss, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        Surface(
            shape = MaterialTheme.shapes.extraLarge,
            color = MaterialTheme.colorScheme.surfaceContainerHigh,
            modifier = Modifier.widthIn(max = 420.dp).fillMaxWidth().padding(horizontal = 8.dp).padding(vertical = 24.dp).semantics { paneTitle = paneName },
        ) {
            Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 4.dp)) {
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    IconButton(onClick = { month = month.minusMonths(1) }) {
                        Icon(Icons.AutoMirrored.Filled.KeyboardArrowLeft, stringResource(R.string.cal_jump_previous))
                    }
                    Text(
                        WeekRules.title(month.atDay(1), locale),
                        modifier = Modifier.weight(1f).semantics {
                            heading()
                            liveRegion = LiveRegionMode.Polite
                        },
                        style = MaterialTheme.typography.titleMedium,
                        textAlign = androidx.compose.ui.text.style.TextAlign.Center,
                    )
                    IconButton(onClick = { month = month.plusMonths(1) }) {
                        Icon(Icons.AutoMirrored.Filled.KeyboardArrowRight, stringResource(R.string.cal_jump_next))
                    }
                }
                Row(Modifier.fillMaxWidth()) {
                    for (i in 0..6) {
                        val day = first.plus(i.toLong())
                        Text(
                            WeekRules.initial(day, locale),
                            modifier = Modifier.weight(1f).semantics { contentDescription = WeekRules.fullName(day, locale) },
                            style = MaterialTheme.typography.labelSmall,
                            color = colors.onSurfaceVariant,
                            textAlign = androidx.compose.ui.text.style.TextAlign.Center,
                        )
                    }
                }
                Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    for (week in JumpRules.grid(month, first)) {
                        Row(Modifier.fillMaxWidth()) {
                            for (day in week) {
                                if (day == null) {
                                    Box(Modifier.weight(1f).heightIn(min = 48.dp))
                                } else {
                                    JumpCell(day, day == selected, day == today, day in dots, locale, { onPick(day) }, Modifier.weight(1f))
                                }
                            }
                        }
                    }
                }
                Row(Modifier.fillMaxWidth().padding(top = 8.dp, end = 8.dp), horizontalArrangement = Arrangement.End) {
                    TextButton(onClick = onDismiss) { Text(stringResource(R.string.cal_jump_close)) }
                    TextButton(onClick = onToday) { Text(stringResource(R.string.cal_today)) }
                }
            }
        }
    }
}

@Composable
private fun JumpCell(day: LocalDate, isSelected: Boolean, isToday: Boolean, hasEntries: Boolean, locale: Locale, onClick: () -> Unit, modifier: Modifier) {
    val colors = MaterialTheme.colorScheme
    val description = dayDescription(day, isSelected, isToday, hasEntries, locale)
    Column(
        modifier
            .heightIn(min = 48.dp)
            .clickable(role = Role.Button, onClick = onClick)
            .semantics(mergeDescendants = true) {
                contentDescription = description
                selected = isSelected
            },
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        Box(
            Modifier
                .size(32.dp)
                .clip(CircleShape)
                .then(if (isSelected) Modifier.background(colors.primary) else Modifier)
                .then(if (isToday && !isSelected) Modifier.border(BorderStroke(1.5.dp, colors.primary), CircleShape) else Modifier),
            contentAlignment = Alignment.Center,
        ) {
            Text(
                day.dayOfMonth.toString(),
                color = if (isSelected) colors.onPrimary else colors.onSurface,
                fontWeight = if (isSelected || isToday) FontWeight.Bold else FontWeight.Medium,
                style = MaterialTheme.typography.bodyMedium,
            )
        }
        EntryDot(hasEntries)
    }
}

private const val LOAD_DELAY_MS = 250L

private val monthSaver = Saver<YearMonth, String>(save = { it.toString() }, restore = { YearMonth.parse(it) })
