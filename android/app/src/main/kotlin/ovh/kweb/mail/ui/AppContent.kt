package ovh.kweb.mail.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.ui.unit.dp
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.key
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.platform.LocalResources
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.LocalViewModelStoreOwner
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import androidx.lifecycle.viewmodel.compose.viewModel
import ovh.kweb.mail.ui.assistant.AssistantScreen
import ovh.kweb.mail.ui.assistant.chat.ChatScreen
import ovh.kweb.mail.ui.away.AwayScreen
import ovh.kweb.mail.ui.calendar.CalendarScreen
import ovh.kweb.mail.ui.calendar.EditEventScreen
import ovh.kweb.mail.ui.calendar.EventScreen
import ovh.kweb.mail.ui.compose.ComposeScreen
import ovh.kweb.mail.ui.contacts.ContactScreen
import ovh.kweb.mail.ui.contacts.ContactsScreen
import ovh.kweb.mail.ui.contacts.EditContactScreen
import ovh.kweb.mail.ui.delivery.DeliveryScreen
import ovh.kweb.mail.ui.notifications.NotificationsScreen
import ovh.kweb.mail.ui.files.FilesScreen
import ovh.kweb.mail.ui.account.MaskedScreen
import ovh.kweb.mail.ui.account.SecurityScreen
import ovh.kweb.mail.ui.filters.FiltersScreen
import ovh.kweb.mail.ui.folders.FoldersScreen
import ovh.kweb.mail.ui.list.MailListScreen
import ovh.kweb.mail.ui.attention.AttentionNav
import ovh.kweb.mail.ui.attention.HomeSetting
import ovh.kweb.mail.ui.home.HomeActions
import ovh.kweb.mail.ui.home.HomeScreen
import ovh.kweb.mail.ui.settings.HomeAttentionScreen
import ovh.kweb.mail.ui.list.MailListViewModel
import ovh.kweb.mail.ui.mailextras.LabelScreen
import ovh.kweb.mail.ui.search.SearchScreen
import ovh.kweb.mail.ui.search.SearchViewModel
import ovh.kweb.mail.ui.sending.ScheduledScreen
import ovh.kweb.mail.ui.sending.SendersScreen
import ovh.kweb.mail.ui.settings.SettingsScreen
import ovh.kweb.mail.ui.shared.SharedCalendarScreen
import ovh.kweb.mail.ui.shared.SharedContactScreen
import ovh.kweb.mail.ui.shared.SharedContactsScreen
import ovh.kweb.mail.ui.shared.SharedEventScreen
import ovh.kweb.mail.ui.shared.SharedFolderScreen
import ovh.kweb.mail.ui.shared.SharedFoldersScreen
import ovh.kweb.mail.ui.shared.SharedMessageScreen
import ovh.kweb.mail.ui.shared.SharedScreen
import ovh.kweb.mail.ui.sharing.LocalOpenShare
import ovh.kweb.mail.ui.sharing.ShareScreen
import ovh.kweb.mail.ui.thread.ThreadRoute
import android.app.Application
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarResult
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import ovh.kweb.mail.R
import ovh.kweb.mail.ui.accounts.AccountSheet
import ovh.kweb.mail.ui.accounts.AccountStoreOwner
import ovh.kweb.mail.ui.accounts.AccountSwitcherViewModel
import ovh.kweb.mail.ui.accounts.AccountsUi
import ovh.kweb.mail.ui.accounts.LocalAccountSession
import ovh.kweb.mail.ui.accounts.LocalAccountsUi
import ovh.kweb.mail.ui.signin.SignInScreen
import ovh.kweb.mail.ui.signin.SignInTarget

/**
 * The whole app: the sign-in screen while there is no account, otherwise the top of the back
 * stack. System back goes back one screen, and from the mail list out of the app.
 */
