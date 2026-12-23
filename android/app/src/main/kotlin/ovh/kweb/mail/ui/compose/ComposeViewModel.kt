package ovh.kweb.mail.ui.compose

import ovh.kweb.mail.accounts.AccountSession
import android.app.Application
import android.net.Uri
import android.util.Log
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.joinAll
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import java.util.concurrent.ConcurrentHashMap
import ovh.kweb.mail.R
import ovh.kweb.mail.background.Background
import ovh.kweb.mail.ui.sending.ScheduledNotices
import ovh.kweb.mail.ui.sending.SendLaterRules
import uniffi.kweb_core.Address
import uniffi.kweb_core.Attachment
import uniffi.kweb_core.Draft
import uniffi.kweb_core.Identity
import uniffi.kweb_core.Protection
import uniffi.kweb_core.SendCheck
import uniffi.kweb_core.TextFormat
import uniffi.kweb_core.Exception as CoreException

/** The three recipient fields. */
enum class Field { To, Cc, Bcc }

/**
 * [Missing]: the core has no such draft. [OnItsWay]: the message was handed over for sending and cannot be edited unless
 * the send is undone. [Failed]: it could not be read, which says nothing about the draft.
 */
enum class Phase { Loading, Ready, Missing, OnItsWay, Failed }

/** What the compose screen shows. The text of a field is what the user is typing; the addresses before it are chips. */
data class ComposeState(
    val phase: Phase = Phase.Loading,
    val kind: ComposeRules.Kind = ComposeRules.Kind.New,
    /** The mail a reply or forward was made from, for "Draft a reply". */
    val sourceMessageId: String? = null,
    val identities: List<Identity> = emptyList(),
    val identityId: String = "",
    val to: List<Address> = emptyList(),
    val cc: List<Address> = emptyList(),
    val bcc: List<Address> = emptyList(),
    val toText: String = "",
    val ccText: String = "",
    val bccText: String = "",
    /** Fields whose leftover text is drawn as wrong. */
    val marked: Set<Field> = emptySet(),
    val ccBccOpen: Boolean = false,
    val subject: String = "",
    val body: String = "",
    /** How the user's own text is drawn in the HTML part (Bold, Italic, Underline, Link). */
    val formats: List<TextFormat> = emptyList(),
    val attachments: List<Attachment> = emptyList(),
    /** Real attachments of the original message for a reply, so the user can choose to include them. */
    val originalAttachments: List<Attachment> = emptyList(),
    val attachingOriginal: Boolean = false,
    /** Names of the files being copied and uploaded. */
    val attaching: List<String> = emptyList(),
    val attachError: String? = null,
    /** Why the last send or save-and-leave did not work, for the error bar. */
    val error: String? = null,
    /** Leaving without saving is offered, because saving failed. */
    val canLeaveAnyway: Boolean = false,
    val sending: Boolean = false,
    /** Wall-clock time of the last save, null before the first. */
    val savedAtMillis: Long? = null,
    val saveFailed: Boolean = false,
    val suggestionsFor: Field? = null,
    val suggestions: List<Address> = emptyList(),
    /** One quiet "Did you mean ...?" suggestion per recipient field, when a newly typed domain looks misspelt. */
    val typoHints: Map<Field, Recipients.TypoHint> = emptyMap(),
    /** Sign and Encrypt as the user set them for this message (M9). */
    val protection: Protection = Protection(sign = false, encrypt = false, quotesDecrypted = false),
    /** The encryption feature is on and the sending address has a private key: the two switches are offered. */
    val canProtect: Boolean = false,
    /** What the keys allow for this message, from the keyring only; null while nothing is asked for. */
    val check: SendCheck? = null,
    /** The signing key is locked: its passphrase is asked for before anything is sent. */
    val passphrasePrompt: PassphrasePrompt? = null,
    /** The signing key is on a security key: the card and its PIN are asked for before the message is made. */
    val cardPrompt: CardSendPrompt? = null,
    /** The text quotes an encrypted message and the reply is not encrypted: sending asks first. */
    val confirmPlain: ComposeAction? = null,
    /** The address whose key the user is about to look for (the question is open), and a lookup that is running. */
    val lookupFor: String? = null,
    val lookingUp: Boolean = false,
    /** What the last lookup said. */
    val lookupNote: String? = null,
) {
    fun text(field: Field) = when (field) {
        Field.To -> toText
        Field.Cc -> ccText
        Field.Bcc -> bccText
    }

    fun addresses(field: Field) = when (field) {
        Field.To -> to
        Field.Cc -> cc
        Field.Bcc -> bcc
    }

    fun withText(field: Field, value: String) = when (field) {
        Field.To -> copy(toText = value)
        Field.Cc -> copy(ccText = value)
        Field.Bcc -> copy(bccText = value)
    }

    fun withAddresses(field: Field, value: List<Address>) = when (field) {
        Field.To -> copy(to = value)
        Field.Cc -> copy(cc = value)
        Field.Bcc -> copy(bcc = value)
    }

    val ready: Boolean get() = phase == Phase.Ready
    val canSend: Boolean get() = ready && !sending && attaching.isEmpty() && !attachingOriginal
}

/** What the user asked for, kept while a question is answered first. */
sealed interface ComposeAction {
    data object SendNow : ComposeAction

    data class SendLater(val sendAt: Long) : ComposeAction
}

/** The question for the passphrase of the signing key. [wrong]: the last one did not open it. */
data class PassphrasePrompt(val action: ComposeAction, val keyName: String, val wrong: Boolean)

/** A security key presented for one send, with its PIN and whether the last try may be used. */
class CardUse(val transport: uniffi.kweb_core.CardTransport, val pin: String, val confirmLastTry: Boolean)

data class CardSendPrompt(
    val action: ComposeAction,
    val busy: Boolean = false,
    val problem: ovh.kweb.mail.ui.crypto.CardProblem? = null,
)

/** What the screen has to do once. */
sealed interface ComposeEvent {
    /** Close the screen and go back. */
    data object Leave : ComposeEvent

    /** The message is with the core: close the screen and show the list, where Undo is offered. */
    data object Sent : ComposeEvent
}

/**
 * One message being written. The state lives here so a rotation loses nothing; the draft itself
 * is saved to the core 2 s after the last change, when the screen goes to the background and when
 * it is left. [start] loads it, [close] saves what is left and lets go of it.
 */
class ComposeViewModel(app: Application, private val acct: AccountSession, private val draftId: String, private val prefillTo: Address? = null) : AndroidViewModel(app) {
    private val eventChannel = Channel<ComposeEvent>(Channel.BUFFERED)

    /** Keeps saves, files being added and the send from running into each other on the same draft. Not held while a file goes up. */
    private val lock = Mutex()

    /** One file goes up at a time: each is held in memory whole, and the server limits how many it takes at once. */
    private val uploadLock = Mutex()
    private var started = false
    @Volatile
    private var done = false

