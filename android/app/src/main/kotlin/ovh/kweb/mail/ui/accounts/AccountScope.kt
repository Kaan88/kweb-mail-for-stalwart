package ovh.kweb.mail.ui.accounts

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import ovh.kweb.mail.R
import ovh.kweb.mail.ui.list.Avatar

/**
 * The one line at the top of a screen whose choices belong to a single account: its round letter and its name. Every such
 * screen uses it, so "whose settings are these" always looks the same. Shown only with several accounts (with one there is
 * nothing to tell apart).
 */
@Composable
fun AccountScopeHeader(modifier: Modifier = Modifier) {
    val rows = LocalAccountsUi.current.rows
    val active = rows.firstOrNull { it.active } ?: return
    if (!AccountRows.showsAccountNames(rows.size)) return
    val said = stringResource(R.string.accounts_delivery_for, active.label)
    Row(
        modifier.fillMaxWidth().padding(start = 32.dp, end = 20.dp, top = 8.dp, bottom = 8.dp).semantics { contentDescription = said },
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Avatar(active.initial, size = 24.dp, tone = active.tone)
        Text(
            active.label,
            style = MaterialTheme.typography.labelLarge,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}
