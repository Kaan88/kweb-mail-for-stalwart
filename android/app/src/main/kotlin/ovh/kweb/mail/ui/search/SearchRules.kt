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
    /** The sender as the search uses it: nothing when it has no letter or digit in it (the server finds nothing with only punctuation). */
    val sender: String? get() = from.trim().takeIf { s -> s.any { it.isLetterOrDigit() } }

    /** Anything besides the scope narrows the search. */
    val narrowed: Boolean get() = sender != null || hasAttachment || date != DateRange.ANY || unreadOnly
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

    /** A search runs for words of two letters or more, or for the filter chips alone (unread, attachments, a sender, a date). */
    fun canSearch(query: String, filters: SearchFilters): Boolean = isSearchable(query) || filters.narrowed

    /** The words the core is asked for: the query when it is long enough, else none (a chip-only search). */
    fun words(query: String): String = if (isSearchable(query)) query.trim() else ""

    /** What the core is asked, from the chips; [scope] is the folder the search was opened from, with its subfolders when the list showed them. */
    fun coreFilter(filters: SearchFilters, scope: List<String>, nowSecs: Long): SearchFilter = SearchFilter(
        mailboxIds = if (scopedToFolder(filters, scope)) scope else emptyList(),
        from = filters.sender,
        hasAttachment = filters.hasAttachment,
        afterSecs = filters.date.days?.let { nowSecs - it * DAY_SECONDS },
        unreadOnly = filters.unreadOnly,
        beforeSecs = null,
    )

    /** "This folder" counts only while the search has a folder to be in. */
    fun scopedToFolder(filters: SearchFilters, scope: List<String>): Boolean = filters.thisFolder && scope.isNotEmpty()

    fun emptyKind(filters: SearchFilters, scope: List<String>): EmptyKind = when {
        filters.narrowed -> EmptyKind.FILTERED
        scopedToFolder(filters, scope) -> EmptyKind.IN_FOLDER
        else -> EmptyKind.PLAIN
    }

    /** The scope with the folders that no longer exist taken out; empty when none is left. */
    fun liveScope(scope: List<String>, existing: Collection<String>): List<String> = scope.filter { it in existing }

    /** A row names its folder unless the whole search is inside one folder, where the line would say the same on every row. */
    fun showFolderOnRows(filters: SearchFilters, scope: List<String>): Boolean =
        !(scopedToFolder(filters, scope) && scope.size == 1)

    /** The folder ids of a result as names, in the order the mail lists them, each once; ids unknown here are left out. */
    fun folderNames(mailboxIds: List<String>, names: Map<String, String>): List<String> =
        mailboxIds.mapNotNull { names[it] }.distinct()
}