    /**
     * Counts openings and closings of the screen. A leave, send or upload remembers the number it
     * started under and touches nothing of the session once it has changed.
     */
    @Volatile
    private var epoch = 0

    /** A leave is waiting for the uploads and the final save: [close] must still save the draft. */
    private var leaving = false

    /** "Discard draft" is running: [close] must throw the draft away, not save it. */
    private var discarding = false

    /**
     * The message was handed to the core to be sent. While a passphrase, a card or a yes is still asked for it was not
     * ([ComposeState.sending] is on already), and the draft is saved like any other. Set under [lock], right before the
     * core gets the text: a screen that goes while the send still waits for its turn saves the draft.
     */
    @Volatile
    private var submitting = false

    /** The uploads in progress. They are kept so that leaving can wait for them and not lose their files. */
    private val uploads = ConcurrentHashMap.newKeySet<Job>()

    /**
     * The draft as the core last returned it: the bookkeeping fields (server copy, update time) come
     * from here. Written under [lock] on a background thread, read on others, hence volatile.
     */
    @Volatile
    private var base: Draft? = null

    /** The draft as it was when the screen opened, to tell an untouched new message. */
    @Volatile
    private var opened: Draft? = null

    /**
     * What the core holds. Whoever stores the draft notes it here while still holding [lock], so a save that was cancelled or
     * overtaken leaves no wrong note; null when it is not known, and the next save then writes.
     */
    @Volatile
    private var saved: Draft? = null
    private val saveKey get() = acct.record.id to draftId
    private var saveJob: Job? = null
    private var senderJob: Job? = null
    private var suggestJob: Job? = null
    private var suggestSeq = 0
    /** Original addresses (lower case) whose domain-typo suggestion the user dismissed in this draft. */
    private val dismissedTypos = HashSet<String>()

    /**
     * Snapshot state and not a flow: a text field fed through a flow's extra hop to the UI thread
     * loses keystrokes when the user types fast.
     */
    var state by mutableStateOf(ComposeState())
        private set

    val events: Flow<ComposeEvent> get() = eventChannel.receiveAsFlow()

    /** Loads the draft; does nothing when it was loaded already. */
    fun start() {
        if (started) return
        started = true
        done = false
        leaving = false
        // An event of an earlier opening (a Leave nobody collected) must not close this one.
        while (eventChannel.tryReceive().isSuccess) {
            // dropped
        }
        submitting = false
        val mine = ++epoch
        viewModelScope.launch {
            // The last save of an earlier opening may still wait for an upload: what it writes is what is opened.
            finalSaves[saveKey]?.join()
            if (mine != epoch) return@launch
            val loaded = withContext(Dispatchers.IO) {
                try {
                    val c = acct.core
                    val (draft, onItsWay) = lock.withLock {
                        val editable = editable()
                        editable to (editable == null && c.draft(draftId) != null)
                    }
                    val identities = try {
                        c.identities()
                    } catch (e: CoreException) {
                        // Without the list the From line is not shown and the draft keeps its identity.
                        Log.w(Background.TAG, "reading the identities failed", e)
                        emptyList()
                    }
                    Triple(draft, identities, onItsWay)
                } catch (e: CoreException) {
                    Log.w(Background.TAG, "reading the draft failed", e)
                    null
                }
            }
            // The screen was closed while the draft was being read: this answer is for nobody.
            if (mine != epoch || !started) return@launch
            if (loaded == null) {
                update { it.copy(phase = Phase.Failed) }
                return@launch
            }
            val (draft, identities, onItsWay) = loaded
            if (draft == null) {
                update { it.copy(phase = if (onItsWay) Phase.OnItsWay else Phase.Missing) }
                if (onItsWay) openWhenBack(mine)
                return@launch
            }
            base = draft
            opened = draft
            saved = draft
            val canProtect = withContext(Dispatchers.IO) { canProtect(identities, draft.identityId) }
            val kind = ComposeRules.kind(draft)
            val originalAttachments = if (kind == ComposeRules.Kind.Reply && !draft.protection.quotesDecrypted) {
                withContext(Dispatchers.IO) {
                    try {
                        acct.core.replySourceAttachments(draftId)
                    } catch (e: CoreException) {
                        Log.d(Background.TAG, "reading original attachments failed: ${e.javaClass.simpleName}")
                        emptyList()
                    }
                }
            } else {
                emptyList()
            }
            if (mine != epoch || !started) return@launch
            // A recipient handed in by the caller goes into a blank new message only; it is not saved until something is.
            val to = if (prefillTo != null && ComposeRules.isBlankNew(draft, identities) && prefillTo !in draft.to) draft.to + prefillTo else draft.to
            state = ComposeState(
                phase = Phase.Ready,
                kind = kind,
                sourceMessageId = draft.sourceMessageId,
                identities = identities,
                identityId = draft.identityId,
                to = to,
                cc = draft.cc,
                bcc = draft.bcc,
                ccBccOpen = draft.cc.isNotEmpty() || draft.bcc.isNotEmpty(),
                subject = draft.subject,
                body = draft.body,
                formats = draft.formats,
                attachments = draft.attachments,
                originalAttachments = originalAttachments,
                protection = draft.protection,
                canProtect = canProtect,
                error = draft.sendError?.let { reason -> getApplication<Application>().getString(R.string.compose_send_failed_before, reason) },
            )
        }
    }

    /**
     * The draft when it may be edited. [uniffi.kweb_core.Core.draft] also gives one that is being sent: the core would refuse
     * every save of it, and take a second Send for the first one, so new text would be lost without a word.
     */
    private fun editable(): Draft? = acct.core.drafts().firstOrNull { it.id == draftId }

    /**
     * Waits, while the screen says that the message is on its way, for an Undo or a refusal that makes it a draft again, or
     * until it has gone.
     */
    private suspend fun openWhenBack(mine: Int) {
        while (mine == epoch) {
            delay(ON_ITS_WAY_MILLIS)
            val (back, gone) = withContext(Dispatchers.IO) {
                try {
                    val there = acct.core.draft(draftId) != null
                    (there && editable() != null) to !there
                } catch (e: CoreException) {
                    false to false
                }
            }
            if (mine != epoch || !started) return
            if (gone) {
                update { it.copy(phase = Phase.Missing) }
                return
            }
            if (back) {
                started = false
                start()
                return
            }
        }
    }

    /** Reading the draft failed and the user asked again. */
    fun retry() {
        if (state.phase != Phase.Failed) return
        started = false
        state = ComposeState()
        start()
    }

    // ---- editing ----

    fun setSubject(value: String) = edit { it.copy(subject = value) }

    /** The text changed: its formats move with it (a typed word at the end of a bold run stays bold). */
    fun setBody(value: String, change: FormatRules.Edit? = null) = edit {
        val moved = change ?: FormatRules.change(it.body, value)
        it.copy(body = value, formats = FormatRules.applyEdits(it.formats, listOf(moved), value.length))
    }

