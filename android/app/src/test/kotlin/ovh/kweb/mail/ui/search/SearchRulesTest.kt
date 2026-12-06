package ovh.kweb.mail.ui.search

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SearchRulesTest {
    @Test fun twoCharactersAreEnough() = assertTrue(SearchRules.isSearchable("ab"))

    @Test fun oneCharacterIsNot() = assertFalse(SearchRules.isSearchable("a"))

    @Test fun blanksDoNotCount() {
        assertFalse(SearchRules.isSearchable("  a "))
        assertFalse(SearchRules.isSearchable("   "))
        assertTrue(SearchRules.isSearchable(" ab "))
    }

    @Test fun aSurrogatePairIsOneCharacter() {
        assertFalse(SearchRules.isSearchable("𝐀"))
        assertTrue(SearchRules.isSearchable("𝐀b"))
    }

    @Test fun noChipsAsksForAllMailWithNoCondition() {
        val f = SearchRules.coreFilter(SearchFilters(), listOf("inbox"), 1_000_000)
        assertTrue(f.mailboxIds.isEmpty())
        assertNull(f.from)
        assertNull(f.afterSecs)
        assertFalse(f.hasAttachment)
        assertFalse(f.unreadOnly)
    }

    @Test fun thisFolderNeedsAFolderAndTakesItsSubfolders() {
        val chips = SearchFilters(thisFolder = true)
        assertEquals(listOf("inbox"), SearchRules.coreFilter(chips, listOf("inbox"), 0).mailboxIds)
        assertEquals(listOf("a", "b"), SearchRules.coreFilter(chips, listOf("a", "b"), 0).mailboxIds)
        assertTrue(SearchRules.coreFilter(chips, emptyList(), 0).mailboxIds.isEmpty())
        assertTrue(SearchRules.scopedToFolder(chips, listOf("inbox")))
        assertFalse(SearchRules.scopedToFolder(chips, emptyList()))
    }

    @Test fun aFolderThatIsGoneLeavesTheScope() {
        assertEquals(listOf("b"), SearchRules.liveScope(listOf("a", "b"), setOf("b", "c")))
        assertTrue(SearchRules.liveScope(listOf("a"), setOf("b")).isEmpty())
    }

    @Test fun rowsNameTheirFolderUnlessTheSearchIsInsideOne() {
        val here = SearchFilters(thisFolder = true)
        assertTrue(SearchRules.showFolderOnRows(SearchFilters(), listOf("a")))
        assertFalse(SearchRules.showFolderOnRows(here, listOf("a")))
        assertTrue(SearchRules.showFolderOnRows(here, listOf("a", "b")))
        assertTrue(SearchRules.showFolderOnRows(here, emptyList()))
    }

    @Test fun theChipsBecomeConditions() {
        val chips = SearchFilters(from = "  maria ", hasAttachment = true, date = DateRange.WEEK, unreadOnly = true)
        val f = SearchRules.coreFilter(chips, emptyList(), 1_000_000)
        assertEquals("maria", f.from)
        assertTrue(f.hasAttachment)
        assertTrue(f.unreadOnly)
        assertEquals(1_000_000L - 7 * 86_400L, f.afterSecs)
        assertEquals(1_000_000L - 365 * 86_400L, SearchRules.coreFilter(SearchFilters(date = DateRange.YEAR), emptyList(), 1_000_000).afterSecs)
        assertEquals(1_000_000L - 30 * 86_400L, SearchRules.coreFilter(SearchFilters(date = DateRange.MONTH), emptyList(), 1_000_000).afterSecs)
    }

    @Test fun aBlankSenderIsNoCondition() {
        assertNull(SearchRules.coreFilter(SearchFilters(from = "   "), emptyList(), 0).from)
        assertFalse(SearchFilters(from = "  ").narrowed)
    }

    @Test fun aSenderWithoutLettersIsNoCondition() {
        assertNull(SearchRules.coreFilter(SearchFilters(from = " @ "), emptyList(), 0).from)
        assertFalse(SearchFilters(from = "@.").narrowed)
        assertTrue(SearchFilters(from = "@ada").narrowed)
    }

    @Test fun scopeAloneDoesNotNarrow() {
        assertFalse(SearchFilters(thisFolder = true).narrowed)
        assertTrue(SearchFilters(unreadOnly = true).narrowed)
        assertTrue(SearchFilters(date = DateRange.MONTH).narrowed)
    }

    @Test fun anEmptyAnswerSaysWhereItLooked() {
        val inbox = listOf("inbox")
        assertEquals(EmptyKind.PLAIN, SearchRules.emptyKind(SearchFilters(), inbox))
        assertEquals(EmptyKind.IN_FOLDER, SearchRules.emptyKind(SearchFilters(thisFolder = true), inbox))
        assertEquals(EmptyKind.PLAIN, SearchRules.emptyKind(SearchFilters(thisFolder = true), emptyList()))
        assertEquals(EmptyKind.FILTERED, SearchRules.emptyKind(SearchFilters(thisFolder = true, unreadOnly = true), inbox))
    }

    @Test fun aResultNamesItsFoldersOnceEach() {
        val names = mapOf("a" to "Inbox", "b" to "Sfera")
        assertEquals(listOf("Sfera", "Inbox"), SearchRules.folderNames(listOf("b", "a", "b", "zzz"), names))
        assertTrue(SearchRules.folderNames(listOf("zzz"), names).isEmpty())
    }

    @Test fun chipsAloneAreASearch() {
        assertFalse(SearchRules.canSearch("", SearchFilters()))
        assertFalse(SearchRules.canSearch("a", SearchFilters(thisFolder = true)))
        assertTrue(SearchRules.canSearch("", SearchFilters(hasAttachment = true)))
        assertTrue(SearchRules.canSearch("a", SearchFilters(unreadOnly = true)))
        assertTrue(SearchRules.canSearch("ab", SearchFilters()))
        // A sender with no letter in it is no condition.
        assertFalse(SearchRules.canSearch("", SearchFilters(from = " - ")))
    }

    @Test fun aTooShortQueryIsLeftOutOfAChipSearch() {
        assertEquals("", SearchRules.words("a"))
        assertEquals("", SearchRules.words("  "))
        assertEquals("ab", SearchRules.words(" ab "))
    }
}
