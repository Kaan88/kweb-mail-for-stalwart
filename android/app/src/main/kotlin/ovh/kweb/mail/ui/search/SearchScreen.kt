package ovh.kweb.mail.ui.search

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.clickable
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.Close
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import ovh.kweb.mail.R
import ovh.kweb.mail.ui.list.Groups
import ovh.kweb.mail.ui.list.MailRow
import ovh.kweb.mail.ui.list.folderName
import ovh.kweb.mail.ui.mailextras.LabelRules
import ovh.kweb.mail.ui.mailextras.messageRowContent

/** Search over all mail, or over the folder it was opened from. Results are single messages; a tap opens the message in its thread. */
@Composable
fun SearchScreen(onBack: () -> Unit, onOpen: (threadId: String, messageId: String) -> Unit, vm: SearchViewModel = viewModel()) {
    val state by vm.state.collectAsStateWithLifecycle()
    val focus = remember { FocusRequester() }
    val focusManager = LocalFocusManager.current
    // Only on the first open with nothing typed: not after a recent search, a return from a result or a back preview.
    LaunchedEffect(Unit) {
        if (!vm.focusAsked && state.query.isEmpty()) {
            vm.focusAsked = true
            runCatching { focus.requestFocus() }
        }
    }
    // The field keeps its own cursor and composing text; it is set here only where the words come from
    // outside (a recent search, the clear button), with the cursor at the end.
    var field by remember { mutableStateOf(TextFieldValue(state.query, TextRange(state.query.length))) }
    val snackbar = remember { SnackbarHostState() }
    val folderGone = stringResource(R.string.search_folder_gone)
    LaunchedEffect(state.scopeDropped) {
        if (state.scopeDropped) {
            vm.scopeDroppedShown()
            snackbar.showSnackbar(folderGone)
        }
    }

    // A Surface, so the text inside takes onBackground (a bare Column would leave it black in the dark theme).
    Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background, contentColor = MaterialTheme.colorScheme.onBackground) {
    Box(Modifier.fillMaxSize()) {
    Column(Modifier.fillMaxSize()) {
        Surface(
            color = MaterialTheme.colorScheme.surfaceContainerHigh,
            shape = CircleShape,
            modifier = Modifier.statusBarsPadding().padding(horizontal = 14.dp, vertical = 8.dp).fillMaxWidth(),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                IconButton(onClick = onBack) {
                    Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = stringResource(R.string.back))
                }
                TextField(
                    value = field,
                    onValueChange = {
                        val changed = it.text != field.text
                        field = it
                        if (changed) vm.onQueryChange(it.text)
                    },
                    modifier = Modifier.weight(1f).focusRequester(focus),
                    placeholder = { Text(stringResource(R.string.search_hint)) },
                    singleLine = true,
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                    keyboardActions = KeyboardActions(onSearch = {
                        vm.remember(state.query)
                        focusManager.clearFocus()
                    }),
                    colors = TextFieldDefaults.colors(
                        focusedContainerColor = Color.Transparent,
                        unfocusedContainerColor = Color.Transparent,
                        focusedIndicatorColor = Color.Transparent,
                        unfocusedIndicatorColor = Color.Transparent,
                    ),
                )
                if (state.query.isNotEmpty()) {
                    IconButton(onClick = {
                        field = TextFieldValue("")
                        vm.onQueryChange("")
                    }) {
                        Icon(Icons.Filled.Close, contentDescription = stringResource(R.string.search_clear))
                    }
                }
            }
        }
        FilterRow(state, vm::setFilters)
        when (val results = state.results) {
            SearchResults.Idle ->
                if (state.query.isEmpty() && state.recents.isNotEmpty()) {
                    Recents(
                        state.recents,
                        onPick = {
                            field = TextFieldValue(it, TextRange(it.length))
                            focusManager.clearFocus()
                            vm.onQueryChange(it)
                        },
                        onForget = vm::forgetRecent,
                    )
                } else {
                    Note(stringResource(R.string.search_idle))
                }
            SearchResults.Searching -> Box(Modifier.fillMaxSize().padding(32.dp), contentAlignment = Alignment.TopCenter) {
                CircularProgressIndicator()
            }
            SearchResults.Failed -> Note(stringResource(R.string.search_failed))
            is SearchResults.Found -> Found(
                results,
                state,
                vm,
                onScroll = { focusManager.clearFocus() },
                onOpen = { threadId, messageId ->
                    vm.remember(state.query)
                    onOpen(threadId, messageId)
                },
            )
        }
    }
    SnackbarHost(snackbar, Modifier.align(Alignment.BottomCenter).navigationBarsPadding())
    }
    }
}

