package ovh.kweb.mail.ui.thread

import androidx.compose.runtime.staticCompositionLocalOf

/**
 * What a card of the thread worked out once and must not work out again when the lazy list makes it anew (scrolled away
 * and back): the folded HTML of a body, and the height its page was shown at, so a page loaded again starts at that
 * height and the list does not jump. Held per thread screen; a few entries per message.
 */
class ThreadCaches {
    private val folded = HashMap<List<Any?>, String>()
    private val heights = HashMap<List<Any?>, Int>()

    fun folded(key: List<Any?>, make: () -> String): String = folded.getOrPut(key, make)

    private val fits = HashMap<List<Any?>, FitRules.Fit?>()

    fun fit(key: List<Any?>): FitRules.Fit? = fits[key]

    fun putFit(key: List<Any?>, fit: FitRules.Fit?) {
        fits[key] = fit
    }

    fun height(key: List<Any?>): Int? = heights[key]

    fun putHeight(key: List<Any?>, px: Int) {
        if (px > 0) heights[key] = px
    }
}

/** The caches of the thread screen around; null outside it (each card then works alone). */
val LocalThreadCaches = staticCompositionLocalOf<ThreadCaches?> { null }