    /** The account's saved templates, in the user's order; empty when they cannot be read. */
    suspend fun templates(): List<uniffi.kweb_core.ComposeTemplate> = withContext(Dispatchers.IO) {
        try {
            acct.core.composeTemplates()
        } catch (e: CoreException) {
            Log.d(Background.TAG, "templates failed: ${e.javaClass.simpleName}")
            emptyList()
        }
    }

    /** Adds a template (named [name], with [text]) at the end of the list. Null when it was kept, else the reason. */
    suspend fun addTemplate(name: String, text: String): String? = withContext(Dispatchers.IO) {
        try {
            val now = acct.core.composeTemplates()
            acct.core.saveComposeTemplates(now + uniffi.kweb_core.ComposeTemplate("", name, text))
            null
        } catch (e: CoreException) {
            e.message ?: e.javaClass.simpleName
        }
    }

    /** The formats after a toolbar button, already worked out by [FormatRules]. */
    fun setFormats(formats: List<TextFormat>) = edit { it.copy(formats = FormatRules.normalize(formats)) }

    /** The text and its formats together, for a list toggle that changed both. */
    fun setBodyAndFormats(body: String, formats: List<TextFormat>) =
        edit { it.copy(body = body, formats = FormatRules.normalize(formats)) }

    /**
     * Another sender: the core puts the new sender's signature in place of the old one (when the
     * user left it as it was) and stores the draft, and the screen shows what it returned, so the
     * text on screen, in the cache and in the sent mail is one. Typing while the core works is not
     * lost: the change is made again on the newer text.
     *
     * What is sent is always what the screen shows: a change the screen did not take is never
     * kept. When the core refuses, or the user kept typing through every try, the sender stays as
     * it was and the screen says so; the next save writes the screen's draft over what the core
     * stored (and a stored new sender whose signature the screen never showed finds nothing to
     * swap back, so the text is kept as shown).
     */
    fun setIdentity(id: String) {
        if (!state.ready || done || state.sending) return
        if (id == state.identityId) {
            // Back to the sender on screen before a change to another one was taken: that change is dropped,
            // and what it may have stored is written over by the screen's draft.
            if (senderJob?.isActive == true) {
                senderJob?.cancel()
                scheduleSave()
            }
            return
        }
        senderJob?.cancel()
        senderJob = viewModelScope.launch {
            repeat(SENDER_TRIES) {
                val result = withContext(Dispatchers.IO) {
                    try {
                        lock.withLock {
                            // Assembled under the lock, so no save that went before holds newer text, and
                            // nothing is stored once the screen is closing or sending.
                            val before = state
                            val draft = assemble(before)
                            if (draft == null || done || before.sending) {
                                null
                            } else {
                                before to acct.core.changeSender(withBookkeeping(draft), id).also {
                                    base = it
                                    // Stored whether the screen takes it or not: the next save compares with this.
                                    saved = it
                                }
                            }
                        }
                    } catch (e: CoreException) {
                        Log.w(Background.TAG, "changing the sender failed", e)
                        null
                    }
                }
                // What the core stored is not taken unless the text is unchanged.
                val (before, changed) = result ?: run {
                    senderNotChanged()
                    return@launch
                }
                if (done || state.sending) return@launch
                if (state.body == before.body && state.formats == before.formats && state.identityId == before.identityId) {
                    update {
                        it.copy(
                            identityId = id, body = changed.body, formats = changed.formats,
                            savedAtMillis = System.currentTimeMillis(), saveFailed = false, error = null, canLeaveAnyway = false,
                        )
                    }
                    // Another field edited meanwhile, or a save of the older draft in between: written if the core lacks it.
                    scheduleSave()
                    senderChanged(id)
                    return@launch
                }
            }
            senderNotChanged()
        }
    }

    /** The sender could not be changed as the screen shows it: it stays, and the next save writes the screen's draft. */
    private fun senderNotChanged() {
        if (done || state.sending) return
        val text = getApplication<Application>().getString(R.string.compose_sender_failed)
        update { it.copy(error = text) }
        scheduleSave()
    }

    /** Sign and Encrypt follow the sender: one without a private key can do neither. */
    private fun senderChanged(id: String) {
        viewModelScope.launch {
            val can = withContext(Dispatchers.IO) { canProtect(state.identities, id) }
            if (state.identityId != id) return@launch
            // Send was tapped before this was known: what was asked for stays asked for. The check before the send says
            // that the key is missing; the message must never go out plain instead.
            if (state.sending || state.confirmPlain != null) {
                update { it.copy(canProtect = can || it.protection.sign || it.protection.encrypt) }
                return@launch
            }
            // A sender without a private key cannot sign or encrypt: both switches go off, so nothing is asked of it.
            update { it.copy(canProtect = can, protection = if (can) it.protection else it.protection.copy(sign = false, encrypt = false)) }
            refreshCheck()
        }
    }

    /** The feature is on and [identityId] is an address with a private key of ours. Core call, local only. */
    private fun canProtect(identities: List<Identity>, identityId: String): Boolean = try {
        val email = identities.firstOrNull { it.id == identityId }?.email?.lowercase()
        email != null && acct.core.cryptoEnabled() &&
            acct.core.cryptoKeys().any { k -> k.hasSecret && k.emails.any { it.lowercase() == email } }
    } catch (e: CoreException) {
        false
    }

    fun setSign(on: Boolean) {
        edit { it.copy(protection = it.protection.copy(sign = on)) }
        refreshCheck()
    }

    fun setEncrypt(on: Boolean) {
        edit { it.copy(protection = it.protection.copy(encrypt = on)) }
        refreshCheck()
    }

    /** "Look for a key" was tapped for [address]: the question that says who learns of it comes first. */
    fun askLookup(address: String) = update { it.copy(lookupFor = address, lookupNote = null) }

    fun cancelLookup() = update { it.copy(lookupFor = null) }

    /** The user agreed: one lookup for one address at its mail provider. Never started any other way. */
    fun lookUp() {
        val address = state.lookupFor ?: return
        update { it.copy(lookupFor = null, lookingUp = true, lookupNote = null) }
        viewModelScope.launch {
            val context = getApplication<Application>()
            val note = withContext(Dispatchers.IO) {
                try {
                    acct.core.cryptoWkdLookup(address)
                    context.getString(R.string.crypto_wkd_found, address)
                } catch (e: CoreException.Invalid) {
                    e.msg.ifBlank { context.getString(R.string.crypto_wkd_failed) }
                } catch (e: CoreException) {
                    context.getString(R.string.crypto_wkd_failed)
                }
            }
            update { it.copy(lookingUp = false, lookupNote = note) }
            refreshCheck()
        }
    }

    private var checkJob: Job? = null

