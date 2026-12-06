package ovh.kweb.mail.ui.list

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.kweb_core.ListFilter
import uniffi.kweb_core.Mailbox
import uniffi.kweb_core.MessageHeader

class LabelListRulesTest {
    private fun box(id: String, role: String? = null) = Mailbox(id, id, role, null, 0u, 0u, 0u, false)

    private fun mail(id: String, at: Long, vararg boxes: String) =
        MessageHeader(id, "t$id", boxes.toList(), "", "", emptyList(), "s", "p", at, false, false, false, 0uL)

    private val boxes = listOf(box("inbox", "inbox"), box("trash", "trash"), box("junk", "junk"), box("work"))

    @Test fun newestFirstAndNothingFromTrashOrSpam() {
        val rows = LabelListRules.rows(
            listOf(mail("a", 1, "inbox"), mail("b", 3, "work"), mail("c", 2, "trash"), mail("d", 4, "junk"), mail("e", 5, "trash", "work")),
            boxes,
            ListFilter.ALL,
        )
        assertEquals(listOf("e", "b", "a"), rows.map { it.id })
    }

    @Test fun theChipsCutTheLabelsMailLikeAFolder() {
        val unread = mail("u", 2, "inbox").copy(isUnread = true)
        val flagged = mail("f", 1, "inbox").copy(isFlagged = true)
        val files = mail("p", 3, "inbox").copy(hasAttachment = true)
        val all = listOf(unread, flagged, files)
        assertEquals(listOf("u"), LabelListRules.rows(all, boxes, ListFilter.UNREAD).map { it.id })
        assertEquals(listOf("f"), LabelListRules.rows(all, boxes, ListFilter.FLAGGED).map { it.id })
        assertEquals(listOf("p"), LabelListRules.rows(all, boxes, ListFilter.ATTACHMENTS).map { it.id })
    }

    @Test fun aMessageWithoutFoldersStays() = assertEquals(listOf("x"), LabelListRules.rows(listOf(mail("x", 1)), boxes, ListFilter.ALL).map { it.id })
}

class DrawerRulesTest {
    @Test fun sharedWithMeIsHiddenOnlyWhenTheServerSaidNothingIsShared() {
        assertFalse(DrawerRules.sharedEntryShown(false))
        assertTrue(DrawerRules.sharedEntryShown(true))
        // Not asked yet, or the question failed: the entry stays.
        assertTrue(DrawerRules.sharedEntryShown(null))
    }
}
