package ovh.kweb.mail.ui.assistant.chat

import java.time.LocalDateTime
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import java.util.Locale
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import ovh.kweb.mail.R
import ovh.kweb.mail.ui.UiMessage
import ovh.kweb.mail.ui.assistant.AssistantRules
import ovh.kweb.mail.ui.assistant.AssistantRules.ChatGate as Gate
import ovh.kweb.mail.ui.assistant.chat.ChatRules.ChangeKind
import ovh.kweb.mail.ui.assistant.chat.ChatRules.EventField
import ovh.kweb.mail.ui.assistant.chat.ChatRules.StepKind
import uniffi.kweb_core.AiActionMode
import uniffi.kweb_core.AiApplied
import uniffi.kweb_core.AiAutoResult
import uniffi.kweb_core.AiAbout
import uniffi.kweb_core.AiChange
import uniffi.kweb_core.AiChatEnd
import uniffi.kweb_core.AiChatTurn
import uniffi.kweb_core.AiContextSize
import uniffi.kweb_core.AiEffort
import uniffi.kweb_core.AiLink
import uniffi.kweb_core.AiMessageRef
import uniffi.kweb_core.AiProposal
import uniffi.kweb_core.AiRisk
import uniffi.kweb_core.AiSettings
import uniffi.kweb_core.AiStep
import uniffi.kweb_core.AiToolKind
import uniffi.kweb_core.AwayMessage
import uniffi.kweb_core.EventInput
import ovh.kweb.mail.ui.filters.FilterWords
import ovh.kweb.mail.ui.assistant.chat.ChatRules.DetailField
import ovh.kweb.mail.ui.assistant.chat.ChatRules.DetailLine
import uniffi.kweb_core.Exception as CoreException

class ChatRulesTest {
    /** English words, as the resources have them. */
    private object Words : ChatWords {
        private fun messages(count: Int) = if (count == 1) "1 message" else "$count messages"

        override fun step(kind: StepKind) = when (kind) {
            StepKind.SEARCH -> "Searching mail"
            StepKind.READ_MESSAGE -> "Reading a message"
            StepKind.SUGGEST -> "Preparing a suggestion"
            StepKind.OTHER -> "Working"
            else -> kind.name
        }

        override fun stepWithDetail(line: String, detail: String) = "$line: $detail"

        override fun title(kind: ChangeKind, count: Int, target: String) = when (kind) {
            ChangeKind.ARCHIVE -> "Archive ${messages(count)}?"
            ChangeKind.MOVE -> "Move ${messages(count)} to $target?"
            ChangeKind.MARK_READ -> "Mark ${messages(count)} as read?"
            ChangeKind.MARK_UNREAD -> "Mark ${messages(count)} as unread?"
            ChangeKind.STAR -> "Star ${messages(count)}?"
            ChangeKind.UNSTAR -> "Remove the star from ${messages(count)}?"
            ChangeKind.TAG -> "Tag ${messages(count)} with $target?"
            ChangeKind.UNTAG -> "Remove $target from ${messages(count)}?"
            ChangeKind.ADD_EVENT -> "Add this event?"
            ChangeKind.ADD_TASK -> "Add this task?"
            ChangeKind.ADD_FILTER -> "Add the filter rule “$target”?"
            ChangeKind.FILTER_OFF -> "Switch off the filter rule “$target”?"
            ChangeKind.SET_AWAY -> "Switch on the away message?"
            ChangeKind.NEW_FOLDER -> "Create the folder “$target”?"
            else -> "$kind $target?"
        }

        override fun done(kind: ChangeKind, count: Int, target: String, second: String) = when (kind) {
            ChangeKind.ARCHIVE -> "Archived ${messages(count)}"
            ChangeKind.MOVE -> "Moved ${messages(count)} to $target"
            ChangeKind.ADD_EVENT -> "Added the event"
            ChangeKind.RENAME_FOLDER -> "Renamed the folder “$target” to “$second”"
            else -> "$kind $count $target"
        }

        override fun warning(count: Int) = "This changes ${messages(count)} at once."

        override fun allDay(day: String) = "$day, all day"

        override fun inZone(time: String, zone: String) = "$time ($zone)"

        override fun reminder(minutes: Int) = "$minutes minutes before"

        override fun repeats() = "Yes"

        override fun repeatRule(rule: uniffi.kweb_core.RepeatRule, locale: Locale) =
            "every ${rule.interval} ${rule.frequency}" + rule.byDay.joinToString("") { " $it" } + (rule.until?.let { " until $it" } ?: "") + (rule.count?.let { " $it times" } ?: "")

        override fun filterWords() = FilterWords(
            field = { f, header -> if (header.isNotBlank()) "$f($header)" else f },
            comparator = { it },
            action = { it },
            and = " and ",
            or = " or ",
            more = { "+$it" },
            arrow = "->",
            anyMail = "any mail",
            noActions = "nothing",
        )

        override fun ruleMatch(all: Boolean) = if (all) "All conditions" else "Any condition"

        override fun ruleState(on: Boolean) = if (on) "On" else "Off"

        override fun awayStart() = "Now"

        override fun awayEnd() = "Until switched off"

        override fun topLevel() = "Top level"

        override fun awayWarning() = "Sent to everyone"

        override fun ruleWarning() = "Wide rule"
        override fun noDue() = "No due date"
        override fun deleteTaskWarning() = "Deletes the task"
        override fun deleteEventWarning(role: uniffi.kweb_core.DeleteRole) = "Deletes ($role)"
        override fun guestsUpdateWarning() = "Guests get an update"
        override fun oneOccurrence() = "This occurrence only"
        override fun wholeSeries() = "The whole series"
        override fun lasting(start: String, minutes: Int) = "$start, $minutes min"
        override fun none() = "(none)"
        override fun wholeSeriesTime() = "Series time"
        override fun lastingDays(start: String, days: Int) = "$start, $days days"
        override fun andMore(list: String, more: Int) = "$list and $more more"
        override fun answer(status: String) = "answer:$status"
        override fun blockAction() = "to Trash"
        override fun unsubscribeRequest(host: String) = "request to $host"
        override fun unsubscribeMail(address: String) = "mail to $address"
        override fun replyWarning(organiser: String) = "reply to $organiser"
        override fun spamWarning(count: Int) = "spam $count"
        override fun blockWarning(address: String) = "block $address"
        override fun unsubscribeWarning() = "leaves the list"
        override fun trashWarning(count: Int) = "trash $count"
        override fun deleteContactWarning() = "delete contact"
        override fun unknownAddress(address: String) = "$address (unknown)"
        override fun rulePosition(at: Int, of: Int) = "$at of $of"
        override fun deleteFolderWarning() = "delete folder"
        override fun deleteLabelWarning() = "delete label"
        override fun removeFilterWarning() = "remove rule"
        override fun unknownWarning() = "unknown"
        override fun filtersStart(rules: Int) = "filters on, $rules rules"
        override fun folderUnread(count: Int) = "$count unread"
        override fun markFolderWarning() = "whole folder"
        override fun notSpamWarning(count: Int) = "not spam $count"
        override fun deleteForeverWarning(count: Int) = "for good $count"
        override fun trustAction() = "pictures load"
        override fun untrustAction() = "pictures wait"
        override fun trustWarning(address: String) = "trust $address"
        override fun cancelScheduledWarning() = "back to Drafts"
        override fun signatureWarning() = "new signature"
        override fun newMaskedWarning() = "no undo"
        override fun deleteMaskedWarning() = "delete masked"
        override fun maskedOffWarning() = "masked off"
    }

    private fun settings(enabled: Boolean = true, consented: Boolean = true, allowChat: Boolean = true, chatConsented: Boolean = true) = AiSettings(
        enabled = enabled, serviceId = "s1", serviceName = "OpenAI", baseUrl = "https://api.openai.com/v1", model = "gpt-x", effort = AiEffort.DEFAULT, contextSize = AiContextSize.NORMAL, hasKey = false, consented = consented,
        allowSummaries = true, allowDrafts = true, allowRewrites = true,
        allowIdeas = false, allowExtract = false, allowExplain = false, allowChat = allowChat, chatConsented = chatConsented, actions = AiActionMode.ASK_FIRST, toolsUnsupported = false, instructions = "",
        services = emptyList(), chatgpt = false, chatgptAccount = "",
    )

    private fun ref(id: String) = AiMessageRef(id, "t-$id", "Subject $id", "Ada <ada@example.org>", "Inbox")

    private fun refs(count: Int) = (1..count).map { ref("m$it") }

    private fun proposal(id: String, change: AiChange, risk: AiRisk = AiRisk.CHANGE, canAuto: Boolean = false) =
        AiProposal(id, risk, change, canAuto)

    private fun turn(
        text: String = "Done.",
        proposals: List<AiProposal> = emptyList(),
        links: List<AiLink> = emptyList(),
        steps: UInt = 1u,
        end: AiChatEnd = AiChatEnd.ANSWERED,
        toolsOff: Boolean = false,
        automatic: List<AiAutoResult> = emptyList(),
    ) = AiChatTurn(text, proposals, links, steps, end, toolsOff, automatic)

