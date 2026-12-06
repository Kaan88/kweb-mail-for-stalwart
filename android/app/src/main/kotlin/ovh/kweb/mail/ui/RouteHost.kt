package ovh.kweb.mail.ui

import androidx.activity.OnBackPressedDispatcher
import androidx.activity.OnBackPressedDispatcherOwner
import androidx.activity.compose.LocalOnBackPressedDispatcherOwner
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
import androidx.compose.foundation.layout.Box
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.pointerInput
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import kotlin.coroutines.cancellation.CancellationException

/** How the screen changes when the back stack does. */
enum class RouteMotion { None, Push, Pop, Fade }

object RouteMotionRules {
    /**
     * A route put on top slides in, a route taken off slides out the other way, a tab switch or a
     * stack rebuilt from elsewhere (a notification, a saved form) fades, and an unchanged top screen
     * does not move. (Another account gets a host of its own, so it never animates.)
     */
    fun of(before: List<Route>, after: List<Route>): RouteMotion = when {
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

    /** A finished back gesture takes the top off only if the stack is still the one it started on (no notification rebuilt it). */
    fun gestureMayPop(atStart: List<Route>, now: List<Route>): Boolean = atStart == now

    /** The stack as far as [route]: what a screen sees under itself, also while it is leaving (then [kept], the last seen). */
    fun upTo(stack: List<Route>, route: Route, kept: List<Route>?): List<Route> {
        val i = stack.lastIndexOf(route)
        return if (i >= 0) stack.subList(0, i + 1) else kept ?: stack
    }
}

/**
 * False for a screen that is not the top of the stack: shown under a back gesture or still animating away.
 * Such a screen takes no touch and its back handlers are off; a screen can also skip costly work while it is false.
 */
val LocalRouteActive = compositionLocalOf { true }

/** A screen of one account; two equal routes of different accounts are different screens. */
private data class Shown(val account: String, val route: Route)

/** A dispatcher nobody calls: the back handlers of a screen that is not on top register here and stay off. */
private class InertBack(override val lifecycle: Lifecycle) : OnBackPressedDispatcherOwner {
    override val onBackPressedDispatcher = OnBackPressedDispatcher()
}

/**
 * The top of the back stack, animated: pushes slide in, pops slide out, and the system back gesture
 * drags the top screen away with the one underneath visible (predictive back). The gesture is only
 * this host's when no screen's own back handler is on (a sheet, the drawer, a selection, a form that
 * asks): those are registered later, so they win and no preview shows. Only the top screen is active
 * ([LocalRouteActive]): the one under a drag and the ones animating away take no touch and their back
 * handlers are off, so they cannot take a gesture or open a second screen.
 *
 * [onShowing] names the routes composed right now, so that their view model stores and saved state are
 * kept until the screen has really gone.
 */
@OptIn(androidx.compose.animation.ExperimentalSharedTransitionApi::class)
@Composable
fun RouteHost(
    stack: List<Route>,
    account: String,
    onBack: () -> Unit,
    onShowing: (Set<Route>) -> Unit,
    content: @Composable (Route) -> Unit,
) {
    val target = Shown(account, stack.last())
    val top = rememberUpdatedState(target)
    val state = remember { SeekableTransitionState(target) }
    // The stack as it was at the last composition: what a change is measured against.
    val lastSeen = remember { arrayOf(stack) }
    val change = remember(target) { RouteMotionRules.of(lastSeen[0], stack) }
    SideEffect { lastSeen[0] = stack }
    var motion by remember { mutableStateOf(RouteMotion.None) }
    var progress by remember { mutableFloatStateOf(0f) }
    // The screen a back gesture in progress shows underneath.
    var below by remember { mutableStateOf<Shown?>(null) }
    val currentStack by rememberUpdatedState(stack)
    val currentAccount by rememberUpdatedState(account)
    val back by rememberUpdatedState(onBack)
    val showing by rememberUpdatedState(onShowing)

    PredictiveBackHandler(enabled = stack.size > 1) { events ->
        val atStart = currentStack
        val under = RouteMotionRules.underneath(atStart)
        if (under == null) {
            events.collect {}
            return@PredictiveBackHandler
        }
        motion = RouteMotion.Pop
        progress = 0f
        below = Shown(currentAccount, under)
        try {
            events.collect { progress = it.progress }
            // The stack loses its top; the change of target runs the rest of the way.
            if (RouteMotionRules.gestureMayPop(atStart, currentStack)) back() else below = null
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
        if (below == target) {
            // A finished back gesture.
            state.animateTo(target)
            below = null
            return@LaunchedEffect
        }
        below = null
        motion = change
        if (change == RouteMotion.None) state.snapTo(target) else state.animateTo(target)
    }

    val composed = remember { HashSet<Route>() }
    val realBack = LocalOnBackPressedDispatcherOwner.current
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val inert = remember(lifecycle) { InertBack(lifecycle) }

    val transition = rememberTransition(state, label = "route")
    androidx.compose.animation.SharedTransitionLayout {
    val sharedScope = this
    transition.AnimatedContent(
        transitionSpec = { spec(motion) },
        contentKey = { RouteStateRules.key(it.account, it.route) },
    ) { shown ->
        DisposableEffect(shown) {
            composed += shown.route
            showing(composed.toSet())
            onDispose {
                composed -= shown.route
                showing(composed.toSet())
            }
        }
        val active = shown == top.value
        Box {
            CompositionLocalProvider(
                LocalOnBackPressedDispatcherOwner provides (if (active && realBack != null) realBack else inert),
                LocalRouteActive provides active,
                ovh.kweb.mail.ui.exp.LocalSharedScope provides sharedScope,
                ovh.kweb.mail.ui.exp.LocalAnimScope provides this@AnimatedContent,
            ) { content(shown.route) }
            if (!active) {
                // Takes every touch, so that a leaving or previewed screen cannot be tapped.
                Box(
                    Modifier.matchParentSize().pointerInput(Unit) {
                        awaitPointerEventScope { while (true) awaitPointerEvent().changes.forEach { it.consume() } }
                    },
                )
            }
        }
    }
    }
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
            // Fully opaque all the way (as the system's own back preview): the slide carries it off the screen; a fade let text ghost through.
            slideOutHorizontally(tween(SLIDE_MS, easing = LinearEasing)) { it },
            targetContentZIndex = -1f,
        )
    RouteMotion.Fade -> fadeIn(tween(220, 90)) togetherWith fadeOut(tween(90))
}