@Composable
fun AppContent(app: AppViewModel = viewModel()) {
    val signedIn by SessionState.signedIn.collectAsStateWithLifecycle()
    val session by app.session.collectAsStateWithLifecycle()
    val switcher: AccountSwitcherViewModel = viewModel()
    val rows by switcher.rows.collectAsStateWithLifecycle()
    val application = LocalContext.current.applicationContext as Application

    val failed by app.failed.collectAsStateWithLifecycle()
    val active by ovh.kweb.mail.accounts.Accounts.active.collectAsStateWithLifecycle()
    when (AccountOpening.screen(signedIn, session?.record?.id, active?.id, failed?.id)) {
        // The accounts are being read, or the active one's session is opening (a cold start): a plain background.
        AccountOpening.Screen.BLANK -> Box(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background))
        AccountOpening.Screen.SIGN_IN -> SignInScreen()
        // The screens of one account: its own view models (they hold its session), dropped on a switch.
        AccountOpening.Screen.ACCOUNT, AccountOpening.Screen.BROKEN -> {
          // The snackbar and its collectors are not inside the key of the account: a message sent right after a switch must reach the screen.
          val snackbar = remember { SnackbarHostState() }
          val resources = LocalResources.current
          LaunchedEffect(app) { app.messages.collect { snackbar.showSnackbar(resources.getString(it)) } }
          LaunchedEffect(app) { app.notices.collect { snackbar.showSnackbar(it.resolve(resources)) } }
          // Something arrived for another account while a form is open: offer the switch instead of dropping the form.
          LaunchedEffect(app) {
              app.offers.collect { offer ->
                  val result = snackbar.showSnackbar(
                      resources.getString(R.string.accounts_this_is_for, offer.label),
                      actionLabel = resources.getString(R.string.accounts_switch),
                      duration = SnackbarDuration.Long,
                  )
                  if (result == SnackbarResult.ActionPerformed) offer.accept()
              }
          }
          val broken = failed
          session.let { current ->
            if (current == null) {
                if (broken != null) BrokenAccount(app, broken, snackbar)
            } else {
                key(current.record.id) {
                    val owner = remember(current.record.id) { AccountStoreOwner(application, current, app.accountStore) }
                    val ui = remember(rows) { AccountsUi(rows, app::selectAccount, { app.open(Route.AddAccount) }, { app.open(Route.Settings) }, app::selectAccountBySwipe) }
                    CompositionLocalProvider(
                        LocalAccountSession provides current,
                        LocalViewModelStoreOwner provides owner,
                        LocalAccountsUi provides ui,
                        LocalReselected provides app.reselected,
                    ) { SignedInContent(app, snackbar) }
                }
            }
          }
        }
    }
}

/**
 * The active account could not be opened and no other account can take its place. It is named (login and server), may
 * be opened again ("Try again": a passing failure, such as a full disk, goes away), or removed after a question that
 * names it and says what goes with it.
 */
@Composable
private fun BrokenAccount(app: AppViewModel, record: ovh.kweb.mail.accounts.AccountRecord, snackbar: SnackbarHostState) {
    val label = remember(record) { "${record.username} · ${ovh.kweb.mail.accounts.AccountLabels.host(record.serverUrl)}" }
    var asking by remember(record.id) { mutableStateOf(false) }
    Box(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)) {
        androidx.compose.foundation.layout.Column(
            Modifier.align(Alignment.Center).padding(24.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            androidx.compose.material3.Text(
                stringResource(R.string.accounts_broken_title),
                style = MaterialTheme.typography.titleMedium,
                modifier = Modifier.semantics { heading() },
            )
            androidx.compose.material3.Text(
                label,
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                textAlign = TextAlign.Center,
                modifier = Modifier.padding(top = 8.dp),
            )
            androidx.compose.material3.Button(onClick = app::retryOpen, modifier = Modifier.padding(top = 24.dp)) {
                androidx.compose.material3.Text(stringResource(R.string.accounts_broken_retry))
            }
            androidx.compose.material3.TextButton(onClick = { asking = true }, modifier = Modifier.padding(top = 8.dp)) {
                androidx.compose.material3.Text(stringResource(R.string.accounts_broken_remove))
            }
        }
        SnackbarHost(snackbar, Modifier.align(Alignment.BottomCenter).navigationBarsPadding())
    }
    if (asking) {
        androidx.compose.material3.AlertDialog(
            onDismissRequest = { asking = false },
            title = { androidx.compose.material3.Text(stringResource(R.string.accounts_remove_title, label)) },
            text = { androidx.compose.material3.Text(stringResource(R.string.accounts_broken_remove_text)) },
            confirmButton = {
                androidx.compose.material3.TextButton(onClick = {
                    asking = false
                    app.removeBrokenAccount(record.id)
                }) { androidx.compose.material3.Text(stringResource(R.string.accounts_broken_remove)) }
            },
            dismissButton = {
                androidx.compose.material3.TextButton(onClick = { asking = false }) {
                    androidx.compose.material3.Text(stringResource(R.string.cancel))
                }
            },
        )
    }
}

