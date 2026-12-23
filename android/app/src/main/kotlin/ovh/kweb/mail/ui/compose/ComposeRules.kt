package ovh.kweb.mail.ui.compose

import uniffi.kweb_core.Address
import uniffi.kweb_core.Attachment
import uniffi.kweb_core.Draft
import uniffi.kweb_core.Identity

/** The rules of the compose screen that need no Android. */
object ComposeRules {
    /** How long after the last change the draft is saved. */
    const val AUTOSAVE_MILLIS = 2_000L

    /** The wait before the text in a recipient field is looked up. */
    const val SUGGEST_MILLIS = 300L

    /** What the draft is: sets the title of the screen. */
    enum class Kind { New, Reply, Forward }

    fun kind(draft: Draft): Kind = when {
        draft.sourceMessageId == null -> Kind.New
        draft.isForward -> Kind.Forward
        else -> Kind.Reply
    }

    /**
     * Original message attachments that can still be carried into this draft: only for a reply (never a new message or
     * a forward), never for an encrypted original (`quotesDecrypted`), and only files whose blob id is not already
     * attached to the draft.
     */
    fun attachableOriginalFiles(
        kind: Kind,
        quotesDecrypted: Boolean,
        originalFiles: List<Attachment>,
        currentAttachments: List<Attachment>,
    ): List<Attachment> {
        if (kind != Kind.Reply || quotesDecrypted || originalFiles.isEmpty()) return emptyList()
        val present = currentAttachments.mapTo(HashSet()) { it.blobId }
        return originalFiles.filter { it.blobId !in present }
    }

    /** Whether Compose should offer the action that carries the original message's attachments into this reply. */
    fun offersOriginalAttachments(
        kind: Kind,
        quotesDecrypted: Boolean,
        originalFiles: List<Attachment>,
        currentAttachments: List<Attachment>,
    ): Boolean = attachableOriginalFiles(kind, quotesDecrypted, originalFiles, currentAttachments).isNotEmpty()

    /** What the user can have changed: the rest of a draft is the core's bookkeeping. */
    fun sameContent(a: Draft, b: Draft): Boolean = a.identityId == b.identityId && a.to == b.to && a.cc == b.cc &&
        a.bcc == b.bcc && a.subject == b.subject && a.body == b.body && a.formats == b.formats &&
        a.attachments == b.attachments &&
        a.protection.sign == b.protection.sign && a.protection.encrypt == b.protection.encrypt

    /** The files in [stored] beyond those [known], counted: the same file added twice is there twice. */
    fun landed(stored: List<Attachment>, known: List<Attachment>): List<Attachment> =
        stored.toMutableList().apply { known.forEach { remove(it) } }

    /** The body a fresh new draft starts with for [signature], matching `compose::rules::with_signature("", sig)`. */
    fun startingBody(signature: String): String {
        val normalized = signature.replace("\r\n", "\n").trimEnd()
        return if (normalized.isBlank()) "" else "\n\n-- \n$normalized"
    }

    /**
     * Leaving throws the draft away instead of saving it: it was a blank new message when the
     * screen opened (no recipients, subject, attachments, formatting or user text, not an answer,
     * never edited and never on the server; the text may only be its sender's starting signature)
     * and nothing has been changed since. A [prefill] recipient the screen added itself is not a
     * change: the message is still untouched when it is the only addition.
     */
    fun discardsOnLeave(
        opened: Draft,
        now: Draft,
        prefill: Address? = null,
        identities: List<Identity> = emptyList(),
    ): Boolean = isBlankNew(opened, identities) &&
        (sameContent(opened, now) || (prefill != null && sameContent(opened.copy(to = listOf(prefill)), now)))

    /**
     * A draft nobody has written in yet. When [identities] does not name the draft's sender and
     * the body is non-empty, keep the draft (when in doubt, never discard).
     */
    fun isBlankNew(draft: Draft, identities: List<Identity> = emptyList()): Boolean {
        if (draft.edited || draft.sourceMessageId != null || draft.serverId != null ||
            draft.sendError != null || draft.to.isNotEmpty() || draft.cc.isNotEmpty() ||
            draft.bcc.isNotEmpty() || draft.subject.isNotBlank() || draft.attachments.isNotEmpty() ||
            draft.formats.isNotEmpty()
        ) return false
        if (draft.body.isEmpty()) return true
        val identity = identities.firstOrNull { it.id == draft.identityId } ?: return false
        return draft.body == startingBody(identity.signature)
    }
}
