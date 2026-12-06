package ovh.kweb.mail.ui.list

/** What the drawer offers, decided without Android. */
object DrawerRules {
    /**
     * "Shared with me" is shown unless the server said that nothing is shared with the account ([anyShared] false). While it
     * is not known (not asked yet, or the question failed, say offline) the entry stays, so a share is never out of reach.
     */
    fun sharedEntryShown(anyShared: Boolean?): Boolean = anyShared != false
}
