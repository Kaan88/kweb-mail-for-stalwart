package ovh.kweb.mail.ui.list

import uniffi.kweb_core.ListFilter
import uniffi.kweb_core.Mailbox
import uniffi.kweb_core.MessageHeader

/** The mail list of a label (shown like a folder). Pure. */
object LabelListRules {
    /**
     * [messages] as the list shows them: newest first, without mail in Trash or Spam (a label's mail is in any folder, but
     * deleted and junk mail does not belong in a working list), and cut by the chip [filter].
     */
    fun rows(messages: List<MessageHeader>, mailboxes: List<Mailbox>, filter: ListFilter): List<MessageHeader> {
        val hidden = mailboxes.filter { it.role == "trash" || it.role == "junk" }.map { it.id }.toSet()
        return messages
            .filter { m -> m.mailboxIds.isEmpty() || m.mailboxIds.any { it !in hidden } }
            .filter {
                when (filter) {
                    ListFilter.ALL -> true
                    ListFilter.UNREAD -> it.isUnread
                    ListFilter.FLAGGED -> it.isFlagged
                    ListFilter.ATTACHMENTS -> it.hasAttachment
                }
            }
            .sortedByDescending { it.receivedAt }
    }
}
