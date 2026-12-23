package ovh.kweb.mail.ui.compose

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.kweb_core.PendingSend
import uniffi.kweb_core.Address
import uniffi.kweb_core.Attachment
import uniffi.kweb_core.Draft
import uniffi.kweb_core.FormatKind
import uniffi.kweb_core.Identity
import uniffi.kweb_core.Protection
import uniffi.kweb_core.TextFormat

class ComposeRulesTest {
    private fun pending(id: String, sendAt: Long) = PendingSend(id, "s", sendAt, unsureUntil = 0, takingBack = false)

    private fun draft(
        body: String = "",
        subject: String = "",
        to: List<Address> = emptyList(),
        attachments: List<Attachment> = emptyList(),
        source: String? = null,
        forward: Boolean = false,
        serverId: String? = null,
        sendError: String? = null,
        identityId: String = "i1",
        formats: List<TextFormat> = emptyList(),
        edited: Boolean = false,
    ) = Draft("d1", identityId, to, emptyList(), emptyList(), subject, body, attachments, source, forward, serverId, sendError, 0, Protection(false, false, false), formats, edited)

    private fun identity(id: String, signature: String = "") =
        Identity(id, "Me", "$id@example.test", signature, "")

    private val someone = Address("", "a@b.c")
    private val file = Attachment("blob", "a.pdf", "application/pdf", 10u, null, false)

    @Test fun aDraftWithNoSourceIsANewMessage() = assertEquals(ComposeRules.Kind.New, ComposeRules.kind(draft()))

    @Test fun aDraftWithASourceIsAReplyUnlessItForwards() {
        assertEquals(ComposeRules.Kind.Reply, ComposeRules.kind(draft(source = "m1")))
        assertEquals(ComposeRules.Kind.Forward, ComposeRules.kind(draft(source = "m1", forward = true)))
    }

    @Test fun originalAttachmentsAreOfferedOnlyForUnencryptedRepliesWhileMissing() {
        val a = Attachment("b1", "a.pdf", "application/pdf", 10u, null, false)
        val b = Attachment("b2", "b.txt", "text/plain", 5u, null, false)
        val originals = listOf(a, b)
        // Offered for a reply while none are attached yet.
        assertTrue(ComposeRules.offersOriginalAttachments(ComposeRules.Kind.Reply, false, originals, emptyList()))
        assertEquals(originals, ComposeRules.attachableOriginalFiles(ComposeRules.Kind.Reply, false, originals, emptyList()))
        // Not offered for a new message, a forward, an encrypted original, or when there are no files.
        assertFalse(ComposeRules.offersOriginalAttachments(ComposeRules.Kind.New, false, originals, emptyList()))
        assertFalse(ComposeRules.offersOriginalAttachments(ComposeRules.Kind.Forward, false, originals, emptyList()))
        assertFalse(ComposeRules.offersOriginalAttachments(ComposeRules.Kind.Reply, true, originals, emptyList()))
        assertFalse(ComposeRules.offersOriginalAttachments(ComposeRules.Kind.Reply, false, emptyList(), emptyList()))
        // Once all original files are attached, no longer offered.
        assertFalse(ComposeRules.offersOriginalAttachments(ComposeRules.Kind.Reply, false, originals, originals))
        // If one is removed, only the missing file is offered again.
        assertEquals(listOf(a), ComposeRules.attachableOriginalFiles(ComposeRules.Kind.Reply, false, originals, listOf(b)))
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
        val ids = listOf(identity("i1", "Kaan\r\n"))
        val opened = draft(body = "\n\n-- \nKaan")
        assertTrue(ComposeRules.discardsOnLeave(opened, opened.copy(), identities = ids))
        // With a prefilled recipient and only the signature, still untouched.
        assertTrue(ComposeRules.discardsOnLeave(opened, opened.copy(to = listOf(someone)), someone, ids))
        // When identities are missing, a non-empty body is kept (when in doubt keep the draft).
        assertFalse(ComposeRules.discardsOnLeave(opened, opened.copy(), identities = emptyList()))
    }

    @Test fun aReopenedDraftWithOnlyUserTextIsNeverDiscarded() {
        val ids = listOf(identity("i1", "Kaan"), identity("i2", "Work"))
        // Offline or to-be-encrypted draft reopened after closing (Search shortcut) or process death.
        val withText = draft(body = "Hello there", edited = true)
        assertFalse(ComposeRules.discardsOnLeave(withText, withText.copy(), identities = ids))
        assertFalse(StartedFromShare.discards("d1", withText, withText.copy(), null, ids))
        // Even if the text includes the signature, user words above it keep the draft.
        val withTextAndSig = draft(body = "Hello\n\n-- \nKaan", edited = true)
        assertFalse(ComposeRules.discardsOnLeave(withTextAndSig, withTextAndSig.copy(), identities = ids))
        // Even without the edited flag, text that is not the sender's starting signature is kept.
        val textNotSig = draft(body = "Hello", edited = false)
        assertFalse(ComposeRules.discardsOnLeave(textNotSig, textNotSig.copy(), identities = ids))
    }

