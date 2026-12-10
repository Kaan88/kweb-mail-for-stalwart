package ovh.kweb.mail.ui.compose

import uniffi.kweb_core.FormatKind
import uniffi.kweb_core.TextFormat

/**
 * The rules of rich-text compose that need no Android: where the formats are after an edit, what a
 * toolbar button does to the selection, and how a line becomes a list item. Offsets are UTF-16 code
 * units, as Kotlin strings count them and as the core reads them.
 *
 * A list is lines of the body: one that begins with "• " is a bullet item, one that begins with a
 * number and ". " is a numbered item (the core draws them as `<ul>`/`<ol>`). The plain part keeps
 * the markers, which read fine.
 */
object FormatRules {
    /** One change to the text: at [at], [removed] characters became [inserted]. */
    data class Edit(val at: Int, val removed: Int, val inserted: Int)

    /** A selection, either way round; [min] and [max] are where it starts and ends. */
    data class Sel(val start: Int, val end: Int) {
        val min: Int get() = minOf(start, end)

        val max: Int get() = maxOf(start, end)
    }

    /** The text after a list toggle, with its formats and the selection to keep (its end exclusive). */
    data class ListEdit(val text: String, val formats: List<TextFormat>, val start: Int, val end: Int)

    /** A bullet item's marker. */
    const val BULLET = "\u2022 "

    /** Whether a line's item marker is a bullet or a number. */
    private enum class Kind { Bullet, Number }

    /** The item of a line that begins with "• " or with a number and ". ", as its kind and its own text. */
    private fun item(line: String): Pair<Kind, String>? {
        if (line.startsWith(BULLET)) return Kind.Bullet to line.substring(BULLET.length)
        val digits = line.takeWhile { it in '0'..'9' }.length
        if (digits == 0 || digits == line.length) return null
        if (!line.startsWith(". ", digits)) return null
        return Kind.Number to line.substring(digits + 2)
    }

    /** The marker a line carries now, as its length, or 0 when it is not an item. */
    private fun markerLength(line: String): Int = item(line)?.let { line.length - it.second.length } ?: 0

    /**
     * The formats after the text changed from [old] to [new]. Worked out from the one stretch the
     * two differ in: text typed at the end of a formatted range continues it, text typed before it
     * moves it, and a range whose own text was deleted goes with it. The selections, when they are
     * given, place the change where the user made it when the text alone could be read more than
     * one way (typing "a" into "aaa", or replacing "no" in "no no").
     */
    fun shift(
        formats: List<TextFormat>,
        old: String,
        new: String,
        before: Sel? = null,
        after: Sel? = null,
    ): List<TextFormat> {
        if (old == new || formats.isEmpty()) return formats
        return applyEdits(formats, listOf(change(old, new, before, after)), new.length)
    }

    /**
     * The one stretch two versions of a text differ in. Without selections it is found from what
     * they share at both ends; the selections name it when they agree with the two texts, which is
     * what settles a change between repeated characters.
     */
    fun change(old: String, new: String, before: Sel? = null, after: Sel? = null): Edit {
        if (old == new) return Edit(minOf(new.length, after?.min ?: 0), 0, 0)
        return selectionEdit(old, new, before, after) ?: changeByText(old, new)
    }

    /**
     * The edit the selections describe: what stood between them was taken away, and what stands
     * between them now was typed there. A backspace with nothing selected is the character before
     * the cursor. Nothing of it is used unless it rebuilds [new] from [old].
     */
    private fun selectionEdit(old: String, new: String, before: Sel?, after: Sel?): Edit? {
        if (before == null || after == null) return null
        val at = before.min
        val removed = before.max - before.min
        val candidates = ArrayList<Edit>(2)
        // Typing over a selection, or after it.
        candidates.add(Edit(at, removed, new.length - old.length + removed))
        // A backspace or a delete key with nothing selected: the character next to the cursor went.
        if (before.min == before.max && new.length < old.length) {
            candidates.add(Edit(after.min, old.length - new.length, 0))
        }
        for (edit in candidates) {
            if (edit.inserted < 0 || edit.at < 0) continue
            if (edit.at + edit.removed > old.length || edit.at + edit.inserted > new.length) continue
            val rebuilt = old.substring(0, edit.at) + new.substring(edit.at, edit.at + edit.inserted) +
                old.substring(edit.at + edit.removed)
            if (rebuilt == new) return edit
        }
        return null
    }