    private fun step(tool: AiToolKind, detail: String = "") = AiStep(tool, AiRisk.READ, detail)

    private fun event(
        start: String = "2026-11-12T10:00:00",
        zone: String? = "Europe/Berlin",
        duration: ULong = 3600u,
        allDay: Boolean = false,
        isTask: Boolean = false,
        location: String = "",
        description: String = "",
    ) = EventInput("cal1", "Dentist", location, description, start, zone, duration, allDay, isTask, null, emptyList())

    private val ready = ChatState(gate = Gate.READY)

    private fun running(runId: String = "r1", text: String = "What is new?") = ChatRules.sent(ready, text, runId)

    // ---- the gate ----

    @Test fun theGateFollowsTheCoresOrder() {
        assertEquals(Gate.READY, AssistantRules.chatReady(settings()))
        assertEquals(Gate.OFF, AssistantRules.chatReady(settings(enabled = false, allowChat = false, chatConsented = false)))
        assertEquals(Gate.CHAT_OFF, AssistantRules.chatReady(settings(allowChat = false, chatConsented = false)))
        assertEquals(Gate.NOT_AGREED, AssistantRules.chatReady(settings(chatConsented = false)))
        // The chat's yes needs the first yes: without it the chat is not agreed either.
        assertEquals(Gate.NOT_AGREED, AssistantRules.chatReady(settings(consented = false)))
    }

    @Test fun theListOffersTheChatOnlyWhenAssistantAndChatAreOn() {
        assertFalse(ChatRules.entryShown(null))
        assertFalse(ChatRules.entryShown(settings(enabled = false)))
        assertFalse(ChatRules.entryShown(settings(allowChat = false)))
        assertTrue(ChatRules.entryShown(settings()))
        // Not agreed yet: the entry shows and the chat screen asks for the rest.
        assertTrue(ChatRules.entryShown(settings(chatConsented = false)))
    }

    @Test fun sendNeedsAReadyGateAnIdleChatAndText() {
        assertTrue(ChatRules.canSend(Gate.READY, running = false, input = "hello"))
        assertFalse(ChatRules.canSend(Gate.READY, running = false, input = "  \n"))
        assertFalse(ChatRules.canSend(Gate.READY, running = true, input = "hello"))
        assertFalse(ChatRules.canSend(null, running = false, input = "hello"))
        for (gate in listOf(Gate.OFF, Gate.CHAT_OFF, Gate.NOT_AGREED)) assertFalse(ChatRules.canSend(gate, running = false, input = "hello"))
    }

    // ---- one send ----

    @Test fun sendingAddsTheMessageAndStartsTheRun() {
        val before = ready.copy(items = listOf(ChatItem.Theirs("Earlier.")), notice = UiMessage.Res(R.string.chat_failed))
        val s = ChatRules.sent(before, "What is new?", "r1")
        assertEquals(listOf(ChatItem.Theirs("Earlier."), ChatItem.Mine("What is new?")), s.items)
        assertTrue(s.running)
        assertEquals("r1", s.runId)
        assertEquals(1, s.runStart)
        assertNull(s.notice)
    }

    @Test fun piecesGrowOneAnswer() {
        var s = running()
        s = ChatRules.piece(s, "r1", "Two ")
        s = ChatRules.piece(s, "r1", "new messages.")
        assertEquals(listOf(ChatItem.Mine("What is new?"), ChatItem.Theirs("Two new messages.", streaming = true)), s.items)
    }

    @Test fun latePiecesOfAnOldRunAreDropped() {
        // A run was stopped and the next one began: what the old one still delivers changes nothing.
        var s = ChatRules.stopped(ChatRules.piece(running("old"), "old", "Half"))
        s = ChatRules.sent(s, "Again", "new")
        val before = s
        assertSame(before, ChatRules.piece(s, "old", " an answer"))
        assertSame(before, ChatRules.step(s, "old", step(AiToolKind.SEARCH_MAIL)))
        assertSame(before, ChatRules.finished(s, "old", turn()))
        assertSame(before, ChatRules.failed(s, "old", UiMessage.Res(R.string.chat_failed)))
        // And nothing arrives when nothing runs.
        val idle = ChatRules.stopped(s)
        assertSame(idle, ChatRules.piece(idle, "new", "x"))
        assertSame(idle, ChatRules.step(idle, "new", step(AiToolKind.SEARCH_MAIL)))
    }

    @Test fun aStepClearsTheInterimTextAndJoinsTheStepsBeforeIt() {
        var s = running()
        s = ChatRules.piece(s, "r1", "Let me look.")
        s = ChatRules.step(s, "r1", step(AiToolKind.SEARCH_MAIL, "invoice"))
        assertEquals(listOf(ChatItem.Mine("What is new?"), ChatItem.Steps(listOf(step(AiToolKind.SEARCH_MAIL, "invoice")))), s.items)
        // Text between two tools is interim too, and the second tool joins the group of the first.
        s = ChatRules.piece(s, "r1", "Found it, reading.")
        s = ChatRules.step(s, "r1", step(AiToolKind.READ_MESSAGE, "Invoice 42"))
        assertEquals(2, s.items.size)
        assertEquals(listOf(step(AiToolKind.SEARCH_MAIL, "invoice"), step(AiToolKind.READ_MESSAGE, "Invoice 42")), (s.items[1] as ChatItem.Steps).lines)
    }

    @Test fun theTurnReplacesWhatWasHeardAndBringsChipsCardsAndTheEnd() {
        var s = running()
        s = ChatRules.step(s, "r1", step(AiToolKind.SEARCH_MAIL))
        s = ChatRules.piece(s, "r1", "Two new mess")
        val link = AiLink.Message(ref("m1"))
        val archive = proposal("p1", AiChange.Archive(refs(3)))
        s = ChatRules.finished(s, "r1", turn("Two new messages.", listOf(archive), listOf(link), steps = 30u, end = AiChatEnd.STEP_LIMIT))
        assertEquals(
            listOf(
                ChatItem.Mine("What is new?"),
                ChatItem.Steps(listOf(step(AiToolKind.SEARCH_MAIL))),
                ChatItem.Theirs("Two new messages."),
                ChatItem.Chip(link),
                ChatItem.Card(archive, CardState.Pending),
                ChatItem.Notice(ChatNote.StepLimit(30)),
            ),
            s.items,
        )
        assertFalse(s.running)
        assertNull(s.runId)
    }

    @Test fun theEndIsNamed() {
        fun last(turn: AiChatTurn) = ChatRules.finished(running(), "r1", turn).items.last()
        assertEquals(ChatItem.Theirs("Done."), last(turn()))
        assertEquals(ChatItem.Notice(ChatNote.SizeLimit), last(turn(end = AiChatEnd.SIZE_LIMIT)))
        assertEquals(ChatItem.Notice(ChatNote.StepLimit(30)), last(turn(text = "", steps = 30u, end = AiChatEnd.STEP_LIMIT)))
        // An empty answer with nothing else is said, not left as silence.
        assertEquals(ChatItem.Notice(ChatNote.NoAnswer), last(turn(text = " ")))
        // A card alone is an answer.
        val card = proposal("p1", AiChange.Archive(refs(1)))
        assertEquals(ChatItem.Card(card, CardState.Pending), last(turn(text = "", proposals = listOf(card))))
    }

    @Test fun thatTheModelCannotLookThingsUpIsSaidOnce() {
        var s = ChatRules.finished(running(), "r1", turn(toolsOff = true))
        assertTrue(s.toolsOff)
        assertEquals(ChatItem.Notice(ChatNote.ToolsOff), s.items.last())
        s = ChatRules.finished(ChatRules.sent(s, "And?", "r2"), "r2", turn(toolsOff = true))
        assertTrue(s.toolsOff)
        assertEquals(1, s.items.count { it == ChatItem.Notice(ChatNote.ToolsOff) })
    }

    @Test fun aStopKeepsWhatCameAndMarksIt() {
        var s = ChatRules.piece(running(), "r1", "Half an")
        s = ChatRules.stopped(s)
        assertEquals(ChatItem.Theirs("Half an", streaming = false, stopped = true), s.items.last())
        assertFalse(s.running)
        assertNull(s.runId)
        // Nothing heard yet: the stop is still shown.
        assertEquals(ChatItem.Theirs("", stopped = true), ChatRules.stopped(running()).items.last())
        // A stop when nothing runs does nothing.
        assertSame(ready, ChatRules.stopped(ready))
    }

    @Test fun aFailedSendTakesItsItemsOutAgain() {
        val before = ready.copy(items = listOf(ChatItem.Mine("One"), ChatItem.Theirs("Answer one.")))
        var s = ChatRules.sent(before, "Two", "r2")
        s = ChatRules.step(s, "r2", step(AiToolKind.SEARCH_MAIL))
        s = ChatRules.piece(s, "r2", "Half")
        s = ChatRules.failed(s, "r2", UiMessage.Res(R.string.chat_busy))
        assertEquals(before.items, s.items)
        assertFalse(s.running)
        assertEquals(UiMessage.Res(R.string.chat_busy), s.notice)
    }