    /** Asks the core what the keys allow for the message as it stands now (keyring only, no network). */
    fun refreshCheck() {
        checkJob?.cancel()
        if (!state.canProtect || !state.protection.let { it.sign || it.encrypt }) {
            update { it.copy(check = null) }
            return
        }
        checkJob = viewModelScope.launch {
            val draft = assemble() ?: return@launch
            val result = withContext(Dispatchers.IO) {
                try {
                    acct.core.cryptoSendCheck(draft)
                } catch (e: CoreException) {
                    Log.w(Background.TAG, "checking the keys failed: ${e.javaClass.simpleName}")
                    null
                }
            }
            update { it.copy(check = result) }
        }
    }

    fun openCcBcc() = update { it.copy(ccBccOpen = true) }

    /** The text of a recipient field changed: finished addresses become chips, the rest is looked up for completion. */
    fun onText(field: Field, value: String) {
        val s = state
        if (!s.ready || done || s.sending) return
        takeAddresses(field, value, Recipients.consume(value))
        suggest(field, state.text(field))
    }

    /** Enter, or the field lost focus: whatever is typed is finished if it is an address. */
    fun commit(field: Field) {
        val s = state
        if (!s.ready || done) return
        takeAddresses(field, s.text(field), Recipients.consume(s.text(field), enter = true))
        clearSuggestions()
    }

    fun remove(field: Field, address: Address) {
        edit {
            val next = it.addresses(field) - address
            it.withAddresses(field, next).copy(typoHints = pruneTypoHint(it.typoHints, field, next))
        }
        refreshCheck()
    }

    /** The address sheet switched a recipient to another address of the same contact: it takes the old one's place. */
    fun replace(field: Field, old: Address, replacement: Address) {
        edit {
            val next = Recipients.replace(it.addresses(field), old, replacement)
            it.withAddresses(field, next).copy(typoHints = pruneTypoHint(it.typoHints, field, next))
        }
        refreshCheck()
    }

    /** Replaces the misspelt recipient in [field] with the suggested address on the user's tap. */
    fun acceptTypo(field: Field) {
        val hint = state.typoHints[field] ?: return
        val replacement = hint.original.copy(email = hint.suggestedEmail)
        edit {
            val next = Recipients.replace(it.addresses(field), hint.original, replacement)
            it.withAddresses(field, next).copy(typoHints = it.typoHints - field)
        }
        refreshCheck()
    }

    /** Hides the domain-typo hint for [field] and does not repeat it for that address in this draft. */
    fun dismissTypo(field: Field) {
        val hint = state.typoHints[field] ?: return
        dismissedTypos.add(Recipients.dismissKey(hint.original.email))
        update { it.copy(typoHints = it.typoHints - field) }
    }

    private fun pruneTypoHint(
        hints: Map<Field, Recipients.TypoHint>,
        field: Field,
        addresses: List<Address>,
    ): Map<Field, Recipients.TypoHint> {
        val hint = hints[field] ?: return hints
        return if (hint.original in addresses) hints else hints - field
    }

    /** A suggestion was picked: it becomes a chip and the typed text goes. */
    fun pick(field: Field, address: Address) {
        edit { it.withAddresses(field, Recipients.merge(it.addresses(field), listOf(address))).withText(field, "") }
        update { it.copy(marked = it.marked - field) }
        clearSuggestions()
        refreshCheck()
    }

    fun clearSuggestions() {
        suggestSeq++
        suggestJob?.cancel()
        if (state.suggestions.isNotEmpty() || state.suggestionsFor != null) {
            update { it.copy(suggestions = emptyList(), suggestionsFor = null) }
        }
    }

    private fun takeAddresses(field: Field, typed: String, consumed: Recipients.Consumed) {
        if (consumed.accepted.isEmpty() && consumed.rest == typed && !consumed.rejected) {
            update { it.withText(field, typed).copy(marked = unmark(it.marked, field, typed, false)) }
            return
        }
        val changed = consumed.accepted.isNotEmpty()
        update {
            val merged = Recipients.merge(it.addresses(field), consumed.accepted)
            it.withAddresses(field, merged).withText(field, consumed.rest)
                .copy(marked = unmark(it.marked, field, consumed.rest, consumed.rejected))
        }
        if (changed) {
            scheduleSave()
            refreshCheck()
            checkTypos(field, consumed.accepted)
        }
    }

    private fun checkTypos(field: Field, accepted: List<Address>) {
        val mine = epoch
        val ownDomains = state.identities.mapNotNullTo(HashSet()) { Recipients.domainOf(it.email) }
        val candidates = accepted.filter { Recipients.shouldCheckTypo(it.email, ownDomains, dismissedTypos) }
        if (candidates.isEmpty()) return
        viewModelScope.launch {
            val found = withContext(Dispatchers.IO) {
                var hit: Recipients.TypoHint? = null
                for (address in candidates) {
                    val suggested = try {
                        acct.core.suggestRecipientTypo(address.email)
                    } catch (e: CoreException) {
                        null
                    }
                    if (suggested != null) {
                        hit = Recipients.TypoHint(address, suggested)
                        break
                    }
                }
                hit
            } ?: return@launch
            if (mine != epoch || done) return@launch
            if (Recipients.dismissKey(found.original.email) in dismissedTypos) return@launch
            update { s ->
                if (found.original !in s.addresses(field)) s else s.copy(typoHints = s.typoHints + (field to found))
            }
        }
    }

    /** Updates the set of fields drawn as wrong for the text now in [field]. */
    private fun unmark(marked: Set<Field>, field: Field, rest: String, rejected: Boolean): Set<Field> =
        if (Recipients.isMarked(rest, rejected || field in marked)) marked + field else marked - field

    private fun suggest(field: Field, text: String) {
        suggestJob?.cancel()
        val query = text.trim()
        val seq = ++suggestSeq
        if (query.isEmpty()) {
            update { it.copy(suggestions = emptyList(), suggestionsFor = null) }
            return
        }
        suggestJob = viewModelScope.launch {
            delay(ComposeRules.SUGGEST_MILLIS)
            val found = withContext(Dispatchers.IO) {
                try {
                    acct.core.suggestRecipients(query, SUGGESTIONS.toUInt())
                } catch (e: CoreException) {
                    Log.d(Background.TAG, "completion failed: ${e.javaClass.simpleName}")
                    emptyList()
                }
            }
            // A newer query has been started since: its answer is the one to show.
            if (seq != suggestSeq) return@launch
            update {
                val taken = it.addresses(field).map { a -> a.email.lowercase() }.toSet()
                val shown = found.filter { a -> a.email.lowercase() !in taken && Recipients.isValid(a.email) }
                it.copy(suggestions = shown, suggestionsFor = if (shown.isEmpty()) null else field)
            }
        }
    }

    // ---- attachments ----