    /** The one stretch two versions of a text differ in, found from what they share at both ends. */
    private fun changeByText(old: String, new: String): Edit {
        var prefix = 0
        val max = minOf(old.length, new.length)
        while (prefix < max && old[prefix] == new[prefix]) prefix++
        // A cut inside a surrogate pair would split a character; back off to its start.
        while (prefix > 0 && !onBoundary(old, prefix)) prefix--
        while (prefix > 0 && !onBoundary(new, prefix)) prefix--
        var suffix = 0
        val limit = max - prefix
        while (suffix < limit && old[old.length - 1 - suffix] == new[new.length - 1 - suffix]) suffix++
        while (suffix > 0 && !onBoundary(old, old.length - suffix)) suffix--
        while (suffix > 0 && !onBoundary(new, new.length - suffix)) suffix--
        return Edit(prefix, old.length - prefix - suffix, new.length - prefix - suffix)
    }

    private fun onBoundary(text: String, at: Int): Boolean =
        at <= 0 || at >= text.length || !(text[at - 1].isHighSurrogate() && text[at].isLowSurrogate())

    /**
     * The formats after [edits] (given in the old text's offsets, in any order). A range that
     * covered changed text keeps the part of it that is left, and is dropped when nothing is.
     */
    fun applyEdits(formats: List<TextFormat>, edits: List<Edit>, limit: Int = Int.MAX_VALUE): List<TextFormat> {
        if (formats.isEmpty() || edits.isEmpty()) return formats
        val sorted = edits.sortedBy { it.at }
        val out = formats.mapNotNull { f ->
            val start = mapOffset(sorted, f.start.toInt()).coerceIn(0, limit)
            val end = mapOffset(sorted, f.end.toInt()).coerceIn(0, limit)
            if (end <= start) null else TextFormat(start.toUInt(), end.toUInt(), f.kind)
        }
        return normalize(out)
    }

    private fun mapOffset(edits: List<Edit>, offset: Int): Int {
        var delta = 0
        for (e in edits) {
            val end = e.at + e.removed
            if (offset >= end) {
                delta += e.inserted - e.removed
                continue
            }
            if (offset > e.at) return e.at + delta + e.inserted
            break
        }
        return offset + delta
    }

    /** Formats with the empty ones dropped, the overlapping or touching ones of a kind joined, and in order. */
    fun normalize(formats: List<TextFormat>): List<TextFormat> {
        val sorted = formats.filter { it.end > it.start }.sortedWith(compareBy({ it.start }, { it.end }))
        val out = ArrayList<TextFormat>(sorted.size)
        for (f in sorted) {
            val last = out.lastOrNull()
            if (last != null && last.kind == f.kind && f.start <= last.end) {
                out[out.size - 1] = TextFormat(last.start, maxOf(last.end, f.end), last.kind)
            } else {
                out.add(f)
            }
        }
        return out
    }

    /** A saved selection ([start, end]) put back onto a text of [length]: both ends kept inside it. */
    fun clampedRange(saved: IntArray, length: Int): androidx.compose.ui.text.TextRange {
        val start = saved.getOrElse(0) { 0 }.coerceIn(0, length)
        val end = saved.getOrElse(1) { start }.coerceIn(0, length)
        return androidx.compose.ui.text.TextRange(start, end)
    }

    /** The names a set of styles is saved under ("bold", "italic", "underline"); a link is not a style kept for the next word. */
    fun styleNames(styles: Set<FormatKind>): List<String> = styles.mapNotNull {
        when (it) {
            is FormatKind.Bold -> "bold"
            is FormatKind.Italic -> "italic"
            is FormatKind.Underline -> "underline"
            is FormatKind.Link -> null
        }
    }.sorted()

    /** The styles of [names] (see [styleNames]); an unknown name is left out. */
    fun stylesNamed(names: List<String>): Set<FormatKind> = names.mapNotNull {
        when (it) {
            "bold" -> FormatKind.Bold
            "italic" -> FormatKind.Italic
            "underline" -> FormatKind.Underline
            else -> null
        }
    }.toSet()

