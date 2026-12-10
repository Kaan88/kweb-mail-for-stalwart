package ovh.kweb.mail.ui.list

import uniffi.kweb_core.Mailbox
import uniffi.kweb_core.ListFilter
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.kweb_core.Draft
import uniffi.kweb_core.Protection

class ListRulesTest {
    private fun draft(id: String, error: String? = null) =
        Draft(id, "i", emptyList(), emptyList(), emptyList(), "", "", emptyList(), null, false, null, error, 0, Protection(false, false, false))

    @Test fun aTapInDraftsOpensComposeAndAnywhereElseTheThread() {
        assertTrue(ListRules.opensCompose("drafts"))
        for (role in listOf("inbox", "sent", "archive", "trash", "junk", null)) assertFalse(ListRules.opensCompose(role))
    }

    @Test fun theNewestRefusedDraftIsTheOneTheBarOpens() =
        assertEquals("b", ListRules.failedDraft(listOf(draft("a"), draft("b", "refused"), draft("c", "refused")))?.id)

    @Test fun noRefusedDraftNoBar() = assertNull(ListRules.failedDraft(listOf(draft("a"), draft("b"))))

    private fun folder(role: String?) = Mailbox("m", "m", role, null, 0u, 0u, 0u, false)

    @Test fun backInThePlainInboxLeaves() {
        assertFalse(ListRules.backShowsInbox(folder("inbox"), ListFilter.ALL))
        assertFalse(ListRules.backShowsInbox(null, ListFilter.ALL))
    }

    @Test fun backFromAListAHomeTileOpenedGoesStraightToHome() {
        assertFalse(ListRules.backShowsInbox(folder("sent"), ListFilter.UNREAD, fromHome = true))
    }

    @Test fun backFromAnotherFolderOrAFilterGoesToTheInboxFirst() {
        assertTrue(ListRules.backShowsInbox(folder("sent"), ListFilter.ALL))
        assertTrue(ListRules.backShowsInbox(folder(null), ListFilter.ALL))
        assertTrue(ListRules.backShowsInbox(folder("inbox"), ListFilter.UNREAD))
        assertTrue(ListRules.backShowsInbox(folder("trash"), ListFilter.FLAGGED))
    }

    @Test fun backFromALabelShowsTheInbox() {
        assertTrue(ListRules.backShowsInbox(folder("inbox"), ListFilter.ALL, inLabel = true))
        assertFalse(ListRules.backShowsInbox(folder("inbox"), ListFilter.ALL, fromHome = true, inLabel = true))
    }
}
