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
        val f = SearchRules.coreFilter(SearchFilters(), "inbox", 1_000_000)
        assertNull(f.mailboxId)
        assertNull(f.from)
        assertNull(f.afterSecs)
        assertFalse(f.hasAttachment)
        assertFalse(f.unreadOnly)
    }

    @Test fun thisFolderNeedsAFolder() {
        val chips = SearchFilters(thisFolder = true)
        assertEquals("inbox", SearchRules.coreFilter(chips, "inbox", 0).mailboxId)
        assertNull(SearchRules.coreFilter(chips, null, 0).mailboxId)
        assertTrue(SearchRules.scopedToFolder(chips, "inbox"))
        assertFalse(SearchRules.scopedToFolder(chips, null))
    }

    @Test fun theChipsBecomeConditions() {
        val chips = SearchFilters(from = "  maria ", hasAttachment = true, date = DateRange.WEEK, unreadOnly = true)
        val f = SearchRules.coreFilter(chips, null, 1_000_000)
        assertEquals("maria", f.from)
        assertTrue(f.hasAttachment)
        assertTrue(f.unreadOnly)
        assertEquals(1_000_000L - 7 * 86_400L, f.afterSecs)
        assertEquals(1_000_000L - 365 * 86_400L, SearchRules.coreFilter(SearchFilters(date = DateRange.YEAR), null, 1_000_000).afterSecs)
        assertEquals(1_000_000L - 30 * 86_400L, SearchRules.coreFilter(SearchFilters(date = DateRange.MONTH), null, 1_000_000).afterSecs)
    }

    @Test fun aBlankSenderIsNoCondition() {
        assertNull(SearchRules.coreFilter(SearchFilters(from = "   "), null, 0).from)
        assertFalse(SearchFilters(from = "  ").narrowed)
    }

    @Test fun scopeAloneDoesNotNarrow() {
        assertFalse(SearchFilters(thisFolder = true).narrowed)
        assertTrue(SearchFilters(unreadOnly = true).narrowed)
        assertTrue(SearchFilters(date = DateRange.MONTH).narrowed)
    }

    @Test fun anEmptyAnswerSaysWhereItLooked() {
        assertEquals(EmptyKind.PLAIN, SearchRules.emptyKind(SearchFilters(), "inbox"))
        assertEquals(EmptyKind.IN_FOLDER, SearchRules.emptyKind(SearchFilters(thisFolder = true), "inbox"))
        assertEquals(EmptyKind.PLAIN, SearchRules.emptyKind(SearchFilters(thisFolder = true), null))
        assertEquals(EmptyKind.FILTERED, SearchRules.emptyKind(SearchFilters(thisFolder = true, unreadOnly = true), "inbox"))
    }

    @Test fun aResultNamesItsFoldersOnceEach() {
        val names = mapOf("a" to "Inbox", "b" to "Sfera")
        assertEquals(listOf("Sfera", "Inbox"), SearchRules.folderNames(listOf("b", "a", "b", "zzz"), names))
        assertTrue(SearchRules.folderNames(listOf("zzz"), names).isEmpty())
    }
}
