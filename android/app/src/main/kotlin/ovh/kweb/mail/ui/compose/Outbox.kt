package ovh.kweb.mail.ui.compose

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.withContext
import java.util.TimeZone
import uniffi.kweb_core.Core
import uniffi.kweb_core.Address
import uniffi.kweb_core.DraftKind
import uniffi.kweb_core.PendingSend

/**
 * Hands a message that was just sent from the compose screen to the account's sending host
 * ([ovh.kweb.mail.ui.sending.SendingViewModel]), which shows "Sending…" with Undo over whatever screen
 * the user lands on until the core lets it go. A process-wide channel and not a field of a view model
 * because the compose screen may be gone when the core answers. One reader per account: that host.
 */
object Outbox {
    /** A message sent from account [accountId]. */
    class Sent(val accountId: String, val pending: PendingSend)

    private val channel = Channel<Sent>(Channel.BUFFERED)

    /** What was sent from [accountId]; the host of another account does not show it (its Undo would be for the wrong account). */
    fun sent(accountId: String): Flow<PendingSend> = channel.receiveAsFlow().filter { it.accountId == accountId }.map { it.pending }

    fun announce(accountId: String, pending: PendingSend) {
        channel.trySend(Sent(accountId, pending))
    }
}

/** How long Undo is offered, as the app works it out from the core's answer. */
object SendRules {
    /** How often the count on a bar is drawn again. */
    const val TICK_MILLIS = 250L

    /**
     * How much of the hold-back of [holdSeconds] (the user's Undo time) is left for a message that goes out at [sendAtSeconds]: at most
     * the whole hold-back (a clock that is off must not keep the bar for minutes), zero when it has gone.
     */
    fun remainingMillis(sendAtSeconds: Long, nowMillis: Long, holdSeconds: Int = ovh.kweb.mail.ui.ActionRules.DEFAULT_UNDO_SECONDS): Long =
        (sendAtSeconds * 1000 - nowMillis).coerceIn(0, holdSeconds * 1000L)

    /** The whole seconds the bar counts down from: 3 while 2.1 s are left, never below 1 while any time is. */
    fun secondsLeft(sendAtSeconds: Long, nowMillis: Long, holdSeconds: Int): Int {
        val left = remainingMillis(sendAtSeconds, nowMillis, holdSeconds)
        return if (left <= 0) 0 else ((left + 999) / 1000).toInt()
    }

    /** A bar that stays until the core lets go of its message: one being taken back. */
    const val UNTIL_THE_CORE_SAYS = Long.MAX_VALUE

    /**
     * How long [pending]'s bar stays: its Undo time, or longer while it is not known whether the server has the message (its
     * hand-over got no answer, so Undo must stay on offer whatever the send time says), or [UNTIL_THE_CORE_SAYS] for one being
     * taken back. Zero when it has none.
     */
    fun barMillis(pending: PendingSend, nowMillis: Long, holdSeconds: Int): Long {
        if (pending.takingBack) return UNTIL_THE_CORE_SAYS
        val unsure = (pending.unsureUntil * 1000 - nowMillis).coerceAtLeast(0)
        return maxOf(remainingMillis(pending.sendAt, nowMillis, holdSeconds), unsure)
    }

    /** What a bar says. */
    sealed interface Bar {
        /** "Sending in n seconds…" with Undo. */
        data class Count(val seconds: Int) : Bar
        /** "Sending…" with Undo: not known yet whether the server has it, and Undo still works. */
        data object Unsure : Bar
        /** "Taking it back…" without Undo: the core does it as soon as it can and says how it went. */
        data object TakingBack : Bar
    }

    fun bar(pending: PendingSend, nowMillis: Long, holdSeconds: Int): Bar {
        if (pending.takingBack) return Bar.TakingBack
        val seconds = secondsLeft(pending.sendAt, nowMillis, holdSeconds)
        return if (seconds > 0) Bar.Count(seconds) else Bar.Unsure
    }

    /** The messages of [pending] whose Undo is still on offer at [nowMillis] (or that are being taken back), in the order they leave. */
    fun inWindow(pending: List<PendingSend>, nowMillis: Long, holdSeconds: Int): List<PendingSend> =
        pending.filter { barMillis(it, nowMillis, holdSeconds) > 0 }.sortedBy { it.sendAt }

    /** What the list's quiet bar counts: the messages waiting to go out whose Undo has run out (the others have a bar of their own). */
    fun waitingAfterWindow(pending: List<PendingSend>, nowMillis: Long, holdSeconds: Int): Int =
        pending.count { barMillis(it, nowMillis, holdSeconds) <= 0 }

    /** How long until the first Undo of [pending] runs out (when the quiet count changes); null when none is on offer. */
    fun nextWindowEnd(pending: List<PendingSend>, nowMillis: Long, holdSeconds: Int): Long? =
        pending.map { barMillis(it, nowMillis, holdSeconds) }.filter { it in 1 until UNTIL_THE_CORE_SAYS }.minOrNull()

    /** [held] with [pending] in it once (a second announcement of the same draft replaces the first), in the order they leave. */
    fun withHeld(held: List<PendingSend>, pending: PendingSend): List<PendingSend> =
        (held.filterNot { it.draftId == pending.draftId } + pending).sortedBy { it.sendAt }
}

/** Starts drafts for every way into the compose screen. */
object DraftLauncher {
    /**
     * Asks the core for a draft of [kind] (it is stored at once) and returns its id. Throws what the core throws.
     * [timeZone] is the phone's zone, which the quote and the forward header carry the original's moment in.
     */
    suspend fun create(core: Core, kind: DraftKind, timeZone: String = TimeZone.getDefault().id): String =
        withContext(Dispatchers.IO) { core.newDraft(kind, timeZone).id }

    /** Throws the draft [id] away again; a failure is not worth more than a log line, so none is raised. */
    suspend fun discard(core: Core, id: String) {
        withContext(Dispatchers.IO) { runCatching { core.discardDraft(id) } }
    }
}
