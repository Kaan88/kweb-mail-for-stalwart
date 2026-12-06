package ovh.kweb.mail.ui.exp

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.EaseOut
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Badge
import androidx.compose.material3.BadgedBox
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.SheetState
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.util.fastCoerceIn
import androidx.compose.ui.util.fastRoundToInt
import androidx.compose.ui.util.lerp
import com.kyant.backdrop.Backdrop
import com.kyant.backdrop.backdrops.layerBackdrop
import com.kyant.backdrop.backdrops.rememberCombinedBackdrop
import com.kyant.backdrop.backdrops.rememberLayerBackdrop
import com.kyant.backdrop.drawBackdrop
import com.kyant.backdrop.effects.blur
import com.kyant.backdrop.effects.lens
import com.kyant.backdrop.effects.vibrancy
import com.kyant.backdrop.highlight.Highlight
import com.kyant.backdrop.shadow.InnerShadow
import com.kyant.backdrop.shadow.Shadow
import com.kyant.shapes.Capsule
import kotlinx.coroutines.launch
import ovh.kweb.mail.R
import ovh.kweb.mail.ui.MainTab
import ovh.kweb.mail.ui.MainTabs
import ovh.kweb.mail.ui.Route
import kotlin.math.abs
import kotlin.math.sign

/** The backdrop that the elements of one screen (its top bar, its add button) look through; set by the screen. */
val LocalElementBackdrop = compositionLocalOf<Backdrop?> { null }

/**
 * Makes [this] a pane of glass over [backdrop]. Frost: the content behind is blurred and tinted with [tint] (a theme colour at
 * partial alpha, so the text on it stays readable). Glass: the same plus a lens at the edges, a specular rim and a shadow.
 * Translucent (Android 11 and older): only the tint, a little more opaque.
 */
@Composable
fun Modifier.expPane(backdrop: Backdrop?, shape: Shape, tint: Color, chrome: Chrome): Modifier = when {
    chrome == Chrome.Plain -> this
    backdrop == null || chrome == Chrome.Translucent -> background(tint.copy(alpha = 0.9f), shape)
    chrome == Chrome.Frost -> {
        val blurPx = with(LocalDensity.current) { 20.dp.toPx() }
        drawBackdrop(
            backdrop = backdrop,
            shape = { shape },
            effects = {
                vibrancy()
                blur(blurPx)
            },
            highlight = null,
            shadow = null,
            onDrawSurface = { drawRect(tint.copy(alpha = 0.62f)) },
        )
    }
    else -> {
        val density = LocalDensity.current
        val blurPx = with(density) { 3.dp.toPx() }
        val a = with(density) { 10.dp.toPx() }
        val b = with(density) { 18.dp.toPx() }
        drawBackdrop(
            backdrop = backdrop,
            shape = { shape },
            effects = {
                vibrancy()
                blur(blurPx)
                lens(a, b, chromaticAberration = true)
            },
            onDrawSurface = { drawRect(tint.copy(alpha = 0.55f)) },
        )
    }
}

