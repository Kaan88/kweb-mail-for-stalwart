package ovh.kweb.mail.ui.assistant.chat

import android.content.res.Resources
import java.util.Locale
import ovh.kweb.mail.R
import ovh.kweb.mail.ui.calendar.EventWording
import ovh.kweb.mail.ui.calendar.ResourceWords
import uniffi.kweb_core.DeleteRole
import uniffi.kweb_core.RepeatRule
import ovh.kweb.mail.ui.assistant.chat.ChatRules.ChangeKind
import ovh.kweb.mail.ui.assistant.chat.ChatRules.StepKind
import ovh.kweb.mail.ui.filters.FilterLabels
import ovh.kweb.mail.ui.filters.FilterWords

/** The fragments of text the chat's rules put together, so that the rules stay plain Kotlin a unit test can run. */
interface ChatWords {
    /** "Searching mail". */
    fun step(kind: StepKind): String

    /** "Searching mail: invoice" ([line] is [step]'s text). */
    fun stepWithDetail(line: String, detail: String): String

    /** The question of a card: "Archive 3 messages?", "Move 2 messages to Bills?" ([target] is the folder or the label). */
    fun title(kind: ChangeKind, count: Int, target: String): String

    /** What a card says once it was done: "Archived 3 messages". [second] is the new name when renaming a folder. */
    fun done(kind: ChangeKind, count: Int, target: String, second: String = ""): String

    /** The warning of a change over many messages. */
    fun warning(count: Int): String

    /** "Thursday, 12 November 2026, all day". */
    fun allDay(day: String): String

    /** "... 10:00 (Europe/Berlin)", for a time in another zone than the phone's. */
    fun inZone(time: String, zone: String): String

    /** "15 minutes before". */
    fun reminder(minutes: Int): String

    /** What the "Repeats" line says (also "Stop" of a rule: yes). */
    fun repeats(): String

    /** How a new entry repeats, as the calendar says it: "Every 2 weeks on Mon, Fri, until 1 Mar 2027". */
    fun repeatRule(rule: RepeatRule, locale: Locale): String

    /** The filter editor's words for fields, comparators and actions. */
    fun filterWords(): FilterWords

    /** "All conditions must match" or "Any condition is enough". */
    fun ruleMatch(all: Boolean): String

    /** "On" or "Off". */
    fun ruleState(on: Boolean): String

    /** The away message's start when none is set: "Now". */
    fun awayStart(): String

    /** Its end when none is set: "Until switched off". */
    fun awayEnd(): String

    /** Where a new folder goes when it has no parent. */
    fun topLevel(): String

    /** The warning of an away message card: its text goes to everyone who writes. */
    fun awayWarning(): String

    /** The warning of a rule that matches all mail or stops the rules after it. */
    fun ruleWarning(): String

    /** A task without a due date. */
    fun noDue(): String

    /** The warning of a card that deletes a task. */
    fun deleteTaskWarning(): String

    /** The warning of a card that deletes an event: who is told, by the user's role on it. */
    fun deleteEventWarning(role: DeleteRole): String

    /** The warning of a change of a meeting the user organises with guests. */
    fun guestsUpdateWarning(): String

    /** "This occurrence only". */
    fun oneOccurrence(): String

    /** "The whole series". */
    fun wholeSeries(): String

    /** "Wednesday … 10:00, 45 minutes". */
    fun lasting(start: String, minutes: Int): String

    /** A field that was empty. */
    fun none(): String

    /** "The whole series: only the time of day changes". */
    fun wholeSeriesTime(): String

    /** "Wednesday …, 2 days". */
    fun lastingDays(start: String, days: Int): String

    /** "Ann, Bo and 3 more". */
    fun andMore(list: String, more: Int): String

    /** "Accept", "Maybe", "Decline" for "accepted", "tentative", "declined". */
    fun answer(status: String): String

    /** What a block rule does. */
    fun blockAction(): String

    /** "A one-click request to <host>". */
    fun unsubscribeRequest(host: String): String

    /** "A mail to <address>, from the address the mail came to". */
    fun unsubscribeMail(address: String): String

    fun replyWarning(organiser: String): String

    fun spamWarning(count: Int): String

