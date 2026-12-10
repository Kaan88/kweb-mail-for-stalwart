package ovh.kweb.mail.ui.files

import android.content.ActivityNotFoundException
import android.content.Intent
import android.webkit.MimeTypeMap
import androidx.activity.compose.BackHandler
import androidx.activity.compose.LocalActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.Crossfade
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyItemScope
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Edit
import androidx.compose.material.icons.filled.Share
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Search
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FloatingActionButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.core.content.FileProvider
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.repeatOnLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import java.time.ZoneId
import kotlinx.coroutines.launch
import ovh.kweb.mail.R
import ovh.kweb.mail.ui.account.rememberCopier
import ovh.kweb.mail.ui.accounts.AccountAvatarButton
import ovh.kweb.mail.ui.contacts.SearchPill
import ovh.kweb.mail.ui.calendar.NoticeBar
import ovh.kweb.mail.ui.calendar.rememberLocale
import ovh.kweb.mail.ui.list.Groups
import ovh.kweb.mail.ui.sharing.LocalOpenShare
import ovh.kweb.mail.ui.sharing.ShareRules
import uniffi.kweb_core.ShareKind
import uniffi.kweb_core.FileEntry
import uniffi.kweb_core.FileKind
import uniffi.kweb_core.FileSpace

/** The words for a space: the user's own storage is "My files", the others are named by the owner's address. */
@Composable
internal fun spaceLabel(space: FileSpace): String = if (space.accountId == null) stringResource(R.string.files_my) else space.name