    @Test fun formatsAndChangedIdentityKeepTheDraft() {
        val ids = listOf(identity("i1", "Kaan"), identity("i2", "Work"))
        val bold = TextFormat(0u, 4u, FormatKind.Bold)
        // Formatting alone keeps the draft, even if the body matches the signature.
        val formatted = draft(body = "\n\n-- \nKaan", formats = listOf(bold))
        assertFalse(ComposeRules.discardsOnLeave(formatted, formatted.copy(), identities = ids))
        // Changing identity on the same opening keeps the draft.
        val opened = draft(identityId = "i1", body = "\n\n-- \nKaan")
        assertFalse(ComposeRules.discardsOnLeave(opened, opened.copy(identityId = "i2", body = "\n\n-- \nWork"), identities = ids))
        // After change_sender saved the draft (edited = true) and the screen reopened, it stays kept.
        val reopenedAfterIdentityChange = draft(identityId = "i2", body = "\n\n-- \nWork", edited = true)
        assertFalse(ComposeRules.discardsOnLeave(reopenedAfterIdentityChange, reopenedAfterIdentityChange.copy(), identities = ids))
        // A body holding another identity's signature is not blank for this sender.
        val wrongSig = draft(identityId = "i2", body = "\n\n-- \nKaan", edited = false)
        assertFalse(ComposeRules.discardsOnLeave(wrongSig, wrongSig.copy(), identities = ids))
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
        val pending = listOf(pending("a", 103), pending("b", 101), pending("c", 99))
        assertEquals(listOf("b", "a"), SendRules.inWindow(pending, 100_000, 5).map { it.draftId })
        assertEquals(emptyList<String>(), SendRules.inWindow(pending, 103_000, 5).map { it.draftId })
        // The user's longer Undo time keeps a message that leaves later in its window.
        assertEquals(listOf("a"), SendRules.inWindow(listOf(pending("a", 125)), 100_000, 30).map { it.draftId })
    }

    @Test fun theQuietCountHasOnlyWhatIsPastItsUndo() {
        val pending = listOf(pending("a", 103), pending("b", 99), pending("c", 50))
        assertEquals(2, SendRules.waitingAfterWindow(pending, 100_000, 5))
        assertEquals(3_000L, SendRules.nextWindowEnd(pending, 100_000, 5))
        assertEquals(null, SendRules.nextWindowEnd(pending, 103_000, 5))
        assertEquals(0, SendRules.waitingAfterWindow(emptyList(), 0, 5))
    }

    @Test fun aMessageNotKnownToBeOnTheServerKeepsItsBarWithUndoAfterItsTime() {
        // Its hand-over got no answer: past the send time the bar stays, without a count, until that is known.
        val unsure = pending("a", 101).copy(unsureUntil = 160)
        assertEquals(60_000L, SendRules.barMillis(unsure, 100_000, 5))
        assertEquals(SendRules.Bar.Count(1), SendRules.bar(unsure, 100_000, 5))
        assertEquals(SendRules.Bar.Unsure, SendRules.bar(unsure, 120_000, 5))
        assertEquals(listOf("a"), SendRules.inWindow(listOf(unsure), 120_000, 5).map { it.draftId })
        assertEquals(0, SendRules.waitingAfterWindow(listOf(unsure), 120_000, 5))
        assertEquals(emptyList<String>(), SendRules.inWindow(listOf(unsure), 160_000, 5).map { it.draftId })
    }

    @Test fun aMessageBeingTakenBackKeepsItsBarWithoutUndoUntilTheCoreLetsGo() {
        val taking = pending("a", 50).copy(takingBack = true)
        assertEquals(SendRules.Bar.TakingBack, SendRules.bar(taking, 100_000, 5))
        assertEquals(SendRules.UNTIL_THE_CORE_SAYS, SendRules.barMillis(taking, 100_000, 5))
        assertEquals(listOf("a"), SendRules.inWindow(listOf(taking), 100_000, 5).map { it.draftId })
        // No timer is set for it: the quiet count's next change comes from the others.
        assertEquals(null, SendRules.nextWindowEnd(listOf(taking), 100_000, 5))
    }

    @Test fun aMessageAnnouncedTwiceHasOneBar() {
        val first = pending("a", 105)
        val held = SendRules.withHeld(SendRules.withHeld(emptyList(), first), first.copy(sendAt = 106))
        assertEquals(1, held.size)
        assertEquals(106L, held.single().sendAt)
        assertEquals(listOf("b", "a"), SendRules.withHeld(held, pending("b", 104)).map { it.draftId })
    }

    @Test fun filesThatLandedLateAreCountedNotJustLookedUp() {
        val other = file.copy(blobId = "b2", name = "b.txt")
        assertEquals(listOf(other), ComposeRules.landed(listOf(file, other), listOf(file)))
        // Picked twice, one landed after the screen was gone.
        assertEquals(listOf(file), ComposeRules.landed(listOf(file, file), listOf(file)))
        // Removed by the user and already gone from the core: nothing comes back.
        assertTrue(ComposeRules.landed(emptyList(), listOf(file)).isEmpty())
        assertTrue(ComposeRules.landed(listOf(file), listOf(file, other)).isEmpty())
    }

    @Test fun aPrefilledRecipientAloneIsStillAnUntouchedMessage() {
        val opened = draft()
        assertTrue(ComposeRules.discardsOnLeave(opened, draft(to = listOf(someone)), someone))
        assertFalse(ComposeRules.discardsOnLeave(opened, draft(to = listOf(someone)), null))
        assertFalse(ComposeRules.discardsOnLeave(opened, draft(to = listOf(someone), subject = "Hi"), someone))
        assertFalse(ComposeRules.discardsOnLeave(opened, draft(to = listOf(someone, Address("", "x@y.z"))), someone))
    }
}