/** The chips under the field: where to look (all mail or the folder), then the narrowing ones. */
@Composable
private fun FilterRow(state: SearchState, onChange: (SearchFilters) -> Unit) {
    val filters = state.filters
    var askFrom by remember { mutableStateOf(false) }
    var dateMenu by remember { mutableStateOf(false) }
    val folder = state.folder
    Row(Modifier.fillMaxWidth().padding(start = 14.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
    // Where to look stays in view whatever the narrowing chips do; they scroll beside it.
    FilterChip(
        selected = !SearchRules.scopedToFolder(filters, state.scope),
        onClick = { onChange(filters.copy(thisFolder = false)) },
        label = { Text(stringResource(R.string.search_scope_all)) },
    )
    if (folder != null) {
        FilterChip(
            selected = SearchRules.scopedToFolder(filters, state.scope),
            onClick = { onChange(filters.copy(thisFolder = true)) },
            label = { Text(stringResource(R.string.search_scope_folder, folderName(folder)), maxLines = 1) },
        )
    }
    LazyRow(
        Modifier.weight(1f),
        contentPadding = PaddingValues(end = 14.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        item(key = "from") {
            FilterChip(
                selected = filters.from.isNotBlank(),
                onClick = { askFrom = true },
                label = {
                    Text(
                        if (filters.from.isBlank()) stringResource(R.string.search_chip_from)
                        else stringResource(R.string.search_chip_from_value, filters.from.trim()),
                        maxLines = 1,
                    )
                },
            )
        }
        item(key = "attachment") {
            FilterChip(
                selected = filters.hasAttachment,
                onClick = { onChange(filters.copy(hasAttachment = !filters.hasAttachment)) },
                label = { Text(stringResource(R.string.search_chip_attachment)) },
            )
        }
        item(key = "date") {
            Box {
                FilterChip(
                    selected = filters.date != DateRange.ANY,
                    onClick = { dateMenu = true },
                    label = { Text(dateLabel(if (filters.date == DateRange.ANY) null else filters.date)) },
                )
                DropdownMenu(expanded = dateMenu, onDismissRequest = { dateMenu = false }) {
                    DateRange.entries.forEach { range ->
                        DropdownMenuItem(
                            text = { Text(dateLabel(range)) },
                            onClick = {
                                dateMenu = false
                                onChange(filters.copy(date = range))
                            },
                        )
                    }
                }
            }
        }
        item(key = "unread") {
            FilterChip(
                selected = filters.unreadOnly,
                onClick = { onChange(filters.copy(unreadOnly = !filters.unreadOnly)) },
                label = { Text(stringResource(R.string.search_chip_unread)) },
            )
        }
    }
    }
    if (askFrom) {
        var text by remember { mutableStateOf(filters.from) }
        AlertDialog(
            onDismissRequest = { askFrom = false },
            title = { Text(stringResource(R.string.search_from_title)) },
            text = {
                TextField(
                    value = text,
                    onValueChange = { text = it },
                    label = { Text(stringResource(R.string.search_from_label)) },
                    supportingText = { Text(stringResource(R.string.search_from_support)) },
                    singleLine = true,
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                    keyboardActions = KeyboardActions(onDone = {
                        askFrom = false
                        onChange(filters.copy(from = text.trim()))
                    }),
                )
            },
            confirmButton = {
                TextButton(onClick = {
                    askFrom = false
                    onChange(filters.copy(from = text.trim()))
                }) { Text(stringResource(R.string.search_from_set)) }
            },
            dismissButton = { TextButton(onClick = { askFrom = false }) { Text(stringResource(R.string.cancel)) } },
        )
    }
}

@Composable
private fun dateLabel(range: DateRange?): String = when (range) {
    null -> stringResource(R.string.search_date_any)
    DateRange.ANY -> stringResource(R.string.search_date_any)
    DateRange.WEEK -> stringResource(R.string.search_date_week)
    DateRange.MONTH -> stringResource(R.string.search_date_month)
    DateRange.YEAR -> stringResource(R.string.search_date_year)
}

/** The last searches, shown while the field is empty. */
@Composable
private fun Recents(recents: List<String>, onPick: (String) -> Unit, onForget: (String?) -> Unit) {
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(start = 14.dp, end = 14.dp, top = 8.dp, bottom = 16.dp)) {
        item(key = "recent-header") {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Text(
                    stringResource(R.string.search_recent_title),
                    modifier = Modifier.weight(1f),
                    style = MaterialTheme.typography.titleSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                TextButton(onClick = { onForget(null) }) { Text(stringResource(R.string.search_recent_clear)) }
            }
        }
        itemsIndexed(recents, key = { _, q -> "recent:$q" }) { _, query ->
            Row(Modifier.fillMaxWidth().clickable { onPick(query) }, verticalAlignment = Alignment.CenterVertically) {
                Icon(painterResource(R.drawable.ic_history), contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
                Text(query, modifier = Modifier.weight(1f).padding(horizontal = 14.dp, vertical = 12.dp), maxLines = 1)
                IconButton(onClick = { onForget(query) }) {
                    Icon(Icons.Filled.Close, contentDescription = stringResource(R.string.search_recent_remove))
                }
            }
        }
    }
}

@Composable
private fun Found(
    results: SearchResults.Found,
    state: SearchState,
    vm: SearchViewModel,
    onScroll: () -> Unit,
    onOpen: (String, String) -> Unit,
) {
    val snippets by vm.snippets.state.collectAsStateWithLifecycle()
    val labels by vm.labels.state.collectAsStateWithLifecycle()
    val names = state.mailboxes.associate { it.id to folderName(it) }
    val showFolder = SearchRules.showFolderOnRows(state.filters, state.scope)
    val listState = rememberLazyListState()
    // Scrolling the results puts the keyboard away, so it does not cover them.
    LaunchedEffect(listState.isScrollInProgress) { if (listState.isScrollInProgress) onScroll() }
    Column(Modifier.fillMaxSize()) {
        if (results.fromCache) {
            Surface(
                color = MaterialTheme.colorScheme.secondaryContainer,
                shape = RoundedCornerShape(14.dp),
                modifier = Modifier.padding(start = 14.dp, end = 14.dp, top = 8.dp, bottom = 8.dp).fillMaxWidth(),
            ) {
                Text(
                    stringResource(R.string.search_offline),
                    modifier = Modifier.padding(horizontal = 14.dp, vertical = 10.dp),
                    color = MaterialTheme.colorScheme.onSecondaryContainer,
                    style = MaterialTheme.typography.bodyMedium,
                )
            }
        }
        if (results.messages.isEmpty()) {
            Empty(state, vm)
        } else {
            LazyColumn(
                Modifier.fillMaxSize(),
                state = listState,
                contentPadding = PaddingValues(start = 12.dp, end = 12.dp, top = 8.dp, bottom = 16.dp),
                verticalArrangement = Arrangement.spacedBy(3.dp),
            ) {
                itemsIndexed(results.messages, key = { _, message -> message.id }) { index, message ->
                    val where = SearchRules.folderNames(message.mailboxIds, names).joinToString(", ")
                    MailRow(
                        messageRowContent(
                            message,
                            LabelRules.namesOf(labels.byMessage[message.id], labels.labels),
                            snippets.byMessage[message.id],
                            results.contactNames,
                        ).copy(folder = if (showFolder) where.ifEmpty { null } else null),
                        onClick = { onOpen(message.threadId, message.id) },
                        shape = Groups.shape(index, results.messages.size),
                    )
                }
            }
        }
    }
}

/** Nothing was found: say where it looked, and offer the one step that widens it. */
@Composable
private fun Empty(state: SearchState, vm: SearchViewModel) {
    val kind = SearchRules.emptyKind(state.filters, state.scope)
    Column(Modifier.fillMaxSize().padding(32.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        val text = when (kind) {
            EmptyKind.PLAIN -> stringResource(R.string.search_none)
            EmptyKind.IN_FOLDER -> stringResource(R.string.search_none_in_folder, state.folder?.let { folderName(it) }.orEmpty())
            EmptyKind.FILTERED -> if (SearchRules.scopedToFolder(state.filters, state.scope) && state.folder != null) {
                stringResource(R.string.search_none_filtered_in_folder, folderName(state.folder))
            } else {
                stringResource(R.string.search_none_filtered)
            }
        }
        Text(text, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyLarge)
        if (kind == EmptyKind.FILTERED) {
            TextButton(onClick = { vm.setFilters(SearchFilters(thisFolder = state.filters.thisFolder)) }) {
                Text(stringResource(R.string.search_clear_filters))
            }
        }
        if (SearchRules.scopedToFolder(state.filters, state.scope)) {
            TextButton(onClick = { vm.setFilters(state.filters.copy(thisFolder = false)) }) {
                Text(stringResource(R.string.search_all_mail_button))
            }
        }
    }
}

@Composable
private fun Note(text: String) {
    Box(Modifier.fillMaxSize().padding(32.dp), contentAlignment = Alignment.TopCenter) {
        Text(text, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyLarge)
    }
}
