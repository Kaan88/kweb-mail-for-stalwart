package ovh.kweb.mail.ui.compose

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Clear
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import ovh.kweb.mail.R
import uniffi.kweb_core.FormatKind
import uniffi.kweb_core.TextFormat

/**
 * The body's own text with its formats drawn, so that what is on screen is what goes out. The quote
 * and the signature below it are never drawn formatted (nor sent formatted).
 */
fun formatAnnotated(text: String, formats: List<TextFormat>, linkColor: Color): AnnotatedString {
    if (formats.isEmpty()) return AnnotatedString(text)
    // The quote and the signature are never drawn formatted (nor sent formatted): a format is
    // cut to the stretches that are the user's own text.
    val ranges = FormatRules.ownRanges(text)
    if (ranges.isEmpty()) return AnnotatedString(text)
    val spans = formats.flatMap { f ->
        val link = f.kind is FormatKind.Link
        val style = SpanStyle(
            color = if (link) linkColor else Color.Unspecified,
            fontWeight = if (f.kind is FormatKind.Bold) FontWeight.Bold else null,
            fontStyle = if (f.kind is FormatKind.Italic) FontStyle.Italic else null,
            textDecoration = when (f.kind) {
                is FormatKind.Underline, is FormatKind.Link -> TextDecoration.Underline
                else -> null
            },
        )
        ranges.mapNotNull { range ->
            val start = maxOf(f.start.toInt(), range.first)
            val end = minOf(f.end.toInt(), range.last + 1)
            if (end <= start) null else style to (start until end)
        }
    }
    return buildAnnotatedString {
        append(text)
        for ((style, range) in spans) {
            addStyle(style, range.first, range.last + 1)
        }
    }
}

/**
 * The format toolbar above the keyboard, while the body has the focus: Bold, Italic, Underline, a
 * link, a bulleted and a numbered list, and Clear formatting. With nothing selected a style is kept
 * for the text about to be typed, as Gmail does. The app's icons are the small Material set, which
 * has none for these, so the buttons show the letter or the marker itself.
 */
@Composable
fun FormatBar(
    formats: List<TextFormat>,
    selection: TextRange,
    pending: Set<FormatKind>,
    pendingOff: Set<FormatKind>,
    onToggle: (FormatKind) -> Unit,
    onLink: () -> Unit,
    onList: (Boolean) -> Unit,
    onClear: () -> Unit,
    onTemplates: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    val start = minOf(selection.start, selection.end)
    val end = maxOf(selection.start, selection.end)
    val linkLabel = stringResource(R.string.compose_format_link)
    // Over a selection: a style is on when it covers all of it. At a cursor: the style the next
    // typed word would take — the one on the character before it, or one the user just turned on,
    // unless they turned it off right here.
    fun active(kind: FormatKind): Boolean = when {
        start != end -> FormatRules.covers(formats, kind, start, end)
        kind in pendingOff -> false
        kind in pending -> true
        else -> FormatRules.coversBefore(formats, kind, start)
    }
    Row(
        Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 8.dp, vertical = 2.dp),
        horizontalArrangement = Arrangement.spacedBy(2.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        GlyphButton(
            label = "B",
            description = stringResource(R.string.compose_format_bold),
            active = active(FormatKind.Bold),
            style = MaterialTheme.typography.titleMedium.copy(fontWeight = FontWeight.Bold, color = colors.onSurfaceVariant),
            onClick = { onToggle(FormatKind.Bold) },
        )
        GlyphButton(
            label = "I",
            description = stringResource(R.string.compose_format_italic),
            active = active(FormatKind.Italic),
            style = MaterialTheme.typography.titleMedium.copy(fontStyle = FontStyle.Italic, color = colors.onSurfaceVariant),
            onClick = { onToggle(FormatKind.Italic) },
        )
        GlyphButton(
            label = "U",
            description = stringResource(R.string.compose_format_underline),
            active = active(FormatKind.Underline),
            style = MaterialTheme.typography.titleMedium.copy(
                textDecoration = TextDecoration.Underline,
                color = colors.onSurfaceVariant,
            ),
            onClick = { onToggle(FormatKind.Underline) },
        )
        IconButton(
            onClick = onLink,
            modifier = Modifier.size(40.dp),
            colors = IconButtonDefaults.iconButtonColors(containerColor = Color.Transparent),
        ) {
            Box(Modifier.clearAndSetSemantics { contentDescription = linkLabel }) {
                LinkGlyph(tint = colors.onSurfaceVariant)
            }
        }
        GlyphButton(
            label = "\u2022",
            description = stringResource(R.string.compose_format_bullet),
            active = false,
            style = MaterialTheme.typography.titleMedium.copy(color = colors.onSurfaceVariant),
            onClick = { onList(false) },
        )
        GlyphButton(
            label = "1.",
            description = stringResource(R.string.compose_format_number),
            active = false,
            style = MaterialTheme.typography.titleMedium.copy(color = colors.onSurfaceVariant),
            onClick = { onList(true) },
        )
        IconButton(onClick = onClear, modifier = Modifier.size(40.dp)) {
            Icon(
                Icons.Filled.Clear,
                contentDescription = stringResource(R.string.compose_format_clear),
                tint = colors.onSurfaceVariant,
                modifier = Modifier.size(20.dp),
            )
        }
        TemplatesButton(onTemplates)
    }
}

