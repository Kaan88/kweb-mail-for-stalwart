package ovh.kweb.mail.ui.settings

import ovh.kweb.mail.ui.accounts.AccountRows
import ovh.kweb.mail.ui.accounts.LocalAccountsUi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Info
import ovh.kweb.mail.BuildConfig
import androidx.compose.material.icons.filled.Lock
import androidx.compose.material.icons.filled.Notifications
import androidx.compose.material.icons.filled.Person
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.annotation.StringRes
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.LaunchedEffect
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
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.intl.Locale as ComposeLocale
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import ovh.kweb.mail.ui.accounts.AccountSheet
import ovh.kweb.mail.ui.accounts.AccountsUi
import ovh.kweb.mail.ui.list.Avatar
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import java.util.Locale
import ovh.kweb.mail.R
import ovh.kweb.mail.ui.account.FeaturesRow
import ovh.kweb.mail.ui.assistant.AssistantRules
import ovh.kweb.mail.ui.away.AwayLine
import ovh.kweb.mail.ui.away.AwayRules
import ovh.kweb.mail.ui.list.Groups
import ovh.kweb.mail.ui.theme.themeModeName
import ovh.kweb.mail.ui.theme.ThemeState
import ovh.kweb.mail.ui.theme.themeName
import uniffi.kweb_core.Quota
import uniffi.kweb_core.SyncWindow

