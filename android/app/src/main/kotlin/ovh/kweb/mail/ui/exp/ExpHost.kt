package ovh.kweb.mail.ui.exp

import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.kyant.backdrop.backdrops.rememberLayerBackdrop

/** Reads the switches and shares them, and the recorded screen the bars and sheets look through, with everything below. */
@Composable
fun ExpHost(content: @Composable () -> Unit) {
    val context = LocalContext.current
    LaunchedEffect(Unit) { ExpState.load(context) }
    val settings by ExpState.settings.collectAsStateWithLifecycle()
    val layer = rememberLayerBackdrop()
    CompositionLocalProvider(
        LocalExp provides settings,
        LocalBackdropLayer provides (if (settings.overlay) layer else null),
    ) { content() }
}