    @Test fun aNewChatKeepsNothingButTheGate() {
        var s = ChatRules.finished(running(), "r1", turn(toolsOff = true)).copy(host = "api.openai.com", notice = UiMessage.Res(R.string.chat_failed))
        s = ChatRules.sent(s, "More", "r2")
        val fresh = ChatRules.cleared(s, restarted = false)
        assertEquals(ChatState(gate = Gate.READY, host = "api.openai.com"), fresh)
        assertEquals(listOf(ChatItem.Notice(ChatNote.Restarted)), ChatRules.cleared(s, restarted = true).items)
    }

    // ---- errors ----

    @Test fun theCoresRefusalsAreToldApart() {
        assertEquals(ChatRules.Failure.CANCELLED, ChatRules.failure(CoreException.Invalid("cancelled")))
        assertEquals(ChatRules.Failure.BUSY, ChatRules.failure(CoreException.Invalid("the assistant is already working on something")))
        assertEquals(ChatRules.Failure.OVER, ChatRules.failure(CoreException.Invalid("this conversation is over")))
        assertEquals(ChatRules.Failure.OTHER, ChatRules.failure(CoreException.Invalid("write something first")))
        // Only a refusal counts: the same words in another kind of error are not one of these.
        assertEquals(ChatRules.Failure.OTHER, ChatRules.failure(CoreException.Temporary("cancelled")))
        assertEquals(ChatRules.Failure.OTHER, ChatRules.failure(IllegalStateException("cancelled")))
    }

    @Test fun errorsBecomeMessages() {
        assertEquals(UiMessage.Res(R.string.chat_busy), ChatRules.message(CoreException.Invalid("the assistant is already working on something")))
        // The core's own words for a refusal and for trouble on the way are shown as they are.
        assertEquals(UiMessage.Text("that message is too long"), ChatRules.message(CoreException.Invalid("that message is too long")))
        assertEquals(UiMessage.Text("the service did not answer"), ChatRules.message(CoreException.Temporary("the service did not answer")))
        assertEquals(UiMessage.Res(R.string.assistant_sign_in_needed), ChatRules.message(CoreException.SignInNeeded("x")))
        // A model without tool support is its own plain message, not a raw failure.
        assertEquals(UiMessage.Res(R.string.chat_tools_off), ChatRules.message(CoreException.ToolsUnsupported()))
        // Anything else is the fallback: nothing of the error itself is shown.
        assertEquals(UiMessage.Res(R.string.chat_failed), ChatRules.message(IllegalStateException("secret")))
        assertEquals(UiMessage.Res(R.string.chat_undo_failed), ChatRules.message(IllegalStateException("secret"), R.string.chat_undo_failed))
    }

    // ---- the card ----

    private val archive = AiChange.Archive(refs(3))
    private val addEvent = AiChange.AddEvent(event(), "Private")

    @Test fun onlyAWaitingCardCanBeApprovedOrDeclined() {
        assertEquals(CardState.Applying, ChatRules.approve(CardState.Pending))
        assertEquals(CardState.Declined, ChatRules.decline(CardState.Pending))
        val closed = listOf(
            CardState.Applying,
            CardState.Applied(canUndo = true),
            CardState.Undoing,
            CardState.Undone,
            CardState.Declined,
            CardState.Failed(UiMessage.Res(R.string.chat_apply_failed), canUndo = true),
        )
        for (state in closed) {
            assertNull("$state", ChatRules.approve(state))
            assertNull("$state", ChatRules.decline(state))
        }
    }

    @Test fun anAppliedCardOffersUndoWhenTheCoreSaysSo() {
        assertEquals(CardState.Applied(canUndo = true), ChatRules.applied(AiApplied(true, null)))
        assertEquals(CardState.Applied(canUndo = false), ChatRules.applied(AiApplied(false, "e1")))
        assertEquals(CardState.Applied(canUndo = true, notice = "Saved, filters off."), ChatRules.applied(AiApplied(true, null, "Saved, filters off.")))
        assertEquals(CardState.Undoing, ChatRules.undo(CardState.Applied(canUndo = true)))
        assertNull(ChatRules.undo(CardState.Applied(canUndo = false)))
        for (state in listOf(CardState.Pending, CardState.Applying, CardState.Undoing, CardState.Undone, CardState.Declined)) assertNull("$state", ChatRules.undo(state))
    }

    @Test fun aFailedMailChangeIsClosedAndKeepsItsUndo() {
        val failed = ChatRules.applyFailed(archive, CoreException.Temporary("the server did not answer"))
        assertEquals(CardState.Failed(UiMessage.Text("the server did not answer"), canUndo = true, canRetry = false), failed)
        assertNull(ChatRules.approve(failed))
        assertNull(ChatRules.decline(failed))
        assertEquals(CardState.Undoing, ChatRules.undo(failed))
    }

    @Test fun aFailedEventSaveStaysOpenForAnotherTry() {
        val failed = ChatRules.applyFailed(addEvent, CoreException.Temporary("offline"))
        assertEquals(CardState.Failed(UiMessage.Text("offline"), canUndo = false, canRetry = true), failed)
        assertEquals(CardState.Applying, ChatRules.approve(failed))
        assertEquals(CardState.Declined, ChatRules.decline(failed))
        assertNull(ChatRules.undo(failed))
    }

    @Test fun aRefusedSuggestionIsClosedWithNothingToUndo() {
        for (change in listOf(archive, addEvent)) {
            val failed = ChatRules.applyFailed(change, CoreException.Invalid("this suggestion is no longer there"))
            assertEquals(CardState.Failed(UiMessage.Text("this suggestion is no longer there"), canUndo = false, canRetry = false), failed)
            assertNull(ChatRules.approve(failed))
            assertNull(ChatRules.undo(failed))
        }
    }

    @Test fun aFailedUndoCanBeTriedAgainUnlessItWasRefused() {
        val again = ChatRules.undoFailed(CoreException.Temporary("offline"))
        assertEquals(CardState.Failed(UiMessage.Text("offline"), canUndo = true), again)
        assertEquals(CardState.Undoing, ChatRules.undo(again))
        val gone = ChatRules.undoFailed(CoreException.Invalid("this can no longer be undone"))
        assertEquals(CardState.Failed(UiMessage.Text("this can no longer be undone"), canUndo = false), gone)
        assertNull(ChatRules.undo(gone))
        assertEquals(CardState.Failed(UiMessage.Res(R.string.chat_undo_failed), canUndo = true), ChatRules.undoFailed(IllegalStateException("x")))
    }

    @Test fun theFullCardShowsOnlyWhileItWaitsOrIsBeingDone() {
        assertTrue(ChatRules.isOpen(CardState.Pending))
        assertTrue(ChatRules.isOpen(CardState.Applying))
        for (state in listOf(CardState.Applied(true), CardState.Undoing, CardState.Undone, CardState.Declined, CardState.Failed(UiMessage.Res(R.string.chat_apply_failed), false))) {
            assertFalse("$state", ChatRules.isOpen(state))
        }
    }

    @Test fun aCardIsFoundAndChangedByItsId() {
        val one = proposal("p1", archive)
        val two = proposal("p2", addEvent)
        val s = ChatRules.finished(running(), "r1", turn(proposals = listOf(one, two)))
        val next = ChatRules.withCard(s, "p2", CardState.Applying)
        assertEquals(CardState.Pending, ChatRules.card(next, "p1")?.state)
        assertEquals(CardState.Applying, ChatRules.card(next, "p2")?.state)
        // A card that is gone (a new chat began) changes nothing.
        assertNull(ChatRules.card(next, "p3"))
        assertEquals(next, ChatRules.withCard(next, "p3", CardState.Declined))
    }

    @Test fun taskCardsShowTheTaskItsDueTimeAndADeleteWarning() {
        val zone = java.time.ZoneId.of("UTC")
        val due = AiChange.TaskDue("t1", "Pay rent", "2026-11-18T17:00:00", false, "2026-11-25T00:00:00", true, "Asia/Tokyo")
        assertEquals(ChangeKind.TASK_DUE, ChatRules.kind(due))
        assertTrue(ChatRules.isSetting(due))
        val lines = ChatRules.detailLines(due, Words, Locale.UK, zone)
        assertEquals(DetailLine(DetailField.NAME, "Pay rent"), lines[0])
        assertEquals(DetailField.DUE, lines[1].field)
        assertTrue(lines[1].value.contains("25") && !lines[1].value.contains(":"))
        assertEquals(DetailField.BEFORE, lines[2].field)
        assertTrue(lines[2].value.contains("17:00") && lines[2].value.contains("Asia/Tokyo"))
        val none = AiChange.TaskDone("t1", "Pay rent", "", false, null, true)
        assertEquals(ChangeKind.TASK_DONE, ChatRules.kind(none))
        assertEquals("No due date", ChatRules.detailLines(none, Words, Locale.UK, zone)[1].value)
        val delete = AiChange.DeleteTask("t1", "Pay rent", "", false, null, false, "Personal")
        assertEquals(DetailLine(DetailField.IN, "Personal"), ChatRules.detailLines(delete, Words, Locale.UK, zone)[2])
        assertEquals("Deletes the task", ChatRules.warning(AiProposal("p", AiRisk.CONFIRM, delete), Words))
        assertNull(ChatRules.warning(AiProposal("p", AiRisk.CHANGE, none), Words))
        // As the core keeps them: a refusal closes a task card; a delete whose answer was lost keeps Undo and a retry.
        val closed = ChatRules.applyFailed(delete, CoreException.Invalid("the task changed since it was suggested")) as CardState.Failed
        assertFalse(closed.canUndo || closed.canRetry)
        val unknown = ChatRules.applyFailed(delete, CoreException.Temporary("offline")) as CardState.Failed
        assertTrue(unknown.canUndo && unknown.canRetry)
        val due2 = ChatRules.applyFailed(none, CoreException.Temporary("offline")) as CardState.Failed
        assertTrue(due2.canRetry && !due2.canUndo)
    }

