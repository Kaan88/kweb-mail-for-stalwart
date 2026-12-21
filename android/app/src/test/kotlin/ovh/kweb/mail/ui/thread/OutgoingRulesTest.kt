package ovh.kweb.mail.ui.thread

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.kweb_core.Mailbox
import uniffi.kweb_core.MessageHeader
import uniffi.kweb_core.OutgoingKind
import uniffi.kweb_core.OutgoingMark
import uniffi.kweb_core.ScheduledSend

class OutgoingRulesTest {
    private val now = 1_800_000_000L
    private val boxes = listOf(box("in", "inbox"), box("dr", "drafts"), box("se", "sent"))
    private val me = setOf("me@example.test")

    private fun box(id: String, role: String) = Mailbox(id, id, role, null, 0u, 0u, 0u, false)

    private fun msg(id: String, from: String = "me@example.test", boxes: List<String> = listOf("se"), at: Long = now - 60, unread: Boolean = false) =
        MessageHeader(id, "t", boxes, "", from, emptyList(), "", "", at, unread, false, false, 0u)

    private val marks = listOf(
        OutgoingMark("d", OutgoingKind.DRAFT),
        OutgoingMark("x", OutgoingKind.DISCARDED),
        OutgoingMark("s", OutgoingKind.SENDING),
    )

    @Test fun aThrownAwayDraftIsNotShownAndKeepsNoMark() {
        assertEquals(setOf("x"), OutgoingRules.discarded(marks))
        assertEquals(mapOf("d" to OutgoingKind.DRAFT, "s" to OutgoingKind.SENDING), OutgoingRules.kept(marks))
        assertEquals(setOf("d"), OutgoingRules.drafts(OutgoingRules.kept(marks)))
    }

    @Test fun theCardSaysDraftSendingOrScheduledUntilItsTime() {
        val kept = OutgoingRules.kept(marks)
        val held = mapOf("h" to now + 3600, "late" to now - 1, "d" to now + 60)
        assertEquals(Outgoing.Draft, OutgoingRules.of("d", kept, held, now))
        assertEquals(Outgoing.Sending, OutgoingRules.of("s", kept, held, now))
        assertEquals(Outgoing.Scheduled(now + 3600), OutgoingRules.of("h", kept, held, now))
        // Its time has passed: it has left, and the card says nothing.
        assertNull(OutgoingRules.of("late", kept, held, now))
        assertNull(OutgoingRules.of("other", kept, held, now))
    }

    @Test fun theServerIsAskedOnlyForRecentOwnMailInSentWithoutAMark() {
        val kept = OutgoingRules.kept(marks)
        assertTrue(OutgoingRules.mayHoldScheduled(listOf(msg("a")), kept, boxes, me, now))
        assertEquals(setOf("a"), OutgoingRules.scheduledCandidates(listOf(msg("a")), kept, boxes, me, now))
        // Someone else's, in the Inbox, too old, already marked, or no Sent folder: no request.
        assertFalse(OutgoingRules.mayHoldScheduled(listOf(msg("a", from = "bo@example.test")), kept, boxes, me, now))
        assertFalse(OutgoingRules.mayHoldScheduled(listOf(msg("a", boxes = listOf("in"))), kept, boxes, me, now))
        assertFalse(OutgoingRules.mayHoldScheduled(listOf(msg("a", at = now - OutgoingRules.HELD_AT_MOST_SECS - 1)), kept, boxes, me, now))
        assertFalse(OutgoingRules.mayHoldScheduled(listOf(msg("s")), kept, boxes, me, now))
        assertFalse(OutgoingRules.mayHoldScheduled(listOf(msg("a")), kept, boxes.take(2), me, now))
    }

    @Test fun aNewOwnSentMessageAsksAgainWhileUnchangedCandidatesDoNot() {
        val first = OutgoingRules.scheduledCandidates(listOf(msg("a")), emptyMap(), boxes, me, now)
        assertTrue(OutgoingRules.shouldAskScheduled(first, emptySet()))
        // Same candidates on reload or recomposition: do not ask again.
        assertFalse(OutgoingRules.shouldAskScheduled(first, first))
        // A newly scheduled reply arrives in Sent: ask again.
        val withReply = OutgoingRules.scheduledCandidates(listOf(msg("a"), msg("b")), emptyMap(), boxes, me, now)
        assertTrue(OutgoingRules.shouldAskScheduled(withReply, first))
        assertFalse(OutgoingRules.shouldAskScheduled(withReply, withReply))
        // A draft in Drafts does not trigger a new check.
        val withDraft = OutgoingRules.scheduledCandidates(
            listOf(msg("a"), msg("d", boxes = listOf("dr"))),
            mapOf("d" to OutgoingKind.DRAFT),
            boxes,
            me,
            now,
        )
        assertFalse(OutgoingRules.shouldAskScheduled(withDraft, first))
    }

    @Test fun onlyScheduledMessagesOfThisConversationThatAreAheadAreKept() {
        val list = listOf(
            ScheduledSend("1", "S", listOf("bo@example.test"), now + 100, "a"),
            ScheduledSend("2", "S", listOf("bo@example.test"), now + 100, "elsewhere"),
            ScheduledSend("3", "S", listOf("bo@example.test"), now - 5, "b"),
            ScheduledSend("4", "S", listOf("bo@example.test"), now + 100, ""),
        )
        assertEquals(mapOf("a" to now + 100), OutgoingRules.scheduledIn(list, setOf("a", "b", ""), now))
    }

    @Test fun aDraftNeverStartsOpenAndTheNewestMessageBeforeItDoes() {
        val messages = listOf(msg("a", boxes = listOf("in")), msg("b", boxes = listOf("in"), unread = true), msg("d", boxes = listOf("dr")))
        assertEquals(setOf("b"), ThreadRules.initiallyExpanded(messages, null, setOf("d")))
        // A draft named by the route is still the one it names.
        assertEquals(setOf("d"), ThreadRules.initiallyExpanded(messages, "d", setOf("d")))
        assertEquals(emptySet<String>(), ThreadRules.initiallyExpanded(listOf(msg("d")), null, setOf("d")))
    }
}
