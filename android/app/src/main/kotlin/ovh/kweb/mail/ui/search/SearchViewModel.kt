package ovh.kweb.mail.ui.search

import ovh.kweb.mail.accounts.AccountSession
import android.app.Application
import android.util.Log
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import ovh.kweb.mail.background.Background
import ovh.kweb.mail.ui.SessionState
import ovh.kweb.mail.ui.list.Sender
import ovh.kweb.mail.ui.mailextras.CoreMailExtrasBackend
import ovh.kweb.mail.ui.mailextras.LabelStore
import ovh.kweb.mail.ui.mailextras.SnippetController
import uniffi.kweb_core.Mailbox
import uniffi.kweb_core.MessageHeader

/** What the results area shows. */
sealed interface SearchResults {
    /** Nothing to search for yet: the query is empty or too short. */
    data object Idle : SearchResults

    data object Searching : SearchResults

    data class Found(
        val messages: List<MessageHeader>,
        val fromCache: Boolean,
        val contactNames: Map<String, String> = emptyMap(),
    ) : SearchResults

    data object Failed : SearchResults
}

data class SearchState(
    val query: String = "",
    val results: SearchResults = SearchResults.Idle,
    val filters: SearchFilters = SearchFilters(),
    /** The folder the search was opened from, named by the "This folder" chip; null when it was opened from nowhere in particular. */
    val folder: Mailbox? = null,
    /** The folders "This folder" searches: [folder], and its subfolders when the list showed them. */
    val scope: List<String> = emptyList(),
    /** All the account's folders, to name the folder of each result. */
    val mailboxes: List<Mailbox> = emptyList(),
    /** The last searches, newest first; shown while the field is empty. */
    val recents: List<String> = emptyList(),
    /** The folder the search was scoped to is gone, so all mail was searched: the screen says so once. */
    val scopeDropped: Boolean = false,
)

/** Searches the mail 400 ms after the last key, and only the newest query counts. */
class SearchViewModel(app: Application, private val session: AccountSession) : AndroidViewModel(app) {
    private val stateFlow = MutableStateFlow(SearchState())
    private var job: Job? = null

    val state: StateFlow<SearchState> get() = stateFlow

    private val extras = CoreMailExtrasBackend { session.core }

    /** Where the words were found, for the rows on screen. It never holds the list back: it arrives after it, or not at all. */
    val snippets = SnippetController(viewModelScope, Dispatchers.IO, extras)

    /** The labels of the rows on screen. */
    val labels = LabelStore(viewModelScope, Dispatchers.IO, extras, onError = {})

    init {
        viewModelScope.launch { SessionState.signedIn.collect { if (it == false) clear() } }
        viewModelScope.launch { session.cacheChanges.collect { refreshShown() } }
        // After the app was recreated the search opens at once, so its recent list must not wait for openFrom.
        loadRecents()
    }

    /** Forget the query, the results, the chips and the folder (the Search screen was left for good). */
    fun clear() {
        // The chips go first: with one still on, an empty query would be a chip-only search.
        stateFlow.update { it.copy(filters = SearchFilters(), folder = null, scope = emptyList()) }
        onQueryChange("")
    }

    /** The search is about to open from [folder] (null: from nowhere in particular); the scope starts as all mail. */
    /** The field takes the keyboard once per opening of the search, not each time the screen is composed again. */
    var focusAsked = false

    fun openFrom(folder: Mailbox?, scope: List<String>) {
        focusAsked = false
        stateFlow.update { it.copy(folder = folder, scope = if (folder == null) emptyList() else scope.ifEmpty { listOf(folder.id) }, filters = SearchFilters()) }
        loadRecents()
    }

    private fun loadRecents() {
        viewModelScope.launch {
            val recents = try {
                withContext(Dispatchers.IO) { session.core.recentSearches() }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.w(Background.TAG, "reading the recent searches failed: ${e.javaClass.simpleName}")
                emptyList()
            }
            stateFlow.update { it.copy(recents = recents) }
        }
    }

    /** Keeps the words of a search the user ran (the keyboard's Search key, or a tap on a result). */
    fun remember(query: String) {
        if (!SearchRules.isSearchable(query)) return
        viewModelScope.launch {
            try {
                withContext(Dispatchers.IO) { session.core.recentSearchAdd(query.trim()) }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.w(Background.TAG, "keeping the search failed: ${e.javaClass.simpleName}")
            }
            loadRecents()
        }
    }

    /** Forgets one recent search, or all of them (null). */
    fun forgetRecent(query: String?) {
        viewModelScope.launch {
            try {
                withContext(Dispatchers.IO) { session.core.recentSearchRemove(query) }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.w(Background.TAG, "forgetting the search failed: ${e.javaClass.simpleName}")
            }
            loadRecents()
        }
    }