    /** Whether the whole of [start] until [end] is drawn with [kind]. */
    fun covers(formats: List<TextFormat>, kind: FormatKind, start: Int, end: Int): Boolean {
        if (start >= end) return false
        var at = start
        for (f in formats.sortedBy { it.start }) {
            if (f.kind != kind) continue
            val s = f.start.toInt()
            val e = f.end.toInt()
            if (e <= at) continue
            if (s > at) return false
            at = e
            if (at >= end) return true
        }
        return at >= end
    }

    /** Whether a link covers the whole selection. */
    fun linked(formats: List<TextFormat>, start: Int, end: Int): Boolean =
        start < end && formats.any { it.kind is FormatKind.Link && it.start.toInt() <= start && it.end.toInt() >= end }

    /** [kind] over the selection, or off it when it covers it all. */
    fun toggle(formats: List<TextFormat>, kind: FormatKind, start: Int, end: Int): List<TextFormat> {
        if (start >= end) return formats
        if (covers(formats, kind, start, end)) return trim(formats, start, end) { it == kind }
        return normalize(formats + TextFormat(start.toUInt(), end.toUInt(), kind))
    }

    /** [kind] over [at] until [at] + [length]: the style of text about to be typed. */
    fun insertFormat(formats: List<TextFormat>, at: Int, length: Int, kind: FormatKind): List<TextFormat> =
        if (length <= 0) formats else normalize(formats + TextFormat(at.toUInt(), (at + length).toUInt(), kind))

    /** No formatting of any kind over the selection; at a cursor, the formatting it stands in. */
    fun clear(formats: List<TextFormat>, start: Int, end: Int): List<TextFormat> {
        val (from, to) = if (start < end) {
            start to end
        } else {
            val covering = formats.filter { it.start.toInt() <= start && start < it.end.toInt() }
            if (covering.isEmpty()) return formats
            covering.minOf { it.start.toInt() } to covering.maxOf { it.end.toInt() }
        }
        return trim(formats, from, to) { true }
    }

    /** A link over the selection, replacing any link over it; a text that is not a link is left as it is. */
    fun link(formats: List<TextFormat>, start: Int, end: Int, url: String): List<TextFormat> {
        if (start >= end || !isLink(url)) return formats
        val without = trim(formats, start, end) { it is FormatKind.Link }
        return normalize(without + TextFormat(start.toUInt(), end.toUInt(), FormatKind.Link(url.trim())))
    }

    /** Takes the links off the selection. */
    fun unlink(formats: List<TextFormat>, start: Int, end: Int): List<TextFormat> =
        if (start >= end) formats else trim(formats, start, end) { it is FormatKind.Link }

    /**
     * [kind] taken out of [start] until [end]: the text just typed with a style the user had
     * turned off, so a run does not grow past the place they stopped it.
     */
    fun removeKind(formats: List<TextFormat>, kind: FormatKind, start: Int, end: Int): List<TextFormat> =
        if (end <= start) formats else trim(formats, start, end) { it == kind }

    /**
     * Whether [kind] is drawn on the character just before [cursor], which is the style the next
     * typed word would take (text typed at the end of a run continues it).
     */
    fun coversBefore(formats: List<TextFormat>, kind: FormatKind, cursor: Int): Boolean {
        val at = cursor - 1
        if (at < 0) return false
        return formats.any { it.kind == kind && it.start.toInt() <= at && at < it.end.toInt() }
    }

    /**
     * The styles whose run ends right at [cursor] (the character before it has the style, the one
     * after it has not). A cursor moved there, not typed there, does not continue such a run: what
     * is typed or pasted next is plain unless the user turns the style on.
     */
    fun endingAt(formats: List<TextFormat>, cursor: Int): Set<FormatKind> {
        if (cursor <= 0) return emptySet()
        return formats.filter { it.end.toInt() == cursor }.map { it.kind }
            .filter { kind -> formats.none { it.kind == kind && it.start.toInt() <= cursor && cursor < it.end.toInt() } }
            .toSet()
    }

    private fun removeWhere(formats: List<TextFormat>, start: Int, end: Int, drop: (FormatKind) -> Boolean) =
        trim(formats, start, end, drop)