/**
 * The Files root: the folders and files of the server's file storage as grouped rows, with the bottom bar.
 * Back goes up a folder before it leaves the screen.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun FilesScreen(bottomBar: @Composable () -> Unit, appSnackbar: SnackbarHostState, vm: FilesViewModel = viewModel()) {
    val c = vm.controller
    val state by c.state.collectAsStateWithLifecycle()
    val context = LocalContext.current
    val resources = LocalResources.current
    val locale = rememberLocale()
    val sizeUnits = SizeUnits(
        stringResource(R.string.files_unit_b),
        stringResource(R.string.files_unit_kb),
        stringResource(R.string.files_unit_mb),
        stringResource(R.string.files_unit_gb),
        stringResource(R.string.files_unit_tb),
    )
    val activity = LocalActivity.current
    val scope = rememberCoroutineScope()

    LifecycleResumeEffect(c) {
        c.onShown()
        onPauseOrDispose { }
    }
    // Leaving for another screen for good (not a rotation) closes the "Opening" window: the file must not pop up later.
    DisposableEffect(c) { onDispose { if (activity?.isChangingConfigurations != true) c.cancelOpening() } }

    // A public link is a secret: marked sensitive so the system does not show it in the clipboard preview.
    val copyLink = rememberCopier(sensitive = true) {}
    val shareLink: (String) -> Unit = { url ->
        val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, url)
        try {
            context.startActivity(Intent.createChooser(send, null))
        } catch (_: ActivityNotFoundException) {
            scope.launch { appSnackbar.showSnackbar(resources.getString(R.string.files_link_no_app)) }
        }
    }

    val saver = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("*/*")) { target ->
        if (target == null) c.cancelSave() else c.save(target.toString())
    }
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
        if (uris.isNotEmpty()) c.upload(uris.map { it.toString() })
    }

    // Events are taken only while the screen is on show: a viewer cannot be started from the background, so a
    // file that arrives meanwhile waits in the channel until the user is back.
    val lifecycle = androidx.lifecycle.compose.LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(c, lifecycle) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            c.events.collect { event ->
                when (event) {
                    is FilesEvent.Say -> scope.launch { appSnackbar.showSnackbar(event.message.resolve(resources)) }
                    is FilesEvent.View -> {
                        val uri = FileProvider.getUriForFile(context, "${context.packageName}.files", event.file)
                        var type = event.mediaType
                        if (type == "application/octet-stream") {
                            val extension = event.file.name.substringAfterLast('.', "").lowercase()
                            type = MimeTypeMap.getSingleton().getMimeTypeFromExtension(extension) ?: type
                        }
                        val intent = Intent(Intent.ACTION_VIEW)
                            .setDataAndType(uri, type)
                            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                        try {
                            context.startActivity(intent)
                        } catch (_: ActivityNotFoundException) {
                            scope.launch { appSnackbar.showSnackbar(resources.getString(R.string.files_no_app)) }
                        }
                    }
                    is FilesEvent.TooLarge -> scope.launch {
                        appSnackbar.showSnackbar(
                            resources.getString(
                                R.string.files_too_large,
                                event.name,
                                FileRules.sizeText(event.size.toULong(), locale, sizeUnits),
                                FileRules.sizeText(event.limit, locale, sizeUnits),
                            ),
                        )
                    }
                    is FilesEvent.CopyLink -> copyLink(event.url)
                    is FilesEvent.Unreadable -> scope.launch { appSnackbar.showSnackbar(resources.getString(R.string.files_unreadable, event.name)) }
                    is FilesEvent.UploadDone -> {
                        val done = event.tally.uploaded
                        val text = if (done == event.total) {
                            resources.getQuantityString(R.plurals.files_upload_done, done, done)
                        } else {
                            resources.getString(R.string.files_upload_summary, done, event.total)
                        }
                        scope.launch { appSnackbar.showSnackbar(text) }
                    }
                }
            }
        }
    }

    // Back closes the search, then goes up a folder; at the top it is the app's.
    BackHandler(enabled = state.query != null) { c.closeSearch() }
    BackHandler(enabled = state.query == null && state.canGoUp) { c.up() }
    // Registered last, so it is asked first: Back lets go of the chosen entries before anything else.
    BackHandler(enabled = state.selecting) { c.clearSelection() }

    val zone = remember { ZoneId.systemDefault() }
    val menuAdd = remember { mutableStateOf(false) }

    Scaffold(
        topBar = {
            Crossfade(targetState = state.selecting, animationSpec = tween(150), label = "files top bar") { choosing ->
                if (choosing) FilesSelectionBar(state, c) else FilesTopBar(state, c)
            }
        },
        bottomBar = bottomBar,
        snackbarHost = {
            androidx.compose.foundation.layout.Column {
                ovh.kweb.mail.ui.sending.SendingBars()
                SnackbarHost(appSnackbar)
            }
        },
        floatingActionButton = {
            if (state.mayAdd && !state.selecting) {
                Box {
                    ovh.kweb.mail.ui.list.KwebFab(Icons.Filled.Add, stringResource(R.string.files_add), onClick = { menuAdd.value = true })
                    DropdownMenu(expanded = menuAdd.value, onDismissRequest = { menuAdd.value = false }) {
                        DropdownMenuItem(
                            text = { Text(stringResource(R.string.files_upload)) },
                            leadingIcon = { Icon(painterResource(R.drawable.ic_attachment), contentDescription = null) },
                            onClick = {
                                menuAdd.value = false
                                picker.launch(arrayOf("*/*"))
                            },
                        )
                        DropdownMenuItem(
                            text = { Text(stringResource(R.string.files_new_folder)) },
                            leadingIcon = { Icon(painterResource(R.drawable.ic_folder), contentDescription = null) },
                            onClick = {
                                menuAdd.value = false
                                c.askNewFolder()
                            },
                        )
                    }
                }
            }
        },
        containerColor = MaterialTheme.colorScheme.background,
    ) { padding ->
        Column(Modifier.padding(padding).fillMaxSize()) {
            state.upload?.let { UploadBar(it, onStop = c::stopUpload) }
            val space = state.space
            if (state.query == null && space != null && state.trail.isNotEmpty() && state.trailConfirmed) {
                // Each part is a place to go back to; the last one is where the user is. The line scrolls sideways, showing its end.
                val crumbs = FileRules.crumbs(spaceLabel(space), state.trail)
                val crumbScroll = rememberScrollState()
                LaunchedEffect(crumbs.size) { crumbScroll.scrollTo(crumbScroll.maxValue) }
                Row(
                    Modifier.fillMaxWidth().horizontalScroll(crumbScroll).padding(horizontal = 24.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    crumbs.forEachIndexed { i, crumb ->
                        val last = i == crumbs.lastIndex
                        Text(
                            crumb.label,
                            modifier = (if (last) Modifier.semantics { selected = true }
                            else Modifier.clickable(role = Role.Button) { c.goToDepth(crumb.depth) })
                                .heightIn(min = 48.dp)
                                .wrapContentHeight(Alignment.CenterVertically),
                            style = MaterialTheme.typography.labelLarge,
                            color = if (last) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.onSurfaceVariant,
                            maxLines = 1,
                        )
                        if (!last) {
                            Text(
                                " / ",
                                style = MaterialTheme.typography.labelLarge,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                modifier = Modifier.clearAndSetSemantics { },
                            )
                        }
                    }
                }
            }
            Body(
                state = state,
                c = c,
                zone = zone,
                locale = locale,
                sizeUnits = sizeUnits,
                onAction = { entry, action ->
                    when (action) {
                        RowAction.Open -> c.open(entry)
                        RowAction.Save -> {
                            c.pendingSave = entry
                            saver.launch(entry.name)
                        }
                        RowAction.Rename -> c.askRename(entry)
                        RowAction.Move -> c.askMove(entry)
                        RowAction.PublicLink -> c.askPublicLinks(entry)
                        RowAction.Delete -> c.askDelete(entry)
                    }
                },
            )
        }
    }
    FilesDialogHost(state, c, onCopyLink = copyLink, onShareLink = shareLink)
}

