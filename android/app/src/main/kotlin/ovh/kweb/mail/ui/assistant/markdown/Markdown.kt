package ovh.kweb.mail.ui.assistant.markdown

/** A stretch of text with one look. [link] is set only for an address the app may offer to open (http, https, mailto). */
data class Run(
    val text: String,
    val bold: Boolean = false,
    val italic: Boolean = false,
    val code: Boolean = false,
    val link: String? = null,
)

sealed interface Block {
    data class Paragraph(val runs: List<Run>) : Block
    data class Heading(val level: Int, val runs: List<Run>) : Block
    data class Code(val text: String) : Block
    data class Quote(val blocks: List<Block>) : Block
    data object Rule : Block
    data class Items(val ordered: Boolean, val items: List<Item>) : Block
}

data class Item(val number: Int?, val runs: List<Run>, val sub: Block.Items?)

/**
 * A small Markdown reader for the assistant's answers: paragraphs, bold, italic, inline code, fenced code, headings,
 * lists (one nesting level), quotes, rules and links. No HTML, no pictures (an image shows its alt text). Anything
 * unclosed stays plain text, so a half-arrived answer never fails. The text is data: nothing here acts on it.
 */
object Markdown {
    private const val MAX_DEPTH = 5
    private const val MAX_QUOTE_DEPTH = 3
    private const val MAX_LABEL = 300
    private const val MAX_URL = 2000

    fun parse(source: String): List<Block> = blocks(source.replace("\r\n", "\n").replace('\r', '\n').split('\n'), 0)

    /** The answer without any marks, for Copy: what a reader sees, as plain text. */
    fun plain(source: String): String {
        val out = StringBuilder()
        plainBlocks(parse(source), out, "")
        return out.toString().trim('\n')
    }

    /** One line of a text (a title, a preview) without marks. */
    fun plainLine(source: String): String = plain(source).replace(Regex("\\s*\n+\\s*"), " ").trim()

    /** Whether [url] is one the app offers to open. */
    fun openable(url: String): Boolean {
        val u = url.trim()
        if (u.isEmpty() || u.length > MAX_URL || u.any { it.isWhitespace() || it.isISOControl() }) return false
        val lower = u.lowercase()
        return (lower.startsWith("http://") && lower.length > 7) || (lower.startsWith("https://") && lower.length > 8) ||
            (lower.startsWith("mailto:") && lower.length > 7)
    }

    // ---- blocks ----

    private val ITEM = Regex("^([ \\t]*)([-*+]|\\d{1,9}[.)])[ \\t]+(.*)$")
    /** The level and the words of "## text" (up to six marks, a space after them); closing marks are dropped. */
    private fun heading(line: String): Pair<Int, String>? {
        var i = 0
        while (i < line.length && i < 3 && line[i] == ' ') i++
        var n = 0
        while (i + n < line.length && line[i + n] == '#') n++
        if (n !in 1..6 || i + n >= line.length || (line[i + n] != ' ' && line[i + n] != '	')) return null
        var text = line.substring(i + n).trim()
        val close = text.trimEnd('#')
        if (close.length < text.length && (close.isEmpty() || close.last().let { it == ' ' || it == '	' })) text = close.trim()
        return minOf(n, 3) to text
    }

    private fun isHeading(line: String) = heading(line) != null

    /** Three or more of one of - * _ in a line, with spaces allowed between. */
    private fun isRule(line: String): Boolean {
        var i = 0
        while (i < line.length && i < 3 && line[i] == ' ') i++
        if (i >= line.length || line[i] !in "-*_") return false
        val mark = line[i]
        var count = 0
        for (j in i until line.length) {
            val c = line[j]
            if (c == mark) count++ else if (c != ' ' && c != '	') return false
        }
        return count >= 3
    }

    private fun isFence(line: String) = line.trimStart().startsWith("```")
    private fun isQuote(line: String) = line.trimStart().startsWith(">")

    private fun startsBlock(line: String): Boolean =
        isFence(line) || isQuote(line) || isHeading(line) || isRule(line) || ITEM.matches(line)