/**
 * The settings of the app in grouped rows: everyday settings first, then mail, storage and one row for the
 * account's own tools ([AccountManagementScreen], which also holds Sign out).
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SettingsScreen(
    onBack: () -> Unit,
    onOpenDeliveryCheck: () -> Unit,
    onOpenAbout: () -> Unit,
    onOpenReading: () -> Unit,
    onOpenActions: () -> Unit,
    onOpenAppearance: () -> Unit,
    onOpenCrypto: () -> Unit,
    onOpenAway: () -> Unit,
    onOpenFilters: () -> Unit,
    onOpenAssistant: () -> Unit,
    onOpenNotifications: () -> Unit,
    onOpenHomeAttention: () -> Unit,
    onOpenDeviceCalendar: () -> Unit,
    onOpenScheduled: () -> Unit,
    onOpenSenders: () -> Unit,
    onOpenTemplates: () -> Unit,
    onOpenAccountManagement: () -> Unit,
    onAddAccount: (() -> Unit)? = null,
    vm: SettingsViewModel = viewModel(),
) {
    val state by vm.state.collectAsStateWithLifecycle()
    val theme by ThemeState.choice.collectAsStateWithLifecycle()
    val themeMode by ThemeState.mode.collectAsStateWithLifecycle()
    val snackbar = remember { SnackbarHostState() }
    val resources = LocalResources.current

    LifecycleResumeEffect(vm) {
        vm.load()
        onPauseOrDispose { }
    }
    LaunchedEffect(vm) { vm.messages.collect { snackbar.showSnackbar(it.resolve(resources)) } }
    var asking by remember { mutableStateOf<String?>(null) }

    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(stringResource(R.string.settings_title)) },
                navigationIcon = {
                    IconButton(onClick = onBack) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = stringResource(R.string.back))
                    }
                },
                colors = TopAppBarDefaults.topAppBarColors(containerColor = MaterialTheme.colorScheme.background),
            )
        },
        snackbarHost = { SnackbarHost(snackbar, Modifier.navigationBarsPadding()) },
        containerColor = MaterialTheme.colorScheme.background,
        // The list runs behind the gesture bar and ends above it.
        contentWindowInsets = WindowInsets.safeDrawing.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal),
    ) { padding ->
        Column(Modifier.padding(padding).fillMaxWidth().verticalScroll(rememberScrollState()).navigationBarsPadding().padding(bottom = 24.dp)) {
            // Whose settings these are comes first; then what belongs to this account; then what belongs to the app.
            val accounts = LocalAccountsUi.current
            AccountHeader(accounts)

            GroupHeading(stringResource(R.string.settings_group_account))
            SectionTitle(stringResource(R.string.settings_mail))
            Group {
                SettingsRow(
                    Groups.shape(0, 6),
                    stringResource(R.string.away_title),
                    awayLine(state.away),
                    icon = { Icon(painterResource(R.drawable.ic_schedule), contentDescription = null) },
                    onClick = onOpenAway,
                )
                SettingsRow(
                    Groups.shape(1, 6),
                    stringResource(R.string.filters_title),
                    filtersLine(state.filters),
                    icon = { Icon(painterResource(R.drawable.ic_filter), contentDescription = null) },
                    onClick = onOpenFilters,
                )
                SettingsRow(
                    Groups.shape(2, 6),
                    stringResource(R.string.scheduled_title),
                    state.scheduled?.takeIf { it > 0 }?.let { pluralStringResource(R.plurals.scheduled_count, it, it) },
                    icon = { Icon(Icons.AutoMirrored.Filled.Send, contentDescription = null) },
                    onClick = onOpenScheduled,
                )
                SettingsRow(
                    Groups.shape(3, 6),
                    stringResource(R.string.senders_title),
                    null,
                    icon = { Icon(Icons.Filled.Person, contentDescription = null) },
                    onClick = onOpenSenders,
                )
                SettingsRow(
                    Groups.shape(4, 6),
                    stringResource(R.string.crypto_title),
                    stringResource(R.string.crypto_settings_detail),
                    icon = { Icon(Icons.Filled.Lock, contentDescription = null) },
                    onClick = onOpenCrypto,
                )
                SettingsRow(
                    Groups.shape(5, 6),
                    stringResource(R.string.assistant_title),
                    assistantLine(state.assistant),
                    icon = { Icon(painterResource(R.drawable.ic_assistant), contentDescription = null) },
                    onClick = onOpenAssistant,
                )
            }

            SectionTitle(stringResource(R.string.notifications_title))
            Group {
                SettingsRow(
                    Groups.shape(0, 2),
                    stringResource(R.string.notifications_title),
                    stringResource(R.string.notifications_settings_detail),
                    icon = { Icon(Icons.Filled.Notifications, contentDescription = null) },
                    onClick = onOpenNotifications,
                )
                SettingsRow(
                    Groups.shape(1, 2),
                    stringResource(R.string.delivery_check_title),
                    stringResource(R.string.settings_delivery_detail),
                    icon = { Icon(painterResource(R.drawable.ic_sync), contentDescription = null) },
                    onClick = onOpenDeliveryCheck,
                )
            }

            SectionTitle(stringResource(R.string.tab_calendar))
            Group {
                SettingsRow(
                    Groups.shape(0, 2),
                    stringResource(R.string.devcal_title),
                    stringResource(R.string.devcal_settings_detail),
                    icon = { Icon(painterResource(R.drawable.ic_calendar), contentDescription = null) },
                    onClick = onOpenDeviceCalendar,
                )
                BirthdaysSettingRow(Groups.shape(1, 2))
            }

            SectionTitle(stringResource(R.string.settings_storage))
            StorageGroup(state.storage)
            Group(Modifier.padding(top = 8.dp)) {
                SettingsRow(
                    Groups.shape(0, 2),
                    stringResource(R.string.settings_window),
                    state.syncWindow?.let { stringResource(windowLabel(it)) },
                    icon = { Icon(painterResource(R.drawable.ic_sync), contentDescription = null) },
                    onClick = { asking = "window" },
                )
                SettingsRow(
                    Groups.shape(1, 2),
                    stringResource(R.string.settings_clear),
                    stringResource(if (state.clearing) R.string.settings_clearing else R.string.settings_clear_detail),
                    icon = { Icon(Icons.Filled.Delete, contentDescription = null) },
                    onClick = if (state.clearing) null else ({ asking = "clear" }),
                )
            }

            // The account's own tools (name, sign out, masked addresses, security, administration) are on one screen of their own.
            val shown = accounts.rows.firstOrNull { it.active }
            val several = AccountRows.showsAccountNames(accounts.rows.size)
            Group(Modifier.padding(top = 20.dp)) {
                SettingsRow(
                    Groups.shape(0, 1),
                    stringResource(R.string.account_management_title),
                    if (several && shown != null) shown.label else stringResource(R.string.account_management_detail),
                    icon = { Icon(Icons.Filled.Settings, contentDescription = null) },
                    onClick = onOpenAccountManagement,
                )
            }

            GroupHeading(stringResource(R.string.settings_group_app))
            SectionTitle(stringResource(R.string.settings_general))
            Group {
                SettingsRow(
                    Groups.shape(0, 5),
                    stringResource(R.string.appearance_title),
                    stringResource(R.string.appearance_detail, stringResource(themeName(theme)), stringResource(themeModeName(themeMode))),
                    icon = { Icon(painterResource(R.drawable.ic_palette), contentDescription = null) },
                    onClick = onOpenAppearance,
                )
                SettingsRow(
                    Groups.shape(1, 5),
                    stringResource(R.string.reading_title),
                    stringResource(R.string.reading_settings_detail),
                    icon = { Icon(painterResource(R.drawable.ic_article), contentDescription = null) },
                    onClick = onOpenReading,
                )
                SettingsRow(
                    Groups.shape(2, 5),
                    stringResource(R.string.actions_title),
                    stringResource(R.string.actions_settings_detail),
                    icon = { Icon(painterResource(R.drawable.ic_archive), contentDescription = null) },
                    onClick = onOpenActions,
                )
                SettingsRow(
                    Groups.shape(3, 5),
                    stringResource(R.string.templates_title),
                    stringResource(R.string.templates_detail),
                    icon = { Icon(painterResource(R.drawable.ic_notes), contentDescription = null) },
                    onClick = onOpenTemplates,
                )
                SettingsRow(
                    Groups.shape(4, 5),
                    stringResource(R.string.att_settings_title),
                    stringResource(R.string.att_settings_detail),
                    icon = { Icon(painterResource(R.drawable.ic_home), contentDescription = null) },
                    onClick = onOpenHomeAttention,
                )
            }

            Group(Modifier.padding(top = 20.dp)) {
                SettingsRow(
                    Groups.shape(0, 1),
                    stringResource(R.string.about_title),
                    stringResource(R.string.about_settings_detail, BuildConfig.VERSION_NAME),
                    icon = { Icon(Icons.Filled.Info, contentDescription = null) },
                    onClick = onOpenAbout,
                )
            }

            // Last of all, so it is never in the way of the rows above (the accounts sheet has it too).
            if (onAddAccount != null) {
                Group(Modifier.padding(top = 16.dp)) {
                    SettingsRow(
                        Groups.shape(0, 1),
                        stringResource(R.string.accounts_add),
                        icon = { Icon(Icons.Filled.Add, contentDescription = null, tint = MaterialTheme.colorScheme.primary) },
                        onClick = onAddAccount,
                    )
                }
            }
        }
    }

    when (asking) {
        "window" -> ChoiceDialog(
            R.string.settings_window,
            SyncWindow.entries.map { Option(it, windowLabel(it)) },
            state.syncWindow ?: SyncWindow.STANDARD,
            onPick = vm::setSyncWindow,
            onDismiss = { asking = null },
        )
        "clear" -> AlertDialog(
            onDismissRequest = { asking = null },
            title = { Text(stringResource(R.string.settings_clear)) },
            text = { Text(stringResource(R.string.settings_clear_text)) },
            confirmButton = { TextButton(onClick = { vm.clearCache(); asking = null }) { Text(stringResource(R.string.settings_clear_confirm)) } },
            dismissButton = { TextButton(onClick = { asking = null }) { Text(stringResource(R.string.cancel)) } },
        )
    }

}

/**
 * "Security and server", one group under one title: masked addresses and the account's security when the server
 * offers them to this sign-in, or one row that signs in again when it would offer them after that, and always last
 * the row for server administration (it is there for every signed-in account). The shapes follow the rows shown.
 */