/** A bottom sheet that looks through the screen when a glass or frost effect is on; the ordinary sheet otherwise. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ExpSheet(
    onDismissRequest: () -> Unit,
    sheetState: SheetState = rememberModalBottomSheetState(),
    containerColor: Color = MaterialTheme.colorScheme.surfaceContainerLow,
    content: @Composable androidx.compose.foundation.layout.ColumnScope.() -> Unit,
) {
    val chrome = LocalExp.current.chrome
    val backdrop = LocalBackdropLayer.current
    if (chrome == Chrome.Plain || chrome == Chrome.Translucent) {
        ModalBottomSheet(
            onDismissRequest = onDismissRequest,
            sheetState = sheetState,
            containerColor = if (chrome == Chrome.Translucent) containerColor.copy(alpha = 0.93f) else containerColor,
            content = content,
        )
    } else {
        ModalBottomSheet(
            onDismissRequest = onDismissRequest,
            sheetState = sheetState,
            containerColor = Color.Transparent,
            tonalElevation = 0.dp,
            dragHandle = null,
        ) {
            val shape = RoundedCornerShape(topStart = 28.dp, topEnd = 28.dp)
            Column(Modifier.fillMaxWidth().expPane(backdrop, shape, containerColor, Chrome.Frost)) {
                Box(
                    Modifier.align(Alignment.CenterHorizontally).padding(vertical = 10.dp).size(32.dp, 4.dp)
                        .clip(RoundedCornerShape(2.dp)).background(MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.4f)),
                )
                androidx.compose.runtime.CompositionLocalProvider(LocalContentColor provides MaterialTheme.colorScheme.onSurface) { content() }
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// The bottom bar.
// ---------------------------------------------------------------------------------------------------------------------

/** One tab as icon and word, with the number of unread mail on Mail. */
@Composable
private fun TabFace(tab: MainTab, badge: Int, bold: Boolean, iconScale: Float = 1f) {
    val label = stringResource(tab.label)
    Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center) {
        val icon: @Composable () -> Unit = {
            Icon(painterResource(tab.icon), contentDescription = null, modifier = Modifier.size(24.dp).graphicsLayer { scaleX = iconScale; scaleY = iconScale })
        }
        if (tab.route == Route.MailList && badge > 0) {
            val description = pluralStringResource(R.plurals.unread_count, badge, badge)
            BadgedBox(
                badge = { Badge { Text(if (badge > 99) "99+" else badge.toString()) } },
                modifier = Modifier.semantics { contentDescription = "$label, $description" },
            ) { icon() }
        } else {
            icon()
        }
        Text(
            label,
            fontSize = 11.sp,
            fontWeight = if (bold) FontWeight.Bold else FontWeight.Medium,
            maxLines = 1,
            softWrap = false,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

/**
 * The bar of the four or five tabs for the effects other than glass: flush at the bottom, frosted, and with the selected tab's
 * pill morphing (a spring that overshoots: from a small rounded square into a wide pill) when "expressive" is on.
 */
@Composable
fun ExpNavBar(selected: Route, mailUnread: Int, onSelect: (Route) -> Unit, homeOn: Boolean) {
    val exp = LocalExp.current
    val colors = MaterialTheme.colorScheme
    val tabs = MainTabs.of(homeOn)
    Row(
        Modifier.fillMaxWidth()
            .expPane(LocalBackdropLayer.current, RoundedCornerShape(topStart = 0.dp, topEnd = 0.dp), colors.surfaceContainer, exp.chrome)
            .then(if (exp.chrome == Chrome.Plain) Modifier.background(colors.surfaceContainer) else Modifier)
            .navigationBarsPadding()
            .height(72.dp)
            .padding(horizontal = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        for (tab in tabs) {
            val on = tab.route == selected
            // Expressive: a bouncy spring (it overshoots, so the pill swells past its size and settles); otherwise a calm one.
            val t by animateFloatAsState(
                if (on) 1f else 0f,
                if (exp.expressive) spring(dampingRatio = 0.45f, stiffness = 380f) else spring(dampingRatio = 1f, stiffness = 700f),
                label = "tab",
            )
            Box(
                Modifier.weight(1f).fillMaxWidth().clickable(
                    interactionSource = null, indication = null, role = Role.Tab,
                ) { onSelect(tab.route) },
                contentAlignment = Alignment.Center,
            ) {
                // The pill sits behind the icon: 40 by 32 with square-ish corners when off, 68 by 34 and fully round when on.
                val width = lerp(40f, 68f, t.coerceAtLeast(0f)).dp
                val corner = lerp(8f, 17f, t.coerceIn(0f, 1.4f)).dp
                Box(
                    Modifier.padding(bottom = 16.dp).width(width).height(lerp(32f, 34f, t).dp)
                        .alpha(t.coerceIn(0f, 1f))
                        .background(colors.secondaryContainer, RoundedCornerShape(corner)),
                )
                CompositionLocalProvider(LocalContentColor provides if (on) colors.onSecondaryContainer else colors.onSurfaceVariant) {
                    TabFace(tab, mailUnread, bold = on, iconScale = if (exp.expressive) lerp(1f, 1.12f, t) else 1f)
                }
            }
        }
    }
}

/** The floating pill of the tabs in liquid glass: a lens over the content, a glass blob that follows the finger between tabs. */
@Composable
fun GlassTabBar(selected: Route, mailUnread: Int, onSelect: (Route) -> Unit, homeOn: Boolean, backdrop: Backdrop, modifier: Modifier = Modifier) {
    val tabs = remember(homeOn) { MainTabs.of(homeOn) }
    val tabsCount = tabs.size
    val selectedIndex = tabs.indexOfFirst { it.route == selected }.coerceAtLeast(0)
    val colors = MaterialTheme.colorScheme
    val accent = colors.primary
    val containerColor = colors.surfaceContainer.copy(alpha = 0.56f)
    val onSurface = colors.onSurface
    val tabsBackdrop = rememberLayerBackdrop()
    val currentSelected by androidx.compose.runtime.rememberUpdatedState(selectedIndex)
    val currentSelect by androidx.compose.runtime.rememberUpdatedState(onSelect)

    BoxWithConstraints(modifier, contentAlignment = Alignment.CenterStart) {
        val density = LocalDensity.current
        val tabWidth = with(density) { (constraints.maxWidth.toFloat() - 8f.dp.toPx()) / tabsCount }

        val offsetAnimation = remember { Animatable(0f) }
        val panelOffset by remember(density) {
            derivedStateOf {
                val fraction = (offsetAnimation.value / constraints.maxWidth).fastCoerceIn(-1f, 1f)
                with(density) { 4f.dp.toPx() * fraction.sign * EaseOut.transform(abs(fraction)) }
            }
        }

        val isLtr = LocalLayoutDirection.current == LayoutDirection.Ltr
        val animationScope = rememberCoroutineScope()
        val dampedDragAnimation = remember(animationScope, tabsCount) {
            DampedDragAnimation(
                animationScope = animationScope,
                initialValue = currentSelected.toFloat(),
                valueRange = 0f..(tabsCount - 1).toFloat(),
                visibilityThreshold = 0.001f,
                initialScale = 1f,
                pressedScale = 78f / 56f,
                onDragStarted = {},
                onDragStopped = {
                    val targetIndex = targetValue.fastRoundToInt().fastCoerceIn(0, tabsCount - 1)
                    animateToValue(targetIndex.toFloat())
                    if (targetIndex != currentSelected) currentSelect(tabs[targetIndex].route)
                    animationScope.launch { offsetAnimation.animateTo(0f, spring(1f, 300f, 0.5f)) }
                },
                onDrag = { _, dragAmount ->
                    updateValue((targetValue + dragAmount.x / tabWidth * if (isLtr) 1f else -1f).fastCoerceIn(0f, (tabsCount - 1).toFloat()))
                    animationScope.launch { offsetAnimation.snapTo(offsetAnimation.value + dragAmount.x) }
                },
            )
        }
        // A tab chosen by a tap (or by anything else) moves the blob there.
        LaunchedEffect(dampedDragAnimation) {
            snapshotFlow { currentSelected }.collect { dampedDragAnimation.animateToValue(it.toFloat()) }
        }

        val interactiveHighlight = remember(animationScope) {
            InteractiveHighlight(
                animationScope = animationScope,
                position = { size, _ ->
                    Offset(
                        if (isLtr) (dampedDragAnimation.value + 0.5f) * tabWidth + panelOffset
                        else size.width - (dampedDragAnimation.value + 0.5f) * tabWidth + panelOffset,
                        size.height / 2f,
                    )
                },
            )
        }

        val faces: @Composable RowScope.() -> Unit = {
            for ((i, tab) in tabs.withIndex()) {
                Box(
                    Modifier.weight(1f).height(56.dp).clickable(interactionSource = null, indication = null, role = Role.Tab) { onSelect(tab.route) },
                    contentAlignment = Alignment.Center,
                ) {
                    TabFace(tab, mailUnread, bold = i == selectedIndex)
                }
            }
        }

        // The pane itself, with the faces of the tabs on it.
        Row(
            Modifier
                .graphicsLayer { translationX = panelOffset }
                .drawBackdrop(
                    backdrop = backdrop,
                    shape = { Capsule() },
                    effects = {
                        vibrancy()
                        blur(6f.dp.toPx())
                        lens(20f.dp.toPx(), 28f.dp.toPx())
                    },
                    layerBlock = {
                        val progress = dampedDragAnimation.pressProgress
                        val scale = lerp(1f, 1f + 16f.dp.toPx() / size.width, progress)
                        scaleX = scale
                        scaleY = scale
                    },
                    onDrawSurface = { drawRect(containerColor) },
                )
                .then(interactiveHighlight.modifier)
                .height(64f.dp)
                .fillMaxWidth()
                .padding(4f.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            CompositionLocalProvider(LocalContentColor provides onSurface) { faces() }
        }

        // The same faces in the accent colour, hidden: what the blob magnifies and tints while it is pressed.
        Row(
            Modifier
                .clearAndSetSemantics {}
                .alpha(0f)
                .layerBackdrop(tabsBackdrop)
                .graphicsLayer { translationX = panelOffset }
                .drawBackdrop(
                    backdrop = backdrop,
                    shape = { Capsule() },
                    effects = {
                        val progress = dampedDragAnimation.pressProgress
                        vibrancy()
                        blur(6f.dp.toPx())
                        lens(20f.dp.toPx() * progress, 28f.dp.toPx() * progress)
                    },
                    highlight = { Highlight.Default.copy(alpha = dampedDragAnimation.pressProgress) },
                    onDrawSurface = { drawRect(containerColor) },
                )
                .then(interactiveHighlight.modifier)
                .height(56f.dp)
                .fillMaxWidth()
                .padding(horizontal = 4f.dp)
                .graphicsLayer(colorFilter = ColorFilter.tint(accent)),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            CompositionLocalProvider(LocalContentColor provides accent) { faces() }
        }

        // The blob: clear glass that swells and shows a lens and chromatic fringe under the finger.
        Box(
            Modifier
                .padding(horizontal = 4f.dp)
                .graphicsLayer {
                    translationX = if (isLtr) dampedDragAnimation.value * tabWidth + panelOffset
                    else size.width - (dampedDragAnimation.value + 1f) * tabWidth + panelOffset
                }
                .then(interactiveHighlight.gestureModifier)
                .then(dampedDragAnimation.modifier)
                .drawBackdrop(
                    backdrop = rememberCombinedBackdrop(backdrop, tabsBackdrop),
                    shape = { Capsule() },
                    effects = {
                        val progress = dampedDragAnimation.pressProgress
                        lens(10f.dp.toPx() * progress, 14f.dp.toPx() * progress, chromaticAberration = true)
                    },
                    highlight = { Highlight.Default.copy(alpha = dampedDragAnimation.pressProgress) },
                    shadow = { Shadow(alpha = dampedDragAnimation.pressProgress) },
                    innerShadow = { InnerShadow(radius = 8f.dp * dampedDragAnimation.pressProgress, alpha = dampedDragAnimation.pressProgress) },
                    layerBlock = {
                        scaleX = dampedDragAnimation.scaleX
                        scaleY = dampedDragAnimation.scaleY
                        val velocity = dampedDragAnimation.velocity / 10f
                        scaleX /= 1f - (velocity * 0.75f).fastCoerceIn(-0.2f, 0.2f)
                        scaleY *= 1f - (velocity * 0.25f).fastCoerceIn(-0.2f, 0.2f)
                    },
                    onDrawSurface = {
                        val progress = dampedDragAnimation.pressProgress
                        drawRect(accent.copy(alpha = 0.16f), alpha = 1f - progress)
                        drawRect(Color.Black.copy(alpha = 0.03f * progress))
                    },
                )
                .height(56f.dp)
                .fillMaxWidth(1f / tabsCount),
        )
    }
}


/** The bottom bar of the root screens, floating over the content: glass, frost or the plain one with the springy pill. */
@Composable
fun ExpBottomBar(selected: Route, mailUnread: Int, onSelect: (Route) -> Unit, homeOn: Boolean) {
    val exp = LocalExp.current
    val backdrop = LocalBackdropLayer.current
    if (exp.chrome == Chrome.Glass && backdrop != null) {
        GlassTabBar(
            selected, mailUnread, onSelect, homeOn, backdrop,
            Modifier.navigationBarsPadding().padding(horizontal = 20.dp).padding(bottom = 8.dp),
        )
    } else {
        ExpNavBar(selected, mailUnread, onSelect, homeOn)
    }
}

/** Space the add button keeps free at the bottom when the bar floats over the content. */
fun floatingBarPadding(exp: ExpSettings): PaddingValues = if (exp.overlay) PaddingValues(bottom = 80.dp) else PaddingValues()
