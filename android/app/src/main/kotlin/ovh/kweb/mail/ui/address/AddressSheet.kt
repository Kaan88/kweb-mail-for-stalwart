package ovh.kweb.mail.ui.address

import android.util.Log
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Create
import androidx.compose.material.icons.filled.Email
import androidx.compose.material.icons.filled.Person
import androidx.compose.material.icons.filled.Search
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.painter.Painter
import androidx.compose.ui.graphics.vector.rememberVectorPainter
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import ovh.kweb.mail.R
import ovh.kweb.mail.background.Background
import ovh.kweb.mail.ui.account.rememberCopier
import ovh.kweb.mail.ui.accounts.LocalAccountSession
import ovh.kweb.mail.ui.list.Avatar
import ovh.kweb.mail.ui.list.Sender
import uniffi.kweb_core.Address
import uniffi.kweb_core.Core

/** Where the address sheet's actions lead; given by the app around the signed-in screens. */
class AddressNav(
    /** A new message to [Address]. */
    val write: (Address) -> Unit,
    val openContact: (contactId: String) -> Unit,
    /** The contact form, new, with the name and the address filled in. */
    val addContact: (Address) -> Unit,
    /** The search, for the mail with this address in it (from, to or copy). */
    val findMail: (email: String) -> Unit,
)

val LocalAddressNav = staticCompositionLocalOf<AddressNav?> { null }

/** The user's contact that holds [email], read from the core (the address book, network when the cache has none); null when none does. */
suspend fun findContact(core: Core, email: String): AddressContact? = withContext(Dispatchers.IO) {
    val rows = core.contacts(email.trim()).rows
    for (row in AddressRules.candidates(rows, email)) {
        val detail = core.contact(row.id)
        val emails = detail.contact.emails.map { it.value }
        if (AddressRules.holds(emails, email)) return@withContext AddressContact(detail.id, detail.contact.name, emails)
    }
    null
}

/** What the sheet knows of the contact: still looking, found (or not), or the address book could not be read. */
private sealed interface Lookup {
    data object Looking : Lookup
    data class Done(val contact: AddressContact?) : Lookup
    data object Failed : Lookup
}

/**
 * One address in full, and what can be done with it: copy it, write to it, add it to the contacts or open the contact, and
 * find the mail with it. In the compose screen also [onRemove] and, when the contact has other addresses, [onSwitch] to one of
 * them ([inCompose]: no "Write to", the message is being written).
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun AddressSheet(
    address: Address,
    onDismiss: () -> Unit,
    inCompose: Boolean = false,
    onRemove: (() -> Unit)? = null,
    onSwitch: ((Address) -> Unit)? = null,
) {
    val nav = LocalAddressNav.current
    val session = LocalAccountSession.current
    // The account shown when a hide finishes, not the one this sheet was composed with.
    val current by rememberUpdatedState(session)
    val state = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val scope = rememberCoroutineScope()
    val openedFor = remember { session.record.id }
    var lookup by remember(address.email) { mutableStateOf<Lookup>(Lookup.Looking) }
    LaunchedEffect(address.email) {
        lookup = try {
            Lookup.Done(findContact(session.core, address.email))
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            Log.d(Background.TAG, "looking up a contact failed: ${e.javaClass.simpleName}")
            Lookup.Failed
        }
    }
    val close: (() -> Unit) -> Unit = { then ->
        scope.launch { state.hide() }.invokeOnCompletion { cause ->
            onDismiss()
            // A hide that was cancelled (Back during the animation) runs nothing, and nothing runs for another account.
            if (cause == null && AddressRules.sameAccount(openedFor, current.record.id)) then()
        }
    }
    val copy = rememberCopier(sensitive = false, onCopied = {})
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = state, containerColor = MaterialTheme.colorScheme.surfaceContainerLow) {
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).navigationBarsPadding().padding(bottom = 16.dp)) {
            Row(
                Modifier.fillMaxWidth().padding(horizontal = 24.dp, vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(16.dp),
            ) {
                Avatar(Sender.initial(address.name, address.email), size = 48.dp, strong = true)
                SelectionContainer(Modifier.weight(1f)) {
                    Column {
                        Text(
                            AddressRules.title(address),
                            style = MaterialTheme.typography.titleMedium,
                            fontWeight = FontWeight.Bold,
                            modifier = Modifier.semantics { heading() },
                        )
                        if (address.name.isNotBlank() && !AddressRules.same(address.name, address.email)) {
                            Text(address.email, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                    }
                }
            }
            HorizontalDivider(Modifier.padding(vertical = 8.dp))
            SheetRow(painterResource(R.drawable.ic_copy), stringResource(R.string.address_copy)) { close { copy(address.email.trim()) } }
            if (!inCompose && nav != null) {
                SheetRow(rememberVectorPainter(Icons.Filled.Create), stringResource(R.string.address_write)) { close { nav.write(address) } }
            }
            if (nav != null) {
                when (val found = lookup) {
                    Lookup.Looking -> Row(
                        Modifier.fillMaxWidth().heightIn(min = 56.dp).padding(horizontal = 24.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(20.dp),
                    ) {
                        CircularProgressIndicator(Modifier.size(24.dp), strokeWidth = 2.dp)
                        Text(stringResource(R.string.address_looking), color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    is Lookup.Done -> {
                        val contact = found.contact
                        if (contact != null) {
                            SheetRow(rememberVectorPainter(Icons.Filled.Person), stringResource(R.string.address_open_contact)) { close { nav.openContact(contact.id) } }
                        } else {
                            SheetRow(rememberVectorPainter(Icons.Filled.Add), stringResource(R.string.address_add_contact)) { close { nav.addContact(address) } }
                        }
                    }
                    // The address book could not be read (offline, no address book): adding is still offered.
                    Lookup.Failed -> SheetRow(rememberVectorPainter(Icons.Filled.Add), stringResource(R.string.address_add_contact)) { close { nav.addContact(address) } }
                }
                SheetRow(rememberVectorPainter(Icons.Filled.Search), stringResource(R.string.address_find_mail)) { close { nav.findMail(address.email.trim()) } }
            }
            if (onSwitch != null) {
                val others = AddressRules.otherAddresses((lookup as? Lookup.Done)?.contact, address.email)
                if (others.isNotEmpty()) {
                    Text(
                        stringResource(R.string.address_other_addresses),
                        style = MaterialTheme.typography.labelLarge,
                        color = MaterialTheme.colorScheme.primary,
                        modifier = Modifier.padding(start = 24.dp, end = 24.dp, top = 12.dp, bottom = 4.dp).semantics { heading() },
                    )
                    others.forEach { other ->
                        SheetRow(
                            rememberVectorPainter(Icons.Filled.Email),
                            other,
                            description = stringResource(R.string.address_switch_to, other),
                        ) { close { onSwitch(AddressRules.switched(address, other)) } }
                    }
                }
            }
            if (onRemove != null) {
                SheetRow(rememberVectorPainter(Icons.Filled.Close), stringResource(R.string.address_remove)) { close { onRemove() } }
            }
        }
    }
}

@Composable
private fun SheetRow(icon: Painter, label: String, description: String? = null, onClick: () -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 56.dp)
            .clickable(role = Role.Button, onClickLabel = description, onClick = onClick)
            .padding(horizontal = 24.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(20.dp),
    ) {
        Icon(icon, contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
        Text(label, style = MaterialTheme.typography.bodyLarge, modifier = Modifier.weight(1f))
    }
}
