package ovh.kweb.mail.ui.calendar

import androidx.annotation.StringRes
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import ovh.kweb.mail.R
import uniffi.kweb_core.EventDetail
import uniffi.kweb_core.Occurrence

/**
 * Calendars that are filled from an iCal subscription: the next refresh would write over any change, so the core gives them
 * without the right to write and refuses every change. Here is only what the screens show of that.
 */
object SubscribedCalendars {
    /** Why the entry can only be read, for its screen; null where there is nothing to explain. */
    @StringRes
    fun line(detail: EventDetail): Int? = if (detail.fromSubscription) R.string.cal_subscribed else null

    /** What the editor says instead of a form. */
    @StringRes
    fun editorLine(fromSubscription: Boolean): Int = if (fromSubscription) R.string.cal_subscribed else R.string.cal_read_only

    /** Whether a task can be ticked in a list: not one in a calendar that can only be read. */
    fun tickable(entry: Occurrence, selecting: Boolean, readOnly: Set<String>): Boolean =
        !selecting && CalendarSelectionRules.selectable(entry, readOnly)
}

/** The line under the title of an entry from a subscription. */
@Composable
internal fun SubscribedLine(detail: EventDetail) {
    SubscribedCalendars.line(detail)?.let {
        Text(
            stringResource(it),
            modifier = Modifier.padding(start = 24.dp, end = 24.dp, bottom = 16.dp),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}