    @Test fun eventCardsSayWhichWhenWhatWasAndWhoIsTold() {
        val zone = java.time.ZoneId.of("UTC")
        val old = uniffi.kweb_core.AiEventFields("Review", "2026-11-20T10:00:00", 3600uL, false, "Room 1", "")
        val new = old.copy(start = "2026-11-20T11:00:00", location = "Room 2")
        val change = AiChange.ChangeEvent("e1", "2026-11-20T10:00:00", false, "Personal", old, new, true, listOf("Bo <bo@example.test>"), null)
        val lines = ChatRules.detailLines(change, Words, Locale.UK, zone)
        assertEquals(DetailLine(DetailField.WHICH, "This occurrence only"), lines[0])
        assertEquals(DetailLine(DetailField.NAME, "Review"), lines[1])
        assertTrue(lines[2].field == DetailField.WHEN && lines[2].value.contains("11:00") && lines[2].value.endsWith("60 min"))
        assertEquals(DetailLine(DetailField.PLACE, "Room 2"), lines[3])
        assertEquals(DetailLine(DetailField.SENT_TO, "Bo <bo@example.test>"), lines.last())
        assertTrue(ChatRules.undoneTellsGuests(change))
        val was = lines[lines.size - 2]
        assertTrue(was.field == DetailField.BEFORE && was.value.contains("10:00") && was.value.contains("Room 1") && !was.value.contains("Review"))
        assertEquals("Guests get an update", ChatRules.warning(AiProposal("p", AiRisk.CONFIRM, change), Words))
        assertEquals(ChangeKind.CHANGE_EVENT, ChatRules.kind(change))
        val delete = AiChange.DeleteEvent("e1", null, true, "Personal", old, emptyList(), uniffi.kweb_core.DeleteRole.GUEST, null)
        val series = AiChange.ChangeEvent("e1", null, true, "Personal", old, new, false, emptyList(), null)
        assertEquals(DetailLine(DetailField.WHICH, "Series time"), ChatRules.detailLines(series, Words, Locale.UK, zone)[0])
        val day = old.copy(allDay = true, start = "2026-11-20T00:00:00", durationSecs = 172_800uL)
        assertTrue(ChatRules.`when`(day, Words, Locale.UK, null).endsWith("2 days"))
        val many = (1..12).map { "Guest $it <g$it@example.test>" }
        assertTrue(ChatRules.guestLine(many, Words).endsWith("Guest 10 <g10@example.test> and 2 more"))
        assertEquals("A B", ChatRules.guestLine(listOf("A\nB"), Words))
        // An invitation's delete names nobody it is sent to.
        assertTrue(ChatRules.detailLines(delete, Words, Locale.UK, zone).none { it.field == DetailField.SENT_TO })
        assertEquals(DetailLine(DetailField.WHICH, "The whole series"), ChatRules.detailLines(delete, Words, Locale.UK, zone)[0])
        assertEquals("Deletes (GUEST)", ChatRules.warning(AiProposal("p", AiRisk.CONFIRM, delete), Words))
        // A past meeting the user organises names nobody and does not promise a cancellation.
        val pastDelete = AiChange.DeleteEvent("e1", null, false, "Personal", old, emptyList(), uniffi.kweb_core.DeleteRole.ORGANISER_PAST, null)
        assertTrue(ChatRules.detailLines(pastDelete, Words, Locale.UK, zone).none { it.field == DetailField.SENT_TO })
        assertEquals("Deletes (ORGANISER_PAST)", ChatRules.warning(AiProposal("p", AiRisk.CONFIRM, pastDelete), Words))
        assertFalse(ChatRules.undoneTellsGuests(series))
        val unknown = ChatRules.applyFailed(delete, CoreException.Temporary("offline")) as CardState.Failed
        assertTrue(unknown.canUndo && unknown.canRetry)
    }

    @Test fun mailCardsSayWhatIsSentAndToWhom() {
        val zone = java.time.ZoneId.of("UTC")
        val answer = AiChange.AnswerInvitation("e1", "Party", "2026-11-20T10:00:00", false, null, 3600uL, "Europe/Istanbul", "declined", "accepted", "bo@example.test (Bo)")
        val lines = ChatRules.detailLines(answer, Words, Locale.UK, zone)
        assertTrue(lines.contains(DetailLine(DetailField.ANSWER, "answer:declined")))
        assertTrue(lines.contains(DetailLine(DetailField.SENT_TO, "bo@example.test (Bo)")))
        assertEquals("reply to bo@example.test (Bo)", ChatRules.warning(AiProposal("p", AiRisk.CONFIRM, answer), Words))
        val leave = AiChange.Unsubscribe(listOf(ref("m1")), "lists.example.org", "leave@lists.example.org", "unsubscribe", "")
        assertEquals(listOf("request to lists.example.org", "mail to leave@lists.example.org", "unsubscribe"),
            ChatRules.detailLines(leave, Words, Locale.UK, zone).map { it.value })
        assertEquals("leaves the list", ChatRules.warning(AiProposal("p", AiRisk.CONFIRM, leave), Words))
        val trash = AiChange.MoveToTrash(listOf(ref("m1"), ref("m2")))
        assertEquals(2, ChatRules.messages(trash).size)
        assertEquals("trash 2", ChatRules.warning(AiProposal("p", AiRisk.CONFIRM, trash), Words))
        val block = AiChange.BlockSender("x@example.test", listOf(ref("m1")), 3u)
        assertEquals(ChangeKind.BLOCK_SENDER, ChatRules.kind(block))
        assertEquals(DetailLine(DetailField.ALSO, "filters on, 3 rules"), ChatRules.detailLines(block, Words, Locale.UK, zone).last())
    }

    @Test fun aWholeFolderNotSpamAndDeletingForGoodSayWhatTheyDo() {
        val zone = java.time.ZoneId.of("UTC")
        val folder = AiChange.MarkFolderRead("in", "Inbox", 7u)
        assertEquals(ChangeKind.MARK_FOLDER_READ, ChatRules.kind(folder))
        assertTrue(ChatRules.isSetting(folder))
        assertTrue(ChatRules.messages(folder).isEmpty())
        assertEquals("MARK_FOLDER_READ Inbox?", ChatRules.title(folder, Words))
        assertEquals(listOf(DetailLine(DetailField.IN, "Inbox"), DetailLine(DetailField.STATE, "7 unread")),
            ChatRules.detailLines(folder, Words, Locale.UK, zone))
        assertEquals("whole folder", ChatRules.warning(AiProposal("p", AiRisk.CONFIRM, folder), Words))
        val back = AiChange.NotSpam(listOf(ref("m1")))
        assertEquals(ChangeKind.NOT_SPAM, ChatRules.kind(back))
        assertFalse(ChatRules.isSetting(back))
        assertEquals(1, ChatRules.messages(back).size)
        assertEquals("not spam 1", ChatRules.warning(AiProposal("p", AiRisk.CONFIRM, back), Words))
        val gone = AiChange.DeleteForever(listOf(ref("m1"), ref("m2")))
        assertEquals(ChangeKind.DELETE_FOREVER, ChatRules.kind(gone))
        assertEquals(2, ChatRules.messages(gone).size)
        assertEquals("for good 2", ChatRules.warning(AiProposal("p", AiRisk.CONFIRM, gone), Words))
        for (tool in listOf(AiToolKind.MARK_FOLDER_READ, AiToolKind.NOT_SPAM, AiToolKind.DELETE_FOREVER)) {
            assertEquals(StepKind.SUGGEST, ChatRules.stepKind(tool))
        }
    }