    private fun blocks(lines: List<String>, depth: Int): List<Block> {
        val out = ArrayList<Block>()
        var i = 0
        while (i < lines.size) {
            val line = lines[i]
            if (line.isBlank()) { i++; continue }
            if (isFence(line)) {
                var end = i + 1
                while (end < lines.size && !lines[end].trimStart().startsWith("```")) end++
                if (end < lines.size) {
                    out += Block.Code(lines.subList(i + 1, end).joinToString("\n"))
                    i = end + 1
                    continue
                }
                // Not closed (an answer still arriving): plain text until it is.
                val rest = lines.subList(i, lines.size)
                out += Block.Paragraph(listOf(Run(rest.joinToString("\n"))))
                break
            }
            val heading = heading(line)
            if (heading != null) {
                out += Block.Heading(heading.first, inline(heading.second))
                i++
                continue
            }
            if (isRule(line)) { out += Block.Rule; i++; continue }
            if (isQuote(line) && depth < MAX_QUOTE_DEPTH) {
                val inner = ArrayList<String>()
                while (i < lines.size && isQuote(lines[i])) {
                    inner += lines[i].trimStart().removePrefix(">").removePrefix(" ")
                    i++
                }
                out += Block.Quote(blocks(inner, depth + 1))
                continue
            }
            if (ITEM.matches(line)) {
                val (block, next) = list(lines, i)
                out += block
                i = next
                continue
            }
            val para = StringBuilder(line.trim())
            i++
            while (i < lines.size && lines[i].isNotBlank() && !(startsBlock(lines[i]) && !(isQuote(lines[i]) && depth >= MAX_QUOTE_DEPTH))) {
                para.append('\n').append(lines[i].trim())
                i++
            }
            out += Block.Paragraph(inline(para.toString()))
        }
        return out
    }

    private fun indentOf(raw: String): Int {
        var n = 0
        for (c in raw) {
            if (c == ' ') n++ else if (c == '\t') n += 4 else break
        }
        return n
    }

    private class Draft(val number: Int?, val text: StringBuilder, val sub: MutableList<Draft> = ArrayList(), var subOrdered: Boolean = false)

    private fun list(lines: List<String>, from: Int): Pair<Block.Items, Int> {
        val first = ITEM.matchEntire(lines[from])!!
        val base = indentOf(first.groupValues[1])
        val ordered = first.groupValues[2].first().isDigit()
        val start = if (ordered) first.groupValues[2].dropLast(1).toIntOrNull() ?: 1 else 0
        val top = ArrayList<Draft>()
        var i = from
        var counter = start
        while (i < lines.size) {
            val line = lines[i]
            if (line.isBlank()) {
                // A single blank line inside a list is allowed when another item follows.
                val next = lines.getOrNull(i + 1)
                if (next != null && ITEM.matches(next) && indentOf(next) >= base) { i++; continue }
                break
            }
            val m = ITEM.matchEntire(line)
            if (m != null) {
                val indent = indentOf(m.groupValues[1])
                val isOrdered = m.groupValues[2].first().isDigit()
                if (indent < base + 2) {
                    if (indent < base || isOrdered != ordered) break
                    top += Draft(if (ordered) counter++ else null, StringBuilder(m.groupValues[3].trim()))
                } else {
                    val parent = top.lastOrNull() ?: break
                    if (parent.sub.isEmpty()) parent.subOrdered = isOrdered
                    parent.sub += Draft(if (parent.subOrdered) parent.sub.size + 1 else null, StringBuilder(m.groupValues[3].trim()))
                }
                i++
                continue
            }
            // A line that is not a mark of its own, indented under an item, goes on with that item.
            if (startsBlock(line) || indentOf(line) <= base) break
            val owner = top.lastOrNull() ?: break
            (owner.sub.lastOrNull() ?: owner).text.append('\n').append(line.trim())
            i++
        }
        val items = top.map { d ->
            val sub = if (d.sub.isEmpty()) null else Block.Items(d.subOrdered, d.sub.map { Item(it.number, inline(it.text.toString()), null) })
            Item(d.number, inline(d.text.toString()), sub)
        }
        return Block.Items(ordered, items) to i
    }

    // ---- inline ----

    private data class Look(val bold: Boolean = false, val italic: Boolean = false, val link: String? = null, val linked: Boolean = false)

    fun inline(source: String): List<Run> {
        val out = ArrayList<Run>()
        Inline(source, out).run(0, source.length, Look(), 0)
        return merge(out)
    }