/** The head of Files: the same rounded field as the Inbox and Contacts, with the account at its right end. */
@Composable
private fun FilesTopBar(state: FilesState, c: FilesController) {
    val query = state.query
    Column(Modifier.background(MaterialTheme.colorScheme.background).statusBarsPadding()) {
        if (query != null) {
            SearchPill(
                initial = query,
                onChange = c::setQuery,
                autoFocus = true,
                label = stringResource(R.string.files_search),
                leading = {
                    IconButton(onClick = c::closeSearch) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = stringResource(R.string.files_search_close))
                    }
                },
                trailing = { AccountAvatarButton() },
            )
        } else {
            SearchPill(
                initial = "",
                onChange = {},
                label = stringResource(R.string.files_search),
                // A folder below the top has its way up in the field, where the search icon is.
                leading = if (state.canGoUp) {
                    {
                        IconButton(onClick = c::up) {
                            Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = stringResource(R.string.files_up))
                        }
                    }
                } else {
                    null
                },
                onTap = { if (state.space != null) c.openSearch() },
                trailing = { AccountAvatarButton() },
            )
        }
    }
}

@Composable
private fun SearchField(text: String, onChange: (String) -> Unit) {
    val colors = MaterialTheme.colorScheme
    val focus = remember { FocusRequester() }
    val label = stringResource(R.string.files_search)
    LaunchedEffect(Unit) { focus.requestFocus() }
    Box(contentAlignment = Alignment.CenterStart) {
        if (text.isEmpty()) Text(label, color = colors.onSurfaceVariant, style = MaterialTheme.typography.bodyLarge, maxLines = 1)
        BasicTextField(
            value = text,
            onValueChange = onChange,
            singleLine = true,
            textStyle = MaterialTheme.typography.bodyLarge.copy(color = colors.onSurface),
            cursorBrush = SolidColor(colors.primary),
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
            keyboardActions = KeyboardActions(onSearch = { onChange(text) }),
            modifier = Modifier.fillMaxWidth().focusRequester(focus).semantics { contentDescription = label },
        )
    }
}