    /** The formats with the ones [drop] selects cut out of [start] until [end]. */
    private fun trim(
        formats: List<TextFormat>,
        start: Int,
        end: Int,
        drop: (FormatKind) -> Boolean,
    ): List<TextFormat> {
        val out = ArrayList<TextFormat>(formats.size + 1)
        for (f in formats) {
            if (!drop(f.kind)) {
                out.add(f)
                continue
            }
            val s = f.start.toInt()
            val e = f.end.toInt()
            if (e <= start || s >= end) {
                out.add(f)
                continue
            }
            if (s < start) out.add(TextFormat(s.toUInt(), start.toUInt(), f.kind))
            if (e > end) out.add(TextFormat(end.toUInt(), e.toUInt(), f.kind))
        }
        return normalize(out)
    }

    /** Whether an address may be a link: http, https or mailto, and nothing else. */
    fun isLink(url: String): Boolean {
        val u = url.trim()
        if (u.isEmpty() || u.any { it.isWhitespace() }) return false
        val lower = u.lowercase()
        return when {
            lower.startsWith("http://") -> u.length > 7
            lower.startsWith("https://") -> u.length > 8
            lower.startsWith("mailto:") -> u.length > 7
            else -> false
        }
    }

    /**
     * The stretches of [body] that are the user's own text, which is the only text the toolbar may
     * format (and the only text the core draws formatting on): before the quote and, when something
     * is written under it, after it. The quote itself (its attribution and ">" lines, or a forwarded
     * message with its header) and the signature are not in them. Mirrors `compose::html`.
     */
    fun ownRanges(body: String): List<IntRange> {
        val lines = body.split("\n")
        val starts = IntArray(lines.size)
        var at = 0
        for (i in lines.indices) {
            starts[i] = at
            at += lines[i].length + 1
        }
        val quote = quoteStart(lines)
        if (quote < 0) return listOfNotNull(stretch(lines, starts, 0, lines.size, body.length, skipBlank = false))
        val out = ArrayList<IntRange>(2)
        // The signature is looked for in each stretch on its own, as the core draws them: in a reply
        // it stands above the quote, and the answer below the quote is the user's own text still.
        stretch(lines, starts, 0, quote, starts[quote], skipBlank = false)?.let { out.add(it) }
        if (!isForwardSeparator(lines[quote])) {
            val after = quoteRun(lines, quote)
            stretch(lines, starts, after, lines.size, body.length, skipBlank = true)?.let { out.add(it) }
        }
        return out
    }

    /**
     * The user's own lines of one stretch ([first] until [last]), cut at the stretch's own "-- "
     * line, which begins its signature. `end` is where the stretch ends in the body. What is written
     * below a quote starts on a line of its own, so the blank lines before it are skipped; above a
     * quote the blanks belong to the text the user is writing.
     */
    private fun stretch(
        lines: List<String>,
        starts: IntArray,
        first: Int,
        last: Int,
        end: Int,
        skipBlank: Boolean,
    ): IntRange? {
        var from = first
        if (skipBlank) {
            while (from < last && lines[from].isBlank()) from++
        }
        var signature = -1
        for (i in from until last) {
            if (lines[i] == "-- " || lines[i] == "--") signature = i
        }
        val to = if (signature >= 0) starts[signature] else end
        val start = if (from < lines.size) starts[from] else end
        return (start until to).takeIf { !it.isEmpty() }
    }

    /** The line after the last quoted line of the run that begins at [quote]. */
    private fun quoteRun(lines: List<String>, quote: Int): Int {
        var last = quote
        var i = quote + 1
        while (i < lines.size) {
            if (lines[i].startsWith(">")) {
                last = i
                i++
            } else if (lines[i].isBlank()) {
                var next = i + 1
                while (next < lines.size && lines[next].isBlank()) next++
                if (next < lines.size && lines[next].startsWith(">")) i = next else break
            } else {
                break
            }
        }
        return last + 1
    }

    /** The line that begins the quote (an attribution with a ">" line under it) or the forward. */
    private fun quoteStart(lines: List<String>): Int {
        for ((i, line) in lines.withIndex()) {
            if (isForwardSeparator(line)) return i
            if (isAttribution(line) && lines.drop(i + 1).firstOrNull { it.isNotBlank() }?.startsWith(">") == true) return i
        }
        return -1
    }

