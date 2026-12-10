package ovh.kweb.mail.ui.settings

import ovh.kweb.mail.accounts.AccountSession
import android.app.Application
import android.util.Log
import java.io.File
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.receiveAsFlow
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import java.time.ZoneId
import kotlinx.coroutines.withContext
import ovh.kweb.mail.background.Background
import ovh.kweb.mail.background.MailAction
import ovh.kweb.mail.background.NotificationActionRules
import ovh.kweb.mail.ui.SessionState
import ovh.kweb.mail.ui.account.AccountRules
import ovh.kweb.mail.ui.account.FeaturesRow
import ovh.kweb.mail.ui.assistant.AssistantRules
import ovh.kweb.mail.ui.away.AwayLine
import ovh.kweb.mail.ui.away.AwayRules
import ovh.kweb.mail.ui.delivery.DeliveryViewModel
import ovh.kweb.mail.R
import ovh.kweb.mail.accounts.AccountPaths
import ovh.kweb.mail.accounts.Accounts
import ovh.kweb.mail.ui.UiMessage
import uniffi.kweb_core.Quota
import uniffi.kweb_core.SyncWindow

/** The storage section: not read yet, read, or not readable. */
sealed interface StorageState {
    data object Loading : StorageState

    data class Loaded(val quotas: List<Quota>) : StorageState

    /** The server could not be asked (offline, or it does not say). */
    data object Unavailable : StorageState
}

/** The state line of the away message row: not read yet, read, or not readable (the row then says nothing). */
sealed interface AwayRowState {
    data object Loading : AwayRowState

    data class Known(val line: AwayLine) : AwayRowState

    data object Unknown : AwayRowState
}

/** The state line of the filters row: not read yet, on, off, or not readable (the row then says nothing). */
enum class FiltersRowState { Loading, On, Off, Unknown }

/** The state line of the assistant row: not read yet, read, or not readable (the row then says nothing). */
sealed interface AssistantRowState {
    data object Loading : AssistantRowState

    data class Known(val line: AssistantRules.StateLine) : AssistantRowState

    data object Unknown : AssistantRowState
}

data class SettingsState(
    val name: String = "",
    /** The name the user gave the account (empty: none). */
    val accountName: String = "",
    /** How much mail each folder keeps on the phone; null until read. */
    val syncWindow: SyncWindow? = null,
    /** "Clear cache and resync" is running. */
    val clearing: Boolean = false,
    /** The server's host, empty until the account is read. */
    val server: String = "",
    val storage: StorageState = StorageState.Loading,
    val away: AwayRowState = AwayRowState.Loading,
    val assistant: AssistantRowState = AssistantRowState.Loading,
    val filters: FiltersRowState = FiltersRowState.Loading,
    /** How many messages are held back to be sent later; null until read or when it could not be. */
    val scheduled: Int? = null,
    /** What the server offers beyond mail; the "Security and server" group shows only for [FeaturesRow.Offered] and [FeaturesRow.SignInAgain]. */
    val features: FeaturesRow = FeaturesRow.Unknown,
    /** Masked addresses in use and the server's limit (null: not read or not given). */
    val maskedUsed: Int? = null,
    val maskedLimit: Int? = null,
    /** The buttons of this account's mail notifications, in order. */
    val notificationActions: List<MailAction> = NotificationActionRules.DEFAULT,
)

/** What the Settings screen shows: the account from the core and the quotas from the server. */
class SettingsViewModel(app: Application, private val session: AccountSession) : AndroidViewModel(app) {
    private val stateFlow = MutableStateFlow(SettingsState())

    val state: StateFlow<SettingsState> get() = stateFlow

    private val messageChannel = Channel<UiMessage>(Channel.BUFFERED)

    /** What to tell the user after a change of the data settings (a refusal says why). */
    val messages: Flow<UiMessage> get() = messageChannel.receiveAsFlow()

