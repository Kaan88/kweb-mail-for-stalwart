package ovh.kweb.mail.ui.exp

import androidx.compose.animation.AnimatedVisibilityScope
import androidx.compose.animation.ExperimentalSharedTransitionApi
import androidx.compose.animation.SharedTransitionScope
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.interaction.InteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.animation.core.animateFloat
import androidx.compose.ui.Modifier
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.unit.dp

/** The scopes the shared elements need: set by the route host around the screens. */
@OptIn(ExperimentalSharedTransitionApi::class)
val LocalSharedScope = compositionLocalOf<SharedTransitionScope?> { null }
val LocalAnimScope = compositionLocalOf<AnimatedVisibilityScope?> { null }

/** The conversation a list row or a thread screen stands for (its thread id); null where nothing is shared. */
/** The conversation whose row was tapped last: only it shares its avatar and subject with the conversation screen. */
object ExpOpening {
    val threadId = androidx.compose.runtime.mutableStateOf<String?>(null)
    private var subject: String? = null

    fun set(id: String, subjectText: String) {
        subject = subjectText
        threadId.value = id
    }

    /** The subject of the row that was tapped, to show until the conversation has loaded its own. */
    fun subjectFor(id: String): String? = if (id == threadId.value) subject?.takeIf { it.isNotEmpty() } else null
}

val LocalShareId = compositionLocalOf<String?> { null }

/**
 * Marks this element as the same one on the list and on the conversation screen: it flies from one to the other when the
 * route changes. [part] says which element it is ("avatar", "subject"). Does nothing when the switch is off or no host is there.
 */
@OptIn(ExperimentalSharedTransitionApi::class)
@Composable
fun Modifier.expShared(part: String, bounds: Boolean = false, id: String? = LocalShareId.current): Modifier {
    val exp = LocalExp.current
    val scope = LocalSharedScope.current
    val anim = LocalAnimScope.current
    // Only the row that was tapped takes part: the other rows' texts must not fly about in the overlay.
    if (!exp.shared || scope == null || anim == null || id == null || id != ExpOpening.threadId.value) return this
    return with(scope) {
        val state = rememberSharedContentState("$part:$id")
        if (bounds) {
            this@expShared.sharedBounds(
                state, anim, enter = fadeIn(), exit = fadeOut(),
                resizeMode = SharedTransitionScope.ResizeMode.scaleToBounds(androidx.compose.ui.layout.ContentScale.FillWidth, androidx.compose.ui.Alignment.CenterStart),
            )
        } else {
            this@expShared.sharedElement(state, anim)
        }
    }
}

/** A scale that gives under a finger and bounces back past its size, when "expressive" is on; 1 otherwise. */
@Composable
fun springPress(source: InteractionSource, pressedScale: Float = 0.94f): Float {
    val exp = LocalExp.current
    val pressed by source.collectIsPressedAsState()
    val scale by animateFloatAsState(
        if (exp.expressive && pressed) pressedScale else 1f,
        spring(dampingRatio = 0.35f, stiffness = 600f),
        label = "press",
    )
    return scale
}

fun Modifier.scaled(scale: Float): Modifier = if (scale == 1f) this else graphicsLayer { scaleX = scale; scaleY = scale }

/**
 * The pull-to-refresh indicator in the expressive form: a shape that morphs through a cycle of rounded shapes (hand-made: this app's material3 is 1.4.0, whose
 * expressive LoadingIndicator is not public). [topRoom] is the height of a bar over the list.
 */
@Composable
fun androidx.compose.foundation.layout.BoxScope.ExpRefreshIndicator(
    state: androidx.compose.material3.pulltorefresh.PullToRefreshState,
    isRefreshing: Boolean,
    topRoom: androidx.compose.ui.unit.Dp,
) {
    val colors = androidx.compose.material3.MaterialTheme.colorScheme
    val threshold = androidx.compose.material3.pulltorefresh.PullToRefreshDefaults.PositionalThreshold
    androidx.compose.foundation.layout.Box(
        Modifier
            .align(androidx.compose.ui.Alignment.TopCenter)
            .padding(top = topRoom)
            .size(48.dp)
            .graphicsLayer {
                val f = if (isRefreshing) 1f else state.distanceFraction.coerceIn(0f, 1.3f)
                translationY = f * threshold.toPx() - size.height
                alpha = f.coerceIn(0f, 1f)
            }
            .shadow(4.dp, androidx.compose.foundation.shape.CircleShape)
            .background(colors.surfaceContainerHigh, androidx.compose.foundation.shape.CircleShape),
        contentAlignment = androidx.compose.ui.Alignment.Center,
    ) {
        if (isRefreshing) {
            MorphLoader(Modifier.size(32.dp))
        } else {
            MorphLoader(Modifier.size(32.dp), progress = { state.distanceFraction.coerceIn(0f, 1f) })
        }
    }
}

/** A loading mark: the morphing shape when "expressive" is on, the ordinary circle otherwise. */
@Composable
fun KwebLoading(modifier: Modifier = Modifier) {
    if (LocalExp.current.expressive) {
        MorphLoader(modifier)
    } else {
        androidx.compose.material3.CircularProgressIndicator(modifier)
    }
}

/**
 * A hand-made "shape morph" loading mark (material3 1.4.0 keeps the expressive LoadingIndicator internal): a rounded blob whose outline
 * is a radius of a few cosine waves; their weights trade places over time, so it runs from a three-lobed shape to four, five and six
 * lobes and round again, turning as it goes. With [progress] (a pull) it turns and grows with the finger instead.
 */
@Composable
fun MorphLoader(modifier: Modifier = Modifier, progress: (() -> Float)? = null) {
    val color = androidx.compose.material3.MaterialTheme.colorScheme.primary
    val infinite = androidx.compose.animation.core.rememberInfiniteTransition(label = "morph")
    val running by infinite.animateFloat(
        0f, 1f,
        androidx.compose.animation.core.infiniteRepeatable(androidx.compose.animation.core.tween(2600, easing = androidx.compose.animation.core.LinearEasing)),
        label = "phase",
    )
    androidx.compose.foundation.Canvas(modifier) {
        val pull = progress?.invoke()
        val phase = if (pull != null) pull * 1.5f else running
        val grow = if (pull != null) 0.55f + 0.45f * pull else 1f
        val ns = intArrayOf(3, 4, 5, 6)
        // Each wave swells and fades in turn: a smooth bump around its own slot of the cycle.
        val weights = FloatArray(4) { i ->
            val d = ((phase * 4f - i) % 4f + 4f) % 4f
            val dist = minOf(d, 4f - d)
            (1f - dist).coerceAtLeast(0f).let { it * it * (3f - 2f * it) }
        }
        val r0 = size.minDimension / 2f * 0.78f * grow
        val path = androidx.compose.ui.graphics.Path()
        val steps = 72
        for (k in 0..steps) {
            val a = (k.toFloat() / steps) * (2f * Math.PI.toFloat())
            var r = 1f
            for (i in 0..3) r += 0.16f * weights[i] * kotlin.math.cos(ns[i] * a)
            val x = center.x + r0 * r * kotlin.math.cos(a)
            val y = center.y + r0 * r * kotlin.math.sin(a)
            if (k == 0) path.moveTo(x, y) else path.lineTo(x, y)
        }
        path.close()
        rotate(phase * 360f * 1.5f, center) { drawPath(path, color) }
    }
}