    /**
     * Where a cursor at [position] in [old] stands once the text became [new] by a change made
     * elsewhere (a new sender's signature): the one changed stretch is found from both ends, a
     * cursor before it stays, one after it moves by as much as the text grew, and one inside it
     * goes to the end of what replaced it. Counted in UTF-16 units, as the field counts, and never
     * between the two halves of an emoji.
     */
    fun moveWith(old: String, new: String, position: Int): Int {
        val most = minOf(old.length, new.length)
        var prefix = 0
        while (prefix < most && old[prefix] == new[prefix]) prefix++
        if (prefix > 0 && old[prefix - 1].isHighSurrogate()) prefix--
        var suffix = 0
        while (suffix < most - prefix && old[old.length - 1 - suffix] == new[new.length - 1 - suffix]) suffix++
        if (suffix > 0 && new[new.length - suffix].isLowSurrogate()) suffix--
        val at = position.coerceIn(0, old.length)
        val moved = when {
            at <= prefix -> at
            at >= old.length - suffix -> at + new.length - old.length
            else -> new.length - suffix
        }.coerceIn(0, new.length)
        val splits = moved in 1 until new.length && new[moved - 1].isHighSurrogate() && new[moved].isLowSurrogate()
        return if (splits) moved + 1 else moved
    }

    /** A keystroke moved onto the current text: the text it makes, the edit there and the selection after it. */
    data class Rebased(val text: String, val edit: Edit, val selection: Sel)

    /**
     * A keystroke the field applied to [stale] (making [typed], with the selection going from
     * [before] to [after]) while the text had already become [current] by a change made elsewhere
     * (a new sender's signature): the same change made on [current], so neither is lost. `null`
     * when the text the keystroke removed is no longer there as it was; the keystroke is then
     * dropped rather than undoing the other change. All in UTF-16 units.
     */
    fun rebase(stale: String, typed: String, current: String, before: Sel?, after: Sel): Rebased? {
        val edit = change(stale, typed, before, after)
        val at = moveWith(stale, current, edit.at)
        val end = if (edit.removed == 0) at else moveWith(stale, current, edit.at + edit.removed)
        if (end - at != edit.removed || current.substring(at, end) != stale.substring(edit.at, edit.at + edit.removed)) return null
        // Text typed at the edge of the other change goes where the cursor had gone with it.
        val inserted = typed.substring(edit.at, edit.at + edit.inserted)
        val text = current.substring(0, at) + inserted + current.substring(end)
        fun place(p: Int): Int = when {
            p < edit.at -> moveWith(stale, current, p).coerceAtMost(at)
            p <= edit.at + edit.inserted -> at + (p - edit.at)
            else -> moveWith(stale, current, p - edit.inserted + edit.removed) - edit.removed + edit.inserted
        }.coerceIn(0, text.length)
        return Rebased(text, Edit(at, edit.removed, edit.inserted), Sel(place(after.start), place(after.end)))
    }

    /**
     * Whether a style may begin at [position]: inside the user's own text, or at the empty place it
     * would start — the first line of an empty message, or the empty line the user just opened
     * below the quote. Never inside the quote or the signature, nor on an empty line after either
     * (the end of a new message or a forward is below its signature or the forwarded text, which
     * the core never draws a style or a list on).
     */
    fun canFormatAt(body: String, position: Int): Boolean {
        if (ownRanges(body).any { position in it.first..(it.last + 1) }) return true
        if (position != body.length || !(body.isEmpty() || body.endsWith("\n"))) return false
        val lines = body.split("\n")
        val quote = quoteStart(lines)
        val from = when {
            quote < 0 -> 0
            isForwardSeparator(lines[quote]) -> return false
            else -> quoteRun(lines, quote)
        }
        return (from until lines.size).none { lines[it] == "-- " || lines[it] == "--" }
    }

    /**
     * Where the user's own text ends at its first stretch: the quote below it or the signature,
     * or the end of the body when there is neither.
     */
    fun ownTextEnd(body: String): Int {
        val lines = body.split("\n")
        var end = body.length
        var at = 0
        for ((i, line) in lines.withIndex()) {
            val next = lines.drop(i + 1).firstOrNull { it.isNotBlank() }
            if (isForwardSeparator(line) || (isAttribution(line) && next?.startsWith(">") == true)) {
                end = at
                break
            }
            at += line.length + 1
        }
        var signature = -1
        at = 0
        for (line in lines) {
            if (line == "-- " || line == "--") signature = at
            at += line.length + 1
        }
        return if (signature >= 0) minOf(signature, end) else end
    }

