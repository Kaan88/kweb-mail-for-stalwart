package ovh.kweb.mail.ui.compose

import uniffi.kweb_core.Address

/**
 * What a recipient field accepts as an address, in plain Kotlin. The validity rule is the
 * core's: exactly one "@", something before it and something after it, no blanks. Anything
 * stricter is the server's to say when the message is sent.
 */
object Recipients {
    /** What one try at turning typed text into recipients made. */
    data class Consumed(
        /** The addresses that became chips, in the order typed. */
        val accepted: List<Address>,
        /** What stays in the text field. */
        val rest: String,
        /** Something that was meant to be an address (a separator or Enter followed it) is not one, and stays in [rest]. */
        val rejected: Boolean,
    )

    fun isValid(email: String): Boolean {
        // The core's MAX_ADDRESS, counted in bytes as it does.
        if (email.toByteArray().size > 320) return false
        val at = email.indexOf('@')
        return at > 0 && at == email.lastIndexOf('@') && at < email.length - 1 && email.none { it.isWhitespace() }
    }

    /**
     * One address from [text]: "a@b.c", or "Name <a@b.c>" (the name may be in quotes). Null when
     * it is not a valid address. The result's address has no blanks around it.
     */
    fun parse(text: String): Address? {
        val trimmed = text.trim()
        if (trimmed.endsWith('>')) {
            val open = trimmed.lastIndexOf('<')
            if (open < 0) return null
            val email = trimmed.substring(open + 1, trimmed.length - 1).trim()
            if (!isValid(email)) return null
            val name = trimmed.substring(0, open).trim().removeSurrounding("\"").trim()
            return Address(name, email)
        }
        return if (isValid(trimmed)) Address("", trimmed) else null
    }

    /**
     * Takes the finished addresses out of what was typed. A separator (comma or semicolon outside
     * quotes and angle brackets) finishes the part before it; a blank at the end finishes a part
     * that is a whole address; [enter] finishes everything. A part that is not an address stops
     * the walk: it and what follows stay as text, without the separator after it, and [Consumed.rejected] says so.
     */
    fun consume(text: String, enter: Boolean = false): Consumed {
        val accepted = mutableListOf<Address>()
        val parts = split(text)
        for ((index, part) in parts.withIndex()) {
            val last = index == parts.lastIndex
            val trimmed = part.text.trim()
            if (!last) {
                if (trimmed.isEmpty()) continue
                val address = parse(trimmed) ?: return Consumed(accepted, text.substring(part.start).trim().trimEnd(',', ';').trimEnd(), true)
                accepted += address
                continue
            }
            if (trimmed.isEmpty()) return Consumed(accepted, "", false)
            val finished = enter || part.text.last().isWhitespace()
            val address = if (finished) parse(trimmed) else null
            return when {
                address != null -> Consumed(accepted + address, "", false)
                else -> Consumed(accepted, part.text.trimStart(), enter)
            }
        }
        return Consumed(accepted, "", false)
    }

    /** [added] after [existing], without an address that is there already (case does not matter). */
    fun merge(existing: List<Address>, added: List<Address>): List<Address> {
        val seen = existing.map { it.email.lowercase() }.toMutableSet()
        return existing + added.filter { seen.add(it.email.lowercase()) }
    }

    /** [existing] with [old] swapped for [replacement] in its place; when [replacement] is there already, [old] just goes. */
    fun replace(existing: List<Address>, old: Address, replacement: Address): List<Address> {
        val taken = existing.any { it != old && it.email.equals(replacement.email, ignoreCase = true) }
        return if (taken) existing - old else existing.map { if (it == old) replacement else it }
    }

    /**
     * What a chip says: the name, or the address when there is no name, or when another chip of the field has the same name
     * (two "Alex" chips must be told apart).
     */
    fun chipLabel(address: Address, all: List<Address>): String {
        val label = address.name.trim().ifEmpty { address.email.trim() }
        if (address.name.isBlank()) return label
        val twin = all.any { !it.email.equals(address.email, ignoreCase = true) && it.name.trim().equals(label, ignoreCase = true) }
        return if (twin) address.email.trim() else label
    }

    /**
     * Which suggestion a hardware key moves the highlight to: Down the next, Up the one before, both stopping at the ends.
     * [index] is the one highlighted now (-1: none); [count] the suggestions shown.
     */
    fun moveHighlight(index: Int, count: Int, down: Boolean): Int = when {
        count <= 0 -> -1
        down -> (index + 1).coerceAtMost(count - 1)
        else -> (index - 1).coerceAtLeast(0)
    }

    /**
     * The suggestion Enter or Tab takes: the highlighted one, when the menu shows and the highlight is on one of it. When [typed] is
     * itself a whole address, a suggestion is taken only if it is that very address (case does not matter); otherwise null, and Enter
     * commits what was typed (a typed john@acme.co must not become john@acme.com).
     */
    fun picked(suggestions: List<Address>, index: Int, typed: String = ""): Address? {
        val suggestion = suggestions.getOrNull(index) ?: return null
        val own = parse(typed) ?: return suggestion
        return suggestions.firstOrNull { it.email.equals(own.email, ignoreCase = true) }
    }

    /** A quiet domain-typo suggestion for one recipient already turned into a chip. */
    data class TypoHint(val original: Address, val suggestedEmail: String)

    /** Lower-case key for remembering a dismissed typo suggestion in the current draft. */
    fun dismissKey(email: String): String = email.trim().lowercase()

    /** The lower-case domain part of an address, or null when it has none. */
    fun domainOf(email: String): String? = email.trim().substringAfterLast('@', "").lowercase().takeIf { it.isNotEmpty() }

    /**
     * Whether [email] should be checked for a domain typo: never when already dismissed in this draft, and never
     * when its domain belongs to one of the user's own addresses.
     */
    fun shouldCheckTypo(email: String, ownDomains: Set<String>, dismissed: Set<String>): Boolean {
        val key = dismissKey(email)
        if (key.isEmpty() || key in dismissed) return false
        val domain = domainOf(email) ?: return false
        return domain !in ownDomains
    }

    /** The text left in a field is not an address (and not nothing): it must be fixed or cleared before sending. */
    fun blocksSend(rest: String): Boolean = rest.isNotBlank() && parse(rest) == null

    /** Whether the field's leftover text is drawn as wrong: a try to finish it was made and it is still not an address. */
    fun isMarked(rest: String, rejectedBefore: Boolean): Boolean = rejectedBefore && blocksSend(rest)

    private class Part(val text: String, val start: Int)

    /** The parts of [text] between separators; the last has none after it. */
    private fun split(text: String): List<Part> {
        val parts = mutableListOf<Part>()
        var start = 0
        var quoted = false
        var angle = false
        for ((i, c) in text.withIndex()) {
            when {
                c == '"' -> quoted = !quoted
                quoted -> Unit
                c == '<' -> angle = true
                c == '>' -> angle = false
                (c == ',' || c == ';') && !angle -> {
                    parts += Part(text.substring(start, i), start)
                    start = i + 1
                }
            }
        }
        parts += Part(text.substring(start), start)
        return parts
    }
}
