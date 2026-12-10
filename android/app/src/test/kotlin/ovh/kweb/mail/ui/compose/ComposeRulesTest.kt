package ovh.kweb.mail.ui.compose

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.kweb_core.PendingSend
import uniffi.kweb_core.Address
import uniffi.kweb_core.Attachment
import uniffi.kweb_core.Draft
import uniffi.kweb_core.Protection

class ComposeRulesTest {
    private fun draft(
        body: String = "",
        subject: String = "",
        to: List<Address> = emptyList(),
        attachments: List<Attachment> = emptyList(),
        source: String? = null,
        forward: Boolean = false,
        serverId: String? = null,
        sendError: String? = null,
    ) = Draft("d1", "i1", to, emptyList(), emptyList(), subject, body, attachments, source, forward, serverId, sendError, 0, Protection(false, false, false))

    private val someone = Address("", "a@b.c")
    private val file = Attachment("blob", "a.pdf", "application/pdf", 10u, null, false)

    @Test fun aDraftWithNoSourceIsANewMessage() = assertEquals(ComposeRules.Kind.New, ComposeRules.kind(draft()))

    @Test fun aDraftWithASourceIsAReplyUnlessItForwards() {
        assertEquals(ComposeRules.Kind.Reply, ComposeRules.kind(draft(source = "m1")))
        assertEquals(ComposeRules.Kind.Forward, ComposeRules.kind(draft(source = "m1", forward = true)))
    }

    @Test fun contentIgnoresTheCoresBookkeeping() {
        val a = draft(body = "x")
        assertTrue(ComposeRules.sameContent(a, a.copy(serverId = "s", updatedAt = 99, sendError = "no")))
    }

    @Test fun contentSeesEveryFieldTheUserEdits() {
        val a = draft(body = "x")
        assertFalse(ComposeRules.sameContent(a, a.copy(body = "y")))
        assertFalse(ComposeRules.sameContent(a, a.copy(subject = "s")))
        assertFalse(ComposeRules.sameContent(a, a.copy(to = listOf(someone))))
        assertFalse(ComposeRules.sameContent(a, a.copy(cc = listOf(someone))))
        assertFalse(ComposeRules.sameContent(a, a.copy(bcc = listOf(someone))))
        assertFalse(ComposeRules.sameContent(a, a.copy(identityId = "i2")))
        assertFalse(ComposeRules.sameContent(a, a.copy(attachments = listOf(file))))
    }

    @Test fun anUntouchedBlankNewMessageIsDiscarded() {
        val opened = draft()
        assertTrue(ComposeRules.discardsOnLeave(opened, opened))
    }

    @Test fun anUntouchedNewMessageWithOnlyASignatureIsDiscarded() {
        val opened = draft(body = "\n-- \nKaan")
        assertTrue(ComposeRules.discardsOnLeave(opened, opened.copy()))
    }

    @Test fun aNewMessageThatWasWrittenInIsKept() {
        val opened = draft()
        assertFalse(ComposeRules.discardsOnLeave(opened, opened.copy(body = "hi")))
        assertFalse(ComposeRules.discardsOnLeave(opened, opened.copy(to = listOf(someone))))
        assertFalse(ComposeRules.discardsOnLeave(opened, opened.copy(attachments = listOf(file))))
    }

    @Test fun aDraftThatHadContentWhenItOpenedIsNeverDiscarded() {
        assertFalse(ComposeRules.discardsOnLeave(draft(subject = "s"), draft(subject = "s")))
        assertFalse(ComposeRules.discardsOnLeave(draft(to = listOf(someone)), draft(to = listOf(someone))))
        assertFalse(ComposeRules.discardsOnLeave(draft(attachments = listOf(file)), draft(attachments = listOf(file))))
    }

    @Test fun anAnswerIsKeptEvenUntouched() =
        assertFalse(ComposeRules.discardsOnLeave(draft(source = "m1"), draft(source = "m1")))

    @Test fun aDraftThatIsOnTheServerOrFailedToSendIsKept() {
        assertFalse(ComposeRules.discardsOnLeave(draft(serverId = "s"), draft(serverId = "s")))
        assertFalse(ComposeRules.discardsOnLeave(draft(sendError = "refused"), draft(sendError = "refused")))
    }

    @Test fun theTimings() {
        assertEquals(2_000L, ComposeRules.AUTOSAVE_MILLIS)
        assertEquals(300L, ComposeRules.SUGGEST_MILLIS)
    }