    /** Copies each picked file to the cache and hands it to the core, one after the other. */
    fun attach(uris: List<Uri>) {
        if (!state.ready || done || state.sending) return
        val mine = epoch
        for (uri in uris) {
            // Counted at once, without a name yet: asking a slow provider for it must not leave Send on.
            update { it.copy(attaching = it.attaching + "", attachError = null) }
            // Not viewModelScope: a switch of account clears this view model, and a file waiting for its turn would be
            // dropped without a word. [close] waits for these jobs; only a discard cancels them.
            val job = lastSaveScope.launch(Dispatchers.Main.immediate) { attachOne(uri, mine) }
            uploads.add(job)
            job.invokeOnCompletion { uploads.remove(job) }
        }
    }

    /** Changes the state only while the screen is still the opening [session]. */
    private fun updateIn(session: Int, change: (ComposeState) -> ComposeState) {
        if (session == epoch) update(change)
    }

    private suspend fun attachOne(uri: Uri, session: Int) {
        val context = getApplication<Application>()
        // What [ComposeState.attaching] holds for this file: "" from [attach] until its name is known.
        var name = ""
        var picked: PickedFile? = null
        try {
            val found = withContext(Dispatchers.IO) { PickedFile.displayName(context, uri) }
            updateIn(session) { it.copy(attaching = it.attaching - "" + found) }
            name = found
            withContext(Dispatchers.IO) {
                val copy = PickedFile.copy(context, uri, found)
                picked = copy
                // Without the lock: it may take minutes, and what is typed meanwhile is saved as always.
                val file = uploadLock.withLock { acct.core.uploadAttachment(draftId, copy.file.path, copy.name, copy.mimeType) }
                // It is up: from here it reaches the draft even when the screen is gone.
                withContext(NonCancellable) {
                    lock.withLock {
                        val after = acct.core.addUploaded(draftId, file)
                        // On screen before the lock is let go: a save waiting for it would else write the draft without the file.
                        // [base] in the same step: [close] would else take the file for one the user had seen and removed.
                        withContext(Dispatchers.Main.immediate) {
                            if (session == epoch) {
                                base = after
                                saved = null
                                update { it.copy(attachments = it.attachments + file) }
                            }
                        }
                    }
                }
            }
            if (session == epoch) scheduleSave()
        } catch (e: CancellationException) {
            throw e
        } catch (e: CoreException.Invalid) {
            Log.w(Background.TAG, "the server did not take an attachment: ${e.msg}")
            updateIn(session) { it.copy(attachError = context.getString(R.string.compose_attach_refused, name)) }
        } catch (e: Exception) {
            Log.w(Background.TAG, "adding an attachment failed", e)
            updateIn(session) { it.copy(attachError = context.getString(R.string.compose_attach_failed, name)) }
        } finally {
            withContext(NonCancellable + Dispatchers.IO) { picked?.delete() }
            updateIn(session) { it.copy(attaching = it.attaching - name) }
        }
    }

    fun removeAttachment(attachment: Attachment) = edit { it.copy(attachments = it.attachments - attachment) }

    /** Carries the original message's real attachments into this reply without re-uploading them. */
    fun attachOriginalFiles() {
        val s = state
        if (!s.ready || done || s.sending || s.attachingOriginal) return
        if (!ComposeRules.offersOriginalAttachments(s.kind, s.protection.quotesDecrypted, s.originalAttachments, s.attachments)) return
        val mine = epoch
        update { it.copy(attachingOriginal = true, attachError = null) }
        // As in [attach]: it goes on when this view model is cleared.
        val job = lastSaveScope.launch(Dispatchers.Main.immediate) {
            val context = getApplication<Application>()
            try {
                val added = withContext(Dispatchers.IO) {
                    lock.withLock {
                        // Write any pending attachment removal before asking the core so removed files are restored accurately.
                        val current = assemble()
                        if (current != null && (saved == null || !ComposeRules.sameContent(saved!!, current))) {
                            val synced = acct.core.saveDraft(withBookkeeping(current))
                            if (mine == epoch) {
                                base = synced
                                saved = current
                            }
                        }
                        val beforeIds = base?.attachments.orEmpty().mapTo(HashSet()) { it.blobId }
                        val after = acct.core.attachOriginalFiles(draftId)
                        val new = after.attachments.filter { it.blobId !in beforeIds }
                        // As in [attachOne]: on screen, and in [base], in one step before a waiting save or [close] can go on.
                        withContext(NonCancellable + Dispatchers.Main.immediate) {
                            if (mine == epoch) {
                                base = after
                                saved = null
                                update { current ->
                                    val present = current.attachments.mapTo(HashSet()) { it.blobId }
                                    current.copy(attachments = current.attachments + new.filter { it.blobId !in present })
                                }
                            }
                        }
                        new
                    }
                }
                if (mine == epoch && added.isNotEmpty()) scheduleSave()
            } catch (e: CancellationException) {
                throw e
            } catch (e: CoreException.Invalid) {
                Log.w(Background.TAG, "attaching original files refused: ${e.javaClass.simpleName}")
                updateIn(mine) { it.copy(attachError = e.msg.ifBlank { context.getString(R.string.compose_attach_original_failed) }) }
            } catch (e: Exception) {
                Log.w(Background.TAG, "attaching original files failed: ${e.javaClass.simpleName}")
                updateIn(mine) { it.copy(attachError = context.getString(R.string.compose_attach_original_failed)) }
            } finally {
                updateIn(mine) { it.copy(attachingOriginal = false) }
            }
        }
        uploads.add(job)
        job.invokeOnCompletion { uploads.remove(job) }
    }

    fun dismissAttachError() = update { it.copy(attachError = null) }

    // ---- saving and leaving ----

    private fun update(change: (ComposeState) -> ComposeState) {
        state = change(state)
    }

    private fun edit(change: (ComposeState) -> ComposeState) {
        if (!state.ready || done || state.sending) return
        update { change(it).copy(error = null, canLeaveAnyway = false) }
        scheduleSave()
    }

    private fun scheduleSave() {
        if (done) return
        saveJob?.cancel()
        saveJob = viewModelScope.launch {
            delay(ComposeRules.AUTOSAVE_MILLIS)
            write()
        }
    }

    /** The draft as the screen shows it, on top of the core's own fields. */
    private fun assemble(s: ComposeState = state): Draft? {
        val b = base ?: return null
        return b.copy(
            identityId = s.identityId, to = s.to, cc = s.cc, bcc = s.bcc, subject = s.subject, body = s.body,
            formats = s.formats, attachments = s.attachments, protection = s.protection,
        )
    }

    /** [draft] with the core's own fields as they are now: a save or an upload may have changed them since it was assembled. */
    private fun withBookkeeping(draft: Draft): Draft {
        val b = base ?: return draft
        // The quote flag is the core's (it set it when it made the reply); the two switches are the user's.
        return draft.copy(
            serverId = b.serverId, updatedAt = b.updatedAt, sendError = b.sendError, edited = b.edited,
            protection = draft.protection.copy(quotesDecrypted = b.protection.quotesDecrypted),
        )
    }