@Composable
internal fun SecurityGroup(
    state: SettingsState,
    onOpenMasked: () -> Unit,
    onOpenSecurity: () -> Unit,
    onSignInAgain: () -> Unit,
    onOpenAdmin: () -> Unit,
    onRetryFeatures: () -> Unit = {},
) {
    val features = state.features
    val offered = features as? FeaturesRow.Offered
    val showMasked = offered?.masked == true
    val showSecurity = offered?.security == true
    val showSignInAgain = features == FeaturesRow.SignInAgain
    val showUnavailable = features == FeaturesRow.Unavailable
    val count = listOf(showMasked, showSecurity, showSignInAgain, showUnavailable).count { it } + 1
    var index = 0
    SectionTitle(stringResource(R.string.settings_security_server))
    Group {
        if (showSignInAgain) {
            SettingsRow(
                Groups.shape(index++, count),
                stringResource(R.string.settings_sign_in_again_account),
                icon = { Icon(Icons.Filled.Lock, contentDescription = null) },
                onClick = onSignInAgain,
            )
        }
        if (showUnavailable) {
            SettingsRow(
                Groups.shape(index++, count),
                stringResource(R.string.offers_unknown),
                quiet = true,
                onClick = onRetryFeatures,
                trailing = { Text(stringResource(R.string.retry), color = MaterialTheme.colorScheme.primary, style = MaterialTheme.typography.labelLarge) },
            )
        }
        if (showMasked) {
            val used = state.maskedUsed
            val limit = state.maskedLimit
            SettingsRow(
                Groups.shape(index++, count),
                stringResource(R.string.masked_title),
                when {
                    used == null -> null
                    limit != null -> stringResource(R.string.masked_count_of, used, limit)
                    else -> pluralStringResource(R.plurals.masked_count, used, used)
                },
                icon = { Icon(painterResource(R.drawable.ic_mail), contentDescription = null) },
                onClick = onOpenMasked,
            )
        }
        if (showSecurity) {
            SettingsRow(
                Groups.shape(index++, count),
                stringResource(R.string.security_title),
                stringResource(R.string.security_settings_detail),
                icon = { Icon(Icons.Filled.Lock, contentDescription = null) },
                onClick = onOpenSecurity,
            )
        }
        ovh.kweb.mail.ui.admin.AdminSettingsRow(Groups.shape(index++, count), onOpenAdmin)
    }
}

