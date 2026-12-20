package ovh.kweb.mail.ui.assistant.chat

import java.time.LocalDateTime
import java.time.format.DateTimeFormatter
import java.time.format.DateTimeParseException
import java.time.format.FormatStyle
import java.util.Locale
import ovh.kweb.mail.R
import ovh.kweb.mail.ui.UiMessage
import ovh.kweb.mail.ui.assistant.AssistantMessages
import ovh.kweb.mail.ui.assistant.AssistantRules.ChatGate
import ovh.kweb.mail.ui.filters.Json
import ovh.kweb.mail.ui.filters.RuleDraft
import ovh.kweb.mail.ui.filters.RuleModel
import uniffi.kweb_core.AiAbout
import uniffi.kweb_core.AiApplied
import uniffi.kweb_core.AiAutoResult
import uniffi.kweb_core.AiChange
import uniffi.kweb_core.AiEventFields
import uniffi.kweb_core.AiChatEnd
import uniffi.kweb_core.AiChatTurn
import uniffi.kweb_core.AiLink
import uniffi.kweb_core.AiMessageRef
import uniffi.kweb_core.AiProposal
import uniffi.kweb_core.AiRisk
import uniffi.kweb_core.AiSettings
import uniffi.kweb_core.AiStep
import uniffi.kweb_core.AiToolKind
import uniffi.kweb_core.EventInput
import uniffi.kweb_core.Exception as CoreException

/** Where an approval card stands. Nothing is done before [Applying], and that only follows the user's tap. */
sealed interface CardState {
    /** Waiting for the user: Approve or Don't. */
    data object Pending : CardState

    data object Applying : CardState

    /**
     * [automatically]: the core did it because the user switched automatic changes on, not on a tap. [draftId]: the
     * draft a draft card saved, which the row offers to open in Compose.
     */
    data class Applied(val canUndo: Boolean, val automatically: Boolean = false, val notice: String = "", val draftId: String? = null) : CardState

    data object Undoing : CardState

    data object Undone : CardState

    data object Declined : CardState

    /**
     * Doing it (or taking it back) failed. [canUndo]: something may have been done and can be taken back.
     * [canRetry]: the suggestion is still open in the core (an event that could not be saved).
     */
    data class Failed(val message: UiMessage, val canUndo: Boolean, val canRetry: Boolean = false) : CardState
}

/** A quiet line in the conversation that is not the assistant's text. */
sealed interface ChatNote {
    data class StepLimit(val steps: Int) : ChatNote

    data object SizeLimit : ChatNote

    /** The service takes no tools: the chat answers from the conversation only. */
    data object ToolsOff : ChatNote

    /** The core had dropped the conversation (the service or model changed): this is a new one. */
    data object Restarted : ChatNote

    /** The answer was empty and nothing came with it. */
    data object NoAnswer : ChatNote

    /** An earlier chat held with another service or model than the ones set now: the next message goes to the current ones. */
    data class HeldWith(val service: String, val model: String) : ChatNote
}

sealed interface ChatItem {
    data class Mine(val text: String) : ChatItem

    /** The assistant's text. [streaming]: still being written. [stopped]: the user stopped it here. */
    data class Theirs(val text: String, val streaming: Boolean = false, val stopped: Boolean = false) : ChatItem

    /** The tools used in a row, drawn as one group. */
    data class Steps(val lines: List<AiStep>) : ChatItem

    /**
     * A suggestion. [edited]: a draft card as the user edited it before approving (recipients only taken off, the
     * subject and text changed); the card shows it and Approve saves exactly it. Null: the suggestion as it came.
     */
    data class Card(
        val proposal: AiProposal,
        val state: CardState,
        val edited: AiChange.SaveDraft? = null,
        /** The core refused the user's edit of a draft card and kept the card open: what it said. */
        val editError: UiMessage? = null,
    ) : ChatItem

    /** Something the user may open by tapping; nothing opens by itself. */
    data class Chip(val link: AiLink) : ChatItem

    data class Notice(val note: ChatNote) : ChatItem
}

/**
 * What the chat screen shows. What the user is typing is not here: it lives in the view model as Compose state (a
 * text field fed through a flow loses the cursor).
 */
data class ChatState(
    /** Whether the chat may be used; null until the settings were read. */
    val gate: ChatGate? = null,
    /** The settings could not be read. */
    val settingsFailed: Boolean = false,
    /** The service the chat sends to, as the empty state names it. */
    val host: String = "",
    val items: List<ChatItem> = emptyList(),
    val running: Boolean = false,
    /** The run a Stop names; pieces for any other run are dropped. */
    val runId: String? = null,
    /** Where the items of the running send begin (its own message), to take them out again when it fails. */
    val runStart: Int = 0,
    val notice: UiMessage? = null,
    val toolsOff: Boolean = false,
    /** A reply draft is being made from a chip. */
    val draftBusy: Boolean = false,
    /** The conversation this chat was opened about (the chip "About: ..."), until it is removed or a new chat begins. */
    val about: AiAbout? = null,
    /** The settings let the chat suggest changes ("Ask first"); with them off there is nothing to make automatic. */
    val actionsOn: Boolean = true,
    /** Automatic changes are on for this chat (the user switched them on; the core holds the real flag). */
    val auto: Boolean = false,
)

/** Every decision of the chat screen. Plain Kotlin: nothing here needs Android or talks to the core. */
object ChatRules {
    // The core's own sentences this screen tells apart (core/src/assistant/mod.rs, core/src/ffi/ai_chat.rs).
    const val CANCELLED = "cancelled"
    const val BUSY = "the assistant is already working on something"
    const val OVER = "this conversation is over"

    /** More messages than this in one card and the list scrolls inside the card. */
    const val CARD_ROWS = 5

    // ---- the gate ----

    /** The mail list offers the chat when the assistant and the chat are on (the chat screen asks for the rest). */
    fun entryShown(settings: AiSettings?): Boolean = settings != null && settings.enabled && settings.allowChat

    // ---- following the newest message ----

    /**
     * Whether the list keeps following its end. Only the user's own scrolling changes it: reaching the end turns it
     * on, scrolling back (towards older text) turns it off. A list that grows under a still finger, or a scroll
     * forward that has not yet reached the end, leaves it as it was, so an answer that arrives is followed when the
     * user was at the bottom and is not when they had scrolled up to read.
     */
    fun followAfterScroll(scrolling: Boolean, atEnd: Boolean, scrolledBackward: Boolean, following: Boolean): Boolean = when {
        !scrolling -> following
        atEnd -> true
        scrolledBackward -> false
        else -> following
    }

    /** "Jump to latest" is offered when the user has left the end, or the list can still scroll forward, and it has something in it. */
    fun jumpOffered(following: Boolean, canScrollForward: Boolean, itemCount: Int): Boolean =
        itemCount > 0 && (!following || canScrollForward)

    // ---- earlier prompts ----

    /**
     * A picked earlier prompt goes into the field to be edited; it is never sent by the pick. A field that already
     * has text keeps it: the prompt is added on a new line.
     */
    fun pickedPrompt(current: String, prompt: String): String = if (current.isBlank()) prompt else current.trimEnd() + "\n" + prompt

    /** Send is offered for a text that is not blank, when the chat may be used and nothing is running. */
    fun canSend(gate: ChatGate?, running: Boolean, input: String): Boolean = gate == ChatGate.READY && !running && input.isNotBlank()

    // ---- one send ----

    /** The user's message goes into the list and the run [runId] begins. */
    fun sent(state: ChatState, text: String, runId: String): ChatState = state.copy(
        items = state.items + ChatItem.Mine(text),
        running = true,
        runId = runId,
        runStart = state.items.size,
        notice = null,
    )

    private fun isCurrent(state: ChatState, runId: String): Boolean = state.running && state.runId == runId