/** The signed-in screens: the top of the back stack, with the snackbars and the sheets that belong to the whole app. */
@Composable
private fun SignedInContent(app: AppViewModel, snackbar: SnackbarHostState) {
    val stack by app.stack.collectAsStateWithLifecycle()
    Box(Modifier.fillMaxSize()) {
            // The search is forgotten once its screen is gone from the stack, not when a thread opens over it.
            val search: SearchViewModel = viewModel()
            val searchOpen = Route.Search in stack
            LaunchedEffect(searchOpen) { if (!searchOpen) search.clear() }
            val accounts = LocalAccountsUi.current
            val account = LocalAccountSession.current.record.id
            // A notification tap named a folder of this account: the list shows it.
            val command by app.listCommand.collectAsStateWithLifecycle()
            // The Inbox's unread count, the badge on Mail; read from the list's own state, so both sides agree.
            val mailList: MailListViewModel = viewModel()
            val calendar: ovh.kweb.mail.ui.calendar.CalendarViewModel = viewModel()
            // The messages just sent, with Undo, over whatever screen is up: one host for the account.
            val sending: ovh.kweb.mail.ui.sending.SendingViewModel = viewModel()
            val sendingResources = LocalResources.current
            LaunchedEffect(sending) {
                sending.events.collect { event ->
                    when (event) {
                        is ovh.kweb.mail.ui.sending.SendingEvent.OpenDraft -> app.open(Route.Compose(event.draftId))
                        is ovh.kweb.mail.ui.sending.SendingEvent.Message -> snackbar.showSnackbar(sendingResources.getString(event.textRes))
                    }
                }
            }
            val unread by remember(mailList) {
                mailList.state.map { s -> s.mailboxes.firstOrNull { it.role == "inbox" }?.unreadEmails?.toInt() ?: 0 }.distinctUntilChanged()
            }.collectAsStateWithLifecycle(0)
            // With Home on, the Mail tab's badge counts what the unread tile covers (folders chosen in Settings); read from the
            // folders' own numbers, so no Home screen is needed. The choice is read again whenever this recomposes (back from Settings).
            val homeOn by HomeSetting.enabled.collectAsStateWithLifecycle()
            val mailboxes by remember(mailList) { mailList.state.map { it.mailboxes }.distinctUntilChanged() }.collectAsStateWithLifecycle(emptyList())
            val chosenFolders = if (homeOn) UiPrefs(LocalContext.current).homeFolders(account) else emptySet()
            val badge = ovh.kweb.mail.ui.home.HomeRules.mailBadge(homeOn, mailboxes, chosenFolders, unread)
            LaunchedEffect(mailList, command) {
                val c = command ?: return@LaunchedEffect
                if (c.accountId != account) return@LaunchedEffect
                mailList.selectFolder(c.folderId)
                app.listCommandDone(c)
            }
            // A share names no account: with several, say which one it is sent from.
            val waitingShare by app.pendingShare.collectAsStateWithLifecycle()
            if (waitingShare != null) {
                AccountSheet(
                    title = stringResource(R.string.accounts_send_from),
                    onDismiss = app::cancelShare,
                    ui = AccountsUi(accounts.rows, app::shareFrom, onAdd = {
                        app.cancelShare()
                        app.open(Route.AddAccount)
                    }),
                )
            }
            val bottomBar: @Composable () -> Unit = { MainNavBar(RouteMotionRules.tab(stack), badge, app::tabTapped, homeOn) }
            // What a finding of the attention layer can open: a conversation, or the editor (the user saves it himself).
            val attentionNav = remember(app) {
                AttentionNav(
                    openThread = { threadId, messageId -> app.open(Route.Thread(threadId, null, messageId)) },
                    openEditor = { app.open(it) },
                    openTasks = { calendar.showTasks(); app.switchTo(Route.Calendar) },
                    openCompose = { app.open(Route.Compose(it)) },
                )
            }
            val openShare = remember(app) { { kind: uniffi.kweb_core.ShareKind, id: String, name: String -> app.open(Route.Share(kind, id, name)) } }
            // Where the address sheet (a tap on an address in a message or on a recipient) leads.
            val addressNav = remember(app, search) {
                ovh.kweb.mail.ui.address.AddressNav(
                    write = app::writeTo,
                    openContact = { app.open(Route.Contact(it)) },
                    addContact = { app.open(Route.EditContact(null, prefill = it)) },
                    findMail = { email ->
                        search.openFrom(null, emptyList())
                        search.onQueryChange(email)
                        app.open(Route.Search)
                    },
                )
            }
            // What a screen remembers (its scroll position) is kept while another screen is over it and dropped when its route leaves the stack.
            val stateHolder = rememberSaveableStateHolder()
            val keptKeys = remember { arrayOf(emptySet<String>()) }
            // A screen still animating away keeps its state until it has left the composition.
            var composedRoutes by remember { mutableStateOf(emptySet<Route>()) }
            LaunchedEffect(stack, account, composedRoutes) {
                val live = stack + composedRoutes
                RouteStateRules.gone(keptKeys[0], account, live).forEach { stateHolder.removeState(it) }
                keptKeys[0] = RouteStateRules.keys(account, live)
            }
            val threadStacks = remember { HashMap<Route, List<Route>>() }
            CompositionLocalProvider(
                LocalOpenShare provides openShare,
                ovh.kweb.mail.ui.sending.LocalSending provides sending,
                ovh.kweb.mail.ui.address.LocalAddressNav provides addressNav,
            ) {
            // Animated, with the back gesture's preview; each screen's own back handlers still come first.
            RouteHost(stack, account, onBack = app::back, onShowing = {
                composedRoutes = it
                app.stores.hold(it)
                threadStacks.keys.retainAll(it)
            }) { route ->
            stateHolder.SaveableStateProvider(RouteStateRules.key(account, route)) {
            when (route) {
                Route.MailList -> MailListScreen(
                    onOpenThread = { threadId, mailboxId, messageId -> app.open(Route.Thread(threadId, mailboxId, messageId, single = messageId != null)) },
                    onOpenSearch = {
                        val here = mailList.state.value
                        // A label's list has no folder of its own: the search is over all mail.
                        if (here.selectedLabelId != null) search.openFrom(null, emptyList()) else search.openFrom(here.current, here.scope)
                        app.open(Route.Search)
                    },
                    onOpenDeliveryCheck = { app.open(Route.DeliveryCheck) },
                    onOpenSettings = { app.open(Route.Settings) },
                    onCompose = { app.open(Route.Compose(it)) },
                    onOpenShared = { app.open(Route.Shared) },
                    onOpenAdminEntry = { app.open(if (it == ovh.kweb.mail.ui.admin.AdminEntry.Dashboard) Route.Enterprise(ovh.kweb.mail.ui.enterprise.EnterprisePage.Dashboard, adminShortcut = true) else Route.Admin(ovh.kweb.mail.ui.admin.AdminScreen.Home)) },
                    onOpenFolders = { folderId, action -> app.open(Route.Folders(folderId, action)) },
                    onOpenLabel = { id, name -> app.open(Route.Label(id, name)) },
                    onOpenChat = { app.open(Route.AssistantChat) },
                    onOpenScheduled = { app.open(Route.Scheduled) },
                    onOpenMail = { threadId, messageId -> app.open(Route.Thread(threadId, null, messageId)) },
                    onAddToCalendar = { app.open(Route.EditEvent(null, it.start.take(10), prefill = it)) },
                    bottomBar = bottomBar,
                    appSnackbar = snackbar,
                )
                Route.Home -> HomeScreen(
                    actions = HomeActions(
                        openMail = { folderId ->
                            mailList.show(folderId, uniffi.kweb_core.ListFilter.UNREAD)
                            app.switchTo(Route.MailList)
                        },
                        openFlagged = {
                            mailList.show(null, uniffi.kweb_core.ListFilter.FLAGGED)
                            app.switchTo(Route.MailList)
                        },
                        openCalendar = { app.switchTo(Route.Calendar) },
                        openEvent = { eventId, recurrenceId -> app.open(Route.Event(eventId, recurrenceId)) },
                        openTasks = { calendar.showTasks(); app.switchTo(Route.Calendar) },
                        openFiles = { app.switchTo(Route.Files) },
                        openSearch = {
                            search.openFrom(null, emptyList())
                            app.open(Route.Search)
                        },
                        openDeliveryCheck = { app.open(Route.DeliveryCheck) },
                        openAway = { app.open(Route.Away) },
                    ),
                    nav = attentionNav,
                    bottomBar = bottomBar,
                    appSnackbar = snackbar,
                )
                Route.HomeAttention -> HomeAttentionScreen(onBack = app::back, onOpenAssistant = { app.open(Route.Assistant) })
                Route.Calendar -> CalendarScreen(
                    onOpenEvent = { eventId, recurrenceId -> app.open(Route.Event(eventId, recurrenceId)) },
                    onAddEvent = { app.open(Route.EditEvent(null, it)) },
                    bottomBar = bottomBar,
                    appSnackbar = snackbar,
                    attentionNav = attentionNav,
                )
                Route.Contacts -> ContactsScreen(
                    onOpenContact = { app.open(Route.Contact(it)) },
                    onAddContact = { app.open(Route.EditContact(null)) },
                    bottomBar = bottomBar,
                    appSnackbar = snackbar,
                )
                Route.Files -> FilesScreen(bottomBar = bottomBar, appSnackbar = snackbar)
                // These keep their state in a store of their own that goes when the route does (see ScreenStores).
                is Route.Event -> key(route) {
                    CompositionLocalProvider(LocalViewModelStoreOwner provides app.stores.owner(route)) {
                        EventScreen(route.eventId, route.recurrenceId, onBack = app::back, onEdit = { id, occurrence -> app.open(Route.EditEvent(id, null, recurrenceId = occurrence)) })
                    }
                }
                is Route.EditEvent -> key(route) {
                    CompositionLocalProvider(LocalViewModelStoreOwner provides app.stores.owner(route)) {
                        EditEventScreen(route.eventId, route.startHint, onBack = app::back, onSaved = app::eventSaved, account = route.account, prefill = route.prefill, startAt = route.startAt, place = route.place, recurrenceId = route.recurrenceId)
                    }
                }
                is Route.Contact -> key(route) {
                    CompositionLocalProvider(LocalViewModelStoreOwner provides app.stores.owner(route)) {
                        ContactScreen(
                            route.contactId,
                            onBack = app::back,
                            onEdit = { app.open(Route.EditContact(it)) },
                            onWrite = { id, to -> app.open(Route.Compose(id, to)) },
                            onOpenMail = { threadId, messageId -> app.open(Route.Thread(threadId, null, messageId)) },
                        )
                    }
                }
                is Route.EditContact -> key(route) {
                    CompositionLocalProvider(LocalViewModelStoreOwner provides app.stores.owner(route)) {
                        EditContactScreen(route.contactId, onBack = app::back, onSaved = app::contactSaved, account = route.account, prefill = route.prefill)
                    }
                }
                // The shared screens: one store per route, and the account is part of every route.
                Route.Shared -> key(route) {
                    CompositionLocalProvider(LocalViewModelStoreOwner provides app.stores.owner(route)) {
                        SharedScreen(
                            onBack = app::back,
                            onOpenMail = { app.open(Route.SharedFolders(it.accountId, it.name)) },
                            onOpenCalendar = { app.open(Route.SharedCalendar(it.accountId, it.name)) },
                            onOpenContacts = { app.open(Route.SharedContacts(it.accountId, it.name)) },
                        )
                    }
                }
                is Route.SharedFolders -> key(route) {
                    CompositionLocalProvider(LocalViewModelStoreOwner provides app.stores.owner(route)) {
                        SharedFoldersScreen(
                            route,
                            onBack = app::back,
                            onGone = app::sharedGone,
                            onOpenFolder = { app.open(Route.SharedFolder(route.account, it)) },
                        )
                    }
                }
                is Route.SharedFolder -> key(route) {
                    CompositionLocalProvider(LocalViewModelStoreOwner provides app.stores.owner(route)) {
                        SharedFolderScreen(
                            route,
                            onBack = app::back,
                            onGone = app::sharedGone,
                            onOpenMessage = { app.open(Route.SharedMail(route.account, route.mailboxId, it)) },
                        )
                    }
                }
                is Route.SharedMail -> key(route) {
                    CompositionLocalProvider(LocalViewModelStoreOwner provides app.stores.owner(route)) {
                        SharedMessageScreen(route, onBack = app::back, onCompose = { app.open(Route.Compose(it)) })
                    }
                }
                is Route.SharedCalendar -> key(route) {
                    CompositionLocalProvider(LocalViewModelStoreOwner provides app.stores.owner(route)) {
                        SharedCalendarScreen(
                            route,
                            onBack = app::back,
                            onGone = app::sharedGone,
                            onOpenEvent = { eventId, recurrenceId -> app.open(Route.SharedEventView(route.account, eventId, recurrenceId)) },
                            onAddEvent = { app.open(Route.EditEvent(null, it, route.account)) },
                        )
                    }
                }
                is Route.SharedEventView -> key(route) {
                    CompositionLocalProvider(LocalViewModelStoreOwner provides app.stores.owner(route)) {
                        SharedEventScreen(route, onBack = app::back, onEdit = { app.open(Route.EditEvent(it, null, route.account)) })
                    }
                }
                is Route.SharedContacts -> key(route) {
                    CompositionLocalProvider(LocalViewModelStoreOwner provides app.stores.owner(route)) {
                        SharedContactsScreen(
                            route,
                            onBack = app::back,
                            onGone = app::sharedGone,
                            onOpenContact = { app.open(Route.SharedContactView(route.account, it)) },
                            onAddContact = { app.open(Route.EditContact(null, route.account)) },
                        )
                    }
                }
                is Route.SharedContactView -> key(route) {
                    CompositionLocalProvider(LocalViewModelStoreOwner provides app.stores.owner(route)) {
                        SharedContactScreen(
                            route,
                            onBack = app::back,
                            onWrite = { id, to -> app.open(Route.Compose(id, to)) },
                            onEdit = { app.open(Route.EditContact(it, route.account)) },
                        )
                    }
                }
                is Route.Share -> key(route) {
                    CompositionLocalProvider(LocalViewModelStoreOwner provides app.stores.owner(route)) {
                        ShareScreen(route, onBack = app::back)
                    }
                }
                Route.Away -> CompositionLocalProvider(LocalViewModelStoreOwner provides app.stores.owner(route)) {
                    AwayScreen(onBack = app::back)
                }
                is Route.Admin -> key(route) { CompositionLocalProvider(LocalViewModelStoreOwner provides app.stores.owner(route)) { ovh.kweb.mail.ui.admin.AdminRoutes(route.screen, onBack = app::back, onOpen = { app.open(Route.Admin(it)) }, onOpenEnterprise = { app.open(Route.Enterprise(it)) }) } }
                is Route.Filters -> CompositionLocalProvider(LocalViewModelStoreOwner provides app.stores.owner(route)) {
                    FiltersScreen(route, onBack = app::back)
                }
                is Route.Enterprise -> key(route) { CompositionLocalProvider(LocalViewModelStoreOwner provides app.stores.owner(route)) { ovh.kweb.mail.ui.enterprise.EnterpriseScreen(route.page, onBack = app::back, onOpen = { app.open(Route.Enterprise(it)) }, onOpenAdmin = if (route.adminShortcut) ({ app.open(Route.Admin(ovh.kweb.mail.ui.admin.AdminScreen.Home)) }) else null) } }
                is Route.Folders -> key(route) {
                    CompositionLocalProvider(LocalViewModelStoreOwner provides app.stores.owner(route)) {
                        FoldersScreen(route, onBack = app::back)
                    }
                }
                is Route.Label -> key(route) {
                    CompositionLocalProvider(LocalViewModelStoreOwner provides app.stores.owner(route)) {
                        LabelScreen(route, onBack = app::back, onOpen = { threadId, messageId -> app.open(Route.Thread(threadId, null, messageId)) })
                    }
                }
                Route.Scheduled -> CompositionLocalProvider(LocalViewModelStoreOwner provides app.stores.owner(route)) {
                    ScheduledScreen(onBack = app::back, onOpenDraft = { app.open(Route.Compose(it)) })
                }
                Route.Senders -> CompositionLocalProvider(LocalViewModelStoreOwner provides app.stores.owner(route)) {
                    SendersScreen(onBack = app::back)
                }
                Route.Templates -> CompositionLocalProvider(LocalViewModelStoreOwner provides app.stores.owner(route)) {
                    ovh.kweb.mail.ui.settings.TemplatesScreen(onBack = app::back)
                }
                Route.PromptTemplates -> CompositionLocalProvider(LocalViewModelStoreOwner provides app.stores.owner(route)) {
                    ovh.kweb.mail.ui.settings.PromptTemplatesScreen(onBack = app::back)
                }
                Route.Assistant -> CompositionLocalProvider(LocalViewModelStoreOwner provides app.stores.owner(route)) {
                    AssistantScreen(
                        onBack = app::back,
                        onOpenHomeAttention = { app.open(Route.HomeAttention) },
                        onOpenPromptTemplates = { app.open(Route.PromptTemplates) },
                    )
                }
                Route.AssistantChat -> CompositionLocalProvider(LocalViewModelStoreOwner provides app.stores.owner(route)) {
                    ChatScreen(
                        onBack = app::back,
                        onOpenThread = { threadId, messageId -> app.open(Route.Thread(threadId, null, messageId)) },
                        onOpenDraft = { app.open(Route.Compose(it)) },
                        onOpenSettings = { app.open(Route.Assistant) },
                        onOpenPromptTemplates = { app.open(Route.PromptTemplates) },
                    )
                }
                is Route.AssistantChatAbout -> key(route) {
                    CompositionLocalProvider(LocalViewModelStoreOwner provides app.stores.owner(route)) {
                        ChatScreen(
                            onBack = app::back,
                            onOpenThread = { threadId, messageId -> app.open(Route.Thread(threadId, null, messageId)) },
                            onOpenDraft = { app.open(Route.Compose(it)) },
                            onOpenSettings = { app.open(Route.Assistant) },
                            onOpenPromptTemplates = { app.open(Route.PromptTemplates) },
                            aboutThreadId = route.threadId,
                        )
                    }
                }
                Route.MaskedAddresses -> CompositionLocalProvider(LocalViewModelStoreOwner provides app.stores.owner(route)) {
                    MaskedScreen(onBack = app::back)
                }
                Route.AccountSecurity -> CompositionLocalProvider(LocalViewModelStoreOwner provides app.stores.owner(route)) {
                    SecurityScreen(onBack = app::back)
                }
                // One thread replacing another (a notification tap) must not inherit the first one's state. The conversations of the
                // list it was opened from are pages of one pager on this one route: Back leaves the route, to the list.
                is Route.Thread -> key(route) {
                    ThreadRoute(
                        app,
                        route,
                        // The stack under this thread, also while it slides away (the pager's source must not change then).
                        RouteMotionRules.upTo(stack, route, threadStacks[route]).also { threadStacks[route] = it },
                        mailList,
                        search,
                        onBack = app::back,
                        onCompose = { app.open(Route.Compose(it)) },
                        onFilterLike = { app.open(Route.Filters(it)) },
                        onOpenFilters = { app.open(Route.Filters()) },
                        // The form opens on the day of what was found; the user saves it himself.
                        onAddToCalendar = { app.open(Route.EditEvent(null, it.start.take(10), prefill = it)) },
                        onOpenScheduled = { app.open(Route.Scheduled) },
                        onAskAssistant = { app.open(Route.AssistantChatAbout(it)) },
                    )
                }
                is Route.Compose -> key(route) { ComposeScreen(route.draftId, route.prefillTo, onLeave = app::back, onSent = app::sent) }
                Route.Settings -> SettingsScreen(
                    onBack = app::back,
                    onOpenDeliveryCheck = { app.open(Route.DeliveryCheck) },
                    onOpenAbout = { app.open(Route.About) },
                    onOpenReading = { app.open(Route.Reading) },
                    onOpenActions = { app.open(Route.Actions) },
                    onOpenAppearance = { app.open(Route.Appearance) },
                    onOpenCrypto = { app.open(Route.Crypto) },
                    onOpenAway = { app.open(Route.Away) },
                    onOpenFilters = { app.open(Route.Filters()) },
                    onOpenAssistant = { app.open(Route.Assistant) },
                    onOpenNotifications = { app.open(Route.Notifications) },
                    onOpenHomeAttention = { app.open(Route.HomeAttention) },
                    onOpenDeviceCalendar = { app.open(Route.DeviceCalendar) },
                    onOpenScheduled = { app.open(Route.Scheduled) },
                    onOpenSenders = { app.open(Route.Senders) },
                    onOpenTemplates = { app.open(Route.Templates) },
                    onOpenAccountManagement = { app.open(Route.AccountManagement) },
                    onAddAccount = { app.open(Route.AddAccount) },
                )
                Route.AccountManagement -> ovh.kweb.mail.ui.settings.AccountManagementScreen(
                    onBack = app::back,
                    onOpenAdmin = { app.open(Route.Admin(ovh.kweb.mail.ui.admin.AdminScreen.Home)) },
                    onOpenMasked = { app.open(Route.MaskedAddresses) },
                    onOpenSecurity = { app.open(Route.AccountSecurity) },
                    onSignInAgain = { app.open(Route.SignInAgain) },
                )
                Route.Search -> SearchScreen(
                    onBack = app::back,
                    onOpen = { threadId, messageId -> app.open(Route.Thread(threadId, null, messageId)) },
                )
                Route.DeviceCalendar -> CompositionLocalProvider(LocalViewModelStoreOwner provides app.stores.owner(route)) {
                    ovh.kweb.mail.ui.devcal.DeviceCalendarScreen(onBack = app::back)
                }
                Route.NotificationButtons -> ovh.kweb.mail.ui.settings.NotificationButtonsScreen(onBack = app::back)
                Route.About -> ovh.kweb.mail.ui.settings.AboutScreen(onBack = app::back)
                Route.Appearance -> ovh.kweb.mail.ui.settings.AppearanceScreen(onBack = app::back)
                Route.Actions -> ovh.kweb.mail.ui.settings.ActionsScreen(onBack = app::back)
                Route.Reading -> ovh.kweb.mail.ui.settings.ReadingScreen(onBack = app::back, onOpenSenders = { app.open(Route.RemoteSenders) })
                Route.RemoteSenders -> ovh.kweb.mail.ui.settings.RemoteSendersScreen(onBack = app::back)
                Route.Crypto -> ovh.kweb.mail.ui.crypto.CryptoSettingsScreen(onBack = app::back)
                Route.DeliveryCheck -> DeliveryScreen(
                    onBack = app::back,
                    onSignInAgain = { app.open(Route.SignInAgain) },
                )
                Route.Notifications -> CompositionLocalProvider(LocalViewModelStoreOwner provides app.stores.owner(route)) {
                    NotificationsScreen(
                        onBack = app::back,
                        onOpenFolders = { app.open(Route.Folders()) },
                        onOpenButtons = { app.open(Route.NotificationButtons) },
                    )
                }
                // Their sign-in is cancelled when the route leaves the stack (its store is cleared with it).
                Route.SignInAgain -> key(route) {
                    CompositionLocalProvider(LocalViewModelStoreOwner provides app.stores.owner(route)) { SignInAgain(app) }
                }
                Route.AddAccount -> key(route) {
                    CompositionLocalProvider(LocalViewModelStoreOwner provides app.stores.owner(route)) { AddAccount(app) }
                }
            }
            }
            }
            }
            // The root screens put these above their bottom bar themselves. Over a message being written the sending bars stay
            // away (its own Send is there; Undo would open a second compose screen over it).
            if (!BackStack.isRoot(stack.last())) {
                // Over a screen with controls at the bottom they sit above those (BackStack.sendingLiftDp), so a tap meant for Undo
                // cannot land on Forward, Send or Sign out once the bar goes.
                val aboveReplyBar = BackStack.sendingLiftDp(stack.last()).dp
                androidx.compose.foundation.layout.Column(Modifier.align(Alignment.BottomCenter).navigationBarsPadding().padding(bottom = aboveReplyBar)) {
                    if (stack.last() !is Route.Compose) {
                        CompositionLocalProvider(ovh.kweb.mail.ui.sending.LocalSending provides sending) {
                            ovh.kweb.mail.ui.sending.SendingBars(Modifier.padding(bottom = 8.dp))
                        }
                    }
                    SnackbarHost(snackbar)
                }
            }
    }
}

/** Signing in again keeps the account, so the server address is already known. */
@Composable
private fun SignInAgain(app: AppViewModel) {
    val serverUrl by app.serverUrl.collectAsStateWithLifecycle()
    val accountId = LocalAccountSession.current.record.id
    SignInScreen(
        suggestedAddress = serverUrl,
        onBack = app::back,
        onCompleted = app::back,
        target = SignInTarget.Again(accountId),
    )
}

/** Adding an account: the server may be the same as the one signed in to, so its address is suggested. */
@Composable
private fun AddAccount(app: AppViewModel) {
    val serverUrl by app.serverUrl.collectAsStateWithLifecycle()
    // A finished sign-in makes the new account the active one, which resets the stack by itself.
    SignInScreen(suggestedAddress = serverUrl, onBack = app::back, target = SignInTarget.New)
}
