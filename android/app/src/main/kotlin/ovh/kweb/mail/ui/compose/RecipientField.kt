package ovh.kweb.mail.ui.compose

import kotlin.math.roundToInt
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.layout.positionInParent
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.ripple
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.error
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntRect
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Popup
import androidx.compose.ui.window.PopupPositionProvider
import androidx.compose.ui.window.PopupProperties
import ovh.kweb.mail.R
import ovh.kweb.mail.ui.list.Avatar
import ovh.kweb.mail.ui.list.Sender
import uniffi.kweb_core.Address

/** The width the labels of the fields (To, Subject, ...) take, so the texts start at one line. */
val FieldLabelWidth: Dp
    @Composable get() = 64.dp * LocalDensity.current.fontScale.coerceAtLeast(1f)

/**
 * One recipient field: the label, a chip for each accepted address, and the text being typed.
 * Completion opens as a floating menu under the field that does not take the focus from it.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun RecipientField(
    label: String,
    addresses: List<Address>,
    text: String,
    marked: Boolean,
    suggestions: List<Address>,
    onText: (String) -> Unit,
    onCommit: () -> Unit,
    onRemove: (Address) -> Unit,
    onPick: (Address) -> Unit,
    modifier: Modifier = Modifier,
    /** A tap on a chip: the address sheet. */
    onOpen: (Address) -> Unit = {},
    /** Escape: the suggestions close. */
    onDismissSuggestions: () -> Unit = {},
    /** One quiet suggested address when a typed domain looks misspelt; null when none. */
    typoHint: String? = null,
    onAcceptTypo: () -> Unit = {},
    onDismissTypo: () -> Unit = {},
    focusRequester: FocusRequester? = null,
    trailing: @Composable (() -> Unit)? = null,
) {
    val focusManager = LocalFocusManager.current
    val ownFocus = remember { FocusRequester() }
    val fieldFocus = focusRequester ?: ownFocus
    var focused by remember { mutableStateOf(false) }
    var hadFocus by remember { mutableStateOf(false) }
    var widthPx by remember { mutableIntStateOf(0) }
    // Where the typing slot after the last chip is, in the field box: offset and size.
    var slot by remember { mutableStateOf<Pair<Offset, IntSize>?>(null) }
    val colors = MaterialTheme.colorScheme
    val invalid = stringResource(R.string.compose_invalid_address)
    // The suggestion a hardware keyboard's Enter or Tab takes; the first one until the arrow keys move it.
    var highlighted by remember(suggestions) { mutableIntStateOf(0) }
    val menuShown = focused && suggestions.isNotEmpty()

    Box(modifier.fillMaxWidth().onSizeChanged { widthPx = it.width }) {
        // Lines of 48 dp: a chip's remove button is a full target, and the label sits level with the first line.
        Column(Modifier.fillMaxWidth().padding(horizontal = 20.dp)) {
            Row(Modifier.heightIn(min = 48.dp), verticalAlignment = Alignment.Top) {
                Text(
                    label,
                    modifier = Modifier.width(FieldLabelWidth).height(48.dp)
                        .pointerInput(fieldFocus) { detectTapGestures { runCatching { fieldFocus.requestFocus() } } }
                        .wrapContentHeight(Alignment.CenterVertically),
                    maxLines = 1,
                    softWrap = false,
                    color = colors.onSurfaceVariant,
                    style = MaterialTheme.typography.bodyLarge,
                )
                // The typing field is a layer behind the chips: when it is not in use it fills the row (a tap anywhere
                // focuses it) and takes no line of its own; in use it sits where a placeholder after the last chip is.
                Box(Modifier.weight(1f).heightIn(min = 48.dp)) {
                    val expanded = focused || text.isNotEmpty()
                    val slotNow = slot
                    val fieldModifier = if (expanded && slotNow != null) {
                        Modifier
                            .offset { IntOffset(slotNow.first.x.roundToInt(), slotNow.first.y.roundToInt()) }
                            .size(with(LocalDensity.current) { DpSize(slotNow.second.width.toDp(), slotNow.second.height.toDp()) })
                    } else {
                        Modifier.fillMaxSize()
                    }
                    BasicTextField(
                        value = text,
                        onValueChange = onText,
                        modifier = fieldModifier
                            .focusRequester(fieldFocus)
                            .onFocusChanged {
                                focused = it.isFocused
                                // Leaving the field finishes what is typed in it.
                                if (hadFocus && !it.isFocused) onCommit()
                                hadFocus = it.isFocused
                            }
                            .onPreviewKeyEvent {
                                if (it.type != KeyEventType.KeyDown) return@onPreviewKeyEvent false
                                when (it.key) {
                                    // With the menu open, Enter and Tab take the highlighted suggestion, not the half-typed text.
                                    Key.Enter, Key.NumPadEnter, Key.Tab -> {
                                        val pick = if (menuShown) Recipients.picked(suggestions, highlighted, text) else null
                                        when {
                                            pick != null -> { onPick(pick); true }
                                            it.key == Key.Tab -> false
                                            else -> { onCommit(); true }
                                        }
                                    }
                                    Key.DirectionDown, Key.DirectionUp -> if (menuShown) {
                                        highlighted = Recipients.moveHighlight(highlighted, suggestions.size, down = it.key == Key.DirectionDown)
                                        true
                                    } else {
                                        false
                                    }
                                    Key.Escape -> if (menuShown) { onDismissSuggestions(); true } else false
                                    else -> false
                                }
                            }
                            .then(if (marked) Modifier.semantics { error(invalid) } else Modifier),
                        textStyle = MaterialTheme.typography.bodyLarge.copy(color = if (marked) colors.error else colors.onSurface),
                        singleLine = true,
                        cursorBrush = SolidColor(if (marked) colors.error else colors.primary),
                        keyboardOptions = KeyboardOptions(
                            capitalization = KeyboardCapitalization.None,
                            autoCorrectEnabled = false,
                            keyboardType = KeyboardType.Email,
                            imeAction = ImeAction.Next,
                        ),
                        keyboardActions = KeyboardActions(
                            onNext = {
                                // With something typed, Next finishes it and stays; with nothing, it moves on.
                                if (text.isNotBlank()) onCommit() else focusManager.moveFocus(androidx.compose.ui.focus.FocusDirection.Next)
                            },
                        ),
                        decorationBox = { inner -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.CenterStart) { inner() } },
                    )
                    FlowRow(
                        Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                        verticalArrangement = Arrangement.Center,
                    ) {
                        addresses.forEach { Chip(it, Recipients.chipLabel(it, addresses), onOpen = { onOpen(it) }, onRemove = { onRemove(it) }) }
                        if (expanded) {
                            Spacer(
                                Modifier
                                    .weight(1f)
                                    .widthIn(min = if (text.isEmpty()) 48.dp else 120.dp)
                                    .height(48.dp)
                                    .onGloballyPositioned { slot = it.positionInParent() to it.size },
                            )
                        }
                    }
                }
                // Level with the label of the line, not with the top of the row.
                if (trailing != null) Box(Modifier.height(48.dp), contentAlignment = Alignment.Center) { trailing() }
            }
            if (marked) {
                Text(
                    invalid,
                    modifier = Modifier.padding(start = FieldLabelWidth, bottom = 4.dp),
                    color = colors.error,
                    style = MaterialTheme.typography.labelMedium,
                )
            }
            if (typoHint != null) {
                Row(
                    Modifier.fillMaxWidth().padding(start = FieldLabelWidth, bottom = 4.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        stringResource(R.string.compose_did_you_mean, typoHint),
                        modifier = Modifier
                            .weight(1f, fill = false)
                            .clip(RoundedCornerShape(8.dp))
                            .clickable(onClick = onAcceptTypo)
                            .padding(vertical = 4.dp, horizontal = 2.dp),
                        color = colors.primary,
                        style = MaterialTheme.typography.labelMedium,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    androidx.compose.material3.IconButton(
                        onClick = onDismissTypo,
                        modifier = Modifier.size(32.dp),
                    ) {
                        Icon(
                            Icons.Filled.Close,
                            contentDescription = stringResource(R.string.compose_did_you_mean_dismiss),
                            modifier = Modifier.size(16.dp),
                            tint = colors.onSurfaceVariant,
                        )
                    }
                }
            }
        }
        if (menuShown) {
            Popup(popupPositionProvider = BelowAnchor, properties = PopupProperties(focusable = false)) {
                val width = with(LocalDensity.current) { widthPx.toDp() }
                SuggestionMenu(suggestions, highlighted, onPick, Modifier.width(width - 28.dp))
            }
        }
    }
}

