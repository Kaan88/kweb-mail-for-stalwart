package ovh.kweb.mail.ui.search

import uniffi.kweb_core.SearchFilter

/** How far back a search looks. */
enum class DateRange(val days: Int?) {
    ANY(null),
    WEEK(7),
    MONTH(30),
    YEAR(365),
}

/** What the chips under the search field say. */
data class SearchFilters(
    /** Only the folder the search was opened from (when there is one); false means all mail. */
    val thisFolder: Boolean = false,
    val from: String = "",
    val hasAttachment: Boolean = false,
    val date: DateRange = DateRange.ANY,
    val unreadOnly: Boolean = false,
) {
    /** Anything besides the scope narrows the search. */
    val narrowed: Boolean get() = from.isNotBlank() || hasAttachment || date != DateRange.ANY || unreadOnly
}

/** Why a search found nothing, which decides what the screen says and offers. */
enum class EmptyKind { PLAIN, IN_FOLDER, FILTERED }

/** When and how much to search. */
object SearchRules {
    const val MIN_LENGTH = 2
    const val DEBOUNCE_MILLIS = 400L
    const val LIMIT = 50u
    private const val DAY_SECONDS = 86_400L

    /** Blanks around the query do not count; one letter would match everything. */
    fun isSearchable(query: String): Boolean = query.trim().codePointCount(0, query.trim().length) >= MIN_LENGTH

    /** What the core is asked, from the chips; [folderId] is the folder the search was opened from. */
    fun coreFilter(filters: SearchFilters, folderId: String?, nowSecs: Long): SearchFilter = SearchFilter(
        mailboxId = if (scopedToFolder(filters, folderId)) folderId else null,
        from = filters.from.trim().ifEmpty { null },
        hasAttachment = filters.hasAttachment,
        afterSecs = filters.date.days?.let { nowSecs - it * DAY_SECONDS },
        unreadOnly = filters.unreadOnly,
    )

    /** "This folder" counts only while the search has a folder to be in. */
    fun scopedToFolder(filters: SearchFilters, folderId: String?): Boolean = filters.thisFolder && folderId != null

    fun emptyKind(filters: SearchFilters, folderId: String?): EmptyKind = when {
        filters.narrowed -> EmptyKind.FILTERED
        scopedToFolder(filters, folderId) -> EmptyKind.IN_FOLDER
        else -> EmptyKind.PLAIN
    }

    /** The folder ids of a result as names, in the order the mail lists them, each once; ids unknown here are left out. */
    fun folderNames(mailboxIds: List<String>, names: Map<String, String>): List<String> =
        mailboxIds.mapNotNull { names[it] }.distinct()
}
