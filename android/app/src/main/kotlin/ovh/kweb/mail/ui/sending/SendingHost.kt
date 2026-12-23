package ovh.kweb.mail.ui.sending

import android.app.Application
import android.util.Log
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import ovh.kweb.mail.R
import ovh.kweb.mail.accounts.AccountSession
import ovh.kweb.mail.background.Background
import ovh.kweb.mail.ui.SessionState
import ovh.kweb.mail.ui.UiPrefs
import ovh.kweb.mail.ui.compose.Outbox
import ovh.kweb.mail.ui.compose.SendRules
import uniffi.kweb_core.PendingSend
import uniffi.kweb_core.Exception as CoreException

/** What the app-wide sending host says after an Undo. */
sealed interface SendingEvent {
    /** The message is a draft again: open it. */
    data class OpenDraft(val draftId: String) : SendingEvent

    /** A short text for the snackbar (it had gone out, or could not be taken back). */
    data class Message(val textRes: Int) : SendingEvent
}

/**
 * The messages of one account that were just sent and may still be taken back: one "Sending… Undo" bar each, shown over
 * whatever screen the user is on (the list, a thread, a contact), not only in the mail list. The one reader of [Outbox] for
 * its account; after a restart of the process the core's own list ([uniffi.kweb_core.Core.pendingSends]) brings back what is
 * still in its window. Lives in the account's store, so it is dropped on an account switch.
 */
class SendingViewModel(app: Application, private val session: AccountSession) : AndroidViewModel(app) {
    private val heldFlow = MutableStateFlow<List<PendingSend>>(emptyList())
    private val eventChannel = Channel<SendingEvent>(Channel.BUFFERED)
    private val ends = HashMap<String, Job>()

    /** The messages whose Undo is on offer, in the order they leave. */
    val held: StateFlow<List<PendingSend>> get() = heldFlow

    val events: Flow<SendingEvent> get() = eventChannel.receiveAsFlow()

    /** Drafts whose Undo was tapped and has not been answered: a second tap does nothing, and the bar stays away meanwhile. */
    private val undoing = HashSet<String>()

    private val holdSeconds: Int get() = UiPrefs(getApplication()).undoSeconds

    init {
        viewModelScope.launch { Outbox.sent(session.record.id).collect { hold(it) } }
        // A message taken back or sent from elsewhere (a pass, another screen) loses its bar; one still held after a restart gets it back.
        viewModelScope.launch { session.cacheChanges.collect { readCore() } }
        viewModelScope.launch {
            SessionState.signedIn.collect { if (it == false) clearAll() }
        }
    }

    /**
     * [pending] goes out at its time unless taken back: its bar is shown until then (or while it is not known whether the server has
     * it, or until a take-back the core does later is done), and the core is asked again when the bar's time is over.
     */
    private fun hold(pending: PendingSend) {
        if (pending.draftId in undoing) return
        val left = SendRules.barMillis(pending, System.currentTimeMillis(), holdSeconds)
        if (left <= 0) return
        heldFlow.update { SendRules.withHeld(it, pending) }
        ends.remove(pending.draftId)?.cancel()
        if (left == SendRules.UNTIL_THE_CORE_SAYS) return
        ends[pending.draftId] = viewModelScope.launch {
            delay(left)
            drop(pending.draftId)
            readCore()
        }
    }

    private fun drop(draftId: String) {
        ends.remove(draftId)?.cancel()
        heldFlow.update { list -> list.filterNot { it.draftId == draftId } }
    }

    private fun clearAll() {
        ends.values.forEach { it.cancel() }
        ends.clear()
        heldFlow.value = emptyList()
    }

    private suspend fun readCore() {
        val pending = withContext(Dispatchers.IO) {
            try {
                session.core.pendingSends()
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.d(Background.TAG, "reading the messages being sent failed: ${e.javaClass.simpleName}")
                null
            }
        } ?: return
        val ids = pending.map { it.draftId }.toSet()
        heldFlow.value.filter { it.draftId !in ids }.forEach { drop(it.draftId) }
        // Shown again with what the core says now (known since, or being taken back).
        SendRules.inWindow(pending, System.currentTimeMillis(), holdSeconds).forEach { if (heldFlow.value.firstOrNull { h -> h.draftId == it.draftId } != it) hold(it) }
        tellUndoReports()
    }

