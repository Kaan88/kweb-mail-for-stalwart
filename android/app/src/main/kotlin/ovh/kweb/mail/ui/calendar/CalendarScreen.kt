package ovh.kweb.mail.ui.calendar

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.ArrowDropDown
import androidx.compose.material.icons.filled.Check
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarResult
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.foundation.selection.toggleable
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import java.time.LocalDate
import java.time.ZoneId
import java.util.Locale
import kotlin.math.abs
import ovh.kweb.mail.R
import ovh.kweb.mail.ui.Route
import ovh.kweb.mail.ui.accounts.AccountAvatarButton
import ovh.kweb.mail.ui.attention.AttentionBox
import ovh.kweb.mail.ui.attention.AttentionNav
import ovh.kweb.mail.ui.attention.AttentionRules
import ovh.kweb.mail.ui.attention.AttentionViewModel
import ovh.kweb.mail.ui.attention.Place
import ovh.kweb.mail.ui.attention.SparkleButton
import ovh.kweb.mail.ui.attention.rememberFindingRunner
import ovh.kweb.mail.ui.attention.rememberWordClock
import ovh.kweb.mail.ui.sharing.PickKind
import ovh.kweb.mail.ui.sharing.SharePickerButton
import uniffi.kweb_core.Finding
import uniffi.kweb_core.Occurrence

