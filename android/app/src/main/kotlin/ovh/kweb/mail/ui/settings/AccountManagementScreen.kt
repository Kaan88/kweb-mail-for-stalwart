package ovh.kweb.mail.ui.settings

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.ExitToApp
import androidx.compose.material.icons.filled.Edit
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import ovh.kweb.mail.R
import ovh.kweb.mail.ui.accounts.AccountRows
import ovh.kweb.mail.ui.accounts.LocalAccountsUi
import ovh.kweb.mail.ui.delivery.DeliveryViewModel
import ovh.kweb.mail.ui.delivery.SignOutDialog
import ovh.kweb.mail.ui.list.Groups

/**
 * The account's own tools on one screen, away from the everyday settings: its name, where it is, signing out (or
 * removing it), masked addresses, the account's security and server administration.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun AccountManagementScreen(
    onBack: () -> Unit,
    onOpenAdmin: () -> Unit,
    onOpenMasked: () -> Unit,
    onOpenSecurity: () -> Unit,
    onSignInAgain: () -> Unit,
    vm: SettingsViewModel = viewModel(),
    delivery: DeliveryViewModel = viewModel(),
) {
    val state by vm.state.collectAsStateWithLifecycle()
    val deliveryState by delivery.state.collectAsStateWithLifecycle()
    val signOutPrompt by delivery.signOutPrompt.collectAsStateWithLifecycle()
    val snackbar = remember { SnackbarHostState() }
    val resources = LocalResources.current
    var naming by remember { mutableStateOf(false) }

    LifecycleResumeEffect(vm) {
        vm.load()
        onPauseOrDispose { }
    }
    // "Signing out did not work" comes back from the shared flow.
    LaunchedEffect(delivery) { delivery.messages.collect { snackbar.showSnackbar(resources.getString(it)) } }
    LaunchedEffect(vm) { vm.messages.collect { snackbar.showSnackbar(it.resolve(resources)) } }

    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(stringResource(R.string.account_management_title)) },
                navigationIcon = {
                    IconButton(onClick = onBack) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = stringResource(R.string.back))
                    }
                },
                colors = TopAppBarDefaults.topAppBarColors(containerColor = MaterialTheme.colorScheme.background),
            )
        },
        snackbarHost = { SnackbarHost(snackbar) },
        containerColor = MaterialTheme.colorScheme.background,
    ) { padding ->
        Column(Modifier.padding(padding).fillMaxWidth().verticalScroll(rememberScrollState()).padding(bottom = 24.dp)) {
            // With several accounts, the title says which one these belong to.
            val accounts = LocalAccountsUi.current.rows
            val shown = accounts.firstOrNull { it.active }
            val several = AccountRows.showsAccountNames(accounts.size)
            SectionTitle(
                if (several && shown != null) stringResource(R.string.accounts_settings_account) + " · " + shown.label else stringResource(R.string.settings_account),
            )
            Group {
                SettingsRow(
                    Groups.shape(0, 3),
                    stringResource(R.string.settings_account_name),
                    state.accountName.ifEmpty { stringResource(R.string.settings_account_name_none) },
                    icon = { Icon(Icons.Filled.Edit, contentDescription = null) },
                    onClick = { naming = true },
                )
                SettingsRow(Groups.shape(1, 3), stringResource(R.string.settings_name), state.name.ifEmpty { "…" })
                SettingsRow(Groups.shape(2, 3), stringResource(R.string.settings_server), state.server.ifEmpty { "…" })
            }

            SecurityGroup(state, onOpenMasked, onOpenSecurity, onSignInAgain, onOpenAdmin)

            // Last and apart: the one action here that cannot be undone by a tap.
            Spacer(Modifier.height(24.dp))
            Group {
                SettingsRow(
                    Groups.shape(0, 1),
                    stringResource(if (several) R.string.accounts_remove else R.string.sign_out),
                    if (deliveryState.signingOut) stringResource(R.string.settings_signing_out) else null,
                    icon = { Icon(Icons.AutoMirrored.Filled.ExitToApp, contentDescription = null, tint = MaterialTheme.colorScheme.error) },
                    titleColor = MaterialTheme.colorScheme.error,
                    onClick = if (deliveryState.signingOut) null else ({ delivery.askSignOut() }),
                )
            }
        }
    }

    if (naming) {
        NameDialog(state.accountName, onSave = { vm.setAccountName(it); naming = false }, onDismiss = { naming = false })
    }
    signOutPrompt?.let {
        SignOutDialog(it, onConfirm = delivery::signOut, onDismiss = delivery::dismissSignOutPrompt, several = AccountRows.showsAccountNames(LocalAccountsUi.current.rows.size))
    }
}
