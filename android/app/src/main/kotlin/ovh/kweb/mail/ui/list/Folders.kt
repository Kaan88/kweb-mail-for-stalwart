package ovh.kweb.mail.ui.list

import uniffi.kweb_core.Mailbox

/** A folder of the drawer with how deep it is nested. */
data class FolderEntry(val mailbox: Mailbox, val depth: Int)

object Folders {
    /** The folders with a role come first, in this order. */
    val ROLE_ORDER = listOf("inbox", "drafts", "sent", "archive", "junk", "trash")

    /**
     * The folders as the pickers and the folder screen list them: those with a role first, in [ROLE_ORDER], then the
     * rest as a tree by `parentId`, siblings by sort order and then name. A folder under a role folder is listed right
     * below it. A folder whose parent is missing counts as a top-level one.
     */
    fun ordered(mailboxes: List<Mailbox>): List<FolderEntry> = order(mailboxes, systemTogether = false)

    /**
     * The drawer's order: like [ordered], but the system folders stay together at the top. A folder under one (the Inbox's
     * own subfolders, say) is not listed under it: it starts a tree of its own after them.
     */
    fun drawerOrdered(mailboxes: List<Mailbox>): List<FolderEntry> = order(mailboxes, systemTogether = true)

    private fun order(mailboxes: List<Mailbox>, systemTogether: Boolean): List<FolderEntry> {
        val ids = mailboxes.map { it.id }.toSet()
        val roleIds = if (systemTogether) mailboxes.filter { it.role in ROLE_ORDER }.map { it.id }.toSet() else emptySet()
        // With the system folders together, the parent of a folder below one does not count: it is the top of a tree of its own.
        val byParent = mailboxes.groupBy { it.parentId?.takeIf { parent -> parent in ids && parent !in roleIds } }
        val roleFolders = mailboxes.filter { it.role in ROLE_ORDER }
            .sortedWith(compareBy<Mailbox> { ROLE_ORDER.indexOf(it.role) }.then(SIBLINGS))
        val out = mutableListOf<FolderEntry>()
        val seen = mutableSetOf<String>()

        fun add(mailbox: Mailbox, depth: Int) {
            if (!seen.add(mailbox.id)) return
            out += FolderEntry(mailbox, depth)
            byParent[mailbox.id].orEmpty().filter { it.role !in ROLE_ORDER }.sortedWith(SIBLINGS).forEach { add(it, depth + 1) }
        }

        roleFolders.forEach { if (systemTogether) { if (seen.add(it.id)) out += FolderEntry(it, 0) } else add(it, 0) }
        byParent[null].orEmpty().filter { it.role !in ROLE_ORDER }.sortedWith(SIBLINGS).forEach { add(it, 0) }
        // Folders in a parent cycle are not reachable from any top-level one; do not lose them.
        mailboxes.filter { it.id !in seen }.sortedWith(SIBLINGS).forEach { add(it, 0) }
        return out
    }

    /** The ids of the folders that have subfolders in [entries] (the drawer's order: a folder's subfolders follow it, one level deeper). */
    fun expandable(entries: List<FolderEntry>): Set<String> =
        entries.filterIndexed { i, e -> entries.getOrNull(i + 1)?.let { it.depth > e.depth } == true }.map { it.mailbox.id }.toSet()

    /** [entries] without what is under a folded folder (a folder in [collapsed] that has subfolders). */
    fun visible(entries: List<FolderEntry>, collapsed: Set<String>): List<FolderEntry> {
        if (collapsed.isEmpty()) return entries
        val parents = expandable(entries)
        val out = ArrayList<FolderEntry>()
        var hiddenBelow: Int? = null
        for (e in entries) {
            val limit = hiddenBelow
            if (limit != null && e.depth > limit) continue
            hiddenBelow = null
            out += e
            if (e.mailbox.id in collapsed && e.mailbox.id in parents) hiddenBelow = e.depth
        }
        return out
    }

    /**
     * The row of [visible] that stands for the shown folder [selectedId]: the folder itself, or, when it is hidden under a
     * folded folder, the nearest folded folder above it. Null when it is not in [entries] at all.
     */
    fun highlighted(entries: List<FolderEntry>, collapsed: Set<String>, selectedId: String?): String? {
        val at = entries.indexOfFirst { it.mailbox.id == selectedId }
        if (at < 0) return null
        val shown = visible(entries, collapsed).map { it.mailbox.id }.toSet()
        if (entries[at].mailbox.id in shown) return selectedId
        var depth = entries[at].depth
        for (i in at - 1 downTo 0) {
            if (entries[i].depth < depth) {
                if (entries[i].mailbox.id in shown) return entries[i].mailbox.id
                depth = entries[i].depth
            }
        }
        return null
    }

    /** Where the drawer scrolls to on opening: the top, or, when the shown folder is lower than the first screen, near it. */
    fun scrollTarget(selectedTop: Int?, selectedHeight: Int, viewport: Int): Int =
        if (selectedTop == null || viewport <= 0 || selectedTop + selectedHeight <= viewport) 0 else selectedTop - viewport / 3

    fun withRole(mailboxes: List<Mailbox>, role: String): Mailbox? = mailboxes.firstOrNull { it.role == role }

    private val SIBLINGS = compareBy<Mailbox>({ it.sortOrder }, { it.name.lowercase() })
}
