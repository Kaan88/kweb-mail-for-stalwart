package ovh.kweb.mail.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.staticCompositionLocalOf
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.emptyFlow

/** The taps on the entry of the bottom bar whose screen is already shown ([AppViewModel.reselected]). */
val LocalReselected = staticCompositionLocalOf<Flow<Route>> { emptyFlow() }

/** Runs [onTop] (scroll the list to its top) each time the bottom bar entry of [root] is tapped while it is shown. */
@Composable
fun ReselectToTop(root: Route, onTop: suspend () -> Unit) {
    val taps = LocalReselected.current
    val action = rememberUpdatedState(onTop)
    LaunchedEffect(taps, root) { taps.collectLatest { if (it == root) action.value() } }
}