/** The quiet line of the away message row: "Off", "On", "On until 21 Nov"; nothing while it is read or when it cannot be. */
@Composable
private fun awayLine(state: AwayRowState): String? {
    val line = (state as? AwayRowState.Known)?.line ?: return null
    val locale = remember { Locale.getDefault() }
    return when (line) {
        AwayLine.Off -> stringResource(R.string.away_state_off)
        AwayLine.On -> stringResource(R.string.away_state_on)
        is AwayLine.Ended -> stringResource(R.string.away_state_ended, AwayRules.shortDate(line.until, locale))
        is AwayLine.OnUntil -> stringResource(R.string.away_state_on_until, AwayRules.shortDate(line.until, locale))
        is AwayLine.OnFrom -> stringResource(R.string.away_state_on_from, AwayRules.shortDate(line.from, locale))
        is AwayLine.OnFromUntil ->
            stringResource(R.string.away_state_on_from_until, AwayRules.shortDate(line.from, locale), AwayRules.shortDate(line.until, locale))
    }
}

/** The quiet line of the filters row: "On" or "Off"; nothing while it is read or when it cannot be. */
@Composable
private fun filtersLine(state: FiltersRowState): String? = when (state) {
    FiltersRowState.On -> stringResource(R.string.filters_state_on)
    FiltersRowState.Off -> stringResource(R.string.filters_state_off)
    else -> null
}

/** The quiet line of the assistant row: "Off", "On", or the model's name; nothing while it is read or when it cannot be. */
@Composable
private fun assistantLine(state: AssistantRowState): String? {
    val line = (state as? AssistantRowState.Known)?.line ?: return null
    return when (line) {
        AssistantRules.StateLine.Off -> stringResource(R.string.assistant_state_off)
        AssistantRules.StateLine.On -> stringResource(R.string.assistant_state_on)
        is AssistantRules.StateLine.Model -> line.name
    }
}

