package ovh.kweb.mail.ui.compose

import uniffi.kweb_core.Attachment
import uniffi.kweb_core.Draft

/**
 * What becomes of a draft whose screen is gone, while picked files may still be going up. [pass] is made at once with
 * `uploading` on when files are, and once more when they have landed (or failed). No Android and no threads in here:
 * the caller holds the draft's lock around each pass.
 */
class LastSave(
    /** The draft as the screen showed it when it went. */
    private var draft: Draft,
    /** What the core held then, as the screen knew it; null when that was not known. */
    private val saved: Draft?,
    /** The files the screen knew of, also those the user had just removed: whatever else the core has landed later. */
    private var known: List<Attachment>,
    /** Whether a draft is still the blank message it was opened as. */
    private val untouched: (Draft) -> Boolean,
    private val store: Store,
) {
    interface Store {
        /** The draft as the core holds it, null when it is gone. */
        fun read(): Draft?

        fun save(draft: Draft)

        fun discard()
    }

    /** A pass has put the text in the core. */
    private var kept = false

    fun pass(uploading: Boolean) {
        var unread = false
        val stored = try {
            store.read()
        } catch (e: Exception) {
            // Without knowing which files landed a write could drop one. Only when it is all that can save the text it is made.
            if (uploading || kept) throw e
            unread = true
            null
        }
        val last = draft.copy(attachments = draft.attachments + ComposeRules.landed(stored?.attachments.orEmpty(), known)).let {
            if (stored == null) it else it.copy(serverId = stored.serverId, updatedAt = stored.updatedAt, sendError = stored.sendError, edited = stored.edited)
        }
        when {
            untouched(last) -> {
                // It may still get a file, or have got one that could not be read. Nothing was written, so what the core
                // holds, and [known] of it, stays as it was.
                if (uploading || unread) return
                store.discard()
            }
            stored != null && ComposeRules.sameContent(stored, last) -> Unit
            // Not there any more and nothing new was written: it is not brought back.
            stored == null && saved != null && ComposeRules.sameContent(saved, last) -> Unit
            else -> store.save(last)
        }
        // The core holds this now: the next pass goes on from it.
        draft = last
        known = last.attachments
        kept = true
    }
}