    @Test fun draftAndContactCardsShowEveryFieldAndFlagUnknownAddresses() {
        val zone = java.time.ZoneId.of("UTC")
        val draft = AiChange.SaveDraft(
            null, false,
            listOf(uniffi.kweb_core.AiRecipient("Ann", "ann@example.test", true), uniffi.kweb_core.AiRecipient("", "x@else.test", false)),
            emptyList(), "Lunch", "Shall we?", "UTC",
        )
        assertEquals(ChangeKind.SAVE_DRAFT, ChatRules.kind(draft))
        assertTrue(ChatRules.isSetting(draft))
        assertEquals(
            listOf("Ann <ann@example.test>", "x@else.test (unknown)", "Lunch", "Shall we?"),
            ChatRules.detailLines(draft, Words, Locale.UK, zone).map { it.value },
        )
        assertEquals("unknown", ChatRules.warning(AiProposal("p", AiRisk.CHANGE, draft), Words))
        val known = draft.copy(to = listOf(uniffi.kweb_core.AiRecipient("Ann", "ann@example.test", true)))
        assertNull(ChatRules.warning(AiProposal("p", AiRisk.CHANGE, known), Words))
        val fields = uniffi.kweb_core.AiContactFields("Zoë", "zoe@x.test", "+49 30", "")
        val delete = AiChange.DeleteContact("c1", "b", "Contacts", fields)
        assertEquals("delete contact", ChatRules.warning(AiProposal("p", AiRisk.CONFIRM, delete), Words))
        assertEquals(listOf(DetailField.NAME, DetailField.MAIL, DetailField.PHONE, DetailField.IN),
            ChatRules.detailLines(delete, Words, Locale.UK, zone).map { it.field })
        val change = AiChange.ChangeContact("c1", "b", "Contacts", fields, fields.copy(phone = "+49 31"))
        assertEquals(DetailLine(DetailField.BEFORE, "+49 30"), ChatRules.detailLines(change, Words, Locale.UK, zone).last())
        // A delete whose answer was lost keeps its Undo.
        val failed = ChatRules.applyFailed(delete, CoreException.Temporary("offline"))
        assertTrue(failed is CardState.Failed && failed.canUndo)
        assertEquals(StepKind.CONTACTS, ChatRules.stepKind(AiToolKind.FIND_CONTACTS))
    }

    @Test fun scheduledAndPictureCardsShowWhatTheyDoAndTheTwoThatMatterWarn() {
        val zone = java.time.ZoneId.of("UTC")
        val cancel = AiChange.CancelScheduled("s1", "Plan", listOf("ann@example.test", "bo@example.test"), 1_794_100_000L)
        assertEquals(ChangeKind.CANCEL_SCHEDULED, ChatRules.kind(cancel))
        assertTrue(ChatRules.isSetting(cancel))
        val lines = ChatRules.detailLines(cancel, Words, Locale.UK, zone)
        assertEquals(listOf(DetailField.SUBJECT, DetailField.TO, DetailField.TO, DetailField.WHEN), lines.map { it.field })
        assertTrue(lines.last().value.contains("2026"))
        assertEquals("back to Drafts", ChatRules.warning(AiProposal("p", AiRisk.CONFIRM, cancel), Words))
        // A send taken back that could not be done is one write: tried again, nothing to undo.
        val failed = ChatRules.applyFailed(cancel, CoreException.Temporary("offline"))
        assertTrue(failed is CardState.Failed && failed.canRetry && !failed.canUndo)

        val trust = AiChange.TrustSender("ann@example.test", listOf(ref("m1")))
        assertEquals(ChangeKind.TRUST_SENDER, ChatRules.kind(trust))
        assertEquals(listOf("ann@example.test", "pictures load"), ChatRules.detailLines(trust, Words, Locale.UK, zone).map { it.value })
        assertEquals("trust ann@example.test", ChatRules.warning(AiProposal("p", AiRisk.CONFIRM, trust), Words))
        assertEquals("TRUST_SENDER ann@example.test?", ChatRules.title(trust, Words))
        val untrust = AiChange.UntrustSender("ann@example.test")
        assertEquals(ChangeKind.UNTRUST_SENDER, ChatRules.kind(untrust))
        assertEquals(listOf("ann@example.test", "pictures wait"), ChatRules.detailLines(untrust, Words, Locale.UK, zone).map { it.value })
        assertNull(ChatRules.warning(AiProposal("p", AiRisk.CHANGE, untrust), Words))

        assertEquals(StepKind.SCHEDULED, ChatRules.stepKind(AiToolKind.LIST_SCHEDULED))
        assertEquals(StepKind.PICTURES, ChatRules.stepKind(AiToolKind.LIST_TRUSTED_SENDERS))
        for (tool in listOf(AiToolKind.CANCEL_SCHEDULED, AiToolKind.TRUST_SENDER, AiToolKind.UNTRUST_SENDER)) {
            assertEquals(StepKind.SUGGEST, ChatRules.stepKind(tool))
        }
    }

    @Test fun sendingAndMaskedAddressCardsShowEveryFieldAndWarn() {
        val zone = java.time.ZoneId.of("UTC")
        val old = uniffi.kweb_core.AiIdentityFields("Me", "", "-- Me")
        val sender = AiChange.ChangeSendingAddress("i1", "me@example.test", old, old.copy(signature = "Best, Me"))
        assertEquals(ChangeKind.CHANGE_SENDER, ChatRules.kind(sender))
        assertTrue(ChatRules.isSetting(sender))
        assertEquals("new signature", ChatRules.warning(AiProposal("p", AiRisk.CONFIRM, sender), Words))
        assertEquals(
            listOf(
                DetailLine(DetailField.MAIL, "me@example.test"),
                DetailLine(DetailField.NAME, "Me"),
                DetailLine(DetailField.ANSWERS, "(none)"),
                DetailLine(DetailField.SIGNATURE, "Best, Me"),
                DetailLine(DetailField.BEFORE, "-- Me"),
            ),
            ChatRules.detailLines(sender, Words, Locale.UK, zone),
        )
        val renamed = sender.copy(after = old.copy(name = "Me Too"))
        assertNull(ChatRules.warning(AiProposal("p", AiRisk.CHANGE, renamed), Words))
        val made = AiChange.CreateMaskedAddress("News", "news.test")
        assertEquals("no undo", ChatRules.warning(AiProposal("p", AiRisk.CONFIRM, made), Words))
        assertEquals(listOf(DetailField.NOTES, DetailField.SITE), ChatRules.detailLines(made, Words, Locale.UK, zone).map { it.field })
        // A new address whose answer was lost is not tried again: a second one would be made.
        val lost = ChatRules.applyFailed(made, CoreException.Temporary("offline"))
        assertTrue(lost is CardState.Failed && !lost.canRetry && !lost.canUndo)
        val on = uniffi.kweb_core.AiMaskedFields("Shop", true)
        val off = AiChange.ChangeMaskedAddress("mk1", "x@mask.test", on, on.copy(enabled = false))
        val offLines = ChatRules.detailLines(off, Words, Locale.UK, zone)
        assertEquals(DetailLine(DetailField.NEW_STATE, "Off"), offLines[2])
        assertEquals(DetailLine(DetailField.BEFORE, "On"), offLines.last())
        assertEquals("masked off", ChatRules.warning(AiProposal("p", AiRisk.CONFIRM, off), Words))
        val delete = AiChange.DeleteMaskedAddress("mk1", "x@mask.test", "shop.test", on)
        assertEquals(ChangeKind.DELETE_MASKED, ChatRules.kind(delete))
        assertEquals("delete masked", ChatRules.warning(AiProposal("p", AiRisk.CONFIRM, delete), Words))
        assertEquals(StepKind.ADDRESSES, ChatRules.stepKind(AiToolKind.LIST_MASKED_ADDRESSES))
        assertEquals(StepKind.SUGGEST, ChatRules.stepKind(AiToolKind.CHANGE_SENDING_ADDRESS))
    }

    private val ann = uniffi.kweb_core.AiRecipient("Ann", "ann@example.test", true)
    private val bob = uniffi.kweb_core.AiRecipient("", "Bob@example.test", false)
    private val carol = uniffi.kweb_core.AiRecipient("Carol", "carol@example.test", true)
    private val suggested = AiChange.SaveDraft(null, false, listOf(ann, bob), listOf(carol), "Lunch", "Shall we?", "UTC")

    @Test fun aDraftEditOnlyTakesRecipientsOffAndIsCheckedLikeTheCore() {
        val start = ChatRules.startEdit(suggested, suggested)
        assertEquals(ChatRules.DraftEdit(emptySet(), "Lunch", "Shall we?"), start)
        // Nothing changed: the card stays the suggestion.
        assertNull(ChatRules.edited(suggested, start))
        // Bob is taken off (by any spelling of his address); the rest keep their list, flag and order.
        val edit = ChatRules.remove(start, " BOB@example.test ").copy(subject = "  Lunch on Friday ", text = "\nShall we meet at noon?\n")
        val (to, cc) = ChatRules.kept(suggested, edit)
        assertEquals(listOf(ann), to)
        assertEquals(listOf(carol), cc)
        val edited = ChatRules.edited(suggested, edit)!!
        assertEquals(suggested.copy(to = listOf(ann), subject = "Lunch on Friday", text = "Shall we meet at noon?"), edited)
        // What goes to the core is exactly what the card shows.
        assertEquals(uniffi.kweb_core.AiDraftEdit(listOf("ann@example.test"), listOf("carol@example.test"), "Lunch on Friday", "Shall we meet at noon?"), ChatRules.draftEdit(edited))
        // Editing again starts from the edit.
        assertEquals(setOf("bob@example.test"), ChatRules.startEdit(suggested, edited).removed)
        // The unknown address is gone with Bob: no warning on the edited card.
        assertEquals("unknown", ChatRules.warning(AiProposal("p", AiRisk.CHANGE, suggested), Words))
        assertNull(ChatRules.warning(AiProposal("p", AiRisk.CHANGE, edited), Words))
    }