/**
 * The agenda of milestone M5: the month as the title, the week strip, then the days that have
 * something on them, each entry a rounded container in its calendar's tone.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun CalendarScreen(
    onOpenEvent: (eventId: String, recurrenceId: String?) -> Unit,
    onAddEvent: (startHint: String) -> Unit,
    bottomBar: @Composable () -> Unit,
    appSnackbar: SnackbarHostState,
    /** What a finding can open (a mail, the editor, the Tasks view). */
    attentionNav: AttentionNav = AttentionNav(openThread = { _, _ -> }, openEditor = {}),
    /** A tap on a birthday. */
    onOpenContact: (contactId: String) -> Unit = {},
    /** Where the buttons with a sparkle are wired (phase 2); the core only returns one when an assistant is set up. */
    onService: (Finding) -> Unit = {},
    vm: CalendarViewModel = viewModel(),
    attention: AttentionViewModel = viewModel(),
) {
    val state by vm.state.collectAsStateWithLifecycle()
    val mode by vm.mode.collectAsStateWithLifecycle()
    val tasks by vm.tasks.collectAsStateWithLifecycle()
    val selection by vm.selection.collectAsStateWithLifecycle()
    val deleteRequest by vm.deleteRequest.collectAsStateWithLifecycle()
    val busy by vm.busy.collectAsStateWithLifecycle()
    val selecting = selection.isNotEmpty()
    val shownEntries = if (mode == CalendarMode.TASKS) tasks.entries else state.entries
    val chosen = remember(shownEntries, selection) { CalendarSelectionRules.chosen(shownEntries, selection) }
    var moving by rememberSaveable { mutableStateOf(false) }
    androidx.activity.compose.BackHandler(enabled = selecting) { vm.clearSelection() }
    // A question about the chosen entries goes when nothing is chosen any more.
    LaunchedEffect(selecting) { if (!selecting) moving = false }
    val found by attention.state.collectAsStateWithLifecycle()
    val snackbar = remember { SnackbarHostState() }
    val resources = LocalResources.current
    val locale = rememberLocale()
    val words = rememberWords()

    // Every time the screen comes up, also from the background: it refreshes the agenda, today and the zone.
    LifecycleResumeEffect(vm) {
        vm.load()
        attention.load()
        onPauseOrDispose { }
    }
    LaunchedEffect(attention) {
        attention.notices.collect { notice ->
            snackbar.currentSnackbarData?.dismiss()
            val result = snackbar.showSnackbar(
                notice.text,
                actionLabel = notice.undo?.let { resources.getString(R.string.att_undo) },
                duration = if (notice.undo != null) SnackbarDuration.Long else SnackbarDuration.Short,
            )
            if (result == SnackbarResult.ActionPerformed) notice.undo?.invoke()
        }
    }
    val tasksMode = mode == CalendarMode.TASKS
    // A change made from a finding (Move to today, Mark done, an Undo) or by the sync: the list follows.
    LaunchedEffect(found.at) { if (tasksMode && found.at > 0) vm.loadTasks(refreshing = false) }
    val findings = remember(found.findings, tasksMode) {
        AttentionRules.forPlace(found.findings, if (tasksMode) Place.Tasks else Place.Calendar)
    }
    // The box with the findings: opened by the sparkle, gone by itself when nothing is left to look at.
    var boxOpen by rememberSaveable(tasksMode) { mutableStateOf(false) }
    LaunchedEffect(findings.isEmpty()) { if (findings.isEmpty()) boxOpen = false }
    // A list keeps what is on screen when something is put above it: the box is brought into view.
    val tasksListState = androidx.compose.foundation.lazy.rememberLazyListState()
    LaunchedEffect(boxOpen, tasksMode) { if (boxOpen && tasksMode) tasksListState.animateScrollToItem(0) }
    ovh.kweb.mail.ui.ReselectToTop(ovh.kweb.mail.ui.Route.Calendar) {
        // The agenda goes to today (its own "top"); the tasks list to its first row.
        if (tasksMode) tasksListState.animateScrollToItem(0)
        else vm.listState.animateScrollToItem(AgendaRules.indexOfDay(vm.state.value.rows, vm.state.value.today) ?: 0)
    }
    val todayHeader = state.rows.any { it is AgendaRules.Row.Header && it.date == state.today }
    val runner = rememberFindingRunner(attention, attentionNav)
    val clock = rememberWordClock(found.at.takeIf { it > 0 } ?: (System.currentTimeMillis() / 1000))
    val attentionBox: @Composable () -> Unit = {
        AttentionBox(
            findings = findings,
            runner = runner,
            clock = clock,
            onClose = { boxOpen = false },
            onDismiss = attention::dismiss,
            onService = onService,
        )
    }
    var jumpOpen by rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(tasksMode) { if (tasksMode) jumpOpen = false }
    val datesWithEntries = remember(state.rows) { JumpRules.datesOfRows(state.rows) }
    if (jumpOpen && !tasksMode) {
        JumpDialog(
            selected = state.selected,
            today = state.today,
            locale = locale,
            known = datesWithEntries,
            load = vm::datesWithEntries,
            onToday = {
                jumpOpen = false
                vm.goToToday()
            },
            onPick = {
                jumpOpen = false
                vm.select(it)
            },
            onDismiss = { jumpOpen = false },
        )
    }
    val sparkle: ovh.kweb.mail.ui.attention.SparkleRunViewModel = viewModel()
    ovh.kweb.mail.ui.attention.SparkleEvents(sparkle, attention, snackbar, onOpenDraft = attentionNav.openCompose)
    LaunchedEffect(vm) {
        vm.undoNotices.collect { notice ->
            snackbar.currentSnackbarData?.dismiss()
            val result = snackbar.showSnackbar(
                notice.text,
                actionLabel = notice.undo?.let { resources.getString(R.string.att_undo) },
                duration = if (notice.undo != null) SnackbarDuration.Long else SnackbarDuration.Short,
            )
            if (result == SnackbarResult.ActionPerformed) notice.undo?.invoke()
        }
    }
    LaunchedEffect(vm) {
        vm.messages.collect {
            snackbar.currentSnackbarData?.dismiss()
            snackbar.showSnackbar(it.resolve(resources))
        }
    }
    LaunchedEffect(vm) {
        vm.scrollTo.collect { date ->
            AgendaRules.indexOfDay(vm.state.value.rows, date)?.let { vm.listState.animateScrollToItem(it) }
        }
    }

    deleteRequest?.let { request ->
        DeleteSelectedDialog(request, onDelete = vm::confirmDelete, onDismiss = vm::dismissDelete)
    }
    if (moving && selecting) {
        MoveDateDialog(
            today = state.today,
            onPick = {
                moving = false
                vm.moveSelected(it)
            },
            onDismiss = { moving = false },
        )
    }
    Scaffold(
        topBar = {
            Column(Modifier.background(MaterialTheme.colorScheme.background)) {
                androidx.compose.animation.Crossfade(targetState = selecting, animationSpec = androidx.compose.animation.core.tween(150), label = "top bar") { choosing ->
                    if (choosing) {
                        CalendarSelectionBar(
                            count = selection.size,
                            tasksOnly = CalendarSelectionRules.tasksOnly(chosen),
                            marksDone = CalendarSelectionRules.marksDone(chosen),
                            moveOffered = CalendarSelectionRules.moveOffered(chosen),
                            allSelected = CalendarSelectionRules.allSelected(shownEntries, selection, state.readOnlyIds),
                            busy = busy,
                            onClose = vm::clearSelection,
                            onDone = vm::markSelectedDone,
                            onMove = { moving = true },
                            onDelete = vm::requestDelete,
                            onSelectAll = vm::selectAll,
                        )
                    } else {
                        Column(Modifier.statusBarsPadding()) {
                TitleRow(
                    title = if (tasksMode) stringResource(R.string.cal_tasks_title) else WeekRules.title(state.selected, locale),
                    shortTitle = if (tasksMode) null else WeekRules.shortTitle(state.selected, locale),
                    todaySelected = state.selected == state.today,
                    onToday = vm::goToToday,
                    onTitle = { jumpOpen = true },
                    showToday = !tasksMode,
                    sparks = findings.size,
                    onSpark = {
                        boxOpen = !boxOpen
                        // The box sits under the Today header: bring it into view.
                        if (boxOpen && !tasksMode) vm.goToToday()
                    },
                )
                        }
                    }
                }
                // The chips sit above the week strip, so they stay put when the strip goes away in the Tasks view.
                ModeChips(mode, vm::setMode)
                if (!tasksMode) {
                    WeekStrip(
                        selected = state.selected,
                        today = state.today,
                        locale = locale,
                        withEntries = datesWithEntries,
                        onSelect = vm::select,
                        onWeek = vm::moveWeek,
                    )
                }
            }
        },
        bottomBar = bottomBar,
        snackbarHost = {
            Column {
                ovh.kweb.mail.ui.sending.SendingBars()
                SnackbarHost(snackbar)
                SnackbarHost(appSnackbar)
            }
        },
        floatingActionButton = {
            if (selecting) {
                // Nothing is added while entries are chosen.
            } else if (tasksMode) {
                ovh.kweb.mail.ui.list.KwebFab(
                    Icons.Filled.Add,
                    stringResource(R.string.cal_new_task),
                    onClick = {
                        val day = state.today.toString()
                        attentionNav.openEditor(Route.EditEvent(null, day, prefill = EventPrefill("", "${day}T00:00:00", allDay = true, isTask = true)))
                    },
                )
            } else {
                ovh.kweb.mail.ui.list.KwebFab(Icons.Filled.Add, stringResource(R.string.cal_new_entry), onClick = { onAddEvent(state.selected.toString()) })
            }
        },
        containerColor = MaterialTheme.colorScheme.background,
    ) { padding ->
        Column(Modifier.padding(padding).fillMaxSize()) {
            if (state.fromCache) NoticeBar(stringResource(R.string.cal_offline), error = false)
            if (state.failed && state.loaded) {
                NoticeBar(stringResource(R.string.cal_agenda_failed), error = true, action = stringResource(R.string.retry) to vm::refresh)
            }
            if (tasksMode) {
                TasksBody(
                    state = tasks,
                    today = state.today,
                    zone = state.zone,
                    onOpen = { onOpenEvent(it.eventId, it.recurrenceId) },
                    onToggle = vm::setTaskDone,
                    selection = selection,
                    readOnly = state.readOnlyIds,
                    onSelect = vm::toggleSelect,
                    onRefresh = { vm.loadTasks(refreshing = true) },
                    modifier = Modifier.weight(1f).fillMaxWidth(),
                    listState = tasksListState,
                    top = if (boxOpen && findings.isNotEmpty()) {
                        { item(key = "attention") { Box(Modifier.padding(top = 4.dp, bottom = 4.dp)) { attentionBox() } } }
                    } else {
                        null
                    },
                )
            } else PullToRefreshBox(
                isRefreshing = state.refreshing,
                onRefresh = vm::refresh,
                modifier = Modifier.weight(1f).fillMaxWidth(),
            ) {
                LazyColumn(
                    Modifier.fillMaxSize(),
                    state = vm.listState,
                    contentPadding = PaddingValues(bottom = 96.dp),
                ) {
                    // Under the Today header; at the top when today has no header (nothing on it).
                    if (boxOpen && findings.isNotEmpty() && !todayHeader) {
                        item(key = "attention") { Box(Modifier.padding(horizontal = 14.dp, vertical = 4.dp)) { attentionBox() } }
                    }
                    when {
                        !state.loaded && !state.failed -> item(key = "loading") { Centered { CircularProgressIndicator() } }
                        !state.loaded -> item(key = "failed") {
                            Centered {
                                Text(
                                    stringResource(R.string.cal_load_failed),
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    textAlign = TextAlign.Center,
                                )
                                TextButton(onClick = vm::refresh) { Text(stringResource(R.string.retry)) }
                            }
                        }
                        state.rows.isEmpty() -> item(key = "empty") {
                            ovh.kweb.mail.ui.list.EmptyNote(R.drawable.ic_calendar, stringResource(R.string.cal_empty), Modifier.fillParentMaxSize())
                        }
                        else -> items(state.rows, key = { row -> rowKey(row) }) { row ->
                            when (row) {
                                is AgendaRules.Row.Header -> Column {
                                    DayHeading(
                                        AgendaRules.heading(row.date, state.today, locale, stringResource(R.string.cal_today)).uppercase(locale),
                                    )
                                    if (boxOpen && findings.isNotEmpty() && row.date == state.today) {
                                        Box(Modifier.padding(horizontal = 14.dp, vertical = 4.dp)) { attentionBox() }
                                    }
                                    // While entries are chosen a tap is about them: the birthdays only stand there.
                                    BirthdayLines(row.birthdays, onOpen = if (selecting) null else onOpenContact)
                                }
                                is AgendaRules.Row.Entry -> EntryCard(
                                    entry = row.occurrence,
                                    continues = row.continues,
                                    // Tasks are tertiary; calendars take turns from the secondary container on, so the
                                    // add button (primary container) does not lie on a card of its own colour.
                                    tone = if (row.occurrence.isTask) 2 else (AgendaRules.tone(row.occurrence.calendarId, state.calendarIds) + 1) % AgendaRules.TONES,
                                    zone = state.zone,
                                    locale = locale,
                                    words = words,
                                    onOpen = {
                                        if (selecting) vm.toggleSelect(row.occurrence) else onOpenEvent(row.occurrence.eventId, row.occurrence.recurrenceId)
                                    },
                                    onToggleDone = if (selecting) null else { done -> vm.setTaskDone(row.occurrence, done) },
                                    onLongClick = if (CalendarSelectionRules.selectable(row.occurrence, state.readOnlyIds)) ({ vm.toggleSelect(row.occurrence) }) else null,
                                    selected = CalendarSelectionRules.key(row.occurrence) in selection,
                                )
                            }
                        }
                    }
                }
            }
        }
    }
}

