package ovh.kweb.mail.ui.compose

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.kweb_core.FormatKind
import uniffi.kweb_core.TextFormat

/** [TemplateRules]: a template goes only into the user's own text. */
class TemplateRulesTest {
    private fun bold(start: Int, end: Int) = TextFormat(start.toUInt(), end.toUInt(), FormatKind.Bold)

    private val reply = "Hello\n\nOn Mon, Ann wrote:\n> quoted line\n> more"

    @Test
    fun the_inserted_text_carries_no_link_that_starts_or_ends_at_it() {
        fun link(a: Int, b: Int) = TextFormat(a.toUInt(), b.toUInt(), FormatKind.Link("https://x.example"))
        val after = TemplateRules.insert("abc", listOf(link(0, 3)), 3, 3, "def")!!
        assertEquals(listOf(link(0, 3)), after.formats)
        val before = TemplateRules.insert("abc", listOf(link(0, 3)), 0, 0, "def")!!
        assertEquals(listOf(link(3, 6)), before.formats)
    }

    @Test
    fun a_selection_over_the_core_limit_is_not_offered_for_saving() {
        val long = "a".repeat(TemplateRules.MAX_TEMPLATE_TEXT + 1)
        assertNull(TemplateRules.selectionToSave(long, 0, long.length))
        assertNotNull(TemplateRules.selectionToSave(long, 0, TemplateRules.MAX_TEMPLATE_TEXT))
    }

    @Test
    fun inserts_at_the_cursor_and_moves_the_cursor_after_it() {
        val done = TemplateRules.insert("Hi ", emptyList(), 3, 3, "Thanks!")!!
        assertEquals("Hi Thanks!", done.body)
        assertEquals(10, done.cursor)
    }

    @Test
    fun replaces_a_selection_and_moves_later_formats() {
        val done = TemplateRules.insert("aa bb cc", listOf(bold(6, 8)), 3, 5, "XYZ")!!
        assertEquals("aa XYZ cc", done.body)
        assertEquals(listOf(bold(7, 9)), done.formats)
        // Either way round.
        assertEquals("aa XYZ cc", TemplateRules.insert("aa bb cc", emptyList(), 5, 3, "XYZ")!!.body)
    }

    @Test
    fun the_inserted_text_does_not_take_the_style_of_a_run_it_follows() {
        val done = TemplateRules.insert("abc", listOf(bold(0, 3)), 3, 3, "def")!!
        assertEquals(listOf(bold(0, 3)), done.formats)
    }

    @Test
    fun never_goes_into_a_quote_or_a_signature() {
        assertTrue(TemplateRules.canInsert(reply, 5, 5))
        assertFalse(TemplateRules.canInsert(reply, reply.indexOf("quoted") + 2, reply.indexOf("quoted") + 2))
        assertNull(TemplateRules.insert(reply, emptyList(), reply.indexOf("> more") + 3, reply.indexOf("> more") + 3, "x"))
        val signed = "Hi\n\n-- \nKaan"
        assertFalse(TemplateRules.canInsert(signed, signed.length, signed.length))
        assertNull(TemplateRules.insert(signed, emptyList(), signed.indexOf("Kaan") + 1, signed.indexOf("Kaan") + 1, "x"))
    }

    @Test
    fun a_selection_that_reaches_into_the_quote_is_refused() {
        assertFalse(TemplateRules.canInsert(reply, 2, reply.indexOf("quoted")))
        assertTrue(TemplateRules.canInsert(reply, 0, 5))
    }

    @Test
    fun an_empty_body_takes_a_template() {
        assertEquals("Hi", TemplateRules.insert("", emptyList(), 0, 0, "Hi")!!.body)
        assertNull(TemplateRules.insert("", emptyList(), 0, 0, ""))
    }

    @Test
    fun a_selection_is_saved_only_from_own_text() {
        assertEquals("Hello", TemplateRules.selectionToSave(reply, 0, 5))
        assertNull(TemplateRules.selectionToSave(reply, 3, 3))
        assertNull(TemplateRules.selectionToSave("a   b", 1, 4))
        val q = reply.indexOf("quoted")
        assertNull(TemplateRules.selectionToSave(reply, q, q + 6))
        assertNotNull(TemplateRules.selectionToSave("one two", 0, 3))
    }

    @Test
    fun the_suggested_name_is_the_first_line_cut() {
        assertEquals("Thanks", TemplateRules.suggestedName("\n  Thanks \nmore"))
        assertEquals("a".repeat(30) + "\u2026", TemplateRules.suggestedName("a".repeat(40)))
        assertEquals("", TemplateRules.suggestedName("  "))
    }
}