    /** Gives the account a name (blank removes it). */
    fun setAccountName(text: String) {
        viewModelScope.launch {
            try {
                withContext(Dispatchers.IO) { Accounts.setName(session.record.id, text) }
                stateFlow.update { it.copy(accountName = Accounts.names.value[session.record.id].orEmpty()) }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.w(Background.TAG, "naming the account failed: ${e.javaClass.simpleName}")
                messageChannel.trySend(UiMessage.Res(R.string.settings_name_failed))
            }
        }
    }

    /** Keeps [window] of mail on the phone: a smaller one cuts the cache back at once, a bigger one fetches the rest. */
    fun setSyncWindow(window: SyncWindow) {
        viewModelScope.launch {
            try {
                withContext(Dispatchers.IO) { session.core.setSyncWindow(window) }
                stateFlow.update { it.copy(syncWindow = window) }
                session.publishCacheChanged()
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.w(Background.TAG, "changing the sync window failed: ${e.javaClass.simpleName}")
                messageChannel.trySend(UiMessage.of(e, R.string.settings_window_failed))
            }
        }
    }

    /** Drops the cached mail of this account and fetches it again; the core refuses, with the reason, while something waits to be sent. */
    fun clearCache() {
        if (stateFlow.value.clearing) return
        stateFlow.update { it.copy(clearing = true) }
        val app = getApplication<Application>()
        // The work belongs to the account, not to the screen: leaving the screen does not stop it.
        Accounts.scope.launch {
            val result = try {
                withContext(Dispatchers.IO) {
                    session.core.clearCacheAndResync()
                    // What was downloaded to open or share is dropped too, of this account only.
                    File(app.cacheDir, AccountPaths.blobs(session.record.id)).deleteRecursively()
                    File(app.cacheDir, AccountPaths.attachments(session.record.id)).deleteRecursively()
                }
                session.publishCacheChanged()
                UiMessage.Res(R.string.settings_clear_done)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.w(Background.TAG, "clearing the cache failed: ${e.javaClass.simpleName}")
                UiMessage.of(e, R.string.settings_clear_failed)
            }
            stateFlow.update { it.copy(clearing = false) }
            messageChannel.trySend(result)
        }
    }

    /** Counts sign-outs: a read started before one is about the old account and is dropped. */
    @Volatile
    private var generation = 0

    /** Counts reads of the features; a late answer of an older read is dropped. */
    private var featuresTicket = 0

    init {
        viewModelScope.launch {
            SessionState.signedIn.collect { signedIn ->
                if (signedIn == false) {
                    generation++
                    stateFlow.value = SettingsState()
                }
            }
        }
    }