@Composable
private fun StorageGroup(storage: StorageState) {
    when (storage) {
        StorageState.Loading -> Group {
            SettingsRow(Groups.shape(0, 1), stringResource(R.string.settings_storage_loading), trailing = {
                CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
            })
        }
        StorageState.Unavailable -> Group {
            SettingsRow(Groups.shape(0, 1), stringResource(R.string.settings_storage_unavailable), quiet = true)
        }
        is StorageState.Loaded -> Group {
            if (storage.quotas.isEmpty()) {
                SettingsRow(Groups.shape(0, 1), stringResource(R.string.settings_storage_none), quiet = true)
            }
            storage.quotas.forEachIndexed { index, quota -> QuotaRow(Groups.shape(index, storage.quotas.size), quota) }
        }
    }
}

/** One quota: its name, "x of y used" and a bar that turns to the warning colour above 90 percent. */
@Composable
private fun QuotaRow(shape: Shape, quota: Quota) {
    val colors = MaterialTheme.colorScheme
    val locale = remember { Locale.getDefault() }
    val kind = QuotaRules.kind(quota)
    val title = QuotaRules.name(quota)
        ?: stringResource(if (kind == QuotaRules.Kind.Bytes) R.string.settings_storage_mail else R.string.settings_storage_count)
    val used = QuotaRules.amount(quota.used, kind, locale)
    val limit = quota.limit
    val fraction = QuotaRules.fraction(quota.used, limit)
    val warning = QuotaRules.isWarning(quota.used, limit)
    val text = if (limit == null) {
        stringResource(R.string.quota_no_limit, used)
    } else {
        stringResource(R.string.quota_used_of, used, QuotaRules.amount(limit, kind, locale))
    }
    Column(
        Modifier.fillMaxWidth().clip(shape).background(colors.surfaceContainerLow).padding(horizontal = 20.dp, vertical = 14.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Text(title, style = MaterialTheme.typography.bodyLarge)
        Text(
            text,
            color = if (warning) colors.error else colors.onSurfaceVariant,
            fontWeight = if (warning) FontWeight.Bold else null,
            style = MaterialTheme.typography.bodyMedium,
        )
        if (fraction != null) {
            LinearProgressIndicator(
                progress = { fraction },
                modifier = Modifier.fillMaxWidth().padding(top = 6.dp).height(8.dp).clip(CircleShape),
                color = if (warning) colors.error else colors.primary,
                trackColor = colors.surfaceContainerHighest,
                gapSize = 0.dp,
                drawStopIndicator = {},
            )
        }
    }
}

/** The rows of one group, a small gap apart. */
@Composable
internal fun Group(modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    Column(modifier.padding(horizontal = 12.dp), verticalArrangement = Arrangement.spacedBy(3.dp)) { content() }
}

/**
 * One row of a group. [onClick] null: not a button. [quiet]: only a muted line. [checked] and [onCheckedChange] make the row one
 * switch (the [trailing] indicator must then be passive); [selected] makes it one radio choice that [onClick] picks.
 */
@Composable
internal fun SettingsRow(
    shape: Shape,
    title: String,
    detail: String? = null,
    icon: (@Composable () -> Unit)? = null,
    titleColor: Color = Color.Unspecified,
    quiet: Boolean = false,
    onClick: (() -> Unit)? = null,
    checked: Boolean? = null,
    onCheckedChange: ((Boolean) -> Unit)? = null,
    selected: Boolean? = null,
    enabled: Boolean = true,
    trailing: (@Composable () -> Unit)? = null,
) {
    val colors = MaterialTheme.colorScheme
    Row(
        Modifier
            .fillMaxWidth()
            .clip(shape)
            .background(colors.surfaceContainerLow)
            .then(
                when {
                    checked != null && onCheckedChange != null ->
                        Modifier.toggleable(value = checked, enabled = enabled, role = Role.Switch, onValueChange = onCheckedChange)
                    selected != null && onClick != null ->
                        Modifier.selectable(selected = selected, enabled = enabled, role = Role.RadioButton, onClick = onClick)
                    onClick != null -> Modifier.clickable(enabled = enabled, role = Role.Button, onClick = onClick)
                    else -> Modifier
                },
            )
            .heightIn(min = 56.dp)
            .padding(horizontal = 20.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        if (icon != null) icon()
        Column(Modifier.weight(1f)) {
            Text(
                title,
                color = if (quiet) colors.onSurfaceVariant else if (titleColor == Color.Unspecified) colors.onSurface else titleColor,
                style = MaterialTheme.typography.bodyLarge,
            )
            if (detail != null) {
                Text(detail, color = colors.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
            }
        }
        if (trailing != null) trailing()
    }
}

/**
 * The top of Settings: whose settings these are. The shown account's round letter, name and address; a tap opens the list of
 * accounts to switch (or to add one). With several accounts a chevron says so.
 */
@Composable
private fun AccountHeader(ui: AccountsUi) {
    val active = ui.rows.firstOrNull { it.active } ?: return
    var open by rememberSaveable { mutableStateOf(false) }
    val colors = MaterialTheme.colorScheme
    Row(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 12.dp, vertical = 4.dp)
            .clip(RoundedCornerShape(24.dp))
            .background(colors.surfaceContainerLow)
            .clickable(onClickLabel = stringResource(R.string.settings_account_header_hint)) { open = true }
            .padding(horizontal = 16.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Avatar(active.initial, size = 48.dp, strong = true, tone = active.tone)
        Column(Modifier.weight(1f)) {
            Text(active.label, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
            AccountRows.secondLine(active)?.let {
                Text(it, style = MaterialTheme.typography.bodyMedium, color = colors.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        Icon(Icons.Filled.KeyboardArrowDown, contentDescription = null, tint = colors.onSurfaceVariant)
    }
    // Without the sheet's own Settings row: this already is Settings.
    if (open) AccountSheet(title = stringResource(R.string.accounts_title), onDismiss = { open = false }, ui = AccountsUi(ui.rows, ui.onSwitch, ui.onAdd))
}

/** "This account" or "App": a larger heading over the sections that belong to one or the other. */
@Composable
private fun GroupHeading(text: String) {
    Text(
        text,
        modifier = Modifier.fillMaxWidth().padding(start = 28.dp, end = 20.dp, top = 28.dp, bottom = 0.dp).semantics { heading() },
        style = MaterialTheme.typography.titleLarge,
        color = MaterialTheme.colorScheme.primary,
    )
}

@Composable
internal fun SectionTitle(text: String) {
    Text(
        text.uppercase(ComposeLocale.current.platformLocale),
        modifier = Modifier.fillMaxWidth().padding(start = 32.dp, end = 20.dp, top = 20.dp, bottom = 8.dp).semantics { heading() },
        style = MaterialTheme.typography.labelMedium,
        fontWeight = FontWeight.Bold,
        letterSpacing = 0.8.sp,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
}

@StringRes
private fun windowLabel(window: SyncWindow): Int = when (window) {
    SyncWindow.LIGHT -> R.string.settings_window_light
    SyncWindow.STANDARD -> R.string.settings_window_standard
    SyncWindow.LARGE -> R.string.settings_window_large
    SyncWindow.EVERYTHING -> R.string.settings_window_everything
}

/** The account's name: one line of at most 40 characters; saving it blank removes it. */
@Composable
internal fun NameDialog(current: String, onSave: (String) -> Unit, onDismiss: () -> Unit) {
    var text by rememberSaveable { mutableStateOf(current) }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.settings_account_name)) },
        text = {
            OutlinedTextField(
                value = text,
                onValueChange = { text = it.lines().joinToString(" ").take(40) },
                singleLine = true,
                label = { Text(stringResource(R.string.settings_account_name_hint)) },
                supportingText = { Text(stringResource(R.string.settings_account_name_help)) },
            )
        },
        confirmButton = { TextButton(onClick = { onSave(text) }) { Text(stringResource(R.string.settings_save)) } },
        dismissButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.cancel)) } },
    )
}