    fun blockWarning(address: String): String

    fun unsubscribeWarning(): String

    fun trashWarning(count: Int): String

    /** "Your filters are switched on too: 3 other rules start running". */
    fun deleteContactWarning(): String

    /** An address on a draft that is not in the conversation, the contacts or the user's own, flagged. */
    fun unknownAddress(address: String): String

    fun unknownWarning(): String

    /** A rule's place in the order: "2 of 5". */
    fun rulePosition(at: Int, of: Int): String

    /** The warning of a card that deletes an empty folder. */
    fun deleteFolderWarning(): String

    /** The warning of a card that takes a label off the list. */
    fun deleteLabelWarning(): String

    /** The warning of a card that removes a filter rule. */
    fun removeFilterWarning(): String

    fun filtersStart(rules: Int): String

    /** "3 messages are unread now", on a card that marks a folder read. */
    fun folderUnread(count: Int): String

    /** The warning of a card that marks a whole folder read: older mail on the server too, Undo for what the phone keeps. */
    fun markFolderWarning(): String

    fun notSpamWarning(count: Int): String

    /** The warning of a card that deletes mail for good: it cannot be undone. */
    fun deleteForeverWarning(count: Int): String

    /** What trusting a sender with pictures does. */
    fun trustAction(): String

    /** What taking a sender off the trusted senders does. */
    fun untrustAction(): String

    /** The warning of a card that trusts a sender with pictures: loading them tells the sender. */
    fun trustWarning(address: String): String

    /** The warning of a card that takes a scheduled message back to Drafts. */
    fun cancelScheduledWarning(): String

    /** The warning of a card that changes the signature of a sending address: it goes under every new mail. */
    fun signatureWarning(): String

    /** The warning of a card that makes a masked address: Undo cannot take it back. */
    fun newMaskedWarning(): String

    /** The warning of a card that deletes a masked address: mail to it is turned away for good. */
    fun deleteMaskedWarning(): String

    /** The warning of a card that switches a masked address off: mail to it is turned away while it is off. */
    fun maskedOffWarning(): String
}

/** The chat's wording from the string resources. */
class ResourceChatWords(private val resources: Resources) : ChatWords {
    override fun step(kind: StepKind): String = resources.getString(
        when (kind) {
            StepKind.SEARCH -> R.string.chat_step_search
            StepKind.LIST -> R.string.chat_step_list
            StepKind.READ_MESSAGE -> R.string.chat_step_read_message
            StepKind.READ_THREAD -> R.string.chat_step_read_thread
            StepKind.FOLDERS -> R.string.chat_step_folders
            StepKind.LABELS -> R.string.chat_step_labels
            StepKind.EVENTS -> R.string.chat_step_events
            StepKind.EVENT -> R.string.chat_step_event
            StepKind.OPEN -> R.string.chat_step_open
            StepKind.DRAFT -> R.string.chat_step_draft
            StepKind.SUGGEST -> R.string.chat_step_suggest
            StepKind.FILTERS -> R.string.chat_step_filters
            StepKind.AWAY -> R.string.chat_step_away
            StepKind.CONTACTS -> R.string.chat_step_contacts
            StepKind.SCHEDULED -> R.string.chat_step_scheduled
            StepKind.PICTURES -> R.string.chat_step_pictures
            StepKind.ADDRESSES -> R.string.chat_step_addresses
            StepKind.OTHER -> R.string.chat_step_other
        },
    )

    override fun stepWithDetail(line: String, detail: String): String = resources.getString(R.string.chat_step_with_detail, line, detail)