/** The toggle at the end of the To line that shows Cc and Bcc. */
@Composable
fun CcBccToggle(onClick: () -> Unit) {
    // A chevron in the standard 48 dp target; it shows both fields.
    androidx.compose.material3.IconButton(onClick = onClick) {
        Icon(Icons.Filled.KeyboardArrowDown, contentDescription = stringResource(R.string.compose_cc_bcc))
    }
}

/**
 * A recipient that was accepted: a pill in the secondary container with a small avatar, the name (the address when two chips
 * share a name) and a remove button. A tap on the pill opens the address sheet. The row is 48 dp high, the pill 32 dp inside
 * it, so the remove button is a full 48 dp target without making the pill bigger.
 */
@Composable
private fun Chip(address: Address, label: String, onOpen: () -> Unit, onRemove: () -> Unit) {
    val colors = MaterialTheme.colorScheme
    val name = Sender.label(address.name, address.email).orEmpty()
    val removeLabel = stringResource(R.string.compose_remove_recipient, name)
    // TalkBack reads the name and the address (only the address when there is no name).
    val described = if (address.name.isBlank()) address.email else stringResource(R.string.compose_recipient_chip, name, address.email)
    val openLabel = stringResource(R.string.address_show, address.email)
    val pill = colors.secondaryContainer
    Row(
        Modifier
            .height(48.dp)
            .drawBehind {
                val inset = 8.dp.toPx()
                drawRoundRect(pill, topLeft = Offset(0f, inset), size = Size(size.width, size.height - 2 * inset), cornerRadius = CornerRadius(10.dp.toPx()))
            },
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Row(
            Modifier
                // Takes what the remove button leaves, so a wide label never squeezes the button out at large text sizes.
                .weight(1f, fill = false)
                .padding(vertical = 8.dp)
                .clip(RoundedCornerShape(topStart = 10.dp, bottomStart = 10.dp))
                .clickable(onClickLabel = openLabel, role = Role.Button, onClick = onOpen)
                .semantics { contentDescription = described }
                .height(32.dp)
                .padding(start = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            // Round, in the secondary colour: on a chip that is already the secondary container the usual avatar would not show.
            Box(Modifier.size(24.dp).clip(CircleShape).background(colors.secondary), contentAlignment = Alignment.Center) {
                Text(
                    Sender.initial(address.name, address.email),
                    color = colors.onSecondary,
                    fontWeight = FontWeight.Bold,
                    style = MaterialTheme.typography.labelSmall,
                )
            }
            Spacer(Modifier.width(6.dp))
            Text(
                label,
                modifier = Modifier.widthIn(max = 200.dp).weight(1f, fill = false),
                color = colors.onSecondaryContainer,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                style = MaterialTheme.typography.labelLarge,
            )
        }
        Box(
            Modifier
                .size(48.dp)
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = ripple(bounded = false, radius = 18.dp),
                    onClickLabel = removeLabel,
                    role = Role.Button,
                ) { onRemove() },
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                Icons.Filled.Close,
                contentDescription = removeLabel,
                modifier = Modifier.size(16.dp),
                tint = colors.onSecondaryContainer,
            )
        }
    }
}