    /** The screen has told the user that the folder is gone. */
    fun scopeDroppedShown() = stateFlow.update { it.copy(scopeDropped = false) }

    /** A chip changed: the words are searched again with the new conditions. */
    fun setFilters(filters: SearchFilters) {
        stateFlow.update { it.copy(filters = filters) }
        val query = stateFlow.value.query
        if (SearchRules.canSearch(query, filters)) {
            start(query, debounce = false)
        } else {
            // The last chip was lifted and there are no words: nothing is asked for any more.
            job?.cancel()
            job = null
            snippets.clear()
            stateFlow.update { it.copy(results = SearchResults.Idle) }
        }
    }

    /** Brings the rows on screen up to date with the cache: read, flagged or moved mail changes, gone mail drops out. */
    private suspend fun refreshShown() {
        val shown = stateFlow.value.results as? SearchResults.Found ?: return
        try {
            val (fresh, contactNames) = withContext(Dispatchers.IO) {
                val core = session.core
                val rows = shown.messages.mapNotNull { core.message(it.id) }
                rows to lookupContactNames(core, rows)
            }
            labels.load(fresh.map { it.id })
            if (fresh == shown.messages && contactNames == shown.contactNames) return
            // A new search may have replaced these results meanwhile.
            stateFlow.update {
                if (it.results === shown) it.copy(results = shown.copy(messages = fresh, contactNames = contactNames)) else it
            }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            Log.w(Background.TAG, "refreshing the search results failed", e)
        }
    }

    private fun lookupContactNames(core: uniffi.kweb_core.Core, messages: List<MessageHeader>): Map<String, String> {
        val missing = Sender.namelessEmails(messages)
        if (missing.isEmpty()) return emptyMap()
        return runCatching { Sender.contactNamesMap(core.contactNames(missing)) }.getOrDefault(emptyMap())
    }

    fun onQueryChange(query: String) {
        if (!SearchRules.canSearch(query, stateFlow.value.filters)) {
            job?.cancel()
            snippets.clear()
            job = null
            stateFlow.update { it.copy(query = query, results = SearchResults.Idle) }
            if (query.isEmpty()) labels.reset()
            return
        }
        start(query, debounce = true)
    }

    private fun start(query: String, debounce: Boolean) {
        job?.cancel()
        snippets.clear()
        stateFlow.update { it.copy(query = query, results = SearchResults.Searching) }
        job = viewModelScope.launch {
            if (debounce) delay(SearchRules.DEBOUNCE_MILLIS)
            val results = try {
                // A search that was replaced meanwhile still finishes, but withContext sees the
                // cancellation when it returns, so its answer is never shown.
                val folders = withContext(Dispatchers.IO) {
                    try {
                        session.core.mailboxes()
                    } catch (e: CancellationException) {
                        throw e
                    } catch (e: Exception) {
                        // Only the names of the folders are missing; the search itself goes on.
                        Log.w(Background.TAG, "reading the folders for the search failed: ${e.javaClass.simpleName}")
                        null
                    }
                }
                if (folders != null) dropGoneFolders(folders)
                val now = stateFlow.value
                val narrow = SearchRules.coreFilter(now.filters, now.scope, System.currentTimeMillis() / 1000)
                val (found, contactNames) = withContext(Dispatchers.IO) {
                    val core = session.core
                    val result = core.searchWith(SearchRules.words(query), narrow, SearchRules.LIMIT)
                    result to lookupContactNames(core, result.messages)
                }
                SearchResults.Found(found.messages, found.fromCache, contactNames)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.w(Background.TAG, "search failed", e)
                SearchResults.Failed
            }
            var shown = false
            stateFlow.update {
                shown = it.query == query
                if (shown) it.copy(results = results) else it
            }
            if (shown && results is SearchResults.Found && results.messages.isNotEmpty()) {
                val ids = results.messages.map { it.id }
                labels.refreshLabels()
                labels.load(ids)
                // After the list is up, and only for the words that were searched.
                if (SearchRules.isSearchable(query)) snippets.request(query.trim(), ids)
            }
        }
    }

    /** Remembers the folders and, when the folder the search is scoped to was deleted meanwhile, searches all mail instead. */
    private fun dropGoneFolders(folders: List<Mailbox>) {
        stateFlow.update {
            val live = SearchRules.liveScope(it.scope, folders.map { m -> m.id })
            if (it.scope.isNotEmpty() && live.isEmpty()) {
                it.copy(
                    mailboxes = folders,
                    scope = emptyList(),
                    folder = null,
                    filters = it.filters.copy(thisFolder = false),
                    scopeDropped = it.filters.thisFolder,
                )
            } else {
                it.copy(mailboxes = folders, scope = live)
            }
        }
    }
}