    override fun title(kind: ChangeKind, count: Int, target: String): String = when (kind) {
        ChangeKind.ARCHIVE -> resources.getQuantityString(R.plurals.chat_archive_q, count, count)
        ChangeKind.MOVE -> resources.getQuantityString(R.plurals.chat_move_q, count, count, target)
        ChangeKind.MARK_READ -> resources.getQuantityString(R.plurals.chat_mark_read_q, count, count)
        ChangeKind.MARK_UNREAD -> resources.getQuantityString(R.plurals.chat_mark_unread_q, count, count)
        ChangeKind.STAR -> resources.getQuantityString(R.plurals.chat_star_q, count, count)
        ChangeKind.UNSTAR -> resources.getQuantityString(R.plurals.chat_unstar_q, count, count)
        ChangeKind.TAG -> resources.getQuantityString(R.plurals.chat_tag_q, count, count, target)
        ChangeKind.UNTAG -> resources.getQuantityString(R.plurals.chat_untag_q, count, count, target)
        ChangeKind.ADD_EVENT -> resources.getString(R.string.chat_add_event_q)
        ChangeKind.ADD_TASK -> resources.getString(R.string.chat_add_task_q)
        ChangeKind.ADD_FILTER -> resources.getString(R.string.chat_add_filter_q, target)
        ChangeKind.CHANGE_FILTER -> resources.getString(R.string.chat_change_filter_q, target)
        ChangeKind.FILTER_ON -> resources.getString(R.string.chat_filter_on_q, target)
        ChangeKind.FILTER_OFF -> resources.getString(R.string.chat_filter_off_q, target)
        ChangeKind.SET_AWAY -> resources.getString(R.string.chat_set_away_q)
        ChangeKind.END_AWAY -> resources.getString(R.string.chat_end_away_q)
        ChangeKind.NEW_LABEL -> resources.getString(R.string.chat_new_label_q, target)
        ChangeKind.NEW_FOLDER -> resources.getString(R.string.chat_new_folder_q, target)
        ChangeKind.TASK_DONE -> resources.getString(R.string.chat_task_done_q, target)
        ChangeKind.TASK_UNDONE -> resources.getString(R.string.chat_task_undone_q, target)
        ChangeKind.TASK_DUE -> resources.getString(R.string.chat_task_due_q, target)
        ChangeKind.DELETE_TASK -> resources.getString(R.string.chat_delete_task_q, target)
        ChangeKind.CHANGE_EVENT -> resources.getString(R.string.chat_change_event_q, target)
        ChangeKind.DELETE_EVENT -> resources.getString(R.string.chat_delete_event_q, target)
        ChangeKind.ANSWER_INVITATION -> resources.getString(R.string.chat_answer_q, target)
        ChangeKind.REPORT_SPAM -> resources.getQuantityString(R.plurals.chat_spam_q, count, count)
        ChangeKind.BLOCK_SENDER -> resources.getString(R.string.chat_block_q, target)
        ChangeKind.UNSUBSCRIBE -> resources.getString(R.string.chat_unsubscribe_q)
        ChangeKind.MOVE_TO_TRASH -> resources.getQuantityString(R.plurals.chat_trash_q, count, count)
        ChangeKind.SAVE_DRAFT -> resources.getString(R.string.chat_save_draft_q)
        ChangeKind.ADD_CONTACT -> resources.getString(R.string.chat_add_contact_q, target)
        ChangeKind.CHANGE_CONTACT -> resources.getString(R.string.chat_change_contact_q, target)
        ChangeKind.DELETE_CONTACT -> resources.getString(R.string.chat_delete_contact_q, target)
        ChangeKind.MARK_FOLDER_READ -> resources.getString(R.string.chat_mark_folder_read_q, target)
        ChangeKind.NOT_SPAM -> resources.getQuantityString(R.plurals.chat_not_spam_q, count, count)
        ChangeKind.DELETE_FOREVER -> resources.getQuantityString(R.plurals.chat_delete_forever_q, count, count)
        ChangeKind.RENAME_FOLDER -> resources.getString(R.string.chat_rename_folder_q, target)
        ChangeKind.MOVE_FOLDER -> resources.getString(R.string.chat_move_folder_q, target)
        ChangeKind.DELETE_FOLDER -> resources.getString(R.string.chat_delete_folder_q, target)
        ChangeKind.FOLDER_NOTIFY_ON -> resources.getString(R.string.chat_folder_notify_on_q, target)
        ChangeKind.FOLDER_NOTIFY_OFF -> resources.getString(R.string.chat_folder_notify_off_q, target)
        ChangeKind.DELETE_LABEL -> resources.getString(R.string.chat_delete_label_q, target)
        ChangeKind.MOVE_FILTER -> resources.getString(R.string.chat_move_filter_q, target)
        ChangeKind.REMOVE_FILTER -> resources.getString(R.string.chat_remove_filter_q, target)
        ChangeKind.CANCEL_SCHEDULED -> resources.getString(R.string.chat_cancel_scheduled_q)
        ChangeKind.TRUST_SENDER -> resources.getString(R.string.chat_trust_q, target)
        ChangeKind.UNTRUST_SENDER -> resources.getString(R.string.chat_untrust_q, target)
        ChangeKind.CHANGE_SENDER -> resources.getString(R.string.chat_change_sender_q, target)
        ChangeKind.NEW_MASKED -> resources.getString(R.string.chat_new_masked_q)
        ChangeKind.CHANGE_MASKED -> resources.getString(R.string.chat_change_masked_q, target)
        ChangeKind.DELETE_MASKED -> resources.getString(R.string.chat_delete_masked_q, target)
    }