/** The floating completion menu: rounded, raised, a row for each address; [highlighted] is the one Enter takes. */
@Composable
private fun SuggestionMenu(suggestions: List<Address>, highlighted: Int, onPick: (Address) -> Unit, modifier: Modifier) {
    Surface(
        modifier = modifier,
        shape = RoundedCornerShape(22.dp),
        color = MaterialTheme.colorScheme.surfaceContainerHigh,
        shadowElevation = 6.dp,
    ) {
        Column(Modifier.padding(6.dp)) {
            suggestions.forEachIndexed { index, address ->
                val on = index == highlighted
                Row(
                    Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(16.dp))
                        .then(if (on) Modifier.background(MaterialTheme.colorScheme.secondaryContainer) else Modifier)
                        .semantics { selected = on }
                        .clickable { onPick(address) }
                        .padding(horizontal = 10.dp, vertical = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    Avatar(Sender.initial(address.name, address.email), size = 36.dp)
                    Column(Modifier.weight(1f)) {
                        if (address.name.isNotBlank()) {
                            Text(address.name, fontWeight = FontWeight.Bold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        }
                        Text(
                            address.email,
                            color = if (address.name.isNotBlank()) MaterialTheme.colorScheme.onSurfaceVariant else MaterialTheme.colorScheme.onSurface,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            style = MaterialTheme.typography.bodyMedium,
                        )
                    }
                }
            }
        }
    }
}

/** Puts a popup just under the box it belongs to, or over it when there is no room below. */
private object BelowAnchor : PopupPositionProvider {
    override fun calculatePosition(anchorBounds: IntRect, windowSize: IntSize, layoutDirection: LayoutDirection, popupContentSize: IntSize): IntOffset {
        val x = (anchorBounds.left + (anchorBounds.width - popupContentSize.width) / 2).coerceIn(0, maxOf(0, windowSize.width - popupContentSize.width))
        val below = anchorBounds.bottom
        val y = if (below + popupContentSize.height <= windowSize.height) below else maxOf(0, anchorBounds.top - popupContentSize.height)
        return IntOffset(x, y)
    }
}