    private fun withoutInterim(items: List<ChatItem>): List<ChatItem> {
        val last = items.lastOrNull()
        return if (last is ChatItem.Theirs && last.streaming) items.dropLast(1) else items
    }

    /** The next piece of text of [runId]. A piece of an older run, or one after a Stop, is dropped. */
    fun piece(state: ChatState, runId: String, piece: String): ChatState {
        if (!isCurrent(state, runId) || piece.isEmpty()) return state
        val last = state.items.lastOrNull()
        val items = if (last is ChatItem.Theirs && last.streaming) {
            state.items.dropLast(1) + last.copy(text = last.text + piece)
        } else {
            state.items + ChatItem.Theirs(piece, streaming = true)
        }
        return state.copy(items = items)
    }

    /** A tool is about to be used: the text heard so far was interim and goes; the step joins the steps before it. */
    fun step(state: ChatState, runId: String, step: AiStep): ChatState {
        if (!isCurrent(state, runId)) return state
        val items = withoutInterim(state.items)
        val last = items.lastOrNull()
        return state.copy(
            items = if (last is ChatItem.Steps) items.dropLast(1) + ChatItem.Steps(last.lines + step) else items + ChatItem.Steps(listOf(step)),
        )
    }

    /**
     * The send is complete: the turn's text replaces what was heard, then come the things to open, the suggestions
     * (each waiting for the user) and a line that says why it ended, if not with an answer.
     */
    fun finished(state: ChatState, runId: String, turn: AiChatTurn): ChatState {
        if (!isCurrent(state, runId)) return state
        val items = withoutInterim(state.items).toMutableList()
        if (turn.text.isNotBlank()) items += ChatItem.Theirs(turn.text)
        turn.links.forEach { items += ChatItem.Chip(it) }
        val automatic = turn.automatic.associateBy { it.proposalId }
        turn.proposals.forEach { items += ChatItem.Card(it, cardAfterSend(automatic[it.id])) }
        when (turn.end) {
            AiChatEnd.ANSWERED -> if (turn.text.isBlank() && turn.links.isEmpty() && turn.proposals.isEmpty()) items += ChatItem.Notice(ChatNote.NoAnswer)
            AiChatEnd.STEP_LIMIT -> items += ChatItem.Notice(ChatNote.StepLimit(turn.steps.toInt()))
            AiChatEnd.SIZE_LIMIT -> items += ChatItem.Notice(ChatNote.SizeLimit)
        }
        // Said once, when it is first seen.
        if (turn.toolsOff && !state.toolsOff) items += ChatItem.Notice(ChatNote.ToolsOff)
        return state.copy(items = items, running = false, runId = null, toolsOff = state.toolsOff || turn.toolsOff)
    }

    /**
     * Where a new card stands: waiting, unless the core applied it by itself (done, with an Undo where there is one) or
     * tried to and could not (closed, failed) or left it for a tap (still waiting).
     */
    fun cardAfterSend(result: AiAutoResult?): CardState = when {
        result == null -> CardState.Pending
        result.applied -> CardState.Applied(result.canUndo, automatically = true)
        result.leftOpen -> CardState.Pending
        else -> CardState.Failed(UiMessage.Text(result.message), canUndo = true)
    }

    /**
     * Whether a waiting card offers "Accept, and accept the rest in this chat". The core sets [AiProposal.canAuto]
     * from its own allow-list (`changes::automatic`), so the UI and the core cannot differ; never offered while
     * automatic changes are already on.
     */
    fun canAcceptRest(card: ChatItem.Card, auto: Boolean): Boolean =
        !auto && card.state == CardState.Pending && card.proposal.canAuto

    /** The chip can be taken away until the first message went out: after it the text has been sent. */
    fun aboutRemovable(state: ChatState): Boolean = state.about != null && state.items.none { it is ChatItem.Mine }

    /** The user stopped the run: what came so far stays, marked as stopped, and whatever still arrives is dropped. */
    fun stopped(state: ChatState): ChatState {
        if (!state.running) return state
        val last = state.items.lastOrNull()
        val items = if (last is ChatItem.Theirs && last.streaming) {
            state.items.dropLast(1) + last.copy(streaming = false, stopped = true)
        } else {
            state.items + ChatItem.Theirs("", stopped = true)
        }
        return state.copy(items = items, running = false, runId = null)
    }

    /**
     * The send failed. The core left the conversation as it was before, so the items of this run (the user's message
     * too) go and [message] says why; the caller puts the text back into the input. A failure of an older or a
     * stopped run changes nothing.
     */
    fun failed(state: ChatState, runId: String, message: UiMessage): ChatState {
        if (!isCurrent(state, runId)) return state
        return state.copy(items = state.items.take(state.runStart), running = false, runId = null, notice = message)
    }

    /** A new chat: nothing of the old one stays. [restarted]: the core had dropped the old one, and the list says so. */
    fun cleared(state: ChatState, restarted: Boolean): ChatState = state.copy(
        items = if (restarted) listOf(ChatItem.Notice(ChatNote.Restarted)) else emptyList(),
        running = false,
        runId = null,
        runStart = 0,
        notice = null,
        toolsOff = false,
        draftBusy = false,
        about = null,
        auto = false,
    )

    /** An earlier chat opened again: its words are the list, with a note when it was held with another service or model. */
    fun resumed(state: ChatState, opened: uniffi.kweb_core.AiChatOpened): ChatState = state.copy(
        items = opened.messages.map { if (it.fromUser) ChatItem.Mine(it.text) else ChatItem.Theirs(it.text) } +
            (if (opened.serviceChanged) listOf(ChatItem.Notice(ChatNote.HeldWith(opened.service, opened.model))) else emptyList()),
        running = false,
        runId = null,
        runStart = 0,
        notice = null,
        toolsOff = false,
        draftBusy = false,
        about = null,
        auto = false,
    )

    // ---- errors ----

    enum class Failure { CANCELLED, BUSY, OVER, OTHER }

    /** Which of the core's refusals [error] is. */
    fun failure(error: Throwable): Failure {
        val words = (error as? CoreException.Invalid)?.msg ?: return Failure.OTHER
        return when (words) {
            CANCELLED -> Failure.CANCELLED
            BUSY -> Failure.BUSY
            OVER -> Failure.OVER
            else -> Failure.OTHER
        }
    }

    /** What to tell the user about [error]: the core's single slot is taken, or what the assistant's other screens say. */
    fun message(error: Throwable, fallback: Int = R.string.chat_failed): UiMessage =
        if (failure(error) == Failure.BUSY) UiMessage.Res(R.string.chat_busy) else AssistantMessages.of(error, fallback)

    // ---- the approval card ----

    /** "Approve" (or "Try again" on a suggestion that is still open): the next state, or null when the tap does nothing. */
    fun approve(state: CardState): CardState? = when {
        state == CardState.Pending -> CardState.Applying
        state is CardState.Failed && state.canRetry -> CardState.Applying
        else -> null
    }

    /** "Don't": only a waiting card (or one still open after a failure) can be declined. */
    fun decline(state: CardState): CardState? = when {
        state == CardState.Pending -> CardState.Declined
        state is CardState.Failed && state.canRetry -> CardState.Declined
        else -> null
    }

    fun applied(result: AiApplied): CardState = CardState.Applied(result.canUndo, notice = result.notice, draftId = result.draftId)

    /** "Open in Compose" on the row of a draft card that was saved: while it is saved and not taken back. */
    fun draftToOpen(state: CardState): String? = (state as? CardState.Applied)?.draftId

    // ---- a draft card the user edits ----

    /** What a card shows and what Approve does: the user's edit of a draft card, else the suggestion as it came. */
    fun shown(card: ChatItem.Card): AiChange = card.edited ?: card.proposal.change