    override fun done(kind: ChangeKind, count: Int, target: String, second: String): String = when (kind) {
        ChangeKind.ARCHIVE -> resources.getQuantityString(R.plurals.chat_archived, count, count)
        ChangeKind.MOVE -> resources.getQuantityString(R.plurals.chat_moved, count, count, target)
        ChangeKind.MARK_READ -> resources.getQuantityString(R.plurals.chat_marked_read, count, count)
        ChangeKind.MARK_UNREAD -> resources.getQuantityString(R.plurals.chat_marked_unread, count, count)
        ChangeKind.STAR -> resources.getQuantityString(R.plurals.chat_starred, count, count)
        ChangeKind.UNSTAR -> resources.getQuantityString(R.plurals.chat_unstarred, count, count)
        ChangeKind.TAG -> resources.getQuantityString(R.plurals.chat_tagged, count, count, target)
        ChangeKind.UNTAG -> resources.getQuantityString(R.plurals.chat_untagged, count, count, target)
        ChangeKind.ADD_EVENT -> resources.getString(R.string.chat_added_event)
        ChangeKind.ADD_TASK -> resources.getString(R.string.chat_added_task)
        ChangeKind.ADD_FILTER -> resources.getString(R.string.chat_added_filter, target)
        ChangeKind.CHANGE_FILTER -> resources.getString(R.string.chat_changed_filter, target)
        ChangeKind.FILTER_ON -> resources.getString(R.string.chat_filter_switched_on, target)
        ChangeKind.FILTER_OFF -> resources.getString(R.string.chat_filter_switched_off, target)
        ChangeKind.SET_AWAY -> resources.getString(R.string.chat_away_set)
        ChangeKind.END_AWAY -> resources.getString(R.string.chat_away_ended)
        ChangeKind.NEW_LABEL -> resources.getString(R.string.chat_label_created, target)
        ChangeKind.NEW_FOLDER -> resources.getString(R.string.chat_folder_created, target)
        ChangeKind.TASK_DONE -> resources.getString(R.string.chat_task_marked_done, target)
        ChangeKind.TASK_UNDONE -> resources.getString(R.string.chat_task_marked_undone, target)
        ChangeKind.TASK_DUE -> resources.getString(R.string.chat_task_due_changed, target)
        ChangeKind.DELETE_TASK -> resources.getString(R.string.chat_task_deleted, target)
        ChangeKind.CHANGE_EVENT -> resources.getString(R.string.chat_event_changed, target)
        ChangeKind.DELETE_EVENT -> resources.getString(R.string.chat_event_deleted, target)
        ChangeKind.ANSWER_INVITATION -> resources.getString(R.string.chat_answered, target)
        ChangeKind.REPORT_SPAM -> resources.getQuantityString(R.plurals.chat_spam_done, count, count)
        ChangeKind.BLOCK_SENDER -> resources.getString(R.string.chat_blocked, target)
        ChangeKind.UNSUBSCRIBE -> resources.getString(R.string.chat_unsubscribed)
        ChangeKind.MOVE_TO_TRASH -> resources.getQuantityString(R.plurals.chat_trash_done, count, count)
        ChangeKind.SAVE_DRAFT -> resources.getString(R.string.chat_draft_saved, target)
        ChangeKind.ADD_CONTACT -> resources.getString(R.string.chat_contact_added, target)
        ChangeKind.CHANGE_CONTACT -> resources.getString(R.string.chat_contact_changed, target)
        ChangeKind.DELETE_CONTACT -> resources.getString(R.string.chat_contact_deleted, target)
        ChangeKind.MARK_FOLDER_READ -> resources.getString(R.string.chat_folder_marked_read, target)
        ChangeKind.NOT_SPAM -> resources.getQuantityString(R.plurals.chat_not_spam_done, count, count)
        ChangeKind.DELETE_FOREVER -> resources.getQuantityString(R.plurals.chat_delete_forever_done, count, count)
        ChangeKind.RENAME_FOLDER -> resources.getString(R.string.chat_folder_renamed, target, second)
        ChangeKind.MOVE_FOLDER -> resources.getString(R.string.chat_folder_moved, target)
        ChangeKind.DELETE_FOLDER -> resources.getString(R.string.chat_folder_deleted, target)
        ChangeKind.FOLDER_NOTIFY_ON -> resources.getString(R.string.chat_folder_notify_on_done, target)
        ChangeKind.FOLDER_NOTIFY_OFF -> resources.getString(R.string.chat_folder_notify_off_done, target)
        ChangeKind.DELETE_LABEL -> resources.getString(R.string.chat_label_deleted, target)
        ChangeKind.MOVE_FILTER -> resources.getString(R.string.chat_filter_moved, target)
        ChangeKind.REMOVE_FILTER -> resources.getString(R.string.chat_filter_removed, target)
        ChangeKind.CANCEL_SCHEDULED -> resources.getString(R.string.chat_scheduled_cancelled)
        ChangeKind.TRUST_SENDER -> resources.getString(R.string.chat_trusted, target)
        ChangeKind.UNTRUST_SENDER -> resources.getString(R.string.chat_untrusted, target)
        ChangeKind.CHANGE_SENDER -> resources.getString(R.string.chat_sender_changed, target)
        ChangeKind.NEW_MASKED -> resources.getString(R.string.chat_masked_created)
        ChangeKind.CHANGE_MASKED -> resources.getString(R.string.chat_masked_changed, target)
        ChangeKind.DELETE_MASKED -> resources.getString(R.string.chat_masked_deleted, target)
    }

