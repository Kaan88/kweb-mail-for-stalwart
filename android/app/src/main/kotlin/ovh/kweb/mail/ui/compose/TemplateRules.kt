package ovh.kweb.mail.ui.compose

import uniffi.kweb_core.FormatKind
import uniffi.kweb_core.TextFormat

/**
 * Where a saved template may go in a message and what its insertion does to the text and its formats.
 * A template is the user's own text, so it goes only where the user's own text is (never into a quote or
 * a signature), the same places the format toolbar works in ([FormatRules.ownRanges], [FormatRules.canFormatAt]).
 */
object TemplateRules {
    /** The core's limit for one template's text. */
    const val MAX_TEMPLATE_TEXT = 20_000

    /** The body, formats and cursor after an insertion. */
    data class Inserted(val body: String, val formats: List<TextFormat>, val cursor: Int)

    /** The longest name suggested for a template made from a selection, in characters. */
    const val SUGGESTED_NAME = 30

    /**
     * Whether a template can be put at the selection [start]..[end] (either way round): at a cursor where
     * the user's own text is, or over a selection that lies wholly in one stretch of it.
     */
    fun canInsert(body: String, start: Int, end: Int): Boolean {
        val from = minOf(start, end).coerceIn(0, body.length)
        val to = maxOf(start, end).coerceIn(0, body.length)
        if (from == to) return FormatRules.canFormatAt(body, from)
        return FormatRules.ownRanges(body).any { from in it.first..(it.last + 1) && to <= it.last + 1 }
    }

    /**
     * [text] put in place of the selection (or at the cursor). The formats move with the change; the
     * inserted text has none. Null where a template may not go.
     */
    fun insert(body: String, formats: List<TextFormat>, start: Int, end: Int, text: String): Inserted? {
        if (text.isEmpty() || !canInsert(body, start, end)) return null
        val from = minOf(start, end).coerceIn(0, body.length)
        val to = maxOf(start, end).coerceIn(0, body.length)
        val clean = text.replace("\r\n", "\n")
        val out = body.substring(0, from) + clean + body.substring(to)
        val moved = FormatRules.applyEdits(formats, listOf(FormatRules.Edit(from, to - from, clean.length)), out.length)
        // A style on the text next to the insertion (typing at the end of a bold run continues it) is not put on it.
        var plain = moved
        for (kind in listOf(FormatKind.Bold, FormatKind.Italic, FormatKind.Underline)) {
            plain = FormatRules.removeKind(plain, kind, from, from + clean.length)
        }
        // A link next to or around the new text is cut back so that the text carries none.
        val stop = from + clean.length
        plain = plain.mapNotNull { f ->
            if (f.kind !is FormatKind.Link || f.end.toInt() <= from || f.start.toInt() >= stop) f
            else if (f.start.toInt() < from) f.copy(end = from.toUInt())
            else if (f.end.toInt() > stop) f.copy(start = stop.toUInt())
            else null
        }
        return Inserted(out, FormatRules.normalize(plain), from + clean.length)
    }

    /**
     * The text to save as a template from the selection: only when it lies wholly in the user's own text and is
     * not blank. Null otherwise.
     */
    fun selectionToSave(body: String, start: Int, end: Int): String? {
        val from = minOf(start, end).coerceIn(0, body.length)
        val to = maxOf(start, end).coerceIn(0, body.length)
        if (from == to || !canInsert(body, from, to)) return null
        return body.substring(from, to).takeIf { it.isNotBlank() && it.length <= MAX_TEMPLATE_TEXT }
    }

    /** A name to offer for [text]: its first line, cut at [SUGGESTED_NAME] characters. */
    fun suggestedName(text: String): String {
        val line = text.lineSequence().map { it.trim() }.firstOrNull { it.isNotEmpty() }.orEmpty()
        return if (line.length <= SUGGESTED_NAME) line else line.take(SUGGESTED_NAME).trimEnd() + "…"
    }
}
