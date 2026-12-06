package ovh.kweb.mail.ui.settings

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import ovh.kweb.mail.ui.assistant.chat.PromptTemplateRules
import uniffi.kweb_core.ComposeTemplate

/** [TemplateEdits]: changes are applied by id to the list the core holds now, and text is cut on character boundaries. */
class TemplateEditsTest {
    private fun t(id: String, name: String) = ComposeTemplate(id, name, "text $name")

    @Test
    fun an_edit_replaces_by_id_and_does_not_erase_what_another_screen_added() {
        // The core's list has a new entry the editing screen never saw.
        val core = listOf(t("t1", "A"), t("t2", "B"), t("t3", "New"))
        val edited = TemplateEdits.upsert(core, t("t1", "A2"))
        assertEquals(listOf("A2", "B", "New"), edited.map { it.name })
    }

    @Test
    fun a_new_entry_or_one_whose_id_is_gone_goes_last_without_an_id() {
        val core = listOf(t("t1", "A"))
        assertEquals(listOf("A", "N"), TemplateEdits.upsert(core, t("", "N")).map { it.name })
        val gone = TemplateEdits.upsert(core, t("t9", "G"))
        assertEquals("", gone.last().id)
        assertEquals(2, gone.size)
    }

    @Test
    fun delete_and_move_work_on_the_id() {
        val core = listOf(t("t1", "A"), t("t2", "B"), t("t3", "C"))
        assertEquals(listOf("A", "C"), TemplateEdits.remove(core, "t2").map { it.name })
        assertEquals(core, TemplateEdits.remove(core, "none"))
        assertEquals(listOf("B", "A", "C"), TemplateEdits.moveId(core, "t2", up = true).map { it.name })
        assertEquals(core, TemplateEdits.moveId(core, "t1", up = true))
        assertEquals(core, TemplateEdits.moveId(core, "none", up = false))
    }

    @Test
    fun a_cut_never_splits_a_surrogate_pair() {
        val emoji = "😀" // one character, two UTF-16 units
        val text = "ab" + emoji + "cd"
        assertEquals("ab", TemplateEdits.cut(text, 3))
        assertEquals("ab" + emoji, TemplateEdits.cut(text, 4))
        assertEquals(text, TemplateEdits.cut(text, 10))
        val cut = TemplateEdits.cut(emoji.repeat(3000), PromptTemplateRules.TEXT_MAX)
        assertTrue(cut.length <= PromptTemplateRules.TEXT_MAX)
        assertFalse(Character.isHighSurrogate(cut.last()))
        assertTrue(PromptTemplateRules.suggestedName(emoji.repeat(100)).let { !Character.isHighSurrogate(it.dropLast(1).last()) })
    }
}
