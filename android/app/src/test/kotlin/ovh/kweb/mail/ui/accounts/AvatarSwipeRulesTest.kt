package ovh.kweb.mail.ui.accounts

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class AvatarSwipeRulesTest {
    private fun rows(active: Int, count: Int) =
        (0 until count).map { AccountRow("a$it", "A$it", "h", "a$it@h", "a$it@h", "A", 0, null, it == active, false) }

    @Test
    fun upIsNextAndDownIsPreviousAndTheOrderWraps() {
        val three = rows(1, 3)
        assertEquals("a2", AvatarSwipeRules.target(three, AvatarSwipe.NEXT))
        assertEquals("a0", AvatarSwipeRules.target(three, AvatarSwipe.PREVIOUS))
        assertEquals("a0", AvatarSwipeRules.target(rows(2, 3), AvatarSwipe.NEXT))
        assertEquals("a2", AvatarSwipeRules.target(rows(0, 3), AvatarSwipe.PREVIOUS))
        assertEquals("a0", AvatarSwipeRules.target(rows(1, 2), AvatarSwipe.NEXT))
        assertEquals("a0", AvatarSwipeRules.target(rows(1, 2), AvatarSwipe.PREVIOUS))
    }

    @Test
    fun anAccountThatNeedsSignInIsSkipped() {
        val r = rows(0, 4).mapIndexed { i, row -> if (i == 1 || i == 3) row.copy(needsSignIn = true) else row }
        assertEquals("a2", AvatarSwipeRules.target(r, AvatarSwipe.NEXT))
        assertEquals("a2", AvatarSwipeRules.target(r, AvatarSwipe.PREVIOUS))
        assertNull(AvatarSwipeRules.target(rows(0, 2).map { if (it.active) it else it.copy(needsSignIn = true) }, AvatarSwipe.NEXT))
    }

    @Test
    fun oneAccountOrNoneShownDoesNothing() {
        assertNull(AvatarSwipeRules.target(rows(0, 1), AvatarSwipe.NEXT))
        assertNull(AvatarSwipeRules.target(emptyList(), AvatarSwipe.PREVIOUS))
        assertNull(AvatarSwipeRules.target(rows(-1, 3), AvatarSwipe.NEXT))
    }

    @Test
    fun aDragCountsOnlyPastTheThreshold() {
        assertEquals(AvatarSwipe.NEXT, AvatarSwipeRules.direction(-60f, 50f))
        assertEquals(AvatarSwipe.PREVIOUS, AvatarSwipeRules.direction(50f, 50f))
        assertNull(AvatarSwipeRules.direction(-49f, 50f))
        assertNull(AvatarSwipeRules.direction(0f, 50f))
    }
}
