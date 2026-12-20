package ovh.kweb.mail.ui.thread

import uniffi.kweb_core.Address
import uniffi.kweb_core.Mailbox
import uniffi.kweb_core.MessageHeader

/** The rules of the thread screen that need no Android. */
object ThreadRules {
    private val SPECIAL_ROLES = setOf("trash", "drafts", "sent")

    /**
     * The messages that start expanded: the one the route names when the thread has it, else every
     * unread message and the last one, [drafts] left out. [messages] are oldest first.
     */
    fun initiallyExpanded(messages: List<MessageHeader>, focusId: String?, drafts: Set<String> = emptySet()): Set<String> {
        if (focusId != null && messages.any { it.id == focusId }) return setOf(focusId)
        // A draft is not read but written: it opens in compose from its own line, never as a card (owner, 2026-12-20).
        val read = messages.filter { it.id !in drafts }
        return buildSet {
            read.filter { it.isUnread }.forEach { add(it.id) }
            read.lastOrNull()?.let { add(it.id) }
        }
    }

    /**
     * The message the screen lands on when the thread is first opened, to stand at the top: the one the route names when
     * the thread has it, else the first message that is unread now (before opening marks anything read), else the last
     * one (owner, 2026-12-05). It is chosen at the first read and may be the first message of what the cache had then:
     * older messages of the thread often come only from the server's answer, and then lie above it. Null for no message.
     * [messages] are oldest first.
     */
    fun scrollTarget(messages: List<MessageHeader>, focusId: String?): String? {
        val target = messages.firstOrNull { it.id == focusId } ?: messages.firstOrNull { it.isUnread } ?: messages.lastOrNull()
        return target?.id
    }

    /**
     * Whether the subject heading (item 0 of the list) has scrolled out, so that the top bar shows the subject on one line
     * instead. [offset] is how far the first visible item is scrolled, [headingHeight] what the heading and its margin take.
     */
    fun subjectInBar(firstVisibleIndex: Int, offset: Int, headingHeight: Int): Boolean =
        firstVisibleIndex >= 1 || offset >= headingHeight

    /**
     * The landing target after a read of the thread: chosen at the first read ([first]) and then kept, as the unread state
     * changes once the thread is opened; except that the message the route names wins as soon as it has arrived.
     */
    fun keptTarget(old: String?, first: Boolean, messages: List<MessageHeader>, focusId: String?): String? = when {
        first -> scrollTarget(messages, focusId)
        focusId != null && old != focusId && messages.any { it.id == focusId } -> focusId
        else -> old
    }

    /** How long the landing follows the content as it loads, in milliseconds. */
    const val SCROLL_FOLLOW_MS = 3_000L

    /**
     * Whether the list must be put on its landing item ([target], an index of the list) once more. The list keeps an
     * item it shows at the top in place by itself while items above or below change size, so this is only needed while
     * the target is not at the top: the content below it was too short and is still loading. Never once the user
     * touched the list ([touched]) or after [SCROLL_FOLLOW_MS] ([elapsedMs]); never when the list cannot go further.
     */
    fun landAgain(target: Int, firstIndex: Int, firstOffset: Int, canScrollForward: Boolean, elapsedMs: Long, touched: Boolean): Boolean {
        if (touched || elapsedMs > SCROLL_FOLLOW_MS) return false
        if (firstIndex == target && firstOffset == 0) return false
        // Below the target only when the list was put there; above it only while it can still go down.
        return firstIndex > target || canScrollForward
    }

    /**
     * The thread has nothing left to show: the cache was read, the server was asked (and
     * answered) and no message is there. Before that, "no messages" only means "not here yet".
     */
    fun isGone(loaded: Boolean, refreshed: Boolean, count: Int): Boolean = loaded && refreshed && count == 0

