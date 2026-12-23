package ovh.kweb.mail.ui.compose

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.kweb_core.Attachment
import uniffi.kweb_core.Draft
import uniffi.kweb_core.Protection

class LastSaveTest {
    private val a = Attachment("a", "a.pdf", "application/pdf", 10u, null, false)
    private val b = Attachment("b", "b.txt", "text/plain", 5u, null, false)
    private val blank =
        Draft("d1", "i1", emptyList(), emptyList(), emptyList(), "", "", emptyList(), null, false, null, null, 0, Protection(false, false, false), emptyList(), false)

    /** The core's side: what it holds, and what was asked of it. */
    private class Fake(var held: Draft?) : LastSave.Store {
        var discarded = false
        var saves = 0
        var broken = false

        override fun read(): Draft? = if (broken) throw IllegalStateException("read") else held

        override fun save(draft: Draft) {
            saves++
            held = draft
        }

        override fun discard() {
            discarded = true
            held = null
        }

        fun land(file: Attachment) {
            held = held?.let { it.copy(attachments = it.attachments + file) }
        }
    }

    private fun closing(shown: Draft, known: List<Attachment>, store: Fake) =
        LastSave(shown, store.held, known, { ComposeRules.discardsOnLeave(blank, it) }, store)

    @Test fun aRemovedFileDoesNotComeBackWithOneThatLandsLater() {
        // Blank message: a.pdf attached, b.txt going up, a.pdf removed, and the screen goes before that is saved.
        val store = Fake(blank.copy(attachments = listOf(a)))
        val last = closing(blank, listOf(a), store)
        last.pass(uploading = true)
        store.land(b)
        last.pass(uploading = false)
        assertEquals(listOf(b), store.held?.attachments)
    }

    @Test fun theTextIsStoredBeforeTheFilesAndKeptWithThem() {
        val store = Fake(blank)
        val last = closing(blank.copy(body = "typed"), emptyList(), store)
        last.pass(uploading = true)
        assertEquals("typed", store.held?.body)
        store.land(b)
        store.land(b)
        last.pass(uploading = false)
        assertEquals("typed", store.held?.body)
        assertEquals("picked twice stays twice", listOf(b, b), store.held?.attachments)
    }

    @Test fun aRemovedFileStaysRemovedWhenTheTextWasStoredFirst() {
        val store = Fake(blank.copy(body = "x", attachments = listOf(a)))
        val last = closing(blank.copy(body = "xy"), listOf(a), store)
        last.pass(uploading = true)
        assertTrue(store.held!!.attachments.isEmpty())
        // The same file picked again is a new one.
        store.land(a)
        last.pass(uploading = false)
        assertEquals(listOf(a), store.held?.attachments)
    }

    @Test fun aFileThatLandedBeforeTheFirstPassIsKeptOnce() {
        val store = Fake(blank.copy(body = "x"))
        val last = closing(blank.copy(body = "xy"), emptyList(), store)
        store.land(a)
        last.pass(uploading = true)
        store.land(b)
        last.pass(uploading = false)
        assertEquals(listOf(a, b), store.held?.attachments)
    }

    @Test fun anUntouchedMessageWaitsForItsFileAndGoesWhenNoneComes() {
        val store = Fake(blank)
        val last = closing(blank, emptyList(), store)
        last.pass(uploading = true)
        assertTrue(!store.discarded && store.saves == 0)
        last.pass(uploading = false)
        assertTrue(store.discarded)
    }

    @Test fun aDraftThatIsGoneIsNotBroughtBackWithoutNewText() {
        val text = blank.copy(body = "x")
        val store = Fake(text)
        val last = closing(text, emptyList(), store)
        store.held = null
        last.pass(uploading = false)
        assertNull(store.held)
        assertEquals(0, store.saves)
    }

    @Test fun aFailedReadNeverDropsAFileButTheTextIsStillSaved() {
        val store = Fake(blank)
        val last = closing(blank.copy(body = "typed"), emptyList(), store)
        last.pass(uploading = true)
        store.land(b)
        store.broken = true
        assertThrows(IllegalStateException::class.java) { last.pass(uploading = false) }
        assertEquals(listOf(b), store.held?.attachments)

        val other = Fake(blank)
        val only = closing(blank.copy(body = "typed"), emptyList(), other)
        other.broken = true
        only.pass(uploading = false)
        assertEquals("typed", other.held?.body)

        // A blank message with a file that landed unseen is not thrown away.
        val unseen = Fake(blank)
        val quiet = closing(blank, emptyList(), unseen)
        quiet.pass(uploading = true)
        unseen.land(b)
        unseen.broken = true
        quiet.pass(uploading = false)
        assertEquals(listOf(b), unseen.held?.attachments)
    }
}