    /** The longest subject and text the core takes (core/src/assistant/drafts.rs, tools.rs DRAFT_CHARS). */
    const val DRAFT_SUBJECT_CHARS = 300
    const val DRAFT_TEXT_CHARS = 12_000

    /**
     * An edit in progress: the addresses taken off ([removed], as the core compares them: trimmed, lower case) and the
     * subject and text as typed.
     */
    data class DraftEdit(val removed: Set<String>, val subject: String, val text: String)

    enum class DraftProblem { NO_TO, NO_SUBJECT, SUBJECT_TOO_LONG, NO_TEXT, TEXT_TOO_LONG }

    fun addressKey(email: String): String = email.trim().lowercase(Locale.ROOT)

    /** Editing starts from what the card shows now ([shown]), measured against the suggestion ([original]). */
    fun startEdit(original: AiChange.SaveDraft, shown: AiChange.SaveDraft): DraftEdit {
        val kept = (shown.to + shown.cc).map { addressKey(it.email) }.toSet()
        val removed = (original.to + original.cc).map { addressKey(it.email) }.filter { it !in kept }.toSet()
        return DraftEdit(removed, shown.subject, shown.text)
    }

    /** Takes [email] off the draft. Adding someone is done in Compose, never on the card. */
    fun remove(edit: DraftEdit, email: String): DraftEdit = edit.copy(removed = edit.removed + addressKey(email))

    /** The subject is one line: a line break or tab typed or pasted into it becomes a space. */
    fun oneLine(subject: String): String = subject.replace(Regex("[\r\n\t]"), " ")

    /** The recipients the edit keeps, in the suggestion's order, each in its own list. */
    fun kept(original: AiChange.SaveDraft, edit: DraftEdit): Pair<List<uniffi.kweb_core.AiRecipient>, List<uniffi.kweb_core.AiRecipient>> =
        original.to.filter { addressKey(it.email) !in edit.removed } to original.cc.filter { addressKey(it.email) !in edit.removed }

    /** What stops the edit from being kept, as the core would refuse it; null when it can be kept. */
    fun draftProblem(original: AiChange.SaveDraft, edit: DraftEdit): DraftProblem? {
        val subject = edit.subject.trim()
        val text = edit.text.trim()
        return when {
            kept(original, edit).first.isEmpty() -> DraftProblem.NO_TO
            subject.isEmpty() -> DraftProblem.NO_SUBJECT
            subject.codePointCount(0, subject.length) > DRAFT_SUBJECT_CHARS || subject.any { it.isISOControl() } -> DraftProblem.SUBJECT_TOO_LONG
            text.isEmpty() -> DraftProblem.NO_TEXT
            text.codePointCount(0, text.length) > DRAFT_TEXT_CHARS -> DraftProblem.TEXT_TOO_LONG
            else -> null
        }
    }

    /**
     * The draft as edited, trimmed the way the core trims it, so the card shows exactly what is saved; null when it is
     * the suggestion itself (nothing was changed) or when it cannot be kept.
     */
    fun edited(original: AiChange.SaveDraft, edit: DraftEdit): AiChange.SaveDraft? {
        if (draftProblem(original, edit) != null) return null
        val (to, cc) = kept(original, edit)
        val next = original.copy(to = to, cc = cc, subject = edit.subject.trim(), text = edit.text.trim())
        return if (next == original) null else next
    }

    /** What the core is given for an edited card: the kept addresses and the subject and text. */
    fun draftEdit(edited: AiChange.SaveDraft): uniffi.kweb_core.AiDraftEdit =
        uniffi.kweb_core.AiDraftEdit(edited.to.map { it.email }, edited.cc.map { it.email }, edited.subject, edited.text)

    /**
     * The card of [proposalId] shows [edited] from now on (null: the suggestion again). Only a draft card that still waits
     * for the user can be edited; anything else is left as it is.
     */
    fun withEdit(state: ChatState, proposalId: String, edited: AiChange.SaveDraft?): ChatState = state.copy(
        items = state.items.map {
            if (it is ChatItem.Card && it.proposal.id == proposalId && it.state == CardState.Pending && it.proposal.change is AiChange.SaveDraft) {
                it.copy(edited = edited?.takeIf { e -> e != it.proposal.change }, editError = null)
            } else {
                it
            }
        },
    )

    /**
     * Applying failed. A refusal (Invalid) happens before anything is done and closes the card. Otherwise a mail change
     * is closed by the core, which keeps an Undo for the part that was done; an event that could not be saved stays
     * open for another try.
     */
    fun applyFailed(change: AiChange, error: Throwable): CardState {
        val refused = error is CoreException.Invalid
        // An event, a filter, the away message, a label or a folder is one write: when it failed nothing was done.
        val single = change is AiChange.AddEvent || isSetting(change)
        // A new masked address whose answer was lost may have been made: the core closes its card, so no second try.
        val once = change is AiChange.CreateMaskedAddress
        // A delete whose answer was lost may have happened: the core keeps the task's copy, so Undo stays offered.
        val maybeDone = (change is AiChange.DeleteTask || change is AiChange.DeleteEvent || change is AiChange.DeleteContact || change is AiChange.ChangeContact) && !refused
        return CardState.Failed(
            message(error, R.string.chat_apply_failed),
            // Mail deleted for good has no Undo; mail marked not spam keeps none after a failure either.
            canUndo = !refused && (!single || maybeDone) && change !is AiChange.DeleteForever && change !is AiChange.NotSpam,
            canRetry = !refused && single && !once,
        )
    }

    /**
     * [card] after applying failed with [error]. The core leaves a draft card open when it refuses the user's edit (a refusal,
     * before anything is done), so an edited card goes back to waiting with the error shown and its edit kept; any other
     * card takes the state [applyFailed] says.
     */
    fun afterApplyFailure(card: ChatItem.Card, error: Throwable): ChatItem.Card {
        if (card.edited != null && error is CoreException.Invalid) {
            return card.copy(state = CardState.Pending, editError = message(error, R.string.chat_apply_failed))
        }
        return card.copy(state = applyFailed(shown(card), error), editError = null)
    }

    /** Whether a draft is still an ordinary draft (not sent, being sent, held or deleted): [ordinaryIds] are the ones the core lists. */
    fun draftStillOpenable(draftId: String, ordinaryIds: Collection<String>): Boolean = draftId in ordinaryIds

    /** "Undo": only where something was done that can be taken back. */
    fun undo(state: CardState): CardState? = when {
        state is CardState.Applied && state.canUndo -> CardState.Undoing
        state is CardState.Failed && state.canUndo -> CardState.Undoing
        else -> null
    }

    /** Taking it back failed. A refusal means there is nothing left to undo; anything else may be tried again. */
    fun undoFailed(error: Throwable): CardState = CardState.Failed(message(error, R.string.chat_undo_failed), canUndo = error !is CoreException.Invalid)

    /** Whether the card is still the full card with its list and buttons (afterwards it is one row). */
    fun isOpen(state: CardState): Boolean = state == CardState.Pending || state == CardState.Applying

    /** The items with the card of [proposalId] in [next]; unchanged when it is not there (a new chat began). */
    fun withCard(state: ChatState, proposalId: String, next: CardState): ChatState =
        state.copy(items = state.items.map { if (it is ChatItem.Card && it.proposal.id == proposalId) it.copy(state = next) else it })

    fun card(state: ChatState, proposalId: String): ChatItem.Card? =
        state.items.firstOrNull { it is ChatItem.Card && it.proposal.id == proposalId } as? ChatItem.Card

    // ---- what a card says ----