private fun rowKey(row: AgendaRules.Row): String = when (row) {
    is AgendaRules.Row.Header -> "day/${row.date}"
    is AgendaRules.Row.Entry -> "entry/${row.key}"
}

/** Content in the middle of the list area, with room to pull down on. */
@Composable
private fun androidx.compose.foundation.lazy.LazyItemScope.Centered(content: @Composable () -> Unit) {
    Column(
        Modifier.fillParentMaxSize().padding(32.dp),
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) { content() }
}

@Composable
private fun TitleRow(title: String, shortTitle: String?, todaySelected: Boolean, onToday: () -> Unit, onTitle: () -> Unit, showToday: Boolean, sparks: Int, onSpark: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().padding(start = 24.dp, end = 4.dp, top = 8.dp, bottom = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Row(
            Modifier
                .weight(1f)
                .then(if (showToday) Modifier.clip(RoundedCornerShape(12.dp)).clickable(role = Role.Button, onClickLabel = stringResource(R.string.cal_jump_open), onClick = onTitle) else Modifier),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            // The whole month name when it fits, "Dec 2026" when it would be cut.
            val widthDp = androidx.compose.ui.platform.LocalConfiguration.current.screenWidthDp
            val textScale = androidx.compose.ui.platform.LocalDensity.current.fontScale
            var compact by remember(title, widthDp, textScale, sparks, showToday) { mutableStateOf(false) }
            Text(
                if (compact && shortTitle != null) shortTitle else title,
                modifier = Modifier.weight(1f, fill = false).semantics { heading(); contentDescription = title },
                style = if (sparks > 0) MaterialTheme.typography.titleLarge else MaterialTheme.typography.headlineSmall,
                maxLines = 1,
                onTextLayout = { if (it.hasVisualOverflow && shortTitle != null) compact = true },
                overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
            )
            if (showToday) {
                Icon(Icons.Filled.ArrowDropDown, contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
        SparkleButton(sparks, onSpark, modifier = Modifier.padding(end = 10.dp))
        if (showToday) {
            FilterChip(
                selected = todaySelected,
                onClick = onToday,
                label = { Text(stringResource(R.string.cal_today)) },
                shape = RoundedCornerShape(17.dp),
            )
        }
        SharePickerButton(PickKind.CALENDAR)
        // The account, as at the right end of the other tabs' field: it can be switched here too.
        AccountAvatarButton(Modifier.padding(start = 4.dp, end = 10.dp))
    }
}

/** Agenda and Tasks: the two views of the Calendar tab. */
@Composable
private fun ModeChips(mode: CalendarMode, onMode: (CalendarMode) -> Unit) {
    Row(Modifier.fillMaxWidth().padding(horizontal = 20.dp).padding(bottom = 8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        FilterChip(selected = mode == CalendarMode.AGENDA, onClick = { onMode(CalendarMode.AGENDA) }, label = { Text(stringResource(R.string.cal_chip_agenda)) }, shape = RoundedCornerShape(10.dp))
        FilterChip(selected = mode == CalendarMode.TASKS, onClick = { onMode(CalendarMode.TASKS) }, label = { Text(stringResource(R.string.cal_chip_tasks)) }, shape = RoundedCornerShape(10.dp))
    }
}

/** The seven days of the selected week. A swipe or the arrows change the week; today is the filled circle when it is selected, a ring otherwise. */
@Composable
private fun WeekStrip(selected: LocalDate, today: LocalDate, locale: Locale, withEntries: Set<LocalDate>, onSelect: (LocalDate) -> Unit, onWeek: (Int) -> Unit) {
    val first = remember(locale) { WeekRules.firstDayOfWeek(locale) }
    val days = WeekRules.days(selected, first)
    val threshold = with(LocalDensity.current) { 48.dp.toPx() }
    val rtl = LocalLayoutDirection.current == LayoutDirection.Rtl
    Row(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 12.dp)
            .padding(bottom = 10.dp)
            .pointerInput(rtl) {
                var total = 0f
                detectHorizontalDragGestures(
                    onDragStart = { total = 0f },
                    onDragEnd = {
                        if (abs(total) > threshold) onWeek(if ((total < 0) != rtl) 1 else -1)
                    },
                    onDragCancel = { total = 0f },
                    onHorizontalDrag = { _, amount -> total += amount },
                )
            },
    ) {
        for (day in days) {
            DayCell(day, isSelected = day == selected, isToday = day == today, hasEntries = day in withEntries, locale = locale, onClick = { onSelect(day) }, modifier = Modifier.weight(1f))
        }
    }
}

@Composable
private fun DayCell(day: LocalDate, isSelected: Boolean, isToday: Boolean, hasEntries: Boolean, locale: Locale, onClick: () -> Unit, modifier: Modifier) {
    val colors = MaterialTheme.colorScheme
    val description = dayDescription(day, isSelected, isToday, hasEntries, locale)
    Column(
        modifier.clickable(role = Role.Button, onClick = onClick).semantics(mergeDescendants = true) {
            contentDescription = description
            selected = isSelected
        },
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Text(WeekRules.initial(day.dayOfWeek, locale), style = MaterialTheme.typography.labelSmall, color = colors.onSurfaceVariant)
        Box(
            Modifier
                .size(36.dp)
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

/** What a screen reader says for a day: the full date with its year, then "today", "selected" and "has entries" where they apply. */
@Composable
internal fun dayDescription(day: LocalDate, isSelected: Boolean, isToday: Boolean, hasEntries: Boolean, locale: Locale): String {
    val date = remember(day, locale) { JumpRules.fullDate(day, locale) }
    val parts = listOfNotNull(
        date,
        if (isToday) stringResource(R.string.cal_today) else null,
        if (isSelected) stringResource(R.string.cal_day_selected) else null,
        if (hasEntries) stringResource(R.string.cal_day_has_entries) else null,
    )
    return parts.joinToString(", ")
}

/** The small dot under a day that has entries; the space stays when it has none, so the strip does not jump. */
@Composable
internal fun EntryDot(visible: Boolean) {
    Box(Modifier.size(5.dp).then(if (visible) Modifier.clip(CircleShape).background(MaterialTheme.colorScheme.primary) else Modifier))
}

@Composable
internal fun DayHeading(text: String) {
    Text(
        text,
        modifier = Modifier.fillMaxWidth().padding(start = 20.dp, end = 20.dp, top = 12.dp, bottom = 4.dp).semantics { heading() },
        style = MaterialTheme.typography.labelMedium,
        fontWeight = FontWeight.Bold,
        letterSpacing = 0.7.sp,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
}

/** An entry: its title, a line with time, place and "Invitation", in the container of its calendar. A task has a round box. */
@Composable
internal fun EntryCard(
    entry: Occurrence,
    continues: Boolean,
    tone: Int,
    zone: ZoneId,
    locale: Locale,
    words: Words,
    onOpen: () -> Unit,
    /** Null where a task cannot be ticked (a shared calendar): its box is only drawn. */
    onToggleDone: ((Boolean) -> Unit)?,
    /** A long press chooses the entry; null where entries cannot be chosen. */
    onLongClick: (() -> Unit)? = null,
    /** The entry is among the chosen ones: it gets a border and a check. */
    selected: Boolean = false,
) {
    val haptic = androidx.compose.ui.platform.LocalHapticFeedback.current
    val longClick: (() -> Unit)? = onLongClick?.let { act -> { haptic.performHapticFeedback(androidx.compose.ui.hapticfeedback.HapticFeedbackType.LongPress); act() } }
    val (container, content) = toneColors(tone)
    val span = remember(entry, zone) { Span.ofOccurrence(entry.startsAt, entry.endsAt, entry.allDay, entry.isTask, zone) }
    val continuesWord = stringResource(R.string.cal_continues)
    val line = remember(entry, span, locale, continues) {
        if (continues) {
            listOfNotNull(continuesWord, entry.location.trim().ifEmpty { null }).joinToString(" · ")
        } else {
            EventWording.agendaLine(span, entry.location, EventWording.needsAnswer(entry.myStatus), locale, words)
        }
    }
    val title = entry.title.ifBlank { stringResource(R.string.cal_untitled) }
    Row(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 14.dp, vertical = 3.dp)
            .clip(RoundedCornerShape(20.dp))
            .background(container)
            .then(if (selected) Modifier.border(selectedBorder(MaterialTheme.colorScheme), RoundedCornerShape(20.dp)) else Modifier)
            .combinedClickable(onClick = onOpen, onLongClick = longClick, onLongClickLabel = if (longClick != null) stringResource(R.string.selection_select) else null)
            .semantics { this.selected = selected }
            .padding(start = if (entry.isTask) 6.dp else 14.dp, end = 14.dp, top = 10.dp, bottom = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (entry.isTask) {
            TaskBox(
                done = entry.isDone,
                title = title,
                color = content,
                checkColor = container,
                onToggle = onToggleDone?.let { toggle -> { toggle(!entry.isDone) } },
            )
        }
        Column(Modifier.weight(1f)) {
            Text(
                title,
                color = content,
                style = MaterialTheme.typography.bodyMedium,
                fontWeight = FontWeight.Bold,
                textDecoration = if (entry.isTask && entry.isDone) TextDecoration.LineThrough else null,
            )
            if (line.isNotEmpty()) {
                Text(line, color = content.copy(alpha = 0.8f), style = MaterialTheme.typography.bodySmall)
            }
        }
        if (selected) {
            Icon(Icons.Filled.Check, contentDescription = null, tint = content, modifier = Modifier.padding(start = 8.dp).size(20.dp))
        }
    }
}

/** The round check box of a task. */
@Composable
internal fun TaskBox(done: Boolean, title: String, color: Color, checkColor: Color, onToggle: (() -> Unit)?) {
    // One checkbox node: the task's title as its name and done or not as its state; with no way to change it (a task of
    // a shared or read-only calendar) it is the same node, disabled, and offers no "mark done".
    Box(
        Modifier
            .size(44.dp)
            .clip(CircleShape)
            .toggleable(value = done, enabled = onToggle != null, role = Role.Checkbox, onValueChange = { onToggle?.invoke() })
            .semantics { contentDescription = title },
        contentAlignment = Alignment.Center,
    ) {
        Box(
            Modifier
                .size(22.dp)
                .clip(CircleShape)
                .then(if (done) Modifier.background(color) else Modifier.border(BorderStroke(2.dp, color), CircleShape)),
            contentAlignment = Alignment.Center,
        ) {
            if (done) {
                Icon(Icons.Filled.Check, contentDescription = null, tint = checkColor, modifier = Modifier.size(16.dp))
            }
        }
    }
}