    @Test fun aRefusedEditOfADraftCardLeavesItOpenWithTheError() {
        val edited = suggested.copy(to = listOf(ann))
        val card = ChatItem.Card(proposal("p1", suggested), CardState.Applying, edited = edited)
        val after = ChatRules.afterApplyFailure(card, CoreException.Invalid("a recipient is not on the card"))
        assertEquals(CardState.Pending, after.state)
        assertEquals(UiMessage.Text("a recipient is not on the card"), after.editError)
        assertEquals(edited, after.edited)
        // Not an edit, or not a refusal: the card closes as before.
        val plain = ChatItem.Card(proposal("p1", suggested), CardState.Applying)
        assertEquals(ChatRules.applyFailed(suggested, CoreException.Invalid("gone")), ChatRules.afterApplyFailure(plain, CoreException.Invalid("gone")).state)
        assertNull(ChatRules.afterApplyFailure(plain, CoreException.Invalid("gone")).editError)
        assertEquals(ChatRules.applyFailed(edited, CoreException.Temporary("offline")), ChatRules.afterApplyFailure(card, CoreException.Temporary("offline")).state)
        // A new edit clears the error.
        val state = ChatState(items = listOf(after))
        assertNull(ChatRules.card(ChatRules.withEdit(state, "p1", edited), "p1")!!.editError)
    }

    @Test fun onlyAnOrdinaryDraftIsOfferedToCompose() {
        assertEquals(true, ChatRules.draftStillOpenable("d1", listOf("d1", "d2")))
        assertEquals(false, ChatRules.draftStillOpenable("d1", listOf("d2")))
    }

    @Test fun aDraftEditThatTheCoreWouldRefuseCannotBeKept() {
        val start = ChatRules.startEdit(suggested, suggested)
        val noTo = ChatRules.remove(ChatRules.remove(start, "ann@example.test"), "bob@example.test")
        assertEquals(ChatRules.DraftProblem.NO_TO, ChatRules.draftProblem(suggested, noTo))
        assertNull(ChatRules.edited(suggested, noTo))
        assertEquals(ChatRules.DraftProblem.NO_SUBJECT, ChatRules.draftProblem(suggested, start.copy(subject = "  ")))
        assertEquals(ChatRules.DraftProblem.SUBJECT_TOO_LONG, ChatRules.draftProblem(suggested, start.copy(subject = "s".repeat(301))))
        assertNull(ChatRules.draftProblem(suggested, start.copy(subject = "s".repeat(300))))
        assertEquals(ChatRules.DraftProblem.NO_TEXT, ChatRules.draftProblem(suggested, start.copy(text = "\n ")))
        assertEquals(ChatRules.DraftProblem.TEXT_TOO_LONG, ChatRules.draftProblem(suggested, start.copy(text = "x".repeat(12_001))))
        // A line break pasted into the subject becomes a space.
        assertEquals("a b  c", ChatRules.oneLine("a\nb\r\tc"))
    }

    @Test fun onlyAWaitingDraftCardIsEditedAndApproveSavesTheEdit() {
        val edited = suggested.copy(to = listOf(ann))
        val card = ChatItem.Card(proposal("p1", suggested), CardState.Pending)
        val other = ChatItem.Card(proposal("p2", archive), CardState.Pending)
        val state = ChatState(items = listOf(card, other))
        val after = ChatRules.withEdit(state, "p1", edited)
        assertEquals(edited, ChatRules.card(after, "p1")!!.edited)
        assertEquals(edited, ChatRules.shown(ChatRules.card(after, "p1")!!))
        // Back to the suggestion, and an edit equal to it is no edit.
        assertNull(ChatRules.card(ChatRules.withEdit(after, "p1", null), "p1")!!.edited)
        assertNull(ChatRules.card(ChatRules.withEdit(state, "p1", suggested), "p1")!!.edited)
        // Not a draft card, or one that is no longer waiting: nothing changes.
        assertSame(other, ChatRules.card(ChatRules.withEdit(state, "p2", edited), "p2"))
        val applying = ChatRules.withCard(state, "p1", CardState.Applying)
        assertNull(ChatRules.card(ChatRules.withEdit(applying, "p1", edited), "p1")!!.edited)
        // The saved draft can be opened again from the row until it is taken back.
        val applied = ChatRules.applied(AiApplied(true, null, "", "d1"))
        assertEquals("d1", ChatRules.draftToOpen(applied))
        assertNull(ChatRules.draftToOpen(CardState.Undone))
        assertNull(ChatRules.draftToOpen(ChatRules.applied(AiApplied(true, null, "", null))))
    }

    @Test fun titlesAndPlurals() {
        assertEquals("Archive 3 messages?", ChatRules.title(archive, Words))
        assertEquals("Archive 1 message?", ChatRules.title(AiChange.Archive(refs(1)), Words))
        assertEquals("Move 2 messages to Bills?", ChatRules.title(AiChange.Move(refs(2), "mb1", "Bills"), Words))
        assertEquals("Mark 4 messages as read?", ChatRules.title(AiChange.MarkRead(refs(4), true), Words))
        assertEquals("Mark 4 messages as unread?", ChatRules.title(AiChange.MarkRead(refs(4), false), Words))
        assertEquals("Star 2 messages?", ChatRules.title(AiChange.Star(refs(2), true), Words))
        assertEquals("Remove the star from 1 message?", ChatRules.title(AiChange.Star(refs(1), false), Words))
        assertEquals("Tag 1 message with Travel?", ChatRules.title(AiChange.Tag(refs(1), "l1", "Travel", true), Words))
        assertEquals("Remove Travel from 2 messages?", ChatRules.title(AiChange.Tag(refs(2), "l1", "Travel", false), Words))
        assertEquals("Add this event?", ChatRules.title(addEvent, Words))
        assertEquals("Add this task?", ChatRules.title(AiChange.AddEvent(event(isTask = true), "Private"), Words))
    }

    @Test fun whatWasDoneIsSaidInThePast() {
        assertEquals("Archived 3 messages", ChatRules.doneLine(archive, Words))
        assertEquals("Moved 1 message to Bills", ChatRules.doneLine(AiChange.Move(refs(1), "mb1", "Bills"), Words))
        assertEquals("Added the event", ChatRules.doneLine(addEvent, Words))
    }

    @Test fun everyMessageOfAChangeIsListed() {
        val many = refs(50)
        for (change in listOf(AiChange.Archive(many), AiChange.Move(many, "mb1", "Bills"), AiChange.MarkRead(many, true), AiChange.Star(many, true), AiChange.Tag(many, "l1", "Travel", true))) {
            assertEquals(many, ChatRules.messages(change))
        }
        assertTrue(ChatRules.messages(addEvent).isEmpty())
        assertFalse(ChatRules.scrollsInside(5))
        assertTrue(ChatRules.scrollsInside(6))
    }

    @Test fun onlyAConfirmChangeWarns() {
        assertNull(ChatRules.warning(proposal("p1", archive, AiRisk.CHANGE), Words))
        assertEquals("This changes 12 messages at once.", ChatRules.warning(proposal("p2", AiChange.Archive(refs(12)), AiRisk.CONFIRM), Words))
    }

    // ---- the fields of an event ----

    private val locale = Locale.UK
    private val day = DateTimeFormatter.ofLocalizedDate(FormatStyle.FULL).withLocale(locale)
    private val time = DateTimeFormatter.ofLocalizedTime(FormatStyle.SHORT).withLocale(locale)
    private val start = LocalDateTime.parse("2026-11-12T10:00:00")

    @Test fun anEventSaysDayStartAndEnd() {
        assertEquals("${day.format(start)}, ${time.format(start)} – ${time.format(start.plusHours(1))}", ChatRules.eventWhen(event(), locale, "Europe/Berlin", Words))
        // Over midnight the end names its day.
        val late = start.plusHours(20)
        assertEquals(
            "${day.format(start)}, ${time.format(start)} – ${day.format(late)}, ${time.format(late)}",
            ChatRules.eventWhen(event(duration = 72_000u), locale, "Europe/Berlin", Words),
        )
        // No length: the start alone.
        assertEquals("${day.format(start)}, ${time.format(start)}", ChatRules.eventWhen(event(duration = 0u), locale, "Europe/Berlin", Words))
    }

    @Test fun aZoneOtherThanThePhonesIsNamed() {
        val text = ChatRules.eventWhen(event(zone = "America/New_York"), locale, "Europe/Berlin", Words)
        assertTrue(text, text.endsWith(" (America/New_York)"))
        assertFalse(ChatRules.eventWhen(event(zone = null), locale, "Europe/Berlin", Words).contains("("))
    }

    @Test fun allDayEntriesNameTheirDays() {
        val midnight = LocalDateTime.parse("2026-11-12T00:00:00")
        assertEquals("${day.format(midnight)}, all day", ChatRules.eventWhen(event("2026-11-12T00:00:00", duration = 86_400u, allDay = true), locale, "Europe/Berlin", Words))
        assertEquals(
            "${day.format(midnight)} – ${day.format(midnight.plusDays(2))}, all day",
            ChatRules.eventWhen(event("2026-11-12T00:00:00", duration = 259_200u, allDay = true), locale, "Europe/Berlin", Words),
        )
    }

