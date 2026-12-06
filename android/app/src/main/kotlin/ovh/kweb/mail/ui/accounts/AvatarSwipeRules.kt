package ovh.kweb.mail.ui.accounts

/** Which way a vertical swipe on the avatar goes through the account order. */
enum class AvatarSwipe { NEXT, PREVIOUS }

/** Pure rules of the avatar swipe (up is the next account, down the previous, and the order wraps). */
object AvatarSwipeRules {
    /** How far (in dp) a vertical drag must go before it counts as a switch. */
    const val THRESHOLD_DP = 24

    /** The direction of a finished drag: [totalDrag] is positive downward. Null when it did not go far enough. */
    fun direction(totalDrag: Float, threshold: Float): AvatarSwipe? = when {
        totalDrag <= -threshold -> AvatarSwipe.NEXT
        totalDrag >= threshold -> AvatarSwipe.PREVIOUS
        else -> null
    }

    /** The account a swipe leads to, wrapping round and skipping accounts whose sign-in is needed; null when there is none. */
    fun target(rows: List<AccountRow>, swipe: AvatarSwipe): String? {
        if (rows.size < 2) return null
        val at = rows.indexOfFirst { it.active }
        if (at < 0) return null
        val step = if (swipe == AvatarSwipe.NEXT) 1 else rows.size - 1
        for (i in 1 until rows.size) {
            val row = rows[(at + step * i) % rows.size]
            if (!row.needsSignIn) return row.id
        }
        return null
    }
}
