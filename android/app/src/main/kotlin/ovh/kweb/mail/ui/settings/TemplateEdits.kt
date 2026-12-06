package ovh.kweb.mail.ui.settings

import uniffi.kweb_core.ComposeTemplate

/** Pure changes to a template list, applied by id to the list the core holds now. */
object TemplateEdits {
    /** [template] replaces the entry with its id; a new one (empty id) or one whose id is gone goes last (without the old id). */
    fun upsert(list: List<ComposeTemplate>, template: ComposeTemplate): List<ComposeTemplate> =
        if (template.id.isNotEmpty() && list.any { it.id == template.id }) {
            list.map { if (it.id == template.id) template else it }
        } else {
            list + template.copy(id = "")
        }

    fun remove(list: List<ComposeTemplate>, id: String): List<ComposeTemplate> = list.filter { it.id != id }

    /** The entry with [id] one place up or down; the list as it is when it is not there or at the end. */
    fun moveId(list: List<ComposeTemplate>, id: String, up: Boolean): List<ComposeTemplate> {
        val index = list.indexOfFirst { it.id == id }
        return if (index < 0) list else moved(list, index, up)
    }

    /** [text] cut to at most [max] UTF-16 units without splitting a surrogate pair (the core counts characters, so this is never over). */
    fun cut(text: String, max: Int): String {
        if (text.length <= max) return text
        var end = max
        if (end > 0 && Character.isHighSurrogate(text[end - 1]) && Character.isLowSurrogate(text[end])) end--
        return text.substring(0, end)
    }
}