/** The button that opens the saved templates. */
@Composable
fun TemplatesButton(onClick: () -> Unit) {
    IconButton(onClick = onClick, modifier = Modifier.size(40.dp)) {
        Icon(
            painterResource(R.drawable.ic_article),
            contentDescription = stringResource(R.string.templates_insert),
            tint = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.size(20.dp),
        )
    }
}

@Composable
private fun GlyphButton(
    label: String,
    description: String,
    active: Boolean,
    style: androidx.compose.ui.text.TextStyle,
    onClick: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    IconButton(
        onClick = onClick,
        modifier = Modifier.size(40.dp),
        colors = IconButtonDefaults.iconButtonColors(
            containerColor = if (active) colors.secondaryContainer else Color.Transparent,
            contentColor = if (active) colors.onSecondaryContainer else colors.onSurfaceVariant,
        ),
    ) {
        Text(
            label,
            style = style.copy(fontSize = 17.sp),
            color = if (active) colors.onSecondaryContainer else Color.Unspecified,
            modifier = Modifier.clearAndSetSemantics { contentDescription = description },
        )
    }
}

/** A chain of two links, drawn: the small Material icon set has none. */
@Composable
private fun LinkGlyph(tint: Color) {
    Canvas(Modifier.size(18.dp)) {
        val stroke = 2.dp.toPx()
        rotate(-45f) {
            val link = Size(size.width * 0.50f, size.height * 0.34f)
            val radius = CornerRadius(size.height * 0.17f)
            drawRoundRect(
                color = tint,
                topLeft = Offset(size.width * 0.04f, size.height * 0.33f),
                size = link,
                cornerRadius = radius,
                style = Stroke(stroke),
            )
            drawRoundRect(
                color = tint,
                topLeft = Offset(size.width * 0.46f, size.height * 0.33f),
                size = link,
                cornerRadius = radius,
                style = Stroke(stroke),
            )
        }
    }
}

/**
 * The question for a link's address: it starts with http://, https:// or mailto:, or it is not
 * taken. A selection that already carries a link can have it taken off again.
 */
@Composable
fun LinkDialog(initial: String, canRemove: Boolean, onAdd: (String) -> Unit, onRemove: () -> Unit, onDismiss: () -> Unit) {
    var url by remember { mutableStateOf(initial) }
    val valid = FormatRules.isLink(url)
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.compose_format_link_title)) },
        text = {
            Column {
                OutlinedTextField(
                    value = url,
                    onValueChange = { url = it },
                    singleLine = true,
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
                    label = { Text(stringResource(R.string.compose_format_link_url)) },
                    isError = url.isNotBlank() && !valid,
                )
                if (url.isNotBlank() && !valid) {
                    Text(
                        stringResource(R.string.compose_format_link_invalid),
                        color = MaterialTheme.colorScheme.error,
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
            }
        },
        confirmButton = {
            TextButton(onClick = { onAdd(url.trim()) }, enabled = valid) {
                Text(stringResource(R.string.compose_format_link_add))
            }
        },
        dismissButton = {
            Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                if (canRemove) {
                    TextButton(
                        onClick = onRemove,
                        colors = ButtonDefaults.textButtonColors(contentColor = MaterialTheme.colorScheme.error),
                    ) {
                        Text(stringResource(R.string.compose_format_link_remove))
                    }
                }
                TextButton(onClick = onDismiss) { Text(stringResource(R.string.cancel)) }
            }
        },
    )
}

/** The one line shown instead of the toolbar when the message is to be signed or encrypted. */
@Composable
fun FormatBarHint(onTemplates: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.surfaceContainerLow).padding(start = 20.dp, end = 8.dp, top = 2.dp, bottom = 2.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            stringResource(R.string.compose_format_protected),
            modifier = Modifier.weight(1f),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = MaterialTheme.typography.bodySmall,
        )
        TemplatesButton(onTemplates)
    }
}