    enum class ChangeKind {
        ARCHIVE, MOVE, MARK_READ, MARK_UNREAD, STAR, UNSTAR, TAG, UNTAG, ADD_EVENT, ADD_TASK,
        ADD_FILTER, CHANGE_FILTER, FILTER_ON, FILTER_OFF, SET_AWAY, END_AWAY, NEW_LABEL, NEW_FOLDER,
        TASK_DONE, TASK_UNDONE, TASK_DUE, DELETE_TASK, CHANGE_EVENT, DELETE_EVENT,
        ANSWER_INVITATION, REPORT_SPAM, BLOCK_SENDER, UNSUBSCRIBE, MOVE_TO_TRASH,
        SAVE_DRAFT, ADD_CONTACT, CHANGE_CONTACT, DELETE_CONTACT,
        MARK_FOLDER_READ, NOT_SPAM, DELETE_FOREVER,
        RENAME_FOLDER, MOVE_FOLDER, DELETE_FOLDER, FOLDER_NOTIFY_ON, FOLDER_NOTIFY_OFF, DELETE_LABEL,
        MOVE_FILTER, REMOVE_FILTER,
        CANCEL_SCHEDULED, TRUST_SENDER, UNTRUST_SENDER,
        CHANGE_SENDER, NEW_MASKED, CHANGE_MASKED, DELETE_MASKED,
    }

    fun kind(change: AiChange): ChangeKind = when (change) {
        is AiChange.Archive -> ChangeKind.ARCHIVE
        is AiChange.Move -> ChangeKind.MOVE
        is AiChange.MarkRead -> if (change.read) ChangeKind.MARK_READ else ChangeKind.MARK_UNREAD
        is AiChange.Star -> if (change.on) ChangeKind.STAR else ChangeKind.UNSTAR
        is AiChange.Tag -> if (change.on) ChangeKind.TAG else ChangeKind.UNTAG
        is AiChange.AddEvent -> if (change.input.isTask) ChangeKind.ADD_TASK else ChangeKind.ADD_EVENT
        is AiChange.AddFilter -> ChangeKind.ADD_FILTER
        is AiChange.ChangeFilter -> ChangeKind.CHANGE_FILTER
        is AiChange.ToggleFilter -> if (change.on) ChangeKind.FILTER_ON else ChangeKind.FILTER_OFF
        is AiChange.SetAway -> ChangeKind.SET_AWAY
        is AiChange.EndAway -> ChangeKind.END_AWAY
        is AiChange.CreateLabel -> ChangeKind.NEW_LABEL
        is AiChange.CreateFolder -> ChangeKind.NEW_FOLDER
        is AiChange.TaskDone -> if (change.done) ChangeKind.TASK_DONE else ChangeKind.TASK_UNDONE
        is AiChange.TaskDue -> ChangeKind.TASK_DUE
        is AiChange.DeleteTask -> ChangeKind.DELETE_TASK
        is AiChange.ChangeEvent -> ChangeKind.CHANGE_EVENT
        is AiChange.DeleteEvent -> ChangeKind.DELETE_EVENT
        is AiChange.AnswerInvitation -> ChangeKind.ANSWER_INVITATION
        is AiChange.ReportSpam -> ChangeKind.REPORT_SPAM
        is AiChange.BlockSender -> ChangeKind.BLOCK_SENDER
        is AiChange.Unsubscribe -> ChangeKind.UNSUBSCRIBE
        is AiChange.MoveToTrash -> ChangeKind.MOVE_TO_TRASH
        is AiChange.SaveDraft -> ChangeKind.SAVE_DRAFT
        is AiChange.AddContact -> ChangeKind.ADD_CONTACT
        is AiChange.ChangeContact -> ChangeKind.CHANGE_CONTACT
        is AiChange.DeleteContact -> ChangeKind.DELETE_CONTACT
        is AiChange.MarkFolderRead -> ChangeKind.MARK_FOLDER_READ
        is AiChange.NotSpam -> ChangeKind.NOT_SPAM
        is AiChange.DeleteForever -> ChangeKind.DELETE_FOREVER
        is AiChange.RenameFolder -> ChangeKind.RENAME_FOLDER
        is AiChange.MoveFolder -> ChangeKind.MOVE_FOLDER
        is AiChange.DeleteFolder -> ChangeKind.DELETE_FOLDER
        is AiChange.FolderNotify -> if (change.on) ChangeKind.FOLDER_NOTIFY_ON else ChangeKind.FOLDER_NOTIFY_OFF
        is AiChange.DeleteLabel -> ChangeKind.DELETE_LABEL
        is AiChange.MoveFilter -> ChangeKind.MOVE_FILTER
        is AiChange.RemoveFilter -> ChangeKind.REMOVE_FILTER
        is AiChange.CancelScheduled -> ChangeKind.CANCEL_SCHEDULED
        is AiChange.TrustSender -> ChangeKind.TRUST_SENDER
        is AiChange.UntrustSender -> ChangeKind.UNTRUST_SENDER
        is AiChange.ChangeSendingAddress -> ChangeKind.CHANGE_SENDER
        is AiChange.CreateMaskedAddress -> ChangeKind.NEW_MASKED
        is AiChange.ChangeMaskedAddress -> ChangeKind.CHANGE_MASKED
        is AiChange.DeleteMaskedAddress -> ChangeKind.DELETE_MASKED
    }

    /** A change of the filters, the away message, or a new label or folder: shown as fields, never automatic. */
    fun isSetting(change: AiChange): Boolean = when (change) {
        is AiChange.AddFilter, is AiChange.ChangeFilter, is AiChange.ToggleFilter, is AiChange.SetAway, is AiChange.EndAway,
        is AiChange.CreateLabel, is AiChange.CreateFolder, is AiChange.TaskDone, is AiChange.TaskDue,
        is AiChange.DeleteTask, is AiChange.ChangeEvent, is AiChange.DeleteEvent, is AiChange.AnswerInvitation,
        is AiChange.BlockSender, is AiChange.Unsubscribe, is AiChange.SaveDraft, is AiChange.AddContact,
        is AiChange.ChangeContact, is AiChange.DeleteContact, is AiChange.MarkFolderRead, is AiChange.RenameFolder, is AiChange.MoveFolder,
        is AiChange.DeleteFolder, is AiChange.FolderNotify, is AiChange.DeleteLabel, is AiChange.MoveFilter,
        is AiChange.RemoveFilter, is AiChange.CancelScheduled, is AiChange.TrustSender,
        is AiChange.UntrustSender,
        is AiChange.ChangeSendingAddress, is AiChange.CreateMaskedAddress, is AiChange.ChangeMaskedAddress,
        is AiChange.DeleteMaskedAddress -> true
        else -> false
    }

    /** Every message the change touches, in the core's order; none for an event. */
    fun messages(change: AiChange): List<AiMessageRef> = when (change) {
        is AiChange.Archive -> change.messages
        is AiChange.Move -> change.messages
        is AiChange.MarkRead -> change.messages
        is AiChange.Star -> change.messages
        is AiChange.Tag -> change.messages
        is AiChange.ReportSpam -> change.messages
        is AiChange.MoveToTrash -> change.messages
        is AiChange.BlockSender -> change.messages
        is AiChange.Unsubscribe -> change.messages
        is AiChange.NotSpam -> change.messages
        is AiChange.DeleteForever -> change.messages
        is AiChange.TrustSender -> change.messages
        else -> emptyList()
    }

