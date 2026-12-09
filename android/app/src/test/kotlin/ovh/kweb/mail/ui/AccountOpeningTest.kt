package ovh.kweb.mail.ui

import org.junit.Assert.assertEquals
import org.junit.Test
import ovh.kweb.mail.ui.AccountOpening.Screen

class AccountOpeningTest {
    @Test fun beforeTheAccountsAreReadNothingIsShown() =
        assertEquals(Screen.BLANK, AccountOpening.screen(null, null, null, null))

    @Test fun withoutAccountsTheSignInIsShown() =
        assertEquals(Screen.SIGN_IN, AccountOpening.screen(false, null, null, null))

    @Test fun aColdStartShowsABlankBackgroundWhileTheSessionOpensNeverTheBrokenScreen() {
        // Signed in, the active account known, its session not open yet: the moment that drew "cannot be opened".
        assertEquals(Screen.BLANK, AccountOpening.screen(true, null, "a", null))
        // The accounts were read but the active one is not published yet.
        assertEquals(Screen.BLANK, AccountOpening.screen(true, null, null, null))
    }

    @Test fun anOpenSessionShowsTheAccount() {
        assertEquals(Screen.ACCOUNT, AccountOpening.screen(true, "a", "a", null))
        // A switch: the old account stays on screen while the next one opens.
        assertEquals(Screen.ACCOUNT, AccountOpening.screen(true, "a", "b", null))
    }

    @Test fun onlyARealFailureOfTheActiveAccountShowsTheBrokenScreen() {
        assertEquals(Screen.BROKEN, AccountOpening.screen(true, null, "a", "a"))
        // A failure of an account that is no longer the active one (it was removed, another was picked) is not shown.
        assertEquals(Screen.BLANK, AccountOpening.screen(true, null, "b", "a"))
        // Signed out after removing it: the sign-in.
        assertEquals(Screen.SIGN_IN, AccountOpening.screen(false, null, null, "a"))
    }
}