    override fun warning(count: Int): String = resources.getQuantityString(R.plurals.chat_warning, count, count)

    override fun allDay(day: String): String = resources.getString(R.string.chat_event_all_day, day)

    override fun inZone(time: String, zone: String): String = resources.getString(R.string.chat_event_zone, time, zone)

    override fun reminder(minutes: Int): String = resources.getQuantityString(R.plurals.chat_event_reminder, minutes, minutes)

    override fun repeats(): String = resources.getString(R.string.chat_event_repeats_value)

    override fun repeatRule(rule: RepeatRule, locale: Locale): String = EventWording.repeat(rule, locale, ResourceWords(resources))

    override fun filterWords(): FilterWords = FilterLabels.words(resources)

    override fun ruleMatch(all: Boolean): String =
        resources.getString(if (all) R.string.chat_rule_match_all else R.string.chat_rule_match_any)

    override fun ruleState(on: Boolean): String = resources.getString(if (on) R.string.chat_rule_on else R.string.chat_rule_off)

    override fun awayStart(): String = resources.getString(R.string.chat_away_from_now)

    override fun awayEnd(): String = resources.getString(R.string.chat_away_no_end)

    override fun topLevel(): String = resources.getString(R.string.chat_folder_top_level)

    override fun awayWarning(): String = resources.getString(R.string.chat_away_warning)

    override fun ruleWarning(): String = resources.getString(R.string.chat_rule_warning)

    override fun noDue(): String = resources.getString(R.string.chat_task_no_due)

    override fun deleteTaskWarning(): String = resources.getString(R.string.chat_delete_task_warning)

    override fun deleteEventWarning(role: DeleteRole): String = resources.getString(
        when (role) {
            DeleteRole.ORGANISER -> R.string.chat_delete_event_organiser
            DeleteRole.ORGANISER_PAST -> R.string.chat_delete_event_organiser_past
            DeleteRole.GUEST -> R.string.chat_delete_event_guest
            else -> R.string.chat_delete_event_warning
        },
    )

