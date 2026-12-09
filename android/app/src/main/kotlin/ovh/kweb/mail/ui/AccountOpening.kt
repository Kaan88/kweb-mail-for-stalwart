package ovh.kweb.mail.ui

/**
 * What the app shows while it starts: nothing (a plain background) until the accounts were read and the active one's
 * session is open, the screens of the account once it is, and the "cannot be opened" screen only after a real attempt
 * to open it failed. On a cold start `signedIn` is true before the session opens; drawing the broken screen for that
 * moment offered a one-tap "Remove account" for a healthy account (outside UI audit, 2026-12-10).
 */
object AccountOpening {
    enum class Screen { BLANK, SIGN_IN, ACCOUNT, BROKEN }

    /**
     * [signedIn]: null until the accounts were read. [sessionId]: the account whose session the screens hold (it may
     * still be the previous one while a switch opens the next). [activeId]: the account the app is to show. [failedId]:
     * the account whose last open failed with no other account to show instead.
     */
    fun screen(signedIn: Boolean?, sessionId: String?, activeId: String?, failedId: String?): Screen = when {
        signedIn == null -> Screen.BLANK
        !signedIn -> Screen.SIGN_IN
        sessionId != null -> Screen.ACCOUNT
        failedId != null && failedId == activeId -> Screen.BROKEN
        else -> Screen.BLANK
    }
}
