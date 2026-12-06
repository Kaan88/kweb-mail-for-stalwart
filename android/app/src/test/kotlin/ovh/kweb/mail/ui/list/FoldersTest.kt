package ovh.kweb.mail.ui.list

import org.junit.Assert.assertEquals
import org.junit.Test
import uniffi.kweb_core.Mailbox

class FoldersTest {
    private fun box(id: String, name: String = id, role: String? = null, parent: String? = null, order: UInt = 0u) =
        Mailbox(id, name, role, parent, order, 0u, 0u, false)

    private fun listed(vararg boxes: Mailbox) = Folders.ordered(boxes.toList()).map { it.mailbox.id to it.depth }

    @Test fun systemFoldersComeFirstInTheirOwnOrder() = assertEquals(
        listOf("inbox" to 0, "drafts" to 0, "sent" to 0, "archive" to 0, "junk" to 0, "trash" to 0, "z" to 0),
        listed(
            box("z"),
            box("trash", role = "trash"),
            box("junk", role = "junk"),
            box("archive", role = "archive"),
            box("sent", role = "sent"),
            box("drafts", role = "drafts"),
            box("inbox", role = "inbox"),
        ),
    )

    @Test fun otherFoldersFormATreeBySortOrderThenName() = assertEquals(
        listOf("inbox" to 0, "b" to 0, "b1" to 1, "b11" to 2, "b2" to 1, "a" to 0, "c" to 0),
        listed(
            box("a", order = 5u),
            box("c", name = "Cee", order = 5u),
            box("b", order = 1u),
            box("b2", parent = "b", order = 2u),
            box("b1", parent = "b", order = 1u),
            box("b11", parent = "b1"),
            box("inbox", role = "inbox"),
        ),
    )

    @Test fun aFolderUnderASystemFolderIsListedBelowItWhereTheTreeIsKept() = assertEquals(
        listOf("inbox" to 0, "work" to 1, "sent" to 0),
        listed(box("sent", role = "sent"), box("work", parent = "inbox"), box("inbox", role = "inbox")),
    )

    @Test fun inTheDrawerAFolderUnderASystemFolderStartsATreeAfterAllTheSystemFolders() = assertEquals(
        listOf("inbox" to 0, "sent" to 0, "trash" to 0, "work" to 0, "work1" to 1),
        Folders.drawerOrdered(
            listOf(
                box("sent", role = "sent"),
                box("work", parent = "inbox"),
                box("work1", parent = "work"),
                box("trash", role = "trash"),
                box("inbox", role = "inbox"),
            ),
        ).map { it.mailbox.id to it.depth },
    )

    @Test fun aFolderWhoseParentIsMissingIsTopLevel() = assertEquals(listOf("x" to 0), listed(box("x", parent = "gone")))

    @Test fun aParentCycleLosesNothing() =
        assertEquals(setOf("a", "b"), Folders.ordered(listOf(box("a", parent = "b"), box("b", parent = "a"))).map { it.mailbox.id }.toSet())

    @Test fun namesAreComparedIgnoringCase() = assertEquals(listOf("b" to 0, "a" to 0), listed(box("a", name = "Zed"), box("b", name = "alpha")))

    @Test fun findsAFolderByRole() = assertEquals("t", Folders.withRole(listOf(box("i", role = "inbox"), box("t", role = "trash")), "trash")?.id)

    @Test fun aFoldedFolderHidesItsSubfoldersAtEveryDepth() {
        val all = Folders.ordered(listOf(box("inbox", role = "inbox"), box("a"), box("a1", parent = "a"), box("a11", parent = "a1"), box("b")))
        assertEquals(setOf("a", "a1"), Folders.expandable(all))
        assertEquals(listOf("inbox", "a", "b"), Folders.visible(all, setOf("a")).map { it.mailbox.id })
        assertEquals(listOf("inbox", "a", "a1", "b"), Folders.visible(all, setOf("a1")).map { it.mailbox.id })
        assertEquals(all, Folders.visible(all, emptySet()))
        // A folded folder without subfolders hides nothing.
        assertEquals(all.map { it.mailbox.id }, Folders.visible(all, setOf("b")).map { it.mailbox.id })
    }

    @Test fun aFolderHiddenUnderAFoldedOneIsStoodForByTheFoldedOne() {
        val all = Folders.ordered(listOf(box("inbox", role = "inbox"), box("a"), box("a1", parent = "a"), box("a11", parent = "a1"), box("b")))
        assertEquals("a11", Folders.highlighted(all, emptySet(), "a11"))
        assertEquals("a", Folders.highlighted(all, setOf("a"), "a11"))
        assertEquals("a1", Folders.highlighted(all, setOf("a1"), "a11"))
        assertEquals("a", Folders.highlighted(all, setOf("a", "a1"), "a11"))
        assertEquals("b", Folders.highlighted(all, setOf("a"), "b"))
        assertEquals(null, Folders.highlighted(all, emptySet(), "gone"))
    }

    @Test fun theDrawerOpensAtTheTopOrAtAShownFolderThatIsLower() {
        assertEquals(0, Folders.scrollTarget(null, 50, 1000))
        assertEquals(0, Folders.scrollTarget(400, 50, 1000))
        assertEquals(1500 - 333, Folders.scrollTarget(1500, 50, 1000))
    }
}