    /**
     * The messages Archive, Delete, Move and Spam act on. Opened from a folder: those in it.
     * Opened from a search ([mailboxId] null): those that are not in Trash, Drafts or Sent, since
     * a search result is no sign the user meant a draft or a sent copy; but when every message
     * is in such a folder, all of them.
     */
    fun targets(messages: List<MessageHeader>, mailboxId: String?, mailboxes: List<Mailbox>): List<String> {
        if (mailboxId != null) return messages.filter { mailboxId in it.mailboxIds }.map { it.id }
        val special = mailboxes.filter { it.role in SPECIAL_ROLES }.map { it.id }.toSet()
        val others = messages.filter { m -> m.mailboxIds.none { it in special } }
        return (others.ifEmpty { messages }).map { it.id }
    }

    /**
     * The message Reply, Reply all and Forward of the thread act on: the newest one, except that a
     * draft saved in the thread is not something to answer, so the newest message outside Drafts
     * counts (when every message is a draft, the newest of them). [messages] are oldest first.
     */
    fun replyTarget(messages: List<MessageHeader>, mailboxes: List<Mailbox>): MessageHeader? {
        val drafts = mailboxes.filter { it.role == "drafts" }.map { it.id }.toSet()
        return messages.lastOrNull { m -> m.mailboxIds.none { it in drafts } } ?: messages.lastOrNull()
    }

    /**
     * "Block sender" is offered for a message that has a sender address other than the user's own ([own]: the login and
     * every sending identity, lower case). The core refuses the user's own addresses too; this keeps the entry away.
     */
    fun canBlockSender(header: MessageHeader, own: Set<String>): Boolean =
        header.fromEmail.isNotBlank() && !isOwn(header.fromEmail, own)

    /** Whether [email] is one of the user's own addresses ([own], lower case: the login and the identities). */
    fun isOwn(email: String, own: Set<String>): Boolean = email.trim().lowercase() in own

    /** Delete on any of these removes mail for good: one of them is in Trash. */
    fun deletesForever(messages: List<MessageHeader>, targetIds: List<String>, mailboxes: List<Mailbox>): Boolean {
        val trash = mailboxes.firstOrNull { it.role == "trash" }?.id ?: return false
        return messages.any { it.id in targetIds && trash in it.mailboxIds }
    }

    /**
     * The names of the line under the sender, "to me, Ayşe": the user's own addresses ([own], lower case: the login and
     * every identity, so mail to an alias is "me" too) come out as one [meLabel], first; others by first name, at most
     * [limit] of them and then "+n". Null when there are no recipients.
     */
    fun recipientNames(to: List<Address>, cc: List<Address>, own: Set<String>, meLabel: String, limit: Int = 3): String? {
        val all = (to + cc).distinctBy { it.email.trim().lowercase() }
        val isMe = { a: Address -> isOwn(a.email, own) }
        val names = (if (all.any(isMe)) listOf(meLabel) else emptyList()) + all.filterNot(isMe).map { firstName(it) }
        if (names.isEmpty()) return null
        val shown = names.take(limit).joinToString(", ")
        return if (names.size > limit) "$shown +${names.size - limit}" else shown
    }

    /** "Name <address>", or the address alone. */
    fun fullAddress(a: Address): String = if (a.name.isBlank()) a.email else "${a.name.trim()} <${a.email}>"

    private fun firstName(a: Address): String {
        val label = a.name.trim().ifEmpty { a.email.trim() }
        return label.substringBefore(' ')
    }
}

/** File sizes as short text. */
object SizeFormat {
    /** "812 B", "1.5 KB", "23.4 MB": powers of 1000, one decimal from the kilobyte up. */
    fun format(bytes: Long, locale: java.util.Locale): String {
        if (bytes < 1000) return "${maxOf(bytes, 0)} B"
        val units = listOf("KB", "MB", "GB", "TB")
        var value = bytes / 1000.0
        var unit = 0
        while (value >= 999.95 && unit < units.lastIndex) {
            value /= 1000
            unit++
        }
        return String.format(locale, "%.1f %s", value, units[unit])
    }
}