    /** The folder or label the change names, empty when it names none. */
    private fun target(change: AiChange): String = when (change) {
        is AiChange.Move -> change.mailboxName
        is AiChange.Tag -> change.labelName
        is AiChange.AddFilter -> rule(change.ruleJson)?.name.orEmpty()
        is AiChange.ChangeFilter -> rule(change.ruleJson)?.name.orEmpty()
        is AiChange.ToggleFilter -> rule(change.ruleJson)?.name.orEmpty()
        is AiChange.CreateLabel -> change.name
        is AiChange.CreateFolder -> change.name
        is AiChange.TaskDone -> change.title
        is AiChange.TaskDue -> change.title
        is AiChange.DeleteTask -> change.title
        is AiChange.ChangeEvent -> change.after.title
        is AiChange.DeleteEvent -> change.fields.title
        is AiChange.AnswerInvitation -> change.title
        is AiChange.BlockSender -> change.address
        is AiChange.SaveDraft -> change.subject
        is AiChange.AddContact -> change.fields.name.ifBlank { change.fields.email }
        is AiChange.ChangeContact -> change.before.name.ifBlank { change.before.email }
        is AiChange.DeleteContact -> change.fields.name.ifBlank { change.fields.email }
        is AiChange.MarkFolderRead -> change.mailboxName
        is AiChange.RenameFolder -> change.before
        is AiChange.MoveFolder -> change.name
        is AiChange.DeleteFolder -> change.name
        is AiChange.FolderNotify -> change.name
        is AiChange.DeleteLabel -> change.name
        is AiChange.MoveFilter -> rule(change.ruleJson)?.name.orEmpty()
        is AiChange.RemoveFilter -> rule(change.ruleJson)?.name.orEmpty()
        is AiChange.CancelScheduled -> change.subject
        is AiChange.TrustSender -> change.address
        is AiChange.UntrustSender -> change.address
        is AiChange.ChangeSendingAddress -> change.email
        is AiChange.CreateMaskedAddress -> change.description.ifBlank { change.forDomain }
        is AiChange.ChangeMaskedAddress -> change.email
        is AiChange.DeleteMaskedAddress -> change.email
        else -> ""
    }

    /** A rule of a card, read the way the filter editor reads it; null when it cannot be read. */
    fun rule(json: String): RuleDraft? = try {
        Json.obj(Json.parse(json))?.let { RuleModel.fromMap(it) }
    } catch (_: Json.ParseError) {
        null
    }

    // ---- the fields of a filter, away or new label or folder card ----

    enum class DetailField { NAME, STATE, NEW_STATE, ALSO, MATCH, CONDITION, ACTION, STOP, SPAM, PERIOD, BEFORE, SUBJECT, TEXT, FROM, UNTIL, IN, DUE, WHICH, WHEN, PLACE, NOTES, SENT_TO, ANSWER, SENDER, ANSWERS, TO, CC, MAIL, PHONE, POSITION, SIGNATURE, SITE }

    data class DetailLine(val field: DetailField, val value: String)