    @Test fun aTaskSaysWhenItIsDueAndAStartThatCannotBeReadIsShownAsItIs() {
        assertEquals("${day.format(start)}, ${time.format(start)}", ChatRules.eventWhen(event(duration = 0u, isTask = true), locale, "Europe/Berlin", Words))
        assertEquals("soon", ChatRules.eventWhen(event(start = "soon"), locale, "Europe/Berlin", Words))
    }

    @Test fun everyFieldOfTheEventIsALine() {
        val full = event(location = "Main Street 1", description = "Bring the card.")
        val lines = ChatRules.eventLines(full, "Private", locale, "Europe/Berlin", Words)
        assertEquals(listOf(EventField.TITLE, EventField.WHEN, EventField.CALENDAR, EventField.PLACE, EventField.DESCRIPTION), lines.map { it.field })
        assertEquals(listOf("Dentist", ChatRules.eventWhen(full, locale, "Europe/Berlin", Words), "Private", "Main Street 1", "Bring the card."), lines.map { it.value })
        // Empty fields have no line; a task is due.
        assertEquals(
            listOf(EventField.TITLE, EventField.DUE, EventField.CALENDAR),
            ChatRules.eventLines(event(isTask = true, duration = 0u), "Private", locale, "Europe/Berlin", Words).map { it.field },
        )
        // The card is the record: reminders, if the record has any, are shown.
        val alerts = ChatRules.eventLines(event().copy(alertMinutes = listOf(15u, 60u)), "Private", locale, "Europe/Berlin", Words)
        assertEquals(ChatRules.EventLine(EventField.REMINDERS, "15 minutes before, 60 minutes before"), alerts.last())
        // How it repeats is said whole, after the reminders.
        val rule = uniffi.kweb_core.RepeatRule(uniffi.kweb_core.Frequency.WEEKLY, 2u, listOf("mo", "fr"), "2027-03-01", null)
        val repeating = ChatRules.eventLines(event().copy(alertMinutes = listOf(15u), repeat = rule), "Private", locale, "Europe/Berlin", Words)
        assertEquals(listOf(EventField.REMINDERS, EventField.REPEATS), repeating.takeLast(2).map { it.field })
        assertEquals("every 2 WEEKLY mo fr until 2027-03-01", repeating.last().value)
    }

    // ---- steps ----

    @Test fun everyToolHasAStepLine() {
        assertEquals(StepKind.SEARCH, ChatRules.stepKind(AiToolKind.SEARCH_MAIL))
        assertEquals(StepKind.EVENTS, ChatRules.stepKind(AiToolKind.LIST_EVENTS))
        assertEquals(StepKind.DRAFT, ChatRules.stepKind(AiToolKind.DRAFT_REPLY))
        for (tool in listOf(AiToolKind.ARCHIVE, AiToolKind.MOVE, AiToolKind.MARK, AiToolKind.TAG, AiToolKind.ADD_EVENT)) assertEquals(StepKind.SUGGEST, ChatRules.stepKind(tool))
        // Every tool the core has today has words of its own.
        for (tool in AiToolKind.entries) assertFalse("$tool", ChatRules.stepKind(tool) == StepKind.OTHER)
    }

    @Test fun aStepLineCarriesItsDetailOnOneLine() {
        assertEquals("Searching mail: invoice", ChatRules.stepLine(step(AiToolKind.SEARCH_MAIL, "invoice"), Words))
        assertEquals("Reading a message", ChatRules.stepLine(step(AiToolKind.READ_MESSAGE, "  "), Words))
        assertEquals("Searching mail: two lines", ChatRules.stepLine(step(AiToolKind.SEARCH_MAIL, "two\nlines"), Words))
    }

    // ---- layout ----

    @Test fun chipsThatFollowEachOtherAreOneGroup() {
        val chip = ChatItem.Chip(AiLink.Message(ref("m1")))
        val items = listOf(ChatItem.Mine("q"), chip, chip, chip, ChatItem.Theirs("a"), chip)
        assertEquals(0 to 1, ChatRules.chipRun(items, 0))
        assertEquals(0 to 3, ChatRules.chipRun(items, 1))
        assertEquals(1 to 3, ChatRules.chipRun(items, 2))
        assertEquals(2 to 3, ChatRules.chipRun(items, 3))
        assertEquals(0 to 1, ChatRules.chipRun(items, 4))
        assertEquals(0 to 1, ChatRules.chipRun(items, 5))
    }

    @Test
    fun a_card_the_core_applied_by_itself_is_done_with_its_undo_and_one_it_could_not_is_failed_or_waiting() {
        val one = proposal("c:1", AiChange.Archive(refs(1)))
        val two = proposal("c:2", AiChange.MarkRead(refs(1), true))
        val three = proposal("c:3", AiChange.Star(refs(1), true))
        val four = proposal("c:4", AiChange.Archive(refs(2)))
        val results = listOf(
            AiAutoResult("c:1", applied = true, canUndo = true, leftOpen = false, message = ""),
            AiAutoResult("c:2", applied = false, canUndo = false, leftOpen = false, message = "one of these messages is no longer there"),
            AiAutoResult("c:3", applied = false, canUndo = false, leftOpen = true, message = "waits"),
        )
        val after = ChatRules.finished(running(), "r1", turn("Done.", proposals = listOf(one, two, three, four), automatic = results))
        val cards = after.items.filterIsInstance<ChatItem.Card>().map { it.state }
        assertEquals(CardState.Applied(canUndo = true, automatically = true), cards[0])
        assertEquals(CardState.Failed(UiMessage.Text("one of these messages is no longer there"), canUndo = true), cards[1])
        // Left for a tap, and one the core did not touch at all, both wait as in ask mode.
        assertEquals(CardState.Pending, cards[2])
        assertEquals(CardState.Pending, cards[3])
        assertNotNull(ChatRules.undo(cards[0]))
    }

    @Test
    fun the_rest_is_offered_on_a_waiting_card_only_when_the_core_allows_it_and_auto_is_off() {
        val plain = ChatItem.Card(proposal("c:1", AiChange.Archive(refs(1)), canAuto = true), CardState.Pending)
        assertTrue(ChatRules.canAcceptRest(plain, auto = false))
        assertFalse(ChatRules.canAcceptRest(plain, auto = true))
        assertFalse(ChatRules.canAcceptRest(plain.copy(state = CardState.Applying), auto = false))
        // A change the core marks not automatic (e.g. Confirm, folder/filter settings, repeating events) never offers it.
        val warned = ChatItem.Card(proposal("c:2", AiChange.Archive(refs(11)), AiRisk.CONFIRM, canAuto = false), CardState.Pending)
        assertFalse(ChatRules.canAcceptRest(warned, auto = false))
        val folderNotify = ChatItem.Card(proposal("c:3", AiChange.FolderNotify("w", "Work", true), AiRisk.CHANGE, canAuto = false), CardState.Pending)
        assertFalse(ChatRules.canAcceptRest(folderNotify, auto = false))
        val renameFolder = ChatItem.Card(proposal("c:4", AiChange.RenameFolder("w", "Work", "Jobs", ""), AiRisk.CHANGE, canAuto = false), CardState.Pending)
        assertFalse(ChatRules.canAcceptRest(renameFolder, auto = false))
    }

    @Test
    fun the_conversation_chip_can_be_removed_until_the_first_message_and_a_new_chat_clears_it_and_the_switch() {
        val about = AiAbout("t1", "Lunch", 2u, false)
        val chat = ready.copy(about = about, auto = true)
        assertTrue(ChatRules.aboutRemovable(chat))
        assertFalse(ChatRules.aboutRemovable(ready))
        assertFalse(ChatRules.aboutRemovable(ChatRules.sent(chat, "hi", "r1")))
        val fresh = ChatRules.cleared(chat, restarted = false)
        assertNull(fresh.about)
        assertFalse(fresh.auto)
    }

    @Test
    fun the_list_follows_the_end_until_the_user_scrolls_back_and_again_when_they_come_back() {
        // A list that grows under a still finger keeps what it was.
        assertTrue(ChatRules.followAfterScroll(scrolling = false, atEnd = false, scrolledBackward = false, following = true))
        assertFalse(ChatRules.followAfterScroll(scrolling = false, atEnd = false, scrolledBackward = true, following = false))
        // Scrolling back away from the end stops following; scrolling forward short of the end changes nothing.
        assertFalse(ChatRules.followAfterScroll(scrolling = true, atEnd = false, scrolledBackward = true, following = true))
        assertTrue(ChatRules.followAfterScroll(scrolling = true, atEnd = false, scrolledBackward = false, following = true))
        assertFalse(ChatRules.followAfterScroll(scrolling = true, atEnd = false, scrolledBackward = false, following = false))
        assertTrue(ChatRules.followAfterScroll(scrolling = true, atEnd = true, scrolledBackward = false, following = false))
    }

    @Test
    fun jump_to_latest_is_offered_away_from_the_end_or_while_the_list_can_still_scroll_forward() {
        assertTrue(ChatRules.jumpOffered(following = false, canScrollForward = true, itemCount = 3))
        assertTrue(ChatRules.jumpOffered(following = true, canScrollForward = true, itemCount = 3))
        assertFalse(ChatRules.jumpOffered(following = true, canScrollForward = false, itemCount = 3))
        assertFalse(ChatRules.jumpOffered(following = false, canScrollForward = true, itemCount = 0))
    }