    @Test fun undoIsOfferedForWhatIsLeftOfTheHoldBack() {
        assertEquals(10_000L, SendRules.remainingMillis(sendAtSeconds = 110, nowMillis = 100_000, holdSeconds = 10))
        assertEquals(5_000L, SendRules.remainingMillis(sendAtSeconds = 110, nowMillis = 100_000))
        assertEquals(4_000L, SendRules.remainingMillis(sendAtSeconds = 104, nowMillis = 100_000))
        assertEquals(0L, SendRules.remainingMillis(sendAtSeconds = 99, nowMillis = 100_000))
        assertEquals(30_000L, SendRules.remainingMillis(sendAtSeconds = 130, nowMillis = 100_000, holdSeconds = 30))
        assertEquals(5_000L, SendRules.remainingMillis(sendAtSeconds = 130, nowMillis = 100_000, holdSeconds = 5))
    }

    @Test fun aClockThatIsOffDoesNotKeepTheSnackbarForMinutes() =
        assertEquals(10_000L, SendRules.remainingMillis(sendAtSeconds = 100 + 600, nowMillis = 100_000, holdSeconds = 10))

    @Test fun theBarCountsWholeSecondsDownAndNeverShowsZeroWhileTimeIsLeft() {
        assertEquals(5, SendRules.secondsLeft(sendAtSeconds = 105, nowMillis = 100_000, holdSeconds = 5))
        assertEquals(3, SendRules.secondsLeft(sendAtSeconds = 105, nowMillis = 102_100, holdSeconds = 5))
        assertEquals(1, SendRules.secondsLeft(sendAtSeconds = 105, nowMillis = 104_990, holdSeconds = 5))
        assertEquals(0, SendRules.secondsLeft(sendAtSeconds = 105, nowMillis = 105_000, holdSeconds = 5))
        // A clock that is off: never more than the user's Undo time.
        assertEquals(20, SendRules.secondsLeft(sendAtSeconds = 900, nowMillis = 100_000, holdSeconds = 20))
    }

    @Test fun everyMessageInItsWindowHasItsOwnBarInTheOrderTheyLeave() {
        val pending = listOf(PendingSend("a", "s", 103), PendingSend("b", "s", 101), PendingSend("c", "s", 99))
        assertEquals(listOf("b", "a"), SendRules.inWindow(pending, 100_000, 5).map { it.draftId })
        assertEquals(emptyList<String>(), SendRules.inWindow(pending, 103_000, 5).map { it.draftId })
        // The user's longer Undo time keeps a message that leaves later in its window.
        assertEquals(listOf("a"), SendRules.inWindow(listOf(PendingSend("a", "s", 125)), 100_000, 30).map { it.draftId })
    }

    @Test fun theQuietCountHasOnlyWhatIsPastItsUndo() {
        val pending = listOf(PendingSend("a", "s", 103), PendingSend("b", "s", 99), PendingSend("c", "s", 50))
        assertEquals(2, SendRules.waitingAfterWindow(pending, 100_000, 5))
        assertEquals(3_000L, SendRules.nextWindowEnd(pending, 100_000, 5))
        assertEquals(null, SendRules.nextWindowEnd(pending, 103_000, 5))
        assertEquals(0, SendRules.waitingAfterWindow(emptyList(), 0, 5))
    }

    @Test fun aMessageAnnouncedTwiceHasOneBar() {
        val first = PendingSend("a", "s", 105)
        val held = SendRules.withHeld(SendRules.withHeld(emptyList(), first), first.copy(sendAt = 106))
        assertEquals(1, held.size)
        assertEquals(106L, held.single().sendAt)
        assertEquals(listOf("b", "a"), SendRules.withHeld(held, PendingSend("b", "s", 104)).map { it.draftId })
    }

    @Test fun aPrefilledRecipientAloneIsStillAnUntouchedMessage() {
        val opened = draft()
        assertTrue(ComposeRules.discardsOnLeave(opened, draft(to = listOf(someone)), someone))
        assertFalse(ComposeRules.discardsOnLeave(opened, draft(to = listOf(someone)), null))
        assertFalse(ComposeRules.discardsOnLeave(opened, draft(to = listOf(someone), subject = "Hi"), someone))
        assertFalse(ComposeRules.discardsOnLeave(opened, draft(to = listOf(someone, Address("", "x@y.z"))), someone))
    }
}