    /**
     * Every field of what a setting card would do, nothing shortened: a rule as the filter editor shows it (each
     * condition and each action on its own line), the away message's subject, text and dates, a new label's or
     * folder's name and place. A changed rule shows the new rule whole, then the old one in one line.
     */
    fun detailLines(change: AiChange, words: ChatWords, locale: Locale, zone: java.time.ZoneId): List<DetailLine> = buildList {
        when (change) {
            is AiChange.AddFilter -> rule(change.ruleJson)?.let { addAll(ruleLines(it, words, withState = false)) }
            is AiChange.ChangeFilter -> {
                rule(change.ruleJson)?.let { addAll(ruleLines(it, words, withState = false)) }
                rule(change.beforeJson)?.let { add(DetailLine(DetailField.BEFORE, RuleModel.summary(it, words.filterWords()))) }
            }
            is AiChange.ToggleFilter -> rule(change.ruleJson)?.let { addAll(ruleLines(it, words, withState = true)) }
            is AiChange.SetAway -> {
                val away = change.away
                if (away.subject.isNotBlank()) add(DetailLine(DetailField.SUBJECT, away.subject))
                add(DetailLine(DetailField.TEXT, away.text))
                add(DetailLine(DetailField.FROM, away.from?.let { moment(it, locale, zone) } ?: words.awayStart()))
                add(DetailLine(DetailField.UNTIL, away.until?.let { moment(it, locale, zone) } ?: words.awayEnd()))
            }
            is AiChange.EndAway -> {}
            is AiChange.CreateLabel -> add(DetailLine(DetailField.NAME, change.name))
            is AiChange.CreateFolder -> {
                add(DetailLine(DetailField.NAME, change.name))
                add(DetailLine(DetailField.IN, change.parentName.ifBlank { words.topLevel() }))
            }
            is AiChange.TaskDone -> {
                add(DetailLine(DetailField.NAME, change.title))
                add(DetailLine(DetailField.DUE, due(change.due, change.allDay, words, locale, change.zone)))
            }
            is AiChange.TaskDue -> {
                add(DetailLine(DetailField.NAME, change.title))
                add(DetailLine(DetailField.DUE, due(change.due, change.allDay, words, locale, change.zone)))
                add(DetailLine(DetailField.BEFORE, due(change.before, change.beforeAllDay, words, locale, change.zone)))
            }
            is AiChange.DeleteTask -> {
                add(DetailLine(DetailField.NAME, change.title))
                add(DetailLine(DetailField.DUE, due(change.due, change.allDay, words, locale, change.zone)))
                add(DetailLine(DetailField.IN, change.calendarName))
            }
            is AiChange.ChangeEvent -> {
                val (old, new) = change.before to change.after
                // A whole series moves its time of day only; the card says so.
                val seriesTime = change.series && old.start != new.start
                (if (seriesTime) words.wholeSeriesTime() else which(change.recurrenceId, change.series, words))
                    ?.let { add(DetailLine(DetailField.WHICH, it)) }
                add(DetailLine(DetailField.NAME, new.title))
                add(DetailLine(DetailField.WHEN, `when`(new, words, locale, change.zone)))
                if (new.location.isNotBlank()) add(DetailLine(DetailField.PLACE, new.location))
                if (new.description.isNotBlank()) add(DetailLine(DetailField.NOTES, new.description))
                add(DetailLine(DetailField.IN, change.calendarName))
                val was = buildList {
                    if (old.title != new.title) add(old.title)
                    if (old.start != new.start || old.durationSecs != new.durationSecs || old.allDay != new.allDay) add(`when`(old, words, locale, change.zone))
                    if (old.location != new.location) add(old.location.ifBlank { words.none() })
                    if (old.description != new.description) add(old.description.ifBlank { words.none() })
                }
                if (was.isNotEmpty()) add(DetailLine(DetailField.BEFORE, was.joinToString(" · ")))
                if (change.guestsTold && change.guests.isNotEmpty()) add(DetailLine(DetailField.SENT_TO, guestLine(change.guests, words)))
            }
            is AiChange.AnswerInvitation -> {
                add(DetailLine(DetailField.NAME, change.title))
                add(DetailLine(DetailField.WHEN, due(change.start, change.allDay, words, locale, change.zone)))
                add(DetailLine(DetailField.ANSWER, words.answer(change.answer)))
                add(DetailLine(DetailField.SENT_TO, change.organiser))
            }
            is AiChange.BlockSender -> {
                add(DetailLine(DetailField.SENDER, change.address))
                add(DetailLine(DetailField.ACTION, words.blockAction()))
                change.startsFilters?.let { add(DetailLine(DetailField.ALSO, words.filtersStart(it.toInt()))) }
            }
            is AiChange.Unsubscribe -> {
                change.oneClickHost?.let { add(DetailLine(DetailField.SENT_TO, words.unsubscribeRequest(it))) }
                change.mailTo?.let { add(DetailLine(DetailField.SENT_TO, words.unsubscribeMail(it))) }
                change.mailSubject?.let { add(DetailLine(DetailField.SUBJECT, it)) }
                change.mailBody?.takeIf { it.isNotBlank() }?.let { add(DetailLine(DetailField.TEXT, it)) }
            }
            is AiChange.DeleteEvent -> {
                which(change.recurrenceId, change.series, words)?.let { add(DetailLine(DetailField.WHICH, it)) }
                add(DetailLine(DetailField.NAME, change.fields.title))
                add(DetailLine(DetailField.WHEN, `when`(change.fields, words, locale, change.zone)))
                if (change.fields.location.isNotBlank()) add(DetailLine(DetailField.PLACE, change.fields.location))
                add(DetailLine(DetailField.IN, change.calendarName))
                // Only the organiser's cancellation goes to the guests; an invitation tells nobody.
                if (change.role == uniffi.kweb_core.DeleteRole.ORGANISER && change.guests.isNotEmpty()) {
                    add(DetailLine(DetailField.SENT_TO, guestLine(change.guests, words)))
                }
            }
            is AiChange.SaveDraft -> {
                change.replyTo?.let { add(DetailLine(DetailField.ANSWERS, "${it.subject} · ${it.from}")) }
                change.to.forEach { add(DetailLine(DetailField.TO, recipient(it, words))) }
                change.cc.forEach { add(DetailLine(DetailField.CC, recipient(it, words))) }
                add(DetailLine(DetailField.SUBJECT, change.subject))
                add(DetailLine(DetailField.TEXT, change.text))
            }
            is AiChange.AddContact -> {
                addAll(contactLines(change.fields))
                add(DetailLine(DetailField.IN, change.bookName))
                change.fromMessage?.let { add(DetailLine(DetailField.SENDER, it.from)) }
            }
            is AiChange.ChangeContact -> {
                addAll(contactLines(change.after))
                add(DetailLine(DetailField.IN, change.bookName))
                val (old, new) = change.before to change.after
                val was = buildList {
                    if (old.name != new.name) add(old.name.ifBlank { words.none() })
                    if (old.email != new.email) add(old.email.ifBlank { words.none() })
                    if (old.phone != new.phone) add(old.phone.ifBlank { words.none() })
                    if (old.note != new.note) add(old.note.ifBlank { words.none() })
                }
                if (was.isNotEmpty()) add(DetailLine(DetailField.BEFORE, was.joinToString(" · ")))
            }
            is AiChange.DeleteContact -> {
                addAll(contactLines(change.fields))
                add(DetailLine(DetailField.IN, change.bookName))
            }
            is AiChange.MarkFolderRead -> {
                add(DetailLine(DetailField.IN, change.mailboxName))
                add(DetailLine(DetailField.STATE, words.folderUnread(change.unread.toInt())))
            }
            is AiChange.RenameFolder -> {
                add(DetailLine(DetailField.NAME, change.name))
                add(DetailLine(DetailField.BEFORE, change.before))
                add(DetailLine(DetailField.IN, change.parentName.ifBlank { words.topLevel() }))
            }
            is AiChange.MoveFolder -> {
                add(DetailLine(DetailField.NAME, change.name))
                add(DetailLine(DetailField.IN, change.parentName.ifBlank { words.topLevel() }))
                add(DetailLine(DetailField.BEFORE, change.fromParentName.ifBlank { words.topLevel() }))
            }
            is AiChange.DeleteFolder -> {
                add(DetailLine(DetailField.NAME, change.name))
                add(DetailLine(DetailField.IN, change.parentName.ifBlank { words.topLevel() }))
            }
            is AiChange.FolderNotify -> {
                add(DetailLine(DetailField.NAME, change.name))
                add(DetailLine(DetailField.NEW_STATE, words.ruleState(change.on)))
            }
            is AiChange.DeleteLabel -> add(DetailLine(DetailField.NAME, change.name))
            is AiChange.MoveFilter -> {
                rule(change.ruleJson)?.let { addAll(ruleLines(it, words, withState = true)) }
                add(DetailLine(DetailField.POSITION, words.rulePosition(change.position.toInt(), change.order.size)))
                add(DetailLine(DetailField.BEFORE, words.rulePosition(change.from.toInt(), change.order.size)))
            }
            is AiChange.RemoveFilter -> rule(change.ruleJson)?.let { addAll(ruleLines(it, words, withState = true)) }
            is AiChange.CancelScheduled -> {
                add(DetailLine(DetailField.SUBJECT, change.subject.ifBlank { words.none() }))
                change.to.forEach { add(DetailLine(DetailField.TO, it)) }
                add(DetailLine(DetailField.WHEN, moment(change.sendAt, locale, zone)))
            }
            is AiChange.TrustSender -> {
                add(DetailLine(DetailField.SENDER, change.address))
                add(DetailLine(DetailField.ACTION, words.trustAction()))
            }
            is AiChange.UntrustSender -> {
                add(DetailLine(DetailField.SENDER, change.address))
                add(DetailLine(DetailField.ACTION, words.untrustAction()))
            }
            is AiChange.ChangeSendingAddress -> {
                val (old, new) = change.before to change.after
                add(DetailLine(DetailField.MAIL, change.email))
                add(DetailLine(DetailField.NAME, new.name.ifBlank { words.none() }))
                add(DetailLine(DetailField.ANSWERS, new.replyTo.ifBlank { words.none() }))
                add(DetailLine(DetailField.SIGNATURE, new.signature.ifBlank { words.none() }))
                val was = buildList {
                    if (old.name != new.name) add(old.name.ifBlank { words.none() })
                    if (old.replyTo != new.replyTo) add(old.replyTo.ifBlank { words.none() })
                    if (old.signature != new.signature) add(old.signature.ifBlank { words.none() })
                }
                if (was.isNotEmpty()) add(DetailLine(DetailField.BEFORE, was.joinToString(" · ")))
            }
            is AiChange.CreateMaskedAddress -> {
                if (change.description.isNotBlank()) add(DetailLine(DetailField.NOTES, change.description))
                if (change.forDomain.isNotBlank()) add(DetailLine(DetailField.SITE, change.forDomain))
            }
            is AiChange.ChangeMaskedAddress -> {
                val (old, new) = change.before to change.after
                add(DetailLine(DetailField.MAIL, change.email))
                add(DetailLine(DetailField.NOTES, new.description.ifBlank { words.none() }))
                add(DetailLine(DetailField.NEW_STATE, words.ruleState(new.enabled)))
                val was = buildList {
                    if (old.description != new.description) add(old.description.ifBlank { words.none() })
                    if (old.enabled != new.enabled) add(words.ruleState(old.enabled))
                }
                if (was.isNotEmpty()) add(DetailLine(DetailField.BEFORE, was.joinToString(" · ")))
            }
            is AiChange.DeleteMaskedAddress -> {
                add(DetailLine(DetailField.MAIL, change.email))
                if (change.fields.description.isNotBlank()) add(DetailLine(DetailField.NOTES, change.fields.description))
                if (change.forDomain.isNotBlank()) add(DetailLine(DetailField.SITE, change.forDomain))
                add(DetailLine(DetailField.STATE, words.ruleState(change.fields.enabled)))
            }
            else -> {}
        }
    }

    /** A recipient of a draft; one the core does not know from the conversation, the contacts or the user is flagged. */
    fun recipient(r: uniffi.kweb_core.AiRecipient, words: ChatWords): String {
        val shown = if (r.name.isBlank()) r.email else "${r.name} <${r.email}>"
        return if (r.known) shown else words.unknownAddress(shown)
    }

    private fun contactLines(f: uniffi.kweb_core.AiContactFields): List<DetailLine> = buildList {
        if (f.name.isNotBlank()) add(DetailLine(DetailField.NAME, f.name))
        if (f.email.isNotBlank()) add(DetailLine(DetailField.MAIL, f.email))
        if (f.phone.isNotBlank()) add(DetailLine(DetailField.PHONE, f.phone))
        if (f.note.isNotBlank()) add(DetailLine(DetailField.NOTES, f.note))
    }

    /** Whether a draft card names an address nobody on the conversation, in the contacts or of the user has. */
    fun hasUnknown(change: AiChange): Boolean = change is AiChange.SaveDraft && (change.to + change.cc).any { !it.known }

