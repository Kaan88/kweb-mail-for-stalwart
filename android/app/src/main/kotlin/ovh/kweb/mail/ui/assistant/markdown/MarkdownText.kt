package ovh.kweb.mail.ui.assistant.markdown

import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.snapshotFlow
import kotlinx.coroutines.flow.conflate
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withLink
import androidx.compose.ui.unit.dp
import android.widget.Toast
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import ovh.kweb.mail.R

/**
 * An answer of the assistant with its Markdown shown, selectable. A tap on a link first asks, showing the whole
 * address; the answer can carry words from a mail, so nothing opens by itself.
 */
@Composable
fun MarkdownText(
    text: String,
    modifier: Modifier = Modifier,
    color: Color = MaterialTheme.colorScheme.onSurface,
    style: TextStyle = MaterialTheme.typography.bodyLarge,
) {
    // A short text is read at once; a long one off the main thread. One collector keeps the newest text only.
    var parsed by remember { mutableStateOf(if (text.length < SYNC_LIMIT) Parsed(text, Markdown.parse(text)) else null) }
    val latest by rememberUpdatedState(text)
    LaunchedEffect(Unit) {
        snapshotFlow { latest }.conflate().collect { source ->
            if (parsed?.source != source) {
                val blocks = withContext(Dispatchers.Default) { Markdown.parse(source) }
                parsed = Parsed(source, blocks)
            }
        }
    }
    var asked by remember { mutableStateOf<String?>(null) }
    val colors = MaterialTheme.colorScheme
    val onLink: (String) -> Unit = { asked = it }
    // While the newest reading is awaited, the last one stays when the new text only goes on from it; else the raw text.
    val shown = parsed?.takeIf { text.startsWith(it.source) }
    if (shown == null) {
        SelectionContainer { Text(text, modifier.fillMaxWidth(), style = style, color = color) }
    } else {
        SelectionContainer {
            Column(modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                for (block in shown.blocks) Piece(block, style, color, onLink)
            }
        }
    }
    val facts = asked?.let { Markdown.facts(it) }
    if (facts != null) {
        val handler = LocalUriHandler.current
        val context = LocalContext.current
        run {
            AlertDialog(
                onDismissRequest = { asked = null },
                title = { Text(stringResource(R.string.md_link_title)) },
                text = {
                    Column(Modifier.heightIn(max = 320.dp).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        if (facts.host != null) {
                            Text(stringResource(R.string.md_link_host), style = MaterialTheme.typography.labelMedium, color = colors.onSurfaceVariant)
                            Text(facts.host, style = MaterialTheme.typography.titleMedium)
                            Text(stringResource(R.string.md_link_full), style = MaterialTheme.typography.labelMedium, color = colors.onSurfaceVariant)
                            Text(facts.address, style = MaterialTheme.typography.bodyMedium)
                        } else {
                            Text(stringResource(R.string.md_link_to), style = MaterialTheme.typography.labelMedium, color = colors.onSurfaceVariant)
                            Text(facts.recipient.orEmpty(), style = MaterialTheme.typography.titleMedium)
                            for (field in facts.fields) Text(field, style = MaterialTheme.typography.bodyMedium, color = colors.onSurfaceVariant)
                        }
                    }
                },
                confirmButton = {
                    TextButton(onClick = {
                        asked = null
                        val opened = runCatching { handler.openUri(facts.address) }.isSuccess
                        if (!opened) Toast.makeText(context, R.string.md_link_failed, Toast.LENGTH_SHORT).show()
                    }) { Text(stringResource(R.string.md_link_open)) }
                },
                dismissButton = { TextButton(onClick = { asked = null }) { Text(stringResource(R.string.cancel)) } },
            )
        }
    }
}

private const val SYNC_LIMIT = 4000

private class Parsed(val source: String, val blocks: List<Block>)

@Composable
private fun Piece(block: Block, body: TextStyle, color: Color, onLink: (String) -> Unit) {
    val colors = MaterialTheme.colorScheme
    when (block) {
        is Block.Paragraph -> Text(styled(block.runs, onLink), style = body, color = color)
        is Block.Heading -> Text(
            styled(block.runs, onLink),
            style = when (block.level) {
                1 -> MaterialTheme.typography.titleLarge
                2 -> MaterialTheme.typography.titleMedium
                else -> MaterialTheme.typography.titleSmall
            },
            color = color,
        )
        is Block.Code -> Box(Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(colors.surfaceVariant)) {
            Text(
                block.text,
                modifier = Modifier.horizontalScroll(rememberScrollState()).padding(12.dp),
                style = body.copy(fontFamily = FontFamily.Monospace),
                color = colors.onSurfaceVariant,
                softWrap = false,
            )
        }
        is Block.Quote -> Row(Modifier.fillMaxWidth().height(IntrinsicSize.Min)) {
            Box(Modifier.width(3.dp).fillMaxHeight().background(colors.outlineVariant, RoundedCornerShape(2.dp)))
            Column(Modifier.padding(start = 12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                for (inner in block.blocks) Piece(inner, body, colors.onSurfaceVariant, onLink)
            }
        }
        Block.Rule -> Box(Modifier.fillMaxWidth().padding(vertical = 4.dp).height(1.dp).background(colors.outlineVariant))
        is Block.Items -> Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
            for (item in block.items) {
                ItemRow(item.number, item.runs, 0, body, color, onLink)
                item.sub?.items?.forEach { ItemRow(it.number, it.runs, 1, body, color, onLink) }
            }
        }
    }
}

@Composable
private fun ItemRow(number: Int?, runs: List<Run>, level: Int, body: TextStyle, color: Color, onLink: (String) -> Unit) {
    Row(Modifier.padding(start = (level * 20).dp)) {
        Text(if (number != null) "$number." else if (level == 0) "•" else "◦", style = body, color = color, modifier = Modifier.width(28.dp))
        Text(styled(runs, onLink), style = body, color = color, modifier = Modifier.weight(1f))
    }
}

@Composable
private fun styled(runs: List<Run>, onLink: (String) -> Unit): AnnotatedString {
    val colors = MaterialTheme.colorScheme
    val primary = colors.primary
    val code = colors.surfaceVariant
    return remember(runs, primary, code) {
        val linkStyle = TextLinkStyles(SpanStyle(color = primary, textDecoration = TextDecoration.Underline))
        buildAnnotatedString {
            for (run in runs) {
                var style = SpanStyle()
                if (run.bold) style = style.merge(SpanStyle(fontWeight = FontWeight.Bold))
                if (run.italic) style = style.merge(SpanStyle(fontStyle = FontStyle.Italic))
                if (run.code) style = style.merge(SpanStyle(fontFamily = FontFamily.Monospace, background = code))
                val link = run.link
                if (link != null) {
                    withLink(LinkAnnotation.Clickable(link, linkStyle) { onLink(link) }) {
                        pushStyle(style); append(run.text); pop()
                    }
                } else {
                    pushStyle(style); append(run.text); pop()
                }
            }
        }
    }
}
