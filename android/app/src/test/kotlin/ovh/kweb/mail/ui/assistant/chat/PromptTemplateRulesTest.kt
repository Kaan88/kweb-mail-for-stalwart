package ovh.kweb.mail.ui.assistant.chat

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import ovh.kweb.mail.ui.settings.moved
import uniffi.kweb_core.ComposeTemplate

/** [PromptTemplateRules]: names proposed for a text, limits, and where a new template goes. */
class PromptTemplateRulesTest {
    @Test
    fun the_name_is_the_first_line_cut_short() {
        assertEquals("Summarize my mail", PromptTemplateRules.suggestedName("\n  Summarize my mail  \nand more"))
        val name = PromptTemplateRules.suggestedName("x".repeat(100))
        assertEquals(41, name.length)
        assertTrue(name.endsWith("…"))
        assertEquals("", PromptTemplateRules.suggestedName("  \n "))
    }

    @Test
    fun a_text_is_cut_to_what_the_core_keeps() {
        assertEquals(PromptTemplateRules.TEXT_MAX, PromptTemplateRules.clipped("a".repeat(5000)).length)
        assertEquals("short", PromptTemplateRules.clipped("short"))
    }

    @Test
    fun saving_the_input_needs_text() {
        assertFalse(PromptTemplateRules.canSaveInput("  \n"))
        assertTrue(PromptTemplateRules.canSaveInput("hello"))
    }

    @Test
    fun a_new_template_goes_last_with_no_id_and_the_limit_is_fifty() {
        val old = listOf(ComposeTemplate("t1", "A", "a"))
        val next = PromptTemplateRules.appended(old, ComposeTemplate("t1", "B", "b"))
        assertEquals(listOf("A", "B"), next.map { it.name })
        assertEquals("", next[1].id)
        assertTrue(PromptTemplateRules.canAdd(49))
        assertFalse(PromptTemplateRules.canAdd(50))
    }

    @Test
    fun reordering_swaps_neighbours_and_stops_at_the_ends() {
        assertEquals(listOf(2, 1, 3), moved(listOf(1, 2, 3), 1, up = true))
        assertEquals(listOf(1, 3, 2), moved(listOf(1, 2, 3), 1, up = false))
        assertEquals(listOf(1, 2, 3), moved(listOf(1, 2, 3), 0, up = true))
    }
}