@Composable
private fun UploadBar(upload: UploadState, onStop: () -> Unit) {
    val colors = MaterialTheme.colorScheme
    Column(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 14.dp, vertical = 4.dp)
            .clip(MaterialTheme.shapes.large)
            .background(colors.secondaryContainer)
            .padding(start = 16.dp, end = 8.dp, top = 8.dp, bottom = 10.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text(
                    stringResource(R.string.files_uploading, upload.position, upload.total),
                    color = colors.onSecondaryContainer,
                    style = MaterialTheme.typography.labelLarge,
                )
                val second = if (upload.stopping) stringResource(R.string.files_stopping) else upload.name
                if (second.isNotEmpty()) {
                    Text(second, color = colors.onSecondaryContainer, style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
            TextButton(onClick = onStop, enabled = !upload.stopping) { Text(stringResource(R.string.files_stop), color = colors.onSecondaryContainer) }
        }
        LinearProgressIndicator(Modifier.fillMaxWidth().padding(end = 8.dp, top = 4.dp))
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun Body(
    state: FilesState,
    c: FilesController,
    zone: ZoneId,
    locale: java.util.Locale,
    sizeUnits: SizeUnits,
    onAction: (FileEntry, RowAction) -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    val resources = LocalResources.current
    val query = state.query
    val spaces = state.spaces
    // A tap on the Files tab while it is shown takes whichever list is on screen back to its top.
    val searchList = androidx.compose.foundation.lazy.rememberLazyListState()
    val spacesList = androidx.compose.foundation.lazy.rememberLazyListState()
    val folderList = androidx.compose.foundation.lazy.rememberLazyListState()
    // Only the list that is on screen: scrolling one that was never laid out would wait for ever and block later taps.
    ovh.kweb.mail.ui.ReselectToTop(ovh.kweb.mail.ui.Route.Files) {
        when {
            query != null -> searchList.animateScrollToItem(0)
            spaces == null || spaces.isEmpty() -> Unit
            state.space == null -> spacesList.animateScrollToItem(0)
            else -> folderList.animateScrollToItem(0)
        }
    }
    when {
        // Searching: the answer to the typed text.
        query != null -> {
            val results = state.results
            LazyColumn(Modifier.fillMaxSize(), state = searchList, contentPadding = PaddingValues(bottom = 96.dp)) {
                when {
                    state.searchError != null -> item(key = "error") {
                        Centered {
                            Text(state.searchError.resolve(resources), color = colors.onSurfaceVariant, textAlign = TextAlign.Center)
                            TextButton(onClick = { c.setQuery(query) }) { Text(stringResource(R.string.retry)) }
                        }
                    }
                    state.searching && results == null -> item(key = "loading") { Centered { CircularProgressIndicator() } }
                    results == null -> item(key = "hint") { Centered { Hint(stringResource(R.string.files_search_hint)) } }
                    results.isEmpty() -> item(key = "none") { Centered { Hint(stringResource(R.string.files_search_none)) } }
                    else -> itemsIndexed(results, key = { _, e -> "r/${e.id}" }) { index, entry ->
                        val where = entry.parentId?.let { state.folderNames[it] }?.let { resources.getString(R.string.files_in_folder, it) }
                        EntryRow(entry, index, results.size, subtitle = listOfNotNull(FileRules.subtitle(entry, zone, locale, sizeUnits).ifEmpty { null }, where).joinToString(" · "), state.publicLinkLimits != null, onAction, state.selecting, entry.id in state.selection, c::toggleSelected)
                    }
                }
            }
        }
        spaces == null -> {
            if (state.error != null) FailedBlock(state.error.resolve(resources), onRetry = c::refresh) else Box(Modifier.fillMaxSize(), Alignment.Center) { CircularProgressIndicator() }
        }
        spaces.isEmpty() -> Box(Modifier.fillMaxSize().padding(32.dp), Alignment.Center) { Hint(stringResource(R.string.files_no_storage)) }
        state.space == null -> LazyColumn(Modifier.fillMaxSize(), state = spacesList, contentPadding = PaddingValues(top = 8.dp, bottom = 96.dp)) {
            itemsIndexed(spaces, key = { _, s -> "s/${s.accountId}" }) { index, space ->
                GroupRow(
                    index,
                    spaces.size,
                    onClick = { c.selectSpace(space) },
                    icon = if (space.accountId == null) FileIcon.Folder else FileIcon.Other,
                    shared = space.accountId != null,
                    title = spaceLabel(space),
                    subtitle = if (space.accountId == null) "" else stringResource(R.string.files_shared_with_you),
                )
            }
        }
        else -> {
            val listing = state.listing
            Column(Modifier.fillMaxSize()) {
                if (state.error != null && listing != null) {
                    NoticeBar(state.error.resolve(resources), error = true, action = stringResource(R.string.retry) to c::refresh)
                }
                PullToRefreshBox(isRefreshing = state.refreshing, onRefresh = c::refresh, modifier = Modifier.weight(1f).fillMaxWidth()) {
                    LazyColumn(Modifier.fillMaxSize(), state = folderList, contentPadding = PaddingValues(top = 4.dp, bottom = 96.dp)) {
                        when {
                            listing == null && state.error != null -> item(key = "failed") {
                                Centered {
                                    Text(state.error.resolve(resources), color = colors.onSurfaceVariant, textAlign = TextAlign.Center)
                                    TextButton(onClick = c::refresh) { Text(stringResource(R.string.retry)) }
                                }
                            }
                            listing == null -> item(key = "loading") { Centered { CircularProgressIndicator() } }
                            listing.entries.isEmpty() -> item(key = "empty") { Centered { Hint(stringResource(R.string.files_empty)) } }
                            else -> itemsIndexed(listing.entries, key = { _, e -> e.id }) { index, entry ->
                                EntryRow(entry, index, listing.entries.size, subtitle = FileRules.subtitle(entry, zone, locale, sizeUnits), state.publicLinkLimits != null, onAction, state.selecting, entry.id in state.selection, c::toggleSelected)
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun Hint(text: String) {
    Text(text, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center)
}

@Composable
private fun FailedBlock(text: String, onRetry: () -> Unit) {
    Column(Modifier.fillMaxSize().padding(32.dp), Arrangement.Center, Alignment.CenterHorizontally) {
        Hint(text)
        TextButton(onClick = onRetry) { Text(stringResource(R.string.retry)) }
    }
}

/** Content in the middle of the list area, with room to pull down on. */
@Composable
private fun LazyItemScope.Centered(content: @Composable () -> Unit) {
    Column(
        Modifier.fillParentMaxSize().padding(32.dp),
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) { content() }
}

/** The tonal round badge with the picture of the kind of entry. */
@Composable
internal fun FileIconBadge(icon: FileIcon, size: Int = 44, shared: Boolean = false) {
    val colors = MaterialTheme.colorScheme
    val res = when {
        shared -> R.drawable.ic_group
        icon == FileIcon.Folder -> R.drawable.ic_folder
        icon == FileIcon.Picture -> R.drawable.ic_file_image
        icon == FileIcon.Text -> R.drawable.ic_file_text
        icon == FileIcon.Pdf -> R.drawable.ic_file_pdf
        else -> R.drawable.ic_file_other
    }
    // A round avatar is always the secondary container, folders included.
    Box(
        Modifier.size(size.dp).clip(CircleShape).background(colors.secondaryContainer),
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            painterResource(res),
            contentDescription = null,
            tint = colors.onSecondaryContainer,
            modifier = Modifier.size((size / 2 + 2).dp),
        )
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun GroupRow(
    index: Int,
    count: Int,
    onClick: () -> Unit,
    icon: FileIcon,
    title: String,
    subtitle: String,
    shared: Boolean = false,
    onLongClick: (() -> Unit)? = null,
    endPadding: androidx.compose.ui.unit.Dp = 16.dp,
    /** A row that can be chosen: a tap on its picture chooses it, and a chosen one shows a check mark there. */
    onIconClick: (() -> Unit)? = null,
    selected: Boolean = false,
    trailing: @Composable () -> Unit = {},
) {
    val colors = MaterialTheme.colorScheme
    val container by animateColorAsState(if (selected) colors.secondaryContainer else colors.surfaceContainerLow, tween(150), label = "file row")
    Row(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 12.dp)
            .padding(top = if (index == 0) 0.dp else 3.dp)
            .clip(Groups.shape(index, count))
            .background(container)
            .then(if (onIconClick != null) Modifier.semantics { this.selected = selected } else Modifier)
            .combinedClickable(role = Role.Button, onClick = onClick, onLongClick = onLongClick)
            .padding(start = 16.dp, end = endPadding, top = 8.dp, bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        if (onIconClick == null) {
            FileIconBadge(icon, shared = shared)
        } else {
            Box(
                Modifier
                    .size(48.dp)
                    .clip(CircleShape)
                    .combinedClickable(
                        onClickLabel = stringResource(if (selected) R.string.selection_deselect else R.string.selection_select),
                        onClick = onIconClick,
                        onLongClick = onLongClick,
                    ),
                contentAlignment = Alignment.Center,
            ) {
                AnimatedContent(
                    targetState = selected,
                    transitionSpec = {
                        (fadeIn(tween(160)) + scaleIn(tween(160), initialScale = 0.6f)) togetherWith
                            (fadeOut(tween(90)) + scaleOut(tween(90), targetScale = 0.6f))
                    },
                    label = "file icon",
                ) { chosen ->
                    if (chosen) {
                        Box(Modifier.size(44.dp).clip(CircleShape).background(colors.primary), contentAlignment = Alignment.Center) {
                            Icon(Icons.Filled.Check, contentDescription = null, tint = colors.onPrimary, modifier = Modifier.size(24.dp))
                        }
                    } else {
                        FileIconBadge(icon, shared = shared)
                    }
                }
            }
        }
        Column(Modifier.weight(1f).padding(vertical = 2.dp)) {
            Text(FileRules.middleCut(title), modifier = Modifier.semantics { contentDescription = title }, style = MaterialTheme.typography.bodyLarge, fontWeight = FontWeight.Medium, maxLines = 2, overflow = TextOverflow.Ellipsis)
            if (subtitle.isNotEmpty()) {
                Text(
                    subtitle,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    style = MaterialTheme.typography.bodyMedium,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        trailing()
    }
}

/** One file or folder, with its menu (the three dots, or a long press) for what its rights allow. */
@Composable
private fun EntryRow(
    entry: FileEntry,
    index: Int,
    count: Int,
    subtitle: String,
    publicLinks: Boolean,
    onAction: (FileEntry, RowAction) -> Unit,
    selecting: Boolean,
    selected: Boolean,
    onToggle: (FileEntry) -> Unit,
) {
    val actions = remember(entry, publicLinks) { FileRules.rowActions(entry, publicLinks) }
    // "Share" for a folder of the user's own space; the entries of a shared space are not the user's to share.
    val openShare = LocalOpenShare.current
    val shareable = ShareRules.fileFolderShareable(entry)
    var menu by remember { mutableStateOf(false) }
    val haptic = LocalHapticFeedback.current
    val labels = mapOf(
        RowAction.Open to R.string.files_open,
        RowAction.Save to R.string.files_save,
        RowAction.Rename to R.string.files_rename,
        RowAction.Move to R.string.files_move,
        RowAction.PublicLink to R.string.files_public_link,
        RowAction.Delete to R.string.files_delete,
    )
    val hasMenu = actions.isNotEmpty() || shareable
    val items: @Composable () -> Unit = {
        for (action in actions) {
            DropdownMenuItem(
                text = { Text(stringResource(labels.getValue(action))) },
                leadingIcon = { Icon(actionIcon(action), contentDescription = null) },
                onClick = {
                    menu = false
                    onAction(entry, action)
                },
            )
        }
        if (shareable) {
            DropdownMenuItem(
                text = { Text(stringResource(R.string.share_menu)) },
                leadingIcon = { Icon(Icons.Filled.Share, contentDescription = null) },
                onClick = {
                    menu = false
                    openShare(ShareKind.FILE_FOLDER, entry.id, entry.name)
                },
            )
        }
    }
    Box {
        GroupRow(
            index = index,
            count = count,
            // As in the mail list: a long press or a tap on the picture starts choosing, and while entries are chosen a tap
            // anywhere on a row chooses or lets go of it. The row's menu stays on its dots.
            onClick = { if (selecting) onToggle(entry) else onAction(entry, RowAction.Open) },
            icon = FileRules.iconFor(entry.kind, entry.mediaType, entry.name),
            title = entry.name,
            subtitle = subtitle,
            onLongClick = { haptic.performHapticFeedback(HapticFeedbackType.LongPress); onToggle(entry) },
            onIconClick = { onToggle(entry) },
            selected = selected,
            endPadding = if (!hasMenu || selecting) 16.dp else 4.dp,
            trailing = {
                if (hasMenu && !selecting) {
                    Box {
                        IconButton(onClick = { menu = true }) {
                            Icon(Icons.Filled.MoreVert, contentDescription = stringResource(R.string.files_more, entry.name))
                        }
                        DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) { items() }
                    }
                }
            },
        )
    }
}

/**
 * The bar of the chosen entries, in the place of the search field, as in the mail list: close, how many, Move and Delete
 * when every chosen entry allows them, and Select all.
 */
@Composable
private fun FilesSelectionBar(state: FilesState, c: FilesController) {
    val colors = MaterialTheme.colorScheme
    val chosen = state.chosen
    val count = chosen.size
    Column(Modifier.background(colors.background).statusBarsPadding()) {
        Surface(
            modifier = Modifier.padding(horizontal = 14.dp, vertical = 8.dp).fillMaxWidth().height(52.dp),
            shape = CircleShape,
            color = colors.secondaryContainer,
            contentColor = colors.onSecondaryContainer,
        ) {
            Row(Modifier.padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                IconButton(onClick = c::clearSelection) {
                    Icon(Icons.Filled.Close, contentDescription = stringResource(R.string.selection_close))
                }
                val description = pluralStringResource(R.plurals.selection_count, count, count)
                Text(
                    count.toString(),
                    modifier = Modifier.weight(1f).padding(start = 4.dp).semantics { contentDescription = description },
                    style = MaterialTheme.typography.titleLarge,
                    maxLines = 1,
                )
                if (FileRules.canMoveAll(chosen)) {
                    IconButton(onClick = c::askMoveSelected) {
                        Icon(painterResource(R.drawable.ic_folder), contentDescription = stringResource(R.string.files_move))
                    }
                }
                if (FileRules.canDeleteAll(chosen)) {
                    IconButton(onClick = c::askDeleteSelected) {
                        Icon(Icons.Filled.Delete, contentDescription = stringResource(R.string.files_delete))
                    }
                }
                val shown = state.shown.orEmpty()
                if (shown.isNotEmpty() && !shown.all { it.id in state.selection }) {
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
                                    c.selectAll()
                                },
                            )
                        }
                    }
                }
            }
        }
    }
}

/** The picture of a file row's menu entry. */
@Composable
private fun actionIcon(action: RowAction): androidx.compose.ui.graphics.painter.Painter = when (action) {
    RowAction.Open -> painterResource(R.drawable.ic_files)
    RowAction.Save -> painterResource(R.drawable.ic_download)
    RowAction.Rename -> androidx.compose.ui.graphics.vector.rememberVectorPainter(Icons.Filled.Edit)
    RowAction.Move -> painterResource(R.drawable.ic_folder)
    RowAction.PublicLink -> painterResource(R.drawable.ic_link)
    RowAction.Delete -> androidx.compose.ui.graphics.vector.rememberVectorPainter(Icons.Filled.Delete)
}