    override fun guestsUpdateWarning(): String = resources.getString(R.string.chat_change_event_guests)

    override fun oneOccurrence(): String = resources.getString(R.string.chat_event_one_occurrence)

    override fun wholeSeries(): String = resources.getString(R.string.chat_event_whole_series)

    override fun lasting(start: String, minutes: Int): String =
        resources.getQuantityString(R.plurals.chat_event_lasting, minutes, start, minutes)

    override fun none(): String = resources.getString(R.string.chat_field_none)

    override fun wholeSeriesTime(): String = resources.getString(R.string.chat_event_series_time)

    override fun answer(status: String): String = resources.getString(
        when (status) {
            "accepted" -> R.string.chat_answer_accept
            "tentative" -> R.string.chat_answer_maybe
            else -> R.string.chat_answer_decline
        },
    )

    override fun blockAction(): String = resources.getString(R.string.chat_block_action)

    override fun unsubscribeRequest(host: String): String = resources.getString(R.string.chat_unsubscribe_request, host)

    override fun unsubscribeMail(address: String): String = resources.getString(R.string.chat_unsubscribe_mail, address)

    override fun replyWarning(organiser: String): String = resources.getString(R.string.chat_answer_warning, organiser)

    override fun spamWarning(count: Int): String = resources.getQuantityString(R.plurals.chat_spam_warning, count, count)

    override fun blockWarning(address: String): String = resources.getString(R.string.chat_block_warning, address)

    override fun unsubscribeWarning(): String = resources.getString(R.string.chat_unsubscribe_warning)

    override fun deleteContactWarning(): String = resources.getString(R.string.chat_delete_contact_warning)

    override fun unknownAddress(address: String): String = resources.getString(R.string.chat_unknown_address, address)

    override fun unknownWarning(): String = resources.getString(R.string.chat_unknown_warning)

    override fun rulePosition(at: Int, of: Int): String = resources.getString(R.string.chat_rule_position, at, of)

    override fun deleteFolderWarning(): String = resources.getString(R.string.chat_delete_folder_warning)

    override fun deleteLabelWarning(): String = resources.getString(R.string.chat_delete_label_warning)

    override fun removeFilterWarning(): String = resources.getString(R.string.chat_remove_filter_warning)

    override fun filtersStart(rules: Int): String = resources.getQuantityString(R.plurals.chat_block_filters_on, rules, rules)

    override fun signatureWarning(): String = resources.getString(R.string.chat_signature_warning)

    override fun newMaskedWarning(): String = resources.getString(R.string.chat_new_masked_warning)

    override fun deleteMaskedWarning(): String = resources.getString(R.string.chat_delete_masked_warning)

    override fun maskedOffWarning(): String = resources.getString(R.string.chat_masked_off_warning)

    override fun trashWarning(count: Int): String = resources.getQuantityString(R.plurals.chat_trash_warning, count, count)

    override fun folderUnread(count: Int): String = resources.getQuantityString(R.plurals.chat_folder_unread, count, count)

    override fun markFolderWarning(): String = resources.getString(R.string.chat_mark_folder_warning)

    override fun notSpamWarning(count: Int): String = resources.getQuantityString(R.plurals.chat_not_spam_warning, count, count)

    override fun deleteForeverWarning(count: Int): String =
        resources.getQuantityString(R.plurals.chat_delete_forever_warning, count, count)

    override fun andMore(list: String, more: Int): String =
        resources.getQuantityString(R.plurals.chat_guests_more, more, list, more)

    override fun lastingDays(start: String, days: Int): String =
        resources.getQuantityString(R.plurals.chat_event_lasting_days, days, start, days)

    override fun trustAction(): String = resources.getString(R.string.chat_trust_action)

    override fun untrustAction(): String = resources.getString(R.string.chat_untrust_action)

    override fun trustWarning(address: String): String = resources.getString(R.string.chat_trust_warning, address)

    override fun cancelScheduledWarning(): String = resources.getString(R.string.chat_cancel_scheduled_warning)
}