    /**
     * Writes the draft as the screen shows it, unless the core holds just that. It is assembled, compared, written and
     * noted in one go under [lock], whatever saves, uploads or a change of sender ran before it. [unlessUntouched]: a new
     * message nobody wrote in is not stored. Returns false when the core refused.
     */
    private suspend fun write(unlessUntouched: Boolean = false): Boolean {
        val mine = epoch
        return try {
            val wrote = withContext(Dispatchers.IO) {
                lock.withLock {
                    val draft = if (mine == epoch) assemble() else null
                    val last = saved
                    val first = opened
                    when {
                        draft == null -> false
                        last != null && ComposeRules.sameContent(last, draft) -> false
                        // Only while nothing was stored since it was opened: a text that was saved and then erased is erased there too.
                        unlessUntouched && first != null && last === first &&
                            StartedFromShare.discards(draftId, first, draft, prefillTo, state.identities) -> false
                        else -> {
                            val stored = acct.core.saveDraft(withBookkeeping(draft))
                            if (mine == epoch) {
                                base = stored
                                saved = draft
                            }
                            true
                        }
                    }
                }
            }
            if (wrote) updateIn(mine) { it.copy(savedAtMillis = System.currentTimeMillis(), saveFailed = false) }
            true
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            Log.w(Background.TAG, "saving the draft failed", e)
            updateIn(mine) { it.copy(saveFailed = true) }
            false
        }
    }

    /** The screen went to the background: save now, and stay. */
    fun flush() {
        val s = state
        if (!s.ready || done || (s.sending && !leaving && (submitting || discarding))) return
        saveJob?.cancel()
        commitAll()
        // An untouched new message (e.g. one with only prefillTo) is not stored just because the app went to the background.
        viewModelScope.launch { write(unlessUntouched = true) }
    }

    /**
     * Close and leave: wait for the uploads in progress, save (or throw an untouched new message
     * away), then tell the screen. The screen shows it is finishing meanwhile.
     */
    fun leave() {
        val s = state
        if (!s.ready || done || s.sending) return
        saveJob?.cancel()
        commitAll()
        if (assemble() == null) return
        update { it.copy(sending = true, error = null, canLeaveAnyway = false) }
        leaving = true
        val mine = epoch
        viewModelScope.launch {
            // The files may take minutes: what was written is saved first.
            if (uploads.isNotEmpty()) write(unlessUntouched = true)
            // Assembled once the uploads have landed, so their files are in the draft that is saved.
            uploads.toList().joinAll()
            if (mine != epoch) return@launch
            val draft = assemble() ?: return@launch
            val discard = opened?.let { StartedFromShare.discards(draftId, it, draft, prefillTo, state.identities) } == true
            val ok = if (discard) discard() else write()
            // The screen was closed meanwhile: [close] has taken over the draft.
            if (mine != epoch) return@launch
            leaving = false
            if (ok) {
                done = true
                eventChannel.send(ComposeEvent.Leave)
            } else {
                val text = getApplication<Application>().getString(R.string.compose_leave_save_failed)
                update { it.copy(sending = false, error = text, canLeaveAnyway = true) }
            }
        }
    }

    /** Whether there is anything the user wrote or added: a discard then asks first. */
    val hasContent: Boolean
        get() = state.let {
            it.subject.isNotBlank() || it.body.isNotBlank() || it.to.isNotEmpty() || it.cc.isNotEmpty() || it.bcc.isNotEmpty() ||
                it.toText.isNotBlank() || it.ccText.isNotBlank() || it.bccText.isNotBlank() || it.attachments.isNotEmpty() || it.attaching.isNotEmpty()
        }

    /**
     * "Discard draft": waits for the uploads, then removes the draft through the core's own call (local row, files and the
     * server's copy), and leaves. Nothing is saved after it; a failure keeps the screen with its error and nothing is lost.
     */
    fun discardAndLeave() {
        val s = state
        if (!s.ready || done || s.sending) return
        saveJob?.cancel()
        update { it.copy(sending = true, error = null, canLeaveAnyway = false) }
        discarding = true
        val mine = epoch
        // The files being uploaded are not wanted any more: stop them rather than wait for them.
        uploads.toList().forEach { it.cancel() }
        viewModelScope.launch {
            val ok = discard()
            if (mine != epoch) return@launch
            if (ok) {
                done = true
                eventChannel.send(ComposeEvent.Leave)
            } else {
                discarding = false
                val text = getApplication<Application>().getString(R.string.compose_discard_failed)
                update { it.copy(sending = false, error = text) }
            }
        }
    }

    /** Saving did not work and the user chose to go on leaving. */
    fun leaveAnyway() {
        done = true
        viewModelScope.launch { eventChannel.send(ComposeEvent.Leave) }
    }

    private suspend fun discard(): Boolean = try {
        withContext(Dispatchers.IO) { lock.withLock { acct.core.discardDraft(draftId) } }
        true
    } catch (e: CancellationException) {
        throw e
    } catch (e: Exception) {
        Log.w(Background.TAG, "discarding the draft failed", e)
        false
    }

    fun send() = begin(ComposeAction.SendNow)

    /**
     * "Send later": hands the message to the core to be sent at [sendAt] (Unix seconds). The same checks as
     * [send]; the core's refusal is shown and the draft stays open. Once the core has it the confirmation goes
     * out through [ScheduledNotices], whatever has become of the screen, and the screen closes.
     */
    fun scheduleSend(sendAt: Long) {
        val s = state
        if (!s.canSend || done) return
        val context = getApplication<Application>()
        when (SendLaterRules.check(sendAt, System.currentTimeMillis() / 1000)) {
            SendLaterRules.Check.Ok -> Unit
            SendLaterRules.Check.TooSoon -> return update { it.copy(error = context.getString(R.string.send_later_too_soon)) }
            SendLaterRules.Check.TooFar -> return update { it.copy(error = context.getString(R.string.send_later_too_far)) }
        }
        begin(ComposeAction.SendLater(sendAt))
    }

