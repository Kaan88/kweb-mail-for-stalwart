package ovh.kweb.mail.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class RouteMotionRulesTest {
    private val list = listOf(Route.MailList)
    private val thread = list + Route.Thread("t", null, null)

    @Test fun openingSlidesIn() = assertEquals(RouteMotion.Push, RouteMotionRules.of(list, thread))

    @Test fun backSlidesOut() = assertEquals(RouteMotion.Pop, RouteMotionRules.of(thread, list))

    @Test fun leavingSeveralAtOnceIsStillBack() =
        assertEquals(RouteMotion.Pop, RouteMotionRules.of(listOf(Route.Calendar, Route.Event("e", null), Route.EditEvent("e", null)), listOf(Route.Calendar)))

    @Test fun aTabSwitchFades() {
        assertEquals(RouteMotion.Fade, RouteMotionRules.of(list, listOf(Route.MailList, Route.Calendar)))
        assertEquals(RouteMotion.Fade, RouteMotionRules.of(listOf(Route.MailList, Route.Calendar), list))
        assertEquals(RouteMotion.Fade, RouteMotionRules.of(listOf(Route.MailList, Route.Calendar), listOf(Route.MailList, Route.Contacts)))
    }

    @Test fun aNewStackFromElsewhereFades() =
        assertEquals(RouteMotion.Fade, RouteMotionRules.of(listOf(Route.MailList, Route.Settings), BackStack.forNotification("t", null, "m")))


    @Test fun anUnchangedTopDoesNotMove() =
        assertEquals(RouteMotion.None, RouteMotionRules.of(listOf(Route.Settings), listOf(Route.MailList, Route.Settings)))

    @Test fun theGestureShowsTheRouteUnderneath() {
        assertEquals(Route.MailList, RouteMotionRules.underneath(thread))
        assertNull(RouteMotionRules.underneath(list))
    }

    @Test fun aGestureDoesNotPopAStackRebuiltWhileDragging() {
        assertEquals(true, RouteMotionRules.gestureMayPop(thread, thread.toList()))
        assertEquals(false, RouteMotionRules.gestureMayPop(thread, BackStack.forNotification("t2", null, "m")))
    }

    @Test fun aScreenSeesTheStackUpToItself() {
        val t = Route.Thread("t", null, null)
        val chat = Route.AssistantChatAbout("t")
        assertEquals(listOf(Route.MailList, t), RouteMotionRules.upTo(listOf(Route.MailList, t, chat), t, null))
        // Gone from the stack (sliding away): the last stack it saw.
        assertEquals(listOf(Route.Search, t), RouteMotionRules.upTo(listOf(Route.MailList), t, listOf(Route.Search, t)))
    }

    @Test fun theBarMarksTheTabUnderAScreen() {
        assertEquals(Route.MailList, RouteMotionRules.tab(thread))
        assertEquals(Route.Calendar, RouteMotionRules.tab(listOf(Route.MailList, Route.Calendar, Route.Event("e", null))))
    }
}