    private fun isAttribution(line: String): Boolean = line.trimEnd().endsWith("wrote:")

    private fun isForwardSeparator(line: String): Boolean {
        val text = line.trim()
        return text.equals("---------- Forwarded message ---------", ignoreCase = true) ||
            text.equals("---------- Forwarded message ----------", ignoreCase = true)
    }

    /**
     * The selected lines made bullet items (or numbered ones), or turned back into plain lines
     * when they all are already. A run of numbered lines that the selection touches is numbered
     * from 1 again, so a list never reads 1, 3, 4.
     */
    fun toggleList(body: String, formats: List<TextFormat>, start: Int, end: Int, numbered: Boolean): ListEdit {
        val rawFrom = minOf(start, end)
        val rawTo = maxOf(start, end)
        // Only a line of the user's own text becomes an item: the quote and the signature do not.
        // The empty line the user's text would begin on (an empty message, the line opened under a
        // quote) is the user's too, as it is for a style.
        val empty = rawFrom == rawTo && rawFrom == body.length && canFormatAt(body, rawFrom)
        val range = ownRanges(body).firstOrNull { rawFrom in it.first..(it.last + 1) }
            ?: if (empty) rawFrom until rawFrom else return ListEdit(body, formats, rawFrom, rawTo)
        val from = rawFrom.coerceIn(range.first, maxOf(range.first, range.last + 1))
        val to = rawTo.coerceIn(from, maxOf(from, range.last + 1))
        val lineStart = if (from > 0) body.lastIndexOf('\n', from - 1).let { if (it < 0) 0 else it + 1 } else 0
        // The line the cursor stands on must itself be the user's own text: a cursor right at the
        // end of it may be at the start of the attribution line, which is the quote's.
        if (!empty && lineStart >= range.last + 1) return ListEdit(body, formats, rawFrom, rawTo)
        val selEnd = if (to > lineStart && to <= body.length && body.getOrNull(to - 1) == '\n') to - 1 else to
        val lineEnd = body.indexOf('\n', selEnd.coerceAtMost(body.length)).let { if (it < 0) body.length else it }
        val original = body.split("\n")
        val lines = original.toMutableList()
        val starts = IntArray(lines.size)
        run {
            var at = 0
            for (i in lines.indices) {
                starts[i] = at
                at += lines[i].length + 1
            }
        }
        val first = body.substring(0, lineStart).count { it == '\n' }
        val last = minOf(body.substring(0, lineEnd).count { it == '\n' }, lines.lastIndex)
        val wanted = if (numbered) Kind.Number else Kind.Bullet
        val selected = (first..last).filter { it in lines.indices }
        val removing = selected.filter { lines[it].isNotBlank() }.let { rows ->
            rows.isNotEmpty() && rows.all { item(lines[it])?.first == wanted }
        }
        for (i in selected) {
            val line = lines[i]
            val content = item(line)?.second ?: line
            lines[i] = when {
                removing -> content
                // A blank line in a longer selection stays blank; the one line the cursor is on
                // becomes an empty item, ready to be written.
                line.isBlank() && selected.size > 1 -> line
                line.isBlank() -> if (numbered) "1. $line" else "$BULLET$line"
                else -> if (numbered) "1. $content" else "$BULLET$content"
            }
        }
        // The numbered lines the selection is part of are numbered from 1 again, so taking one item out
        // of a list never leaves 1, 3, 4 behind.
        val run = ArrayList<Int>()
        if (selected.isNotEmpty()) {
            var a = first
            while (a - 1 >= 0 && item(lines[a - 1])?.first == Kind.Number) a--
            var b = last
            while (b + 1 <= lines.lastIndex && item(lines[b + 1])?.first == Kind.Number) b++
            for (j in a..b) {
                if (item(lines[j])?.first == Kind.Number) run.add(j)
            }
        }
        for ((n, j) in run.withIndex()) {
            val content = item(lines[j])?.second ?: continue
            lines[j] = "${n + 1}. $content"
        }
        val edits = ArrayList<Edit>()
        for (j in lines.indices) {
            val before = markerLength(original[j])
            val after = markerLength(lines[j])
            if (before != after) edits.add(Edit(starts[j], before, after))
        }
        if (edits.isEmpty()) return ListEdit(body, formats, from, to)
        val text = lines.joinToString("\n")
        val newFormats = applyEdits(formats, edits, text.length)
        // The two ends of the selection, mapped through the same edits.
        val mapped = mapSelection(edits, from, to, text.length)
        return ListEdit(text, newFormats, mapped.first, mapped.second)
    }