    private fun ruleLines(rule: RuleDraft, words: ChatWords, withState: Boolean): List<DetailLine> = buildList {
        val fw = words.filterWords()
        add(DetailLine(DetailField.NAME, rule.name))
        if (withState) add(DetailLine(DetailField.STATE, words.ruleState(rule.enabled)))
        if (rule.conditions.size > 1) add(DetailLine(DetailField.MATCH, words.ruleMatch(rule.matchAll)))
        rule.conditions.forEach { add(DetailLine(DetailField.CONDITION, RuleModel.conditionText(it, fw))) }
        rule.actions.forEach { add(DetailLine(DetailField.ACTION, RuleModel.actionText(it, fw))) }
        if (rule.stop) add(DetailLine(DetailField.STOP, words.repeats()))
        if (rule.includeSpam) add(DetailLine(DetailField.SPAM, words.repeats()))
        if (rule.periodOn) add(DetailLine(DetailField.PERIOD, listOf(rule.from, rule.until).filter { it.isNotBlank() }.joinToString(" – ")))
    }

    /**
     * A task's due time as the core gives it (local, `2026-11-18T17:00:00`), a date only when [allDay]; none: "No due
     * date". [zone] is the task's own time zone when it is not the phone's: it is named after a time of day.
     */
    fun due(start: String, allDay: Boolean, words: ChatWords, locale: Locale, zone: String? = null): String {
        if (start.isBlank()) return words.noDue()
        val at = try {
            java.time.LocalDateTime.parse(start)
        } catch (_: java.time.format.DateTimeParseException) {
            return start
        }
        return if (allDay) {
            DateTimeFormatter.ofLocalizedDate(FormatStyle.FULL).withLocale(locale).format(at.toLocalDate())
        } else {
            val time = DateTimeFormatter.ofLocalizedDateTime(FormatStyle.FULL, FormatStyle.SHORT).withLocale(locale).format(at)
            if (zone.isNullOrBlank()) time else words.inZone(time, zone)
        }
    }

    /** "This occurrence only" or "The whole series" for a repeating event; null for a single one. */
    private fun which(recurrenceId: String?, series: Boolean, words: ChatWords): String? = when {
        recurrenceId != null -> words.oneOccurrence()
        series -> words.wholeSeries()
        else -> null
    }

    /** When an event is: its start (a date for all day) and its length (days for all day). */
    fun `when`(fields: AiEventFields, words: ChatWords, locale: Locale, zone: String?): String {
        val start = due(fields.start, fields.allDay, words, locale, zone)
        return when {
            fields.durationSecs == 0uL -> start
            fields.allDay -> words.lastingDays(start, (fields.durationSecs / 86_400uL).toInt().coerceAtLeast(1))
            else -> words.lasting(start, (fields.durationSecs / 60uL).toInt())
        }
    }

    /** The guests on one line: each on one line itself, the first [GUESTS_SHOWN], then "and N more". */
    fun guestLine(guests: List<String>, words: ChatWords): String {
        val shown = guests.take(GUESTS_SHOWN).map { it.replace(Regex("\\s+"), " ").trim().take(120) }
        val rest = guests.size - shown.size
        return if (rest > 0) words.andMore(shown.joinToString(", "), rest) else shown.joinToString(", ")
    }

    private const val GUESTS_SHOWN = 10

    /** After an Undo: a change of a meeting the guests heard about is told to them again. */
    fun undoneTellsGuests(change: AiChange): Boolean = change is AiChange.ChangeEvent && change.guestsTold

    private fun moment(at: Long, locale: Locale, zone: java.time.ZoneId): String =
        DateTimeFormatter.ofLocalizedDateTime(FormatStyle.FULL, FormatStyle.SHORT).withLocale(locale)
            .format(java.time.Instant.ofEpochSecond(at).atZone(zone))


    /** "Archive 3 messages?", "Move 2 messages to Bills?", "Add this event?". */
    fun title(change: AiChange, words: ChatWords): String = words.title(kind(change), messages(change).size, target(change))

    /** "Archived 3 messages": the row a card becomes once it was done. */
    fun doneLine(change: AiChange, words: ChatWords): String =
        words.done(kind(change), messages(change).size, target(change), if (change is AiChange.RenameFolder) change.name else "")

    /** The warning line of a change the core classed as Confirm (many messages at once); none otherwise. */
    fun warning(proposal: AiProposal, words: ChatWords): String? = when {
        hasUnknown(proposal.change) -> words.unknownWarning()
        proposal.risk != AiRisk.CONFIRM -> null
        proposal.change is AiChange.DeleteTask -> words.deleteTaskWarning()
        proposal.change is AiChange.DeleteContact -> words.deleteContactWarning()
        proposal.change is AiChange.ChangeSendingAddress -> words.signatureWarning()
        proposal.change is AiChange.CreateMaskedAddress -> words.newMaskedWarning()
        proposal.change is AiChange.DeleteMaskedAddress -> words.deleteMaskedWarning()
        // Switching an address off is the one change of a masked address that asks first.
        proposal.change is AiChange.ChangeMaskedAddress -> words.maskedOffWarning()
        proposal.change is AiChange.AnswerInvitation -> words.replyWarning((proposal.change as AiChange.AnswerInvitation).organiser)
        proposal.change is AiChange.ReportSpam -> words.spamWarning(messages(proposal.change).size)
        proposal.change is AiChange.BlockSender -> words.blockWarning((proposal.change as AiChange.BlockSender).address)
        proposal.change is AiChange.Unsubscribe -> words.unsubscribeWarning()
        proposal.change is AiChange.MoveToTrash -> words.trashWarning(messages(proposal.change).size)
        proposal.change is AiChange.NotSpam -> words.notSpamWarning(messages(proposal.change).size)
        proposal.change is AiChange.DeleteForever -> words.deleteForeverWarning(messages(proposal.change).size)
        proposal.change is AiChange.MarkFolderRead -> words.markFolderWarning()
        proposal.change is AiChange.DeleteEvent -> words.deleteEventWarning((proposal.change as AiChange.DeleteEvent).role)
        proposal.change is AiChange.ChangeEvent -> words.guestsUpdateWarning()
        proposal.change is AiChange.SetAway -> words.awayWarning()
        proposal.change is AiChange.DeleteFolder -> words.deleteFolderWarning()
        proposal.change is AiChange.DeleteLabel -> words.deleteLabelWarning()
        proposal.change is AiChange.RemoveFilter -> words.removeFilterWarning()
        proposal.change is AiChange.CancelScheduled -> words.cancelScheduledWarning()
        proposal.change is AiChange.TrustSender -> words.trustWarning((proposal.change as AiChange.TrustSender).address)
        isSetting(proposal.change) -> words.ruleWarning()
        else -> words.warning(messages(proposal.change).size)
    }

    /** Approve is offered only for a card that can be shown whole: a rule that cannot be read is not approved blind. */
    fun canApprove(change: AiChange): Boolean = when (change) {
        is AiChange.AddFilter -> rule(change.ruleJson) != null
        is AiChange.ChangeFilter -> rule(change.ruleJson) != null && rule(change.beforeJson) != null
        is AiChange.ToggleFilter -> rule(change.ruleJson) != null
        is AiChange.MoveFilter -> rule(change.ruleJson) != null
        is AiChange.RemoveFilter -> rule(change.ruleJson) != null
        else -> true
    }

    /** Whether the message list scrolls inside the card. */
    fun scrollsInside(count: Int): Boolean = count > CARD_ROWS

    // ---- the fields of an event ----

    enum class EventField { TITLE, WHEN, DUE, CALENDAR, PLACE, DESCRIPTION, REMINDERS, REPEATS }