    /**
     * Every send starts here. A plain message goes straight on. One that is to be signed or encrypted is first
     * checked against the keys (nothing is sent or stored for it yet): what is missing is said, a locked key's
     * passphrase is asked for now (before the Undo countdown can start), and a reply that quotes an encrypted
     * message but is not encrypted is confirmed.
     */
    private fun begin(action: ComposeAction, plainConfirmed: Boolean = false) {
        val s = state
        if (!s.canSend || done) return
        val context = getApplication<Application>()
        if (!commitAll()) {
            update { it.copy(error = context.getString(R.string.compose_error_bad_address)) }
            return
        }
        if (assemble() == null) return
        saveJob?.cancel()
        submitting = false
        update { it.copy(sending = true, error = null, canLeaveAnyway = false, passphrasePrompt = null, confirmPlain = null) }
        val mine = epoch
        // Decrypted text going out unencrypted is asked about first, on every path (the core refuses it otherwise).
        if (state.protection.let { it.quotesDecrypted && !it.encrypt && !it.plainConfirmed } && !plainConfirmed) {
            update { it.copy(sending = false, confirmPlain = action) }
            scheduleSave()
            return
        }
        if (!state.protection.let { it.sign || it.encrypt }) {
            run(action, null, false, mine)
            return
        }
        viewModelScope.launch {
            // The autosave was cancelled above and a question may stay open for long: the text is kept first.
            val kept = write()
            if (mine != epoch) return@launch
            if (!kept) {
                update { it.copy(sending = false, error = context.getString(R.string.compose_save_failed)) }
                return@launch
            }
            val draft = withBookkeeping(checkNotNull(assemble()))
            val check = withContext(Dispatchers.IO) {
                try {
                    acct.core.cryptoSendCheck(draft)
                } catch (e: CoreException) {
                    null
                }
            }
            if (check == null) {
                updateIn(mine) { it.copy(sending = false, error = context.getString(R.string.crypto_send_check_failed)) }
                return@launch
            }
            updateIn(mine) { it.copy(check = check) }
            val key = check.needsPassphrase
            when {
                !check.ready -> updateIn(mine) { it.copy(sending = false, error = check.problem ?: context.getString(R.string.crypto_send_check_failed)) }
                // Decrypted text going out unencrypted is asked about first, before a card or a passphrase is used.
                check.quotesDecryptedUnencrypted && !plainConfirmed -> updateIn(mine) { it.copy(confirmPlain = action) }
                check.needsCard != null -> updateIn(mine) { it.copy(cardPrompt = CardSendPrompt(action)) }
                key != null -> updateIn(mine) { it.copy(passphrasePrompt = PassphrasePrompt(action, key, wrong = false)) }
                else -> run(action, null, false, mine)
            }
        }
    }

    /** The passphrase was typed in the dialog. */
    fun submitPassphrase(passphrase: String, keep: Boolean) {
        val prompt = state.passphrasePrompt ?: return
        update { it.copy(passphrasePrompt = null) }
        run(prompt.action, passphrase, keep, epoch)
    }

    /** A security key was presented for signing, with its PIN. */
    fun submitCard(transport: uniffi.kweb_core.CardTransport, pin: String, confirmLastTry: Boolean) {
        val prompt = state.cardPrompt ?: return
        update { it.copy(cardPrompt = prompt.copy(busy = true, problem = null)) }
        run(prompt.action, null, false, epoch, card = CardUse(transport, pin, confirmLastTry))
    }

    /** The passphrase question or the plain-reply question was dismissed: nothing was sent. */
    fun cancelQuestion() = update { it.copy(passphrasePrompt = null, confirmPlain = null, cardPrompt = null, sending = false) }

    /** "Send without encrypting" was confirmed. */
    fun confirmPlainSend() {
        val action = state.confirmPlain ?: return
        // The user's yes travels with the draft: the core refuses the send without it.
        update { it.copy(confirmPlain = null, sending = false, protection = it.protection.copy(plainConfirmed = true)) }
        begin(action, plainConfirmed = true)
    }

    private fun run(
        action: ComposeAction,
        passphrase: String?,
        keep: Boolean,
        mine: Int,
        card: CardUse? = null,
    ) {
        val context = getApplication<Application>()
        val undoSeconds = ovh.kweb.mail.ui.UiPrefs(context).undoSeconds.toUInt()
        viewModelScope.launch {
            try {
                val protected = state.protection.let { it.sign || it.encrypt }
                when (action) {
                    ComposeAction.SendNow -> {
                        val started = android.os.SystemClock.elapsedRealtime()
                        val pending = withContext(Dispatchers.IO) {
                            // Assembled once the save or upload in front of it has finished, so it carries what they changed.
                            lock.withLock {
                                // Closed while it waited for its turn: the draft was saved then, and is no longer this send's.
                                check(mine == epoch) { "the screen was closed" }
                                val draft = withBookkeeping(checkNotNull(assemble()))
                                submitting = true
                                if (card != null) acct.core.sendProtectedWithCard(draft, undoSeconds, card.pin, card.confirmLastTry, card.transport)
                                else if (protected) acct.core.sendProtected(draft, undoSeconds, passphrase, keep)
                                else acct.core.send(draft, undoSeconds)
                            }
                        }
                        // How long the Send button waited (the server is handed the message within the call); no content.
                        Log.d(Background.TAG, "send call took ${android.os.SystemClock.elapsedRealtime() - started} ms")
                        // The message is with the core whatever became of the screen: the sending bar must hear of it.
                        Outbox.announce(acct.record.id, pending)
                        if (mine != epoch) return@launch
                        update { it.copy(cardPrompt = null) }
                        done = true
                        eventChannel.send(ComposeEvent.Sent)
                    }
                    is ComposeAction.SendLater -> {
                        withContext(Dispatchers.IO) {
                            lock.withLock {
                                // Closed while it waited for its turn: the draft was saved then, and is no longer this send's.
                                check(mine == epoch) { "the screen was closed" }
                                val draft = withBookkeeping(checkNotNull(assemble()))
                                submitting = true
                                if (card != null) acct.core.scheduleSendProtectedWithCard(draft, action.sendAt, card.pin, card.confirmLastTry, card.transport)
                                else if (protected) acct.core.scheduleSendProtected(draft, action.sendAt, passphrase, keep)
                                else acct.core.scheduleSend(draft, action.sendAt)
                            }
                        }
                        // The message is with the core whatever became of the screen: the confirmation must still be shown.
                        ScheduledNotices.announce(action.sendAt)
                        if (mine != epoch) return@launch
                        update { it.copy(cardPrompt = null) }
                        done = true
                        eventChannel.send(ComposeEvent.Leave)
                    }
                }
            } catch (e: CancellationException) {
                throw e
            } catch (e: CoreException.Card) {
                // A wrong PIN, one try left, a card taken away: the draft is untouched; the card question stays with
                // the reason and waits for the user (nothing is tried again by itself).
                if (mine == epoch) submitting = false
                updateIn(mine) { it.copy(cardPrompt = it.cardPrompt?.copy(busy = false, problem = ovh.kweb.mail.ui.crypto.cardProblemOf(e))) }
            } catch (e: CoreException.Invalid) {
                if (mine == epoch) submitting = false
                if (card != null) {
                    updateIn(mine) { it.copy(cardPrompt = it.cardPrompt?.copy(busy = false, problem = ovh.kweb.mail.ui.crypto.cardProblemOf(e))) }
                    return@launch
                }
                wrongOrRefused(mine, e.msg, action, passphrase != null)
            } catch (e: CoreException.Temporary) {
                if (action is ComposeAction.SendLater) {
                    Log.w(Background.TAG, "scheduling failed: no answer")
                    afterUnsureSchedule(mine, R.string.send_later_offline)
                } else {
                    Log.w(Background.TAG, "sending failed", e)
                    updateIn(mine) { it.copy(sending = false, cardPrompt = null, error = context.getString(R.string.compose_send_failed)) }
                }
            } catch (e: Exception) {
                Log.w(Background.TAG, "sending failed", e)
                if (action is ComposeAction.SendLater) {
                    afterUnsureSchedule(mine, R.string.send_later_unsure)
                } else {
                    updateIn(mine) { it.copy(sending = false, cardPrompt = null, error = context.getString(R.string.compose_send_failed)) }
                }
            }
        }
    }