    @Test
    fun a_picked_prompt_fills_a_blank_field_and_is_added_below_what_is_already_typed() {
        assertEquals("Summarise my unread mail", ChatRules.pickedPrompt("  ", "Summarise my unread mail"))
        assertEquals("Draft a reply\nSummarise my unread mail", ChatRules.pickedPrompt("Draft a reply \n", "Summarise my unread mail"))
    }

    // ---- filters, the away message, new labels and folders ----

    private val rule = """{"id":"","name":"News","enabled":true,"matchType":"any","conditions":[""" +
        """{"field":"from","comparator":"contains","value":"news"},{"field":"subject","comparator":"is","value":"Weekly"}],""" +
        """"actions":[{"type":"move","value":"Work/News","mailboxId":"w"},{"type":"mark_read"}],"stopProcessing":true}"""

    @Test
    fun a_filter_card_shows_the_whole_rule_line_by_line() {
        val change = AiChange.AddFilter(rule)
        assertEquals(ChangeKind.ADD_FILTER, ChatRules.kind(change))
        assertTrue(ChatRules.isSetting(change))
        assertTrue(ChatRules.messages(change).isEmpty())
        assertEquals("Add the filter rule “News”?", ChatRules.title(change, Words))
        assertEquals(
            listOf(
                DetailLine(DetailField.NAME, "News"),
                DetailLine(DetailField.MATCH, "Any condition"),
                DetailLine(DetailField.CONDITION, "from contains news"),
                DetailLine(DetailField.CONDITION, "subject is Weekly"),
                DetailLine(DetailField.ACTION, "move Work/News"),
                DetailLine(DetailField.ACTION, "mark_read"),
                DetailLine(DetailField.STOP, "Yes"),
            ),
            ChatRules.detailLines(change, Words, Locale.UK, java.time.ZoneId.of("UTC")),
        )
        val off = AiChange.ToggleFilter("r1", rule.replace("\"id\":\"\"", "\"id\":\"r1\""), false)
        assertEquals("Switch off the filter rule “News”?", ChatRules.title(off, Words))
        assertEquals(DetailLine(DetailField.STATE, "On"), ChatRules.detailLines(off, Words, Locale.UK, java.time.ZoneId.of("UTC"))[1])
        val changed = AiChange.ChangeFilter("r1", rule, rule.replace("News", "Letters"))
        val lines = ChatRules.detailLines(changed, Words, Locale.UK, java.time.ZoneId.of("UTC"))
        assertEquals(DetailLine(DetailField.NAME, "Letters"), lines.first())
        assertEquals(DetailField.BEFORE, lines.last().field)
    }

    @Test
    fun a_card_that_cannot_be_read_is_not_approved_and_warnings_fit_the_kind() {
        assertFalse(ChatRules.canApprove(AiChange.AddFilter("not json")))
        assertTrue(ChatRules.canApprove(AiChange.AddFilter(rule)))
        val away = AiChange.SetAway(AwayMessage(isEnabled = true, from = null, until = null, subject = "", text = "Away."))
        assertEquals("Sent to everyone", ChatRules.warning(proposal("1", away, AiRisk.CONFIRM), Words))
        assertEquals("Wide rule", ChatRules.warning(proposal("2", AiChange.AddFilter(rule), AiRisk.CONFIRM), Words))
        assertNull(ChatRules.warning(proposal("3", AiChange.AddFilter(rule)), Words))
        val spam = AiChange.AddFilter(rule.replace("\"stopProcessing\":true", "\"stopProcessing\":true,\"includeSpam\":true"))
        assertTrue(ChatRules.detailLines(spam, Words, Locale.UK, java.time.ZoneId.of("UTC")).any { it.field == DetailField.SPAM })
    }

    @Test
    fun the_away_card_shows_subject_text_and_both_ends() {
        val change = AiChange.SetAway(AwayMessage(isEnabled = true, from = null, until = 1_798_405_199L, subject = "Away", text = "Back on Monday."))
        assertEquals("Switch on the away message?", ChatRules.title(change, Words))
        val lines = ChatRules.detailLines(change, Words, Locale.UK, java.time.ZoneId.of("Europe/Istanbul"))
        assertEquals(listOf(DetailField.SUBJECT, DetailField.TEXT, DetailField.FROM, DetailField.UNTIL), lines.map { it.field })
        assertEquals("Now", lines[2].value)
        assertTrue(lines[3].value, lines[3].value.contains("2026") && lines[3].value.contains("23:59"))
        assertTrue(ChatRules.detailLines(AiChange.EndAway, Words, Locale.UK, java.time.ZoneId.of("UTC")).isEmpty())
    }

    @Test
    fun a_new_folder_names_its_place_and_a_failed_setting_can_be_tried_again() {
        val folder = AiChange.CreateFolder("Taxes", null, "")
        assertEquals("Create the folder “Taxes”?", ChatRules.title(folder, Words))
        assertEquals(DetailLine(DetailField.IN, "Top level"), ChatRules.detailLines(folder, Words, Locale.UK, java.time.ZoneId.of("UTC"))[1])
        val failed = ChatRules.applyFailed(folder, CoreException.Temporary("offline"))
        assertEquals(CardState.Failed(UiMessage.Text("offline"), canUndo = false, canRetry = true), failed)
        val refused = ChatRules.applyFailed(AiChange.CreateLabel("x"), CoreException.Invalid("there is a label with that name already"))
        assertEquals(false, (refused as CardState.Failed).canRetry)
        assertEquals(StepKind.SUGGEST, ChatRules.stepKind(AiToolKind.ADD_FILTER))
        assertEquals(StepKind.FILTERS, ChatRules.stepKind(AiToolKind.LIST_FILTERS))
    }

    @Test
    fun folder_label_and_rule_order_cards_show_what_changes_and_deleting_warns() {
        val utc = java.time.ZoneId.of("UTC")
        val rename = AiChange.RenameFolder("w", "Work", "Jobs", "")
        assertEquals(ChangeKind.RENAME_FOLDER, ChatRules.kind(rename))
        assertTrue(ChatRules.isSetting(rename))
        assertEquals("Renamed the folder “Work” to “Jobs”", ChatRules.doneLine(rename, Words))
        assertEquals(
            listOf(DetailLine(DetailField.NAME, "Jobs"), DetailLine(DetailField.BEFORE, "Work"), DetailLine(DetailField.IN, "Top level")),
            ChatRules.detailLines(rename, Words, Locale.UK, utc),
        )
        val move = AiChange.MoveFolder("t", "Taxes", "w", "Work", null, "")
        assertEquals(
            listOf(DetailLine(DetailField.NAME, "Taxes"), DetailLine(DetailField.IN, "Top level"), DetailLine(DetailField.BEFORE, "Work")),
            ChatRules.detailLines(move, Words, Locale.UK, utc),
        )
        val delete = AiChange.DeleteFolder("o", "Old", "w", "Work")
        assertEquals("delete folder", ChatRules.warning(proposal("1", delete, AiRisk.CONFIRM), Words))
        val label = AiChange.DeleteLabel("todo", "To do")
        assertEquals("delete label", ChatRules.warning(proposal("2", label, AiRisk.CONFIRM), Words))
        assertEquals(listOf(DetailLine(DetailField.NAME, "To do")), ChatRules.detailLines(label, Words, Locale.UK, utc))
        val bell = AiChange.FolderNotify("w", "Work", false)
        assertEquals(ChangeKind.FOLDER_NOTIFY_OFF, ChatRules.kind(bell))
        assertEquals(DetailLine(DetailField.NEW_STATE, "Off"), ChatRules.detailLines(bell, Words, Locale.UK, utc)[1])

        val moved = AiChange.MoveFilter("r1", rule, listOf("r1", "r2", "r3"), 1u, 3u)
        assertEquals(ChangeKind.MOVE_FILTER, ChatRules.kind(moved))
        val lines = ChatRules.detailLines(moved, Words, Locale.UK, utc)
        assertEquals(DetailLine(DetailField.NAME, "News"), lines.first())
        assertEquals(listOf(DetailLine(DetailField.POSITION, "3 of 3"), DetailLine(DetailField.BEFORE, "1 of 3")), lines.takeLast(2))
        val removed = AiChange.RemoveFilter("r1", rule)
        assertEquals("remove rule", ChatRules.warning(proposal("3", removed, AiRisk.CONFIRM), Words))
        assertTrue(ChatRules.canApprove(removed))
        assertFalse(ChatRules.canApprove(AiChange.RemoveFilter("r1", "not json")))
        assertFalse(ChatRules.canApprove(AiChange.MoveFilter("r1", "not json", listOf("r1"), 1u, 1u)))
        assertEquals(StepKind.SUGGEST, ChatRules.stepKind(AiToolKind.DELETE_FOLDER))
        assertEquals(StepKind.SUGGEST, ChatRules.stepKind(AiToolKind.MOVE_FILTER))
    }
}
