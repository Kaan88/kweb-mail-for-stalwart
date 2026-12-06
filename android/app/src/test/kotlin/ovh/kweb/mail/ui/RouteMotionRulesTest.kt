package ovh.kweb.mail.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class RouteMotionRulesTest {
    private val list = listOf(Route.MailList)
    private val thread = list + Route.Thread("t", null, null)

    @Test fun openingSlidesIn() = assertEquals(RouteMotion.Push, RouteMotionRules.of(list, thread, false))

    @Test fun backSlidesOut() = assertEquals(RouteMotion.Pop, RouteMotionRules.of(thread, list, false))

    @Test fun leavingSeveralAtOnceIsStillBack() =
        assertEquals(RouteMotion.Pop, RouteMotionRules.of(listOf(Route.Calendar, Route.Event("e", null), Route.EditEvent("e", null)), listOf(Route.Calendar), false))

    @Test fun aTabSwitchFades() {
        assertEquals(RouteMotion.Fade, RouteMotionRules.of(list, listOf(Route.MailList, Route.Calendar), false))
        assertEquals(RouteMotion.Fade, RouteMotionRules.of(listOf(Route.MailList, Route.Calendar), list, false))
        assertEquals(RouteMotion.Fade, RouteMotionRules.of(listOf(Route.MailList, Route.Calendar), listOf(Route.MailList, Route.Contacts), false))
    }

    @Test fun aNewStackFromElsewhereFades() =
        assertEquals(RouteMotion.Fade, RouteMotionRules.of(listOf(Route.MailList, Route.Settings), BackStack.forNotification("t", null, "m"), false))

    @Test fun anotherAccountDoesNotMove() = assertEquals(RouteMotion.None, RouteMotionRules.of(thread, list, true))

    @Test fun anUnchangedTopDoesNotMove() =
        assertEquals(RouteMotion.None, RouteMotionRules.of(listOf(Route.Settings), listOf(Route.MailList, Route.Settings), false))

    @Test fun theGestureShowsTheRouteUnderneath() {
        assertEquals(Route.MailList, RouteMotionRules.underneath(thread))
        assertNull(RouteMotionRules.underneath(list))
    }

    @Test fun theBarMarksTheTabUnderAScreen() {
        assertEquals(Route.MailList, RouteMotionRules.tab(thread))
        assertEquals(Route.Calendar, RouteMotionRules.tab(listOf(Route.MailList, Route.Calendar, Route.Event("e", null))))
    }
}