    /**
     * The core refused. When a passphrase was typed and the key still wants one, it was the wrong one: the question
     * comes back. Otherwise the core's words are shown (a missing key, a refusal of the server) and nothing was sent.
     */
    private suspend fun wrongOrRefused(mine: Int, message: String, action: ComposeAction, typed: Boolean) {
        val context = getApplication<Application>()
        if (typed) {
            val draft = assemble()
            val check = draft?.let { d ->
                withContext(Dispatchers.IO) {
                    try {
                        acct.core.cryptoSendCheck(d)
                    } catch (e: CoreException) {
                        null
                    }
                }
            }
            val key = check?.needsPassphrase
            if (key != null) {
                updateIn(mine) { it.copy(passphrasePrompt = PassphrasePrompt(action, key, wrong = true)) }
                return
            }
        }
        val text = if (action is ComposeAction.SendLater) message.ifBlank { context.getString(R.string.send_later_failed) } else message
        updateIn(mine) { it.copy(sending = false, error = text) }
    }

    /**
     * The core did not say that the message is scheduled. "Temporary" covers a request that never went out and one
     * whose answer was lost, so the exception does not tell which: the core is asked whether the draft is an
     * ordinary draft again. Only then is it said to be still a draft and Send offered. Otherwise the server may
     * already hold the message: Send stays off (it would look sent and do nothing) and the user is pointed to
     * Scheduled; leaving is still possible.
     */
    private suspend fun afterUnsureSchedule(mine: Int, stillDraftText: Int) {
        val context = getApplication<Application>()
        val ordinary = try {
            withContext(Dispatchers.IO) { acct.core.drafts().any { it.id == draftId } }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            false
        }
        if (ordinary) {
            updateIn(mine) { it.copy(sending = false, cardPrompt = null, error = context.getString(stillDraftText)) }
        } else {
            updateIn(mine) { it.copy(sending = true, cardPrompt = null, error = context.getString(R.string.send_later_unsure), canLeaveAnyway = true) }
        }
    }

    /**
     * Finishes the addresses still being typed in the three fields. False when something is left in
     * one of them that is not an address: it is marked and the message must not go.
     */
    private fun commitAll(): Boolean {
        for (field in Field.entries) {
            val text = state.text(field)
            if (text.isNotBlank()) takeAddresses(field, text, Recipients.consume(text, enter = true))
        }
        return Field.entries.none { Recipients.blocksSend(state.text(it)) }
    }

    /**
     * The screen is gone for good. What is unsaved is written, off the screen's lifetime, and the
     * state is dropped so that opening the same draft again (Undo) starts from the core's copy.
     */
    fun close() {
        if (!started) return
        val s = state
        saveJob?.cancel()
        suggestJob?.cancel()
        if (discarding && !done) {
            // Closed in the middle of a discard (the account was switched, the app went away): the draft is still thrown
            // away, off the screen's lifetime, and never saved again.
            val id = draftId
            val core = acct.core
            val gate = lock
            finish { runCatching { gate.withLock { withContext(Dispatchers.IO) { core.discardDraft(id) } } } }
        } else if (s.ready && !done && (!s.sending || leaving || !submitting)) {
            commitAll()
            val draft = assemble()
            if (draft != null) {
                val jobs = uploads.toList()
                val firstOpened = opened
                val identities = s.identities
                val core = acct.core
                val last = LastSave(
                    draft = draft,
                    saved = saved,
                    known = base?.attachments.orEmpty(),
                    untouched = { firstOpened != null && StartedFromShare.discards(draftId, firstOpened, it, prefillTo, identities) },
                    store = object : LastSave.Store {
                        // Asked of the core itself: a save that was still running when the screen went is in it, and not in [saved].
                        override fun read() = core.draft(draftId)

                        override fun save(draft: Draft) {
                            core.saveDraft(draft)
                        }

                        override fun discard() = core.discardDraft(draftId)
                    },
                )
                // Not viewModelScope: when the account is switched this view model is cleared (which cancels that scope)
                // before or while the screen goes, and the text of the message must still reach its own account.
                finish { finalSave(last, jobs) }
            }
        }
        leaving = false
        discarding = false
        started = false
        done = true
        epoch++
        base = null
        opened = null
        saved = null
        state = ComposeState()
    }

    /** Runs [work] off the screen's lifetime; [start] waits for it before it reads the draft again. */
    private fun finish(work: suspend () -> Unit) {
        val key = saveKey
        val job = lastSaveScope.launch { work() }
        finalSaves[key] = job
        job.invokeOnCompletion { finalSaves.remove(key, job) }
    }

    /**
     * The save of a screen that is gone: writes the draft at once, waits for the uploads still running, takes in
     * the files they added (the screen can no longer show them) and writes it again, or throws it away when it is
     * still the blank message it was ([LastSave]).
     */
    private suspend fun finalSave(last: LastSave, jobs: List<Job>) {
        if (jobs.isNotEmpty()) {
            storeLast(last, uploading = true)
            jobs.joinAll()
        }
        storeLast(last, uploading = false)
    }

    private suspend fun storeLast(last: LastSave, uploading: Boolean) {
        try {
            withContext(Dispatchers.IO) { lock.withLock { last.pass(uploading) } }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            Log.w(Background.TAG, "saving the draft on closing failed", e)
        }
    }

    /** Whatever ends this view model (a switch of account clears it), the draft is saved in the account it was started in. */
    override fun onCleared() {
        close()
    }

    companion object {
        private const val SUGGESTIONS = 6

        /** How often a sender change is made again on newer text before the sender is changed alone. */
        private const val SENDER_TRIES = 5

        /** How often a message on its way is looked at again: often enough that Undo seems to open it. */
        private const val ON_ITS_WAY_MILLIS = 1_000L

        /** What must be finished though the screen, or this view model, is gone: the last save and the picked files. */
        private val lastSaveScope = CoroutineScope(SupervisorJob() + Dispatchers.Default)

        /** The last saves still running, by account and draft: another view model may open the same draft. */
        private val finalSaves = ConcurrentHashMap<Pair<String, String>, Job>()
    }
}