    private fun merge(runs: List<Run>): List<Run> {
        val out = ArrayList<Run>(runs.size)
        for (r in runs) {
            if (r.text.isEmpty()) continue
            val last = out.lastOrNull()
            if (last != null && last.bold == r.bold && last.italic == r.italic && last.code == r.code && last.link == r.link) {
                out[out.lastIndex] = last.copy(text = last.text + r.text)
            } else {
                out += r
            }
        }
        return out
    }

    private class Inline(val s: String, val out: MutableList<Run>) {
        // A closer searched for from some place and not found cannot be found from a later place either.
        private var failed = HashSet<Long>()

        private fun emit(text: String, look: Look, code: Boolean = false) {
            if (text.isNotEmpty()) out += Run(text, look.bold, look.italic, code, look.link)
        }

        private fun word(c: Char) = c.isLetterOrDigit()

        fun run(from: Int, to: Int, look: Look, depth: Int) {
            // The memory of failed searches holds for this stretch only: a smaller stretch fails more often.
            val outer = failed
            failed = HashSet()
            try { runIn(from, to, look, depth) } finally { failed = outer }
        }

        private fun runIn(from: Int, to: Int, look: Look, depth: Int) {
            val plain = StringBuilder()
            fun flush() { emit(plain.toString(), look); plain.setLength(0) }
            var i = from
            while (i < to) {
                val c = s[i]
                when {
                    c == '\\' && i + 1 < to && s[i + 1] in ESCAPABLE -> { plain.append(s[i + 1]); i += 2 }
                    c == '`' -> {
                        var k = 1
                        while (i + k < to && s[i + k] == '`') k++
                        val close = findTicks(i + k, to, k)
                        if (close < 0) { plain.append(s, i, i + k); i += k } else {
                            flush()
                            emit(s.substring(i + k, close).trim(' '), look, code = true)
                            i = close + k
                        }
                    }
                    c == '!' && i + 1 < to && s[i + 1] == '[' -> {
                        val link = link(i + 1, to)
                        if (link == null) { plain.append(c); i++ } else { plain.append(link.label); i = link.end }
                    }
                    c == '[' && !look.linked -> {
                        val link = link(i, to)
                        if (link == null) { plain.append(c); i++ } else {
                            flush()
                            val ok = openable(link.url)
                            val inner = if (ok) look.copy(link = link.url.trim(), linked = true) else look
                            if (depth < MAX_DEPTH) run(link.labelStart, link.labelEnd, inner, depth + 1) else emit(link.label, inner)
                            i = link.end
                        }
                    }
                    (c == '*' || c == '_') && depth < MAX_DEPTH -> {
                        var m = 1
                        while (i + m < to && s[i + m] == c) m++
                        val next = if (i + m < to) s[i + m] else ' '
                        val prev = if (i > from) s[i - 1] else ' '
                        val canOpen = !next.isWhitespace() && (c == '*' || !word(prev))
                        var used = 0
                        if (canOpen) {
                            var len = minOf(m, 3)
                            while (len >= 1) {
                                val close = closer(i + m, to, c, len)
                                if (close >= 0) {
                                    flush()
                                    // The marks beyond the ones used stay as text before the span.
                                    val extra = m - len
                                    if (extra > 0) emit(s.substring(i, i + extra), look)
                                    val inner = look.copy(bold = look.bold || len >= 2, italic = look.italic || len == 1 || len == 3)
                                    run(i + m, close, inner, depth + 1)
                                    used = close + len - i
                                    break
                                }
                                len--
                            }
                        }
                        if (used > 0) i += used else { plain.append(s, i, i + m); i += m }
                    }
                    else -> { plain.append(c); i++ }
                }
            }
            flush()
        }

        private fun findTicks(from: Int, to: Int, k: Int): Int {
            val key = (1L shl 40) or k.toLong()
            if (key in failed) return -1
            var j = from
            while (j < to) {
                if (s[j] == '`') {
                    var n = 1
                    while (j + n < to && s[j + n] == '`') n++
                    if (n == k) return j
                    j += n
                } else {
                    j++
                }
            }
            failed += key
            return -1
        }

