package ovh.kweb.mail.ui.assistant.chat

import ovh.kweb.mail.ui.settings.TemplateEdits
import uniffi.kweb_core.ComposeTemplate

/** Pure decisions for the assistant's prompt templates (the core keeps at most 50, each text at most 4000 characters). */
object PromptTemplateRules {
    const val TEXT_MAX = 4_000
    const val NAME_MAX = 60
    const val COUNT_MAX = 50

    /** A name proposed for a text: its first non-blank line, cut to a short one-line name. */
    fun suggestedName(text: String): String {
        val line = text.lineSequence().map { it.trim() }.firstOrNull { it.isNotEmpty() }.orEmpty()
        val limit = 40
        return if (line.length <= limit) line else TemplateEdits.cut(line, limit).trimEnd() + "…"
    }

    /** The text as it can be kept: the core refuses a longer one. */
    fun clipped(text: String): String = TemplateEdits.cut(text, TEXT_MAX)

    /** Whether [text] is longer than a template can be (it is cut when saved, and the form says so). */
    fun wouldBeCut(text: String): Boolean = text.length > TEXT_MAX

    /** "Save what I typed" is offered for a field with some text in it. */
    fun canSaveInput(input: String): Boolean = input.isNotBlank()

    /** [list] with [template] (new, empty id) at the end; the core checks names and limits. */
    fun appended(list: List<ComposeTemplate>, template: ComposeTemplate): List<ComposeTemplate> = TemplateEdits.upsert(list, template.copy(id = ""))

    /** Whether one more template fits. */
    fun canAdd(count: Int): Boolean = count < COUNT_MAX
}