    /**
     * What Enter does in a list, as Gmail does it. [text] is the body after a line break was typed at [at] (with [formats]
     * already moved by that break): a break at the end of an item (or inside it) starts the next item, with the next number
     * in a numbered list and the items below it numbered again; a break at the end of an empty item ends the list (the marker
     * and the break are taken out and the cursor stays on that line, plain). Null when this is not a list's Enter (the line is
     * not an item, it is not the user's own text, or [at] is not a lone line break), and nothing is changed then.
     */
    fun continueList(text: String, formats: List<TextFormat>, at: Int): ListEdit? {
        if (at < 0 || at >= text.length || text[at] != '\n') return null
        val lineStart = if (at > 0) text.lastIndexOf('\n', at - 1) + 1 else 0
        val line = text.substring(lineStart, at)
        val (kind, content) = item(line) ?: return null
        if (ownRanges(text).none { lineStart in it.first..(it.last + 1) }) return null
        val lineEnd = text.indexOf('\n', at + 1).let { if (it < 0) text.length else it }
        if (content.isEmpty() && at + 1 == lineEnd) {
            // The empty item the user pressed Enter on: the list ends here.
            val out = text.substring(0, lineStart) + text.substring(at + 1)
            val moved = applyEdits(formats, listOf(Edit(lineStart, at + 1 - lineStart, 0)), out.length)
            return ListEdit(out, moved, lineStart, lineStart)
        }
        val number = if (kind == Kind.Number) (line.takeWhile { it in '0'..'9' }.toIntOrNull() ?: return null) + 1 else 0
        val marker = if (kind == Kind.Bullet) BULLET else "$number. "
        // Every change, in the offsets of [text]: the new item's marker, and the new number of each numbered line below it.
        val edits = arrayListOf(Edit(at + 1, 0, marker.length))
        val replacement = hashMapOf<Int, String>(at + 1 to marker)
        if (kind == Kind.Number) {
            var next = number + 1
            var start = lineEnd + 1
            while (start <= text.length) {
                val end = text.indexOf('\n', start).let { if (it < 0) text.length else it }
                val below = text.substring(start, end)
                val (k, rest) = item(below) ?: break
                if (k != Kind.Number) break
                val oldLength = below.length - rest.length
                val wanted = "$next. "
                if (below.substring(0, oldLength) != wanted) {
                    edits.add(Edit(start, oldLength, wanted.length))
                    replacement[start] = wanted
                }
                next++
                if (end >= text.length) break
                start = end + 1
            }
        }
        val out = StringBuilder()
        var done = 0
        for (e in edits.sortedBy { it.at }) {
            out.append(text, done, e.at).append(replacement.getValue(e.at))
            done = e.at + e.removed
        }
        out.append(text, done, text.length)
        val cursor = at + 1 + marker.length
        return ListEdit(out.toString(), applyEdits(formats, edits, out.length), cursor, cursor)
    }

    /**
     * The same as [continueList] for an Enter that arrives as a key (a hardware keyboard), where the field has not yet
     * typed the line break: the break is put at [cursor] here and then handled as [continueList] does. Null when this is
     * not a list's Enter; the field then types its own break, so there is never a double one.
     */
    fun enterInList(text: String, formats: List<TextFormat>, cursor: Int): ListEdit? {
        if (cursor < 0 || cursor > text.length) return null
        val broken = text.substring(0, cursor) + "\n" + text.substring(cursor)
        val moved = applyEdits(formats, listOf(Edit(cursor, 0, 1)), broken.length)
        return continueList(broken, moved, cursor)
    }

    private fun mapSelection(edits: List<Edit>, start: Int, end: Int, limit: Int): Pair<Int, Int> {
        val sorted = edits.sortedBy { it.at }
        return mapOffset(sorted, start).coerceIn(0, limit) to mapOffset(sorted, end).coerceIn(0, limit)
    }
}