        /** The place of the mark that closes a span of [len] marks of [c], searched from [from]; -1 when there is none. */
        private fun closer(from: Int, to: Int, c: Char, len: Int): Int {
            val exact = scan(from, to, c, len, true)
            if (exact >= 0) return exact
            return scan(from, to, c, len, false)
        }

        private fun scan(from: Int, to: Int, c: Char, len: Int, exact: Boolean): Int {
            val key = (2L shl 40) or (c.code.toLong() shl 8) or (len.toLong() shl 4) or (if (exact) 1L else 0L)
            if (key in failed) return -1
            var j = from
            while (j < to) {
                val d = s[j]
                if (d == '\\') { j += 2; continue }
                if (d == c) {
                    var n = 1
                    while (j + n < to && s[j + n] == c) n++
                    val prev = if (j > 0) s[j - 1] else ' '
                    val after = if (j + n < s.length) s[j + n] else ' '
                    val fits = if (exact) n == len else n >= len
                    if (fits && j > from && !prev.isWhitespace() && (c == '*' || !word(after))) return j + n - len
                    j += n
                } else {
                    j++
                }
            }
            failed += key
            return -1
        }

        class Link(val label: String, val labelStart: Int, val labelEnd: Int, val url: String, val end: Int)

        /** "[label](address)" starting at the "[" at [at]; bounded, so a stray bracket costs little. */
        private fun link(at: Int, to: Int): Link? {
            var j = at + 1
            val limit = minOf(to, at + 1 + MAX_LABEL)
            while (j < limit) {
                val d = s[j]
                if (d == '\\') { j += 2; continue }
                if (d == '[') return null
                if (d == ']') break
                j++
            }
            if (j >= limit || s[j] != ']' || j + 1 >= to || s[j + 1] != '(') return null
            val urlStart = j + 2
            var k = urlStart
            var parens = 1
            val urlLimit = minOf(to, urlStart + MAX_URL)
            while (k < urlLimit) {
                val d = s[k]
                if (d == '\n') return null
                if (d == '(') parens++
                if (d == ')') { parens--; if (parens == 0) break }
                k++
            }
            if (k >= urlLimit || s[k] != ')') return null
            var raw = s.substring(urlStart, k).trim()
            // A title after the address ("address \"title\"") is dropped.
            val space = raw.indexOfFirst { it.isWhitespace() }
            if (space >= 0) raw = raw.substring(0, space)
            if (raw.startsWith("<") && raw.endsWith(">") && raw.length >= 2) raw = raw.substring(1, raw.length - 1)
            return Link(s.substring(at + 1, j), at + 1, j, raw, k + 1)
        }
    }

    private const val ESCAPABLE = "\\`*_{}[]()#+-.!|<>~\"'"

    // ---- plain text ----

    private fun plainRuns(runs: List<Run>): String = buildString {
        for (r in runs) {
            append(r.text)
            // A link whose words differ from its address keeps the address, so a copy does not hide it.
            if (r.link != null && r.text != r.link && r.text != r.link.removePrefix("mailto:")) append(" (").append(r.link).append(')')
        }
    }

    private fun plainBlocks(blocks: List<Block>, out: StringBuilder, prefix: String) {
        for (b in blocks) {
            if (out.isNotEmpty() && !out.endsWith("\n\n")) out.append(if (out.endsWith("\n")) "\n" else "\n\n")
            when (b) {
                is Block.Paragraph -> out.append(prefix).append(plainRuns(b.runs).replace("\n", "\n$prefix")).append('\n')
                is Block.Heading -> out.append(prefix).append(plainRuns(b.runs)).append('\n')
                is Block.Code -> out.append(b.text.lines().joinToString("\n") { prefix + it }).append('\n')
                is Block.Quote -> plainBlocks(b.blocks, out, "$prefix> ")
                Block.Rule -> out.append(prefix).append("---").append('\n')
                is Block.Items -> {
                    for (item in b.items) {
                        out.append(prefix).append(if (item.number != null) "${item.number}. " else "- ").append(plainRuns(item.runs)).append('\n')
                        item.sub?.items?.forEach { sub ->
                            out.append(prefix).append("   ").append(if (sub.number != null) "${sub.number}. " else "- ").append(plainRuns(sub.runs)).append('\n')
                        }
                    }
                }
            }
        }
    }
}
