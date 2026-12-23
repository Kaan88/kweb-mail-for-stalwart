package ovh.kweb.mail.ui.calendar

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import ovh.kweb.mail.R
import uniffi.kweb_core.AgendaBirthday

/**
 * The birthdays of a day, under its heading: an icon, the name and the age, with no container, so they do not look like an entry.
 * A tap opens the contact ([onOpen]; null while it must not); there is nothing else to do with one.
 */
@Composable
internal fun BirthdayLines(birthdays: List<AgendaBirthday>, onOpen: ((contactId: String) -> Unit)?) {
    val colors = MaterialTheme.colorScheme
    for (birthday in birthdays) {
        val age = birthday.age?.toInt()
        Row(
            Modifier
                .fillMaxWidth()
                .padding(horizontal = 14.dp)
                .clip(RoundedCornerShape(20.dp))
                .then(
                    if (onOpen != null) {
                        Modifier.clickable(role = Role.Button, onClickLabel = stringResource(R.string.birthday_open)) { onOpen(birthday.contactId) }
                    } else {
                        Modifier.semantics(mergeDescendants = true) { }
                    },
                )
                .heightIn(min = 48.dp)
                .padding(horizontal = 14.dp, vertical = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Icon(painterResource(R.drawable.ic_cake), contentDescription = null, tint = colors.onSurfaceVariant, modifier = Modifier.size(20.dp))
            Column(Modifier.weight(1f)) {
                Text(birthday.name, color = colors.onSurface, style = MaterialTheme.typography.bodyLarge)
                Text(
                    if (age != null) pluralStringResource(R.plurals.birthday_age, age, age) else stringResource(R.string.birthday_label),
                    color = colors.onSurfaceVariant,
                    style = MaterialTheme.typography.bodySmall,
                )
            }
        }
    }
}
