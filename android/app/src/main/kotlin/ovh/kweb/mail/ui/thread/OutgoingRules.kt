package ovh.kweb.mail.ui.thread

import uniffi.kweb_core.Mailbox
import uniffi.kweb_core.MessageHeader
import uniffi.kweb_core.OutgoingKind
import uniffi.kweb_core.OutgoingMark
import uniffi.kweb_core.ScheduledSend

/** What a message of the conversation is on its way out, as its card says it. Null for every other message. */
sealed interface Outgoing {
    /** A draft: a tap opens it for writing, the same draft (owner, 2026-12-20). */
    data object Draft : Outgoing

    /** Sent from this phone and not settled: in its undo window or being handed over. Not opened for writing. */
    data object Sending : Outgoing

    /** The server holds it until [sendAt] (Unix seconds). Cancelled from the Scheduled screen. */
    data class Scheduled(val sendAt: Long) : Outgoing
}

/** The rules of drafts and sends in a conversation that need no Android. */
object OutgoingRules {
    /**
     * How long after its copy was made a message in Sent may still be held by the server: seven days at most, and a day
     * more for clocks. Older mail is never asked about.
     */
    const val HELD_AT_MOST_SECS = 8L * 86_400

    /** The thrown-away drafts among [marks]: their copies go with the next pass, and the conversation does not show them. */
    fun discarded(marks: List<OutgoingMark>): Set<String> =
        marks.filter { it.kind == OutgoingKind.DISCARDED }.map { it.messageId }.toSet()

    /** The marks of what the conversation shows, by message id. */
    fun kept(marks: List<OutgoingMark>): Map<String, OutgoingKind> =
        marks.filter { it.kind != OutgoingKind.DISCARDED }.associate { it.messageId to it.kind }

    /** The drafts among [marks]. */
    fun drafts(marks: Map<String, OutgoingKind>): Set<String> =
        marks.filterValues { it == OutgoingKind.DRAFT }.keys

    /** What the card of [messageId] says: the cache's mark first, else a time the server holds it until that is still ahead. */
    fun of(messageId: String, marks: Map<String, OutgoingKind>, scheduled: Map<String, Long>, nowSecs: Long): Outgoing? =
        when (marks[messageId]) {
            OutgoingKind.DRAFT -> Outgoing.Draft
            OutgoingKind.SENDING -> Outgoing.Sending
            // Not shown at all; never reached, but no mark either.
            OutgoingKind.DISCARDED -> null
            null -> scheduled[messageId]?.takeIf { it > nowSecs }?.let { Outgoing.Scheduled(it) }
        }

    /**
     * The messages of the conversation that the server may hold for later: own messages ([own], lower case) in Sent,
     * with no mark of the cache, whose copy was made within [HELD_AT_MOST_SECS]. Asking costs a request, so a
     * conversation without such mail never asks, and a visit asks again only when a new candidate appears.
     */
    fun scheduledCandidates(
        messages: List<MessageHeader>,
        marks: Map<String, OutgoingKind>,
        mailboxes: List<Mailbox>,
        own: Set<String>,
        nowSecs: Long,
    ): Set<String> {
        val sent = mailboxes.firstOrNull { it.role == "sent" }?.id ?: return emptySet()
        return messages.filter { m ->
            sent in m.mailboxIds && m.id !in marks && ThreadRules.isOwn(m.fromEmail, own) && m.receivedAt >= nowSecs - HELD_AT_MOST_SECS
        }.mapTo(HashSet()) { it.id }
    }

    /** Whether the server may hold one of [messages] for later, so that it is worth asking it. */
    fun mayHoldScheduled(
        messages: List<MessageHeader>,
        marks: Map<String, OutgoingKind>,
        mailboxes: List<Mailbox>,
        own: Set<String>,
        nowSecs: Long,
    ): Boolean = scheduledCandidates(messages, marks, mailboxes, own, nowSecs).isNotEmpty()

    /** Whether [candidates] contains at least one message id the server has not yet been asked about ([asked]). */
    fun shouldAskScheduled(candidates: Set<String>, asked: Set<String>): Boolean = candidates.any { it !in asked }

    /** The times the server holds messages of the conversation until, by message id; only those still ahead. */
    fun scheduledIn(list: List<ScheduledSend>, messageIds: Set<String>, nowSecs: Long): Map<String, Long> =
        list.filter { it.messageId.isNotEmpty() && it.messageId in messageIds && it.sendAt > nowSecs }
            .associate { it.messageId to it.sendAt }
}
