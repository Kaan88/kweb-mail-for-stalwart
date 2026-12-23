package ovh.kweb.mail.ui.settings

import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import ovh.kweb.mail.R
import ovh.kweb.mail.ui.accounts.LocalAccountSession
import ovh.kweb.mail.ui.theme.KwebSwitch

/** "Birthdays from contacts", for the account in view. The agenda reads it each time it comes up. */
@Composable
internal fun BirthdaysSettingRow(shape: Shape) {
    val session = LocalAccountSession.current
    val settings = remember(session) { session.settings }
    var on by remember(settings) { mutableStateOf(settings.birthdaysEnabled) }
    SettingsRow(
        shape,
        stringResource(R.string.birthday_setting),
        stringResource(R.string.birthday_setting_detail),
        icon = { Icon(painterResource(R.drawable.ic_cake), contentDescription = null) },
        checked = on,
        onCheckedChange = {
            on = it
            settings.birthdaysEnabled = it
        },
        trailing = { KwebSwitch(checked = on, onCheckedChange = null) },
    )
}
