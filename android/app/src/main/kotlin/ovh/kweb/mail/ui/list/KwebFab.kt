package ovh.kweb.mail.ui.list

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.foundation.LocalIndication
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ExtendedFloatingActionButton
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import ovh.kweb.mail.ui.exp.Chrome
import ovh.kweb.mail.ui.exp.InteractiveHighlight
import ovh.kweb.mail.ui.exp.LocalElementBackdrop
import ovh.kweb.mail.ui.exp.LocalExp
import ovh.kweb.mail.ui.exp.expPane

/** The one add button of the tabs: an icon and a word, in the primary container, as Mail's "Compose". */
@Composable
fun KwebFab(icon: ImageVector, text: String, onClick: () -> Unit, modifier: Modifier = Modifier) {
    val exp = LocalExp.current
    val backdrop = LocalElementBackdrop.current
    val colors = MaterialTheme.colorScheme
    // The bars float over the content in the experiments: the button stays above them.
    val lifted = modifier.then(if (exp.overlay) Modifier.padding(bottom = 76.dp) else Modifier)
    if (exp.chrome == Chrome.Glass && backdrop != null) {
        // Liquid glass: a pane that bulges and follows the finger, with the light of the touch on it.
        val scope = rememberCoroutineScope()
        val highlight = remember(scope) { InteractiveHighlight(animationScope = scope) }
        Row(
            lifted
                .semantics(mergeDescendants = true) { contentDescription = text }
                .graphicsLayer {
                    val p = highlight.pressProgress
                    val s = 1f + 0.08f * p
                    scaleX = s
                    scaleY = s
                    translationX = highlight.offset.x * 0.06f
                    translationY = highlight.offset.y * 0.06f
                }
                .expPane(backdrop, RoundedCornerShape(20.dp), colors.primaryContainer, Chrome.Glass)
                .then(highlight.modifier)
                .clickable(interactionSource = null, indication = null, role = Role.Button, onClick = onClick)
                .then(highlight.gestureModifier)
                .height(56.dp)
                .padding(horizontal = 20.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            CompositionLocalProvider(LocalContentColor provides colors.onPrimaryContainer) {
                Icon(icon, contentDescription = null, modifier = Modifier.size(24.dp))
                Text(text, style = MaterialTheme.typography.labelLarge)
            }
        }
        return
    }
    if (exp.expressive) {
        // Springy: the button gives under the finger and bounces back past its size; the corners go rounder while it is pressed.
        val source = remember { MutableInteractionSource() }
        val pressed by source.collectIsPressedAsState()
        val scale by animateFloatAsState(if (pressed) 0.92f else 1f, spring(dampingRatio = 0.35f, stiffness = 500f), label = "fab scale")
        val corner by animateFloatAsState(if (pressed) 28f else 20f, spring(dampingRatio = 0.5f, stiffness = 500f), label = "fab corner")
        ExtendedFloatingActionButton(
            onClick = onClick,
            modifier = lifted.graphicsLayer { scaleX = scale; scaleY = scale }.semantics(mergeDescendants = true) { contentDescription = text },
            icon = { Icon(icon, contentDescription = null) },
            text = { Text(text) },
            shape = RoundedCornerShape(corner.coerceAtLeast(0f).dp),
            containerColor = colors.primaryContainer,
            contentColor = colors.onPrimaryContainer,
            interactionSource = source,
        )
        return
    }
    ExtendedFloatingActionButton(
        onClick = onClick,
        modifier = lifted.semantics(mergeDescendants = true) { contentDescription = text },
        icon = { Icon(icon, contentDescription = null) },
        text = { Text(text) },
        shape = RoundedCornerShape(20.dp),
        containerColor = colors.primaryContainer,
        contentColor = colors.onPrimaryContainer,
    )
}