    /** Reads the account and asks the server for the quotas; called each time the screen comes up. */
    fun load() {
        val asked = generation
        stateFlow.update { it.copy(notificationActions = session.settings.notificationActions) }
        viewModelScope.launch {
            val account = withContext(Dispatchers.IO) { session.core.account() }
            if (asked != generation) return@launch
            stateFlow.update {
                it.copy(name = account?.username.orEmpty(), server = DeliveryViewModel.hostOf(account?.serverUrl).orEmpty())
            }
            val named = withContext(Dispatchers.IO) { runCatching { session.core.accountName() }.getOrNull() }
            val window = withContext(Dispatchers.IO) { runCatching { session.core.syncWindow() }.getOrNull() }
            if (asked != generation) return@launch
            stateFlow.update { it.copy(accountName = named.orEmpty(), syncWindow = window ?: it.syncWindow) }
        }
        viewModelScope.launch {
            val result = try {
                StorageState.Loaded(withContext(Dispatchers.IO) { session.core.quota() })
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.w(Background.TAG, "reading the quota failed: ${e.javaClass.simpleName}")
                StorageState.Unavailable
            }
            if (asked != generation) return@launch
            // An answer that is only a failure does not replace numbers that were read earlier.
            stateFlow.update { if (result is StorageState.Unavailable && it.storage is StorageState.Loaded) it else it.copy(storage = result) }
        }
        viewModelScope.launch {
            val result = try {
                val message = withContext(Dispatchers.IO) { session.core.awayMessage() }
                AwayRowState.Known(AwayRules.line(message, System.currentTimeMillis() / 1000, ZoneId.systemDefault()))
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.w(Background.TAG, "reading the away message failed: ${e.javaClass.simpleName}")
                AwayRowState.Unknown
            }
            if (asked != generation) return@launch
            // An answer that is only a failure does not replace a state that was read earlier.
            stateFlow.update { if (result is AwayRowState.Unknown && it.away is AwayRowState.Known) it else it.copy(away = result) }
        }
        viewModelScope.launch {
            val result = try {
                val filters = withContext(Dispatchers.IO) { session.core.filtersState() }
                when {
                    !filters.supported -> FiltersRowState.Unknown
                    filters.active -> FiltersRowState.On
                    else -> FiltersRowState.Off
                }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.w(Background.TAG, "reading the mail filters failed: ${e.javaClass.simpleName}")
                FiltersRowState.Unknown
            }
            if (asked != generation) return@launch
            stateFlow.update { if (result == FiltersRowState.Unknown && (it.filters == FiltersRowState.On || it.filters == FiltersRowState.Off)) it else it.copy(filters = result) }
        }
        viewModelScope.launch {
            val count = try {
                withContext(Dispatchers.IO) { session.core.scheduledSends().size }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.w(Background.TAG, "reading the held messages failed: ${e.javaClass.simpleName}")
                null
            }
            if (asked != generation) return@launch
            // A failed read does not replace a number that was read earlier.
            stateFlow.update { if (count == null) it else it.copy(scheduled = count) }
        }
        viewModelScope.launch {
            val result = try {
                val settings = withContext(Dispatchers.IO) { session.core.aiSettings() }
                AssistantRules.stateLine(settings)?.let { AssistantRowState.Known(it) } ?: AssistantRowState.Unknown
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.w(Background.TAG, "reading the assistant settings failed: ${e.javaClass.simpleName}")
                AssistantRowState.Unknown
            }
            if (asked != generation) return@launch
            stateFlow.update { if (result is AssistantRowState.Unknown && it.assistant is AssistantRowState.Known) it else it.copy(assistant = result) }
        }
        readFeatures(asked)
    }

    /**
     * Asks the server once what it offers this account (and, when masked addresses are offered, how many are in
     * use). A failure shows nothing and does not replace what an earlier read found.
     */
    /** "Retry" on the line that says the server's offers could not be checked. */
    fun retryFeatures() = readFeatures(generation)

    private fun readFeatures(asked: Int) {
        val mine = ++featuresTicket
        viewModelScope.launch {
            val row = try {
                withContext(Dispatchers.IO) { session.core.accountFeatures() }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.w(Background.TAG, "reading the account features failed: ${e.javaClass.simpleName}")
                null
            }
            if (asked != generation || mine != featuresTicket) return@launch
            if (row == null) {
                stateFlow.update { it.copy(features = AccountRules.afterFailedRead(it.features)) }
                return@launch
            }
            val shown = AccountRules.row(row)
            stateFlow.update { it.copy(features = shown) }
            if (shown !is FeaturesRow.Offered || !shown.masked) {
                stateFlow.update { it.copy(maskedUsed = null, maskedLimit = null) }
                return@launch
            }
            val masked = try {
                withContext(Dispatchers.IO) { session.core.maskedAddresses() }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.w(Background.TAG, "reading the masked addresses failed: ${e.javaClass.simpleName}")
                null
            }
            if (asked != generation || mine != featuresTicket || masked == null) return@launch
            stateFlow.update { it.copy(maskedUsed = masked.addresses.size, maskedLimit = masked.limit?.toInt()) }
        }
    }
}