    data class EventLine(val field: EventField, val value: String)

    /**
     * Every field of the entry a card would add, in the order it is read; a field that is empty has no line. Its
     * reminders and how it repeats ("Every 2 weeks on Mon, Fri, until …") are shown whole: the card is the record.
     */
    fun eventLines(input: EventInput, calendarName: String, locale: Locale, phoneZone: String, words: ChatWords): List<EventLine> = buildList {
        add(EventLine(EventField.TITLE, input.title))
        add(EventLine(if (input.isTask) EventField.DUE else EventField.WHEN, eventWhen(input, locale, phoneZone, words)))
        add(EventLine(EventField.CALENDAR, calendarName))
        if (input.location.isNotBlank()) add(EventLine(EventField.PLACE, input.location))
        if (input.description.isNotBlank()) add(EventLine(EventField.DESCRIPTION, input.description))
        if (input.alertMinutes.isNotEmpty()) add(EventLine(EventField.REMINDERS, input.alertMinutes.joinToString { words.reminder(it.toInt()) }))
        input.repeat?.let { add(EventLine(EventField.REPEATS, words.repeatRule(it, locale))) }
    }

    /**
     * Day and time of the entry: the day alone ("…, all day") or the days from first to last for an all-day entry, the
     * day and the time for a task, the day with start and end otherwise; a zone other than the phone's is named. A
     * start that cannot be read is shown as it is.
     */
    fun eventWhen(input: EventInput, locale: Locale, phoneZone: String, words: ChatWords): String {
        val start = try {
            LocalDateTime.parse(input.start)
        } catch (_: DateTimeParseException) {
            return input.start
        }
        val day = DateTimeFormatter.ofLocalizedDate(FormatStyle.FULL).withLocale(locale)
        val time = DateTimeFormatter.ofLocalizedTime(FormatStyle.SHORT).withLocale(locale)
        if (input.allDay) {
            val days = (input.durationSecs.toLong() / SECONDS_PER_DAY).coerceAtLeast(1)
            val first = day.format(start)
            return words.allDay(if (days > 1 && !input.isTask) "$first – ${day.format(start.plusDays(days - 1))}" else first)
        }
        val begin = "${day.format(start)}, ${time.format(start)}"
        val length = input.durationSecs.toLong()
        val text = if (input.isTask || length <= 0) {
            begin
        } else {
            val end = start.plusSeconds(length)
            if (end.toLocalDate() == start.toLocalDate()) "$begin – ${time.format(end)}" else "$begin – ${day.format(end)}, ${time.format(end)}"
        }
        val zone = input.timeZone
        return if (zone != null && zone != phoneZone) words.inZone(text, zone) else text
    }

    private const val SECONDS_PER_DAY = 86_400L

    // ---- steps ----

    enum class StepKind { SEARCH, LIST, READ_MESSAGE, READ_THREAD, FOLDERS, LABELS, EVENTS, EVENT, OPEN, DRAFT, SUGGEST, FILTERS, AWAY, CONTACTS, SCHEDULED, PICTURES, ADDRESSES, OTHER }

    /** What kind of line a tool gets. A tool this screen has no words for (one the core gains later) is "Working". */
    @Suppress("REDUNDANT_ELSE_IN_WHEN")
    fun stepKind(tool: AiToolKind): StepKind = when (tool) {
        AiToolKind.SEARCH_MAIL -> StepKind.SEARCH
        AiToolKind.LIST_MESSAGES, AiToolKind.LIST_TASKS -> StepKind.LIST
        AiToolKind.READ_MESSAGE -> StepKind.READ_MESSAGE
        AiToolKind.READ_THREAD -> StepKind.READ_THREAD
        AiToolKind.LIST_FOLDERS -> StepKind.FOLDERS
        AiToolKind.LIST_LABELS -> StepKind.LABELS
        AiToolKind.LIST_EVENTS, AiToolKind.FIND_FREE_TIME -> StepKind.EVENTS
        AiToolKind.READ_EVENT -> StepKind.EVENT
        AiToolKind.OPEN_MESSAGE -> StepKind.OPEN
        AiToolKind.DRAFT_REPLY -> StepKind.DRAFT
        AiToolKind.ARCHIVE, AiToolKind.MOVE, AiToolKind.MARK, AiToolKind.TAG, AiToolKind.ADD_EVENT, AiToolKind.ADD_TASK,
        AiToolKind.ADD_FILTER, AiToolKind.CHANGE_FILTER, AiToolKind.TOGGLE_FILTER, AiToolKind.SET_AWAY, AiToolKind.END_AWAY,
        AiToolKind.CREATE_LABEL, AiToolKind.CREATE_FOLDER, AiToolKind.MARK_TASK, AiToolKind.CHANGE_TASK_DUE,
        AiToolKind.DELETE_TASK, AiToolKind.CHANGE_EVENT, AiToolKind.DELETE_EVENT, AiToolKind.ANSWER_INVITATION,
        AiToolKind.REPORT_SPAM, AiToolKind.BLOCK_SENDER, AiToolKind.UNSUBSCRIBE, AiToolKind.MOVE_TO_TRASH,
        AiToolKind.SAVE_DRAFT, AiToolKind.ADD_CONTACT, AiToolKind.CHANGE_CONTACT, AiToolKind.DELETE_CONTACT,
        AiToolKind.MARK_FOLDER_READ, AiToolKind.NOT_SPAM, AiToolKind.DELETE_FOREVER -> StepKind.SUGGEST
        AiToolKind.RENAME_FOLDER, AiToolKind.MOVE_FOLDER, AiToolKind.DELETE_FOLDER, AiToolKind.FOLDER_NOTIFICATIONS,
        AiToolKind.DELETE_LABEL, AiToolKind.MOVE_FILTER, AiToolKind.REMOVE_FILTER -> StepKind.SUGGEST
        AiToolKind.CANCEL_SCHEDULED, AiToolKind.TRUST_SENDER, AiToolKind.UNTRUST_SENDER -> StepKind.SUGGEST
        AiToolKind.CHANGE_SENDING_ADDRESS, AiToolKind.CREATE_MASKED_ADDRESS, AiToolKind.CHANGE_MASKED_ADDRESS,
        AiToolKind.DELETE_MASKED_ADDRESS -> StepKind.SUGGEST
        AiToolKind.LIST_SENDING_ADDRESSES, AiToolKind.LIST_MASKED_ADDRESSES -> StepKind.ADDRESSES
        AiToolKind.FIND_CONTACTS -> StepKind.CONTACTS
        AiToolKind.LIST_SCHEDULED -> StepKind.SCHEDULED
        AiToolKind.LIST_TRUSTED_SENDERS -> StepKind.PICTURES
        AiToolKind.LIST_FILTERS -> StepKind.FILTERS
        AiToolKind.READ_AWAY -> StepKind.AWAY
        else -> StepKind.OTHER
    }

    /** "Searching mail: invoice", or the words alone when the step has no detail. The detail is one line. */
    fun stepLine(step: AiStep, words: ChatWords): String {
        val line = words.step(stepKind(step.tool))
        val detail = step.detail.replace('\n', ' ').trim()
        return if (detail.isEmpty()) line else words.stepWithDetail(line, detail)
    }

    // ---- layout ----

    /**
     * The place of the item at [index] among the things to open that follow each other (they are one group): its
     * index in the run and the run's length. An item that is no chip is alone.
     */
    fun chipRun(items: List<ChatItem>, index: Int): Pair<Int, Int> {
        if (items.getOrNull(index) !is ChatItem.Chip) return 0 to 1
        var first = index
        while (first > 0 && items[first - 1] is ChatItem.Chip) first--
        var last = index
        while (last < items.lastIndex && items[last + 1] is ChatItem.Chip) last++
        return (index - first) to (last - first + 1)
    }
}
