package ovh.kweb.mail.ui

import androidx.activity.compose.PredictiveBackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.ContentTransform
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.SeekableTransitionState
import androidx.compose.animation.core.rememberTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import kotlin.coroutines.cancellation.CancellationException

/** How the screen changes when the back stack does. */
enum class RouteMotion { None, Push, Pop, Fade }

object RouteMotionRules {
    /**
     * A route put on top slides in, a route taken off slides out the other way, a tab switch or a
     * stack rebuilt from elsewhere (a notification, a saved form) fades, and another account or an
     * unchanged top screen does not move at all.
     */
    fun of(before: List<Route>, after: List<Route>, accountChanged: Boolean): RouteMotion = when {
        accountChanged -> RouteMotion.None
        before.lastOrNull() == after.lastOrNull() -> RouteMotion.None
        BackStack.isRoot(before.last()) && BackStack.isRoot(after.last()) -> RouteMotion.Fade
        after.size > before.size && after.subList(0, before.size) == before -> RouteMotion.Push
        after.size < before.size && before.subList(0, after.size) == after -> RouteMotion.Pop
        else -> RouteMotion.Fade
    }

    /** What a back gesture shows underneath while it is dragged; null when back does not take a route off. */
    fun underneath(stack: List<Route>): Route? = if (stack.size > 1) stack[stack.size - 2] else null

    /** The root screen the bottom bar marks: the topmost tab on the stack, also while a screen is over it. */
    fun tab(stack: List<Route>): Route = stack.lastOrNull { BackStack.isRoot(it) } ?: stack.last()
}

/** A screen of one account; two equal routes of different accounts are different screens. */
private data class Shown(val account: String, val route: Route)

/**
 * The top of the back stack, animated: pushes slide in, pops slide out, and the system back gesture
 * drags the top screen away with the one underneath visible (predictive back). The gesture is only
 * this host's when no screen's own back handler is on (a sheet, the drawer, a selection, a form that
 * asks): those are registered later, so they win and no preview shows.
 *
 * [onShowing] names the routes composed right now (both sides while a change runs), so that their
 * view model stores are kept until the screen has gone.
 */
@Composable
fun RouteHost(
    stack: List<Route>,
    account: String,
    onBack: () -> Unit,
    onShowing: (Set<Route>) -> Unit,
    content: @Composable (Route) -> Unit,
) {
    val target = Shown(account, stack.last())
    val state = remember { SeekableTransitionState(target) }
    val previous = remember { arrayOf(stack to account) }
    var motion by remember { mutableStateOf(RouteMotion.None) }
    var progress by remember { mutableFloatStateOf(0f) }
    // The screen a back gesture in progress shows underneath.
    var below by remember { mutableStateOf<Shown?>(null) }
    val currentStack by rememberUpdatedState(stack)
    val currentAccount by rememberUpdatedState(account)
    val back by rememberUpdatedState(onBack)

    PredictiveBackHandler(enabled = stack.size > 1) { events ->
        val under = RouteMotionRules.underneath(currentStack)
        if (under == null) {
            events.collect {}
            return@PredictiveBackHandler
        }
        motion = RouteMotion.Pop
        progress = 0f
        below = Shown(currentAccount, under)
        try {
            events.collect { progress = it.progress }
            // The stack loses its top; the change of target below runs the rest of the way.
            back()
        } catch (e: CancellationException) {
            below = null
            throw e
        }
    }

    // While dragged, the transition follows the finger.
    LaunchedEffect(below, progress) {
        val b = below ?: return@LaunchedEffect
        if (state.targetState == target || state.targetState == b) state.seekTo(progress.coerceIn(0f, 1f), b)
    }
    // Let go short of the end: the screen goes back to where it was.
    LaunchedEffect(below) {
        if (below == null && state.targetState != target) state.animateTo(target)
    }

    LaunchedEffect(target) {
        val (beforeStack, beforeAccount) = previous[0]
        previous[0] = stack to account
        if (below == target) {
            // A finished back gesture.
            state.animateTo(target)
            below = null
            return@LaunchedEffect
        }
        below = null
        val m = RouteMotionRules.of(beforeStack, stack, beforeAccount != account)
        motion = m
        if (m == RouteMotion.None) state.snapTo(target) else state.animateTo(target)
    }

    val showing = setOf(state.currentState.route, state.targetState.route)
    LaunchedEffect(showing) { onShowing(showing) }

    val transition = rememberTransition(state, label = "route")
    transition.AnimatedContent(
        transitionSpec = { spec(motion) },
        contentKey = { RouteStateRules.key(it.account, it.route) },
    ) { shown -> content(shown.route) }
}

private const val SLIDE_MS = 300

private fun spec(motion: RouteMotion): ContentTransform = when (motion) {
    RouteMotion.None -> EnterTransition.None togetherWith ExitTransition.None
    RouteMotion.Push ->
        (slideInHorizontally(tween(SLIDE_MS, easing = FastOutSlowInEasing)) { it / 4 } + fadeIn(tween(SLIDE_MS / 2, SLIDE_MS / 6))) togetherWith
            (slideOutHorizontally(tween(SLIDE_MS, easing = FastOutSlowInEasing)) { -it / 4 } + fadeOut(tween(SLIDE_MS / 3)))
    // Linear, so that a dragged pop sits exactly where the finger is; the leaving screen stays on top.
    RouteMotion.Pop ->
        ContentTransform(
            slideInHorizontally(tween(SLIDE_MS, easing = LinearEasing)) { -it / 4 } + fadeIn(tween(SLIDE_MS, easing = LinearEasing)),
            slideOutHorizontally(tween(SLIDE_MS, easing = LinearEasing)) { it / 3 } + fadeOut(tween(SLIDE_MS, easing = LinearEasing)),
            targetContentZIndex = -1f,
        )
    RouteMotion.Fade -> fadeIn(tween(220, 90)) togetherWith fadeOut(tween(90))
}