    /** How the take-backs that had to wait ended, each said once. */
    private suspend fun tellUndoReports() {
        val reports = withContext(Dispatchers.IO) { runCatching { session.core.undoReports() }.getOrDefault(emptyList()) }
        reports.forEach {
            eventChannel.send(SendingEvent.Message(if (it.takenBack) R.string.send_undo_late_done else R.string.send_undo_too_late))
        }
    }

    /** Undo on a bar: the core hands the message back as a draft and the app opens it. Once per message. */
    fun undo(draftId: String) {
        if (!undoing.add(draftId)) return
        drop(draftId)
        viewModelScope.launch {
            try {
                withContext(Dispatchers.IO) { session.core.undoSend(draftId) }
                eventChannel.send(SendingEvent.OpenDraft(draftId))
            } catch (e: CancellationException) {
                throw e
            } catch (e: CoreException.Invalid) {
                eventChannel.send(SendingEvent.Message(R.string.send_undo_too_late))
            } catch (e: Exception) {
                Log.w(Background.TAG, "undoing a send failed: ${e.javaClass.simpleName}")
                undoing.remove(draftId)
                // Not known yet whether the server has it: the core keeps the wish and takes it back as soon as it can.
                readCore()
                val waiting = heldFlow.value.any { it.draftId == draftId && it.takingBack }
                eventChannel.send(SendingEvent.Message(if (waiting) R.string.send_undo_pending else R.string.send_undo_failed))
            } finally {
                undoing.remove(draftId)
            }
            // Still held (the server could not be reached): the bar comes back while there is time to try again.
            readCore()
        }
    }
}

/** The account's sending host, for the screens that show its bars in their own place (above a bottom bar). */
val LocalSending = staticCompositionLocalOf<SendingViewModel?> { null }

/** The bars of the messages being sent, one under the other; nothing when none is held. [only]: just that message's. */
@Composable
fun SendingBars(modifier: Modifier = Modifier, only: String? = null) {
    val vm = LocalSending.current ?: return
    val all by vm.held.collectAsStateWithLifecycle()
    val held = if (only == null) all else all.filter { it.draftId == only }
    if (held.isEmpty()) return
    // One clock for all bars, a tick a second while any is shown.
    var now by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(held) {
        while (true) {
            now = System.currentTimeMillis()
            delay(SendRules.TICK_MILLIS)
        }
    }
    val holdSeconds = UiPrefs(androidx.compose.ui.platform.LocalContext.current).undoSeconds
    Column(modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        held.forEach { pending ->
            SendingBar(
                pending = pending,
                bar = SendRules.bar(pending, now, holdSeconds),
                named = held.size > 1,
                onUndo = { vm.undo(pending.draftId) },
            )
        }
    }
}

@Composable
private fun SendingBar(pending: PendingSend, bar: SendRules.Bar, named: Boolean, onUndo: () -> Unit) {
    val colors = MaterialTheme.colorScheme
    val resources = LocalResources.current
    val sending = stringResource(R.string.send_sending)
    val subject = pending.subject.ifBlank { stringResource(R.string.list_no_subject) }
    Row(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 12.dp)
            .clip(RoundedCornerShape(14.dp))
            .background(colors.inverseSurface)
            .heightIn(min = 48.dp)
            .padding(start = 16.dp, end = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(
            Modifier
                .weight(1f)
                .padding(vertical = 6.dp)
                // Announced once when it appears, not at every tick of the count.
                .semantics {
                    liveRegion = LiveRegionMode.Polite
                    contentDescription = if (named) "$sending $subject" else sending
                },
        ) {
            Text(
                when (bar) {
                    is SendRules.Bar.Count -> resources.getQuantityString(R.plurals.send_sending_in, bar.seconds, bar.seconds)
                    SendRules.Bar.Unsure -> sending
                    SendRules.Bar.TakingBack -> stringResource(R.string.send_taking_back)
                },
                color = colors.inverseOnSurface,
                style = MaterialTheme.typography.labelLarge,
            )
            if (named) {
                Text(
                    subject,
                    color = colors.inverseOnSurface,
                    style = MaterialTheme.typography.bodySmall,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        // One being taken back has no Undo: it was tapped, and the core does it as soon as it can.
        if (bar != SendRules.Bar.TakingBack) {
            val undoLabel = if (named) stringResource(R.string.send_undo_named, subject) else stringResource(R.string.action_undo)
            TextButton(onClick = onUndo, modifier = Modifier.semantics { contentDescription = undoLabel }) {
                Text(stringResource(R.string.action_undo), color = colors.inversePrimary)
            }
        }
    }
}
