package ovh.kweb.mail.ui.list

import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import java.time.temporal.ChronoUnit
import java.util.Locale
import uniffi.kweb_core.Address
import uniffi.kweb_core.MessageHeader
import uniffi.kweb_core.ThreadRow

/** The time at the right of a message row. */
object RowTime {
    /**
     * Time of day for today, [yesterday] for yesterday, the weekday for the days before that up to
     * a week, and the date after that. A time in the future (a clock that is off) counts as today.
     */
    fun format(receivedAtSeconds: Long, nowMillis: Long, zone: ZoneId, locale: Locale, yesterday: String): String {
        val received = Instant.ofEpochSecond(receivedAtSeconds).atZone(zone)
        val today = Instant.ofEpochMilli(nowMillis).atZone(zone).toLocalDate()
        return when (ChronoUnit.DAYS.between(received.toLocalDate(), today)) {
            in Long.MIN_VALUE..0L -> DateTimeFormatter.ofLocalizedTime(FormatStyle.SHORT).withLocale(locale).format(received)
            1L -> yesterday
            in 2L..6L -> DateTimeFormatter.ofPattern("EEE", locale).format(received)
            else -> DateTimeFormatter.ofLocalizedDate(FormatStyle.MEDIUM).withLocale(locale).format(received)
        }
    }
}

/** The preview line of a row. */
object Preview {
    private val blanks = Regex("\\s+")

    /** The server's preview on one line: line breaks and runs of blanks become one space. */
    fun oneLine(preview: String): String = preview.replace(blanks, " ").trim()

    private val wrote = Regex("""(?i)^\s*(on|am|le|el)\b.{0,200}\b(wrote|schrieb|a écrit|escribió|yazdı)\s*:?\s*$""")
    private val inlineWrote = Regex("""(?i)\s*\bOn\b.{3,200}?\bwrote:.*$""")

    /**
     * The collapsed thread row's snippet: [oneLine] without quoted lines (those starting with ">") and without the
     * "On ... wrote:" line that introduces a quote, and what follows it when the preview has no line breaks.
     */
    fun snippet(preview: String): String {
        val own = preview.lines().filterNot { it.trimStart().startsWith(">") || wrote.matches(it) }.joinToString("\n")
        return oneLine(own).replace(inlineWrote, "").trim()
    }
}

/** The sender as a row shows it. */
object Sender {
    /** Key for matching an address against cached contact display names (trimmed, lower case). */
    fun emailKey(email: String): String = email.trim().lowercase(Locale.ROOT)

    /** Turns the core's batch `contactNames` answer into a lower-case address to display name map. */
    fun contactNamesMap(entries: List<Address>): Map<String, String> = buildMap {
        for (entry in entries) {
            val key = emailKey(entry.email)
            val name = entry.name.trim()
            if (key.isNotEmpty() && name.isNotEmpty()) putIfAbsent(key, name)
        }
    }

    /** Distinct sender addresses in [messages] whose mail header gave no name, for one batch lookup per page. */
    fun namelessEmails(messages: List<MessageHeader>): List<String> =
        messages.asSequence()
            .filter { it.fromName.isBlank() && it.fromEmail.isNotBlank() }
            .map { it.fromEmail.trim() }
            .distinctBy { emailKey(it) }
            .toList()

    /** The display name, or the address when the server gave no name, or null when neither exists. */
    fun label(name: String, email: String): String? = name.trim().ifEmpty { email.trim() }.ifEmpty { null }

    /**
     * Display-only sender label: the name the mail gave wins; when the mail gave none, the user's
     * own contact's name for that exact address (trimmed, case-insensitive) stands in; else the address.
     */
    fun displayLabel(name: String, email: String, contactNames: Map<String, String>): String? {
        val given = name.trim()
        if (given.isNotEmpty()) return given
        val contact = contactNames[emailKey(email)]?.trim().orEmpty()
        if (contact.isNotEmpty()) return contact
        return email.trim().ifEmpty { null }
    }

    /** First letter or digit of the sender, upper case, for the round avatar; "?" when there is none. */
    fun initial(name: String, email: String): String {
        val text = label(name, email) ?: return "?"
        var i = 0
        while (i < text.length) {
            val cp = text.codePointAt(i)
            if (Character.isLetterOrDigit(cp)) return String(Character.toChars(cp)).uppercase()
            i += Character.charCount(cp)
        }
        return "?"
    }

    /** Avatar initial using [displayLabel] (given name, else contact name, else address). */
    fun displayInitial(name: String, email: String, contactNames: Map<String, String>): String =
        initial(displayLabel(name, email, contactNames).orEmpty(), "")
}

/** The line above a conversation's subject. The words around the names ("To: ") are the screen's. */
object SenderLine {
    /**
     * One sender: the whole name. Several: their first names joined by ", ". Null when there are
     * none. A sender that is only an address stays whole, since it has no first name.
     */
    fun senders(senders: List<String>): String? {
        val names = senders.map { it.trim() }.filter { it.isNotEmpty() }
        return when (names.size) {
            0 -> null
            1 -> names[0]
            else -> names.joinToString(", ") { it.substringBefore(' ') }
        }
    }

    /** The recipients of a sent or draft message by name, or by address when they have none. */
    fun recipients(to: List<Address>): String? =
        to.mapNotNull { Sender.label(it.name, it.email) }.joinToString(", ").ifEmpty { null }

    /** " · n" after the names when the conversation has more than one message. */
    fun withCount(text: String, messageCount: Int): String = if (messageCount > 1) "$text · $messageCount" else text
}

/** What a mail list row shows when the user answered, forwarded, or did both. */
enum class ReplyMark { ANSWERED, FORWARDED, BOTH }

/** Picks the answered/forwarded mark for a row. */
object ReplyMarkRules {
    fun pick(answered: Boolean, forwarded: Boolean): ReplyMark? = when {
        answered && forwarded -> ReplyMark.BOTH
        answered -> ReplyMark.ANSWERED
        forwarded -> ReplyMark.FORWARDED
        else -> null
    }

    /** For a conversation row: computed across the conversation's messages in this folder, like star and unread. */
    fun forThread(row: ThreadRow): ReplyMark? = pick(row.isAnswered, row.isForwarded)

    /** For a single-message row (search, labels, shared folder, contact mail). */
    fun forMessage(header: MessageHeader): ReplyMark? = pick(header.isAnswered, header.isForwarded)
}
