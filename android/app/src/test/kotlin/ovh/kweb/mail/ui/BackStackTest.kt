package ovh.kweb.mail.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Test
import ovh.kweb.mail.ui.admin.AdminScreen
import ovh.kweb.mail.ui.calendar.EventPrefill

class BackStackTest {
    private val thread = Route.Thread("t1", "inbox", null)

    @Test
    fun aNewAccountFormIsNotReplacedByAnIncomingScreen() {
        val stack = BackStack.initial + Route.Admin(AdminScreen.Home) + Route.Admin(AdminScreen.NewAccount)
        val shown = BackStack.showOver(stack, BackStack.forNotification("t", null, "m"))
        assertEquals(stack + Route.Thread("t", null, "m"), shown)
    }

    @Test fun aTapOnTheTabThatIsShownIsAReselect() {
        assertEquals(true, BackStack.isReselect(BackStack.initial, Route.MailList))
        assertEquals(false, BackStack.isReselect(BackStack.initial, Route.Calendar))
        assertEquals(true, BackStack.isReselect(BackStack.switchTo(Route.Files), Route.Files))
        assertEquals(false, BackStack.isReselect(BackStack.initial + thread, Route.MailList))
        assertEquals(true, BackStack.isReselect(BackStack.switchTo(Route.Calendar, homeOn = true), Route.Calendar))
    }

    @Test fun startsAtTheMailList() = assertEquals(listOf(Route.MailList), BackStack.initial)

    @Test fun pushAddsOnTop() = assertEquals(listOf(Route.MailList, Route.Search), BackStack.push(BackStack.initial, Route.Search))

    @Test fun theSameRouteTwiceCountsOnce() {
        val once = BackStack.push(BackStack.initial, thread)
        assertEquals(once, BackStack.push(once, thread))
    }

    @Test fun anotherThreadIsAnotherRoute() {
        val stack = BackStack.push(BackStack.push(BackStack.initial, thread), Route.Thread("t2", "inbox", null))
        assertEquals(3, stack.size)
    }

    @Test fun popRemovesTheTop() = assertEquals(BackStack.initial, BackStack.pop(listOf(Route.MailList, Route.Search)))

    @Test fun theRootIsNeverPopped() = assertEquals(BackStack.initial, BackStack.pop(BackStack.initial))

    @Test fun aNotificationOpensTheMessageOverTheList() = assertEquals(
        listOf(Route.MailList, Route.Thread("t9", "inbox", "m9")),
        BackStack.forNotification("t9", "inbox", "m9"),
    )

    @Test fun aNotificationReplyOpensTheDraftOverTheList() =
        assertEquals(listOf(Route.MailList, Route.Compose("d1")), BackStack.forCompose("d1"))

    @Test fun composeOverAThreadGoesBackToTheThread() {
        val stack = BackStack.push(BackStack.push(BackStack.initial, thread), Route.Compose("d1"))
        assertEquals(listOf(Route.MailList, thread), BackStack.pop(stack))
    }

    @Test fun theSameDraftTwiceCountsOnce() {
        val once = BackStack.push(BackStack.initial, Route.Compose("d1"))
        assertEquals(once, BackStack.push(once, Route.Compose("d1")))
        // Started from a contact, then opened by Undo, which does not know the recipient.
        val fromContact = BackStack.push(BackStack.initial, Route.Compose("d1", uniffi.kweb_core.Address("", "a@b.c")))
        assertEquals(fromContact, BackStack.push(fromContact, Route.Compose("d1")))
        assertEquals(3, BackStack.push(fromContact, Route.Compose("d2")).size)
    }

    @Test fun sendingReturnsToWhereTheMessageWasWritten() {
        val thread = Route.Thread("t", "inbox", null)
        assertEquals(listOf(Route.MailList, thread), BackStack.afterSend(listOf(Route.MailList, thread, Route.Compose("d")), "d"))
        assertEquals(BackStack.initial, BackStack.afterSend(BackStack.forCompose("d"), "d"))
        assertEquals(listOf(Route.MailList, Route.Contact("c")), BackStack.afterSend(listOf(Route.MailList, Route.Contact("c"), Route.Compose("d")), "d"))
    }

    @Test fun sendingAShortcutDraftOverAnotherDraftReturnsToTheFirstDraft() {
        val stack = listOf(Route.MailList, Route.Compose("A"), Route.Compose("B"))
        assertEquals(listOf(Route.MailList, Route.Compose("A")), BackStack.afterSend(stack, "B"))
        // With Home on, Home stays underneath and draft A stays open.
        assertEquals(
            listOf(Route.Home, Route.MailList, Route.Compose("A")),
            BackStack.afterSend(listOf(Route.Home, Route.MailList, Route.Compose("A"), Route.Compose("B")), "B", homeOn = true),
        )
    }

    @Test fun sendingAnUndoneMessageRemovesOnlyItsOwnComposeScreens() {
        val thread = Route.Thread("t", "inbox", null)
        val prefill = uniffi.kweb_core.Address("Ann", "ann@example.test")
        // An Undo keeps the same draft id and may sit over an earlier screen of that same draft.
        assertEquals(
            listOf(Route.MailList, thread),
            BackStack.afterSend(listOf(Route.MailList, thread, Route.Compose("d", prefill), Route.Compose("d")), "d"),
        )
        // Another draft underneath is kept.
        assertEquals(
            listOf(Route.MailList, Route.Compose("A")),
            BackStack.afterSend(listOf(Route.MailList, Route.Compose("A"), Route.Compose("B", prefill), Route.Compose("B")), "B"),
        )
    }

    @Test fun sendingFromAStackOfOnlyComposeFallsBackToTheListOrRemainingDraft() {
        assertEquals(BackStack.initial, BackStack.afterSend(listOf(Route.Compose("d")), "d"))
        assertEquals(listOf(Route.Home, Route.MailList), BackStack.afterSend(listOf(Route.Compose("d")), "d", homeOn = true))
        assertEquals(BackStack.initial, BackStack.afterSend(listOf(Route.Compose("d"), Route.Compose("d")), "d"))
        assertEquals(listOf(Route.Compose("A")), BackStack.afterSend(listOf(Route.Compose("A"), Route.Compose("B")), "B"))
    }

    @Test fun settingsIsAScreenOverTheList() =
        assertEquals(listOf(Route.MailList, Route.Settings), BackStack.push(BackStack.initial, Route.Settings))

    @Test fun theAgendaSitsOnTheMailList() =
        assertEquals(listOf(Route.MailList, Route.Calendar), BackStack.switchTo(Route.Calendar))

    @Test fun mailIsTheBottomOfTheStack() =
        assertEquals(BackStack.initial, BackStack.switchTo(Route.MailList))

    @Test fun backFromTheAgendaGoesToTheMailListAndThenOut() {
        val stack = BackStack.switchTo(Route.Calendar)
        assertEquals(BackStack.initial, BackStack.pop(stack))
        assertEquals(BackStack.initial, BackStack.pop(BackStack.pop(stack)))
    }

    @Test fun anEventOverTheAgendaGoesBackToTheAgenda() {
        val event = Route.Event("e1", null)
        val stack = BackStack.push(BackStack.switchTo(Route.Calendar), event)
        assertEquals(listOf(Route.MailList, Route.Calendar, event), stack)
        assertEquals(BackStack.switchTo(Route.Calendar), BackStack.pop(stack))
    }

    @Test fun theFormOverAnEventGoesBackToTheEvent() {
        val event = Route.Event("e1", "2026-11-12T10:00:00")
        val stack = BackStack.push(BackStack.push(BackStack.switchTo(Route.Calendar), event), Route.EditEvent("e1", null))
        assertEquals(event, BackStack.pop(stack).last())
    }

    @Test fun theSameOccurrenceTwiceCountsOnce() {
        val once = BackStack.push(BackStack.switchTo(Route.Calendar), Route.Event("e1", "r1"))
        assertEquals(once, BackStack.push(once, Route.Event("e1", "r1")))
    }

    @Test fun twoOccurrencesOfOneEventAreTwoRoutes() =
        assertNotEquals(Route.Event("e1", "r1"), Route.Event("e1", "r2"))

    @Test fun aReminderOpensTheEventOverTheAgenda() =
        assertEquals(listOf(Route.MailList, Route.Calendar, Route.Event("e7", null)), BackStack.forReminder("e7", null))

    @Test fun backFromAReminderGoesToTheAgenda() =
        assertEquals(BackStack.switchTo(Route.Calendar), BackStack.pop(BackStack.forReminder("e7", null)))

    @Test fun sendingFromTheListStillReturnsToTheMailList() =
        assertEquals(BackStack.initial, BackStack.afterSend(BackStack.initial + Route.Compose("d"), "d"))

    @Test fun aReminderOfARepeatingEventOpensThatOccurrence() =
        assertEquals(Route.Event("e7", "2026-11-19T10:00:00"), BackStack.forReminder("e7", "2026-11-19T10:00:00").last())

    @Test fun aTargetReplacesTheStackWhileAScreenIsOnTop() {
        val stack = listOf(Route.MailList, Route.Calendar, Route.Event("e1", null))
        assertEquals(BackStack.forReminder("e7", null), BackStack.showOver(stack, BackStack.forReminder("e7", null)))
    }

    @Test fun aTargetGoesOverAFormSoBackReturnsToIt() {
        val form = Route.EditEvent("e1", null)
        val stack = listOf(Route.MailList, Route.Calendar, form)
        val shown = BackStack.showOver(stack, BackStack.forReminder("e7", null))
        assertEquals(stack + Route.Event("e7", null), shown)
        assertEquals(stack, BackStack.pop(shown))
    }

    @Test fun aTargetGoesOverAMessageBeingWritten() {
        val stack = listOf(Route.MailList, Route.Compose("d1"))
        assertEquals(stack + Route.Thread("t", null, "m"), BackStack.showOver(stack, BackStack.forNotification("t", null, "m")))
    }

    @Test fun aTargetWithNothingToShowLeavesAFormAlone() {
        val stack = listOf(Route.MailList, Route.Compose("d1"))
        assertEquals(stack, BackStack.showOver(stack, BackStack.initial))
    }

    @Test fun savingAnEntryDropsTheFormAndTheEventScreen() {
        val stack = listOf(Route.MailList, Route.Calendar, Route.Event("e1", "r1"), Route.EditEvent("e1", null))
        assertEquals(listOf(Route.MailList, Route.Calendar), BackStack.afterEventSaved(stack))
    }

    @Test fun savingANewEntryGoesBackToWhereItWasStarted() =
        assertEquals(BackStack.switchTo(Route.Calendar), BackStack.afterEventSaved(BackStack.switchTo(Route.Calendar) + Route.EditEvent(null, "2026-11-12")))

    @Test fun theContactsSitOnTheMailList() =
        assertEquals(listOf(Route.MailList, Route.Contacts), BackStack.switchTo(Route.Contacts))

    @Test fun backFromTheContactsGoesToTheMailList() =
        assertEquals(BackStack.initial, BackStack.pop(BackStack.switchTo(Route.Contacts)))

    @Test fun switchingBetweenTheRootsReplacesTheStack() {
        assertEquals(listOf(Route.MailList, Route.Calendar), BackStack.switchTo(Route.Calendar))
        assertEquals(BackStack.initial, BackStack.switchTo(Route.MailList))
    }

    @Test fun theFilesSitOnTheMailList() =
        assertEquals(listOf(Route.MailList, Route.Files), BackStack.switchTo(Route.Files))

    @Test fun onlyTheFourRootsShowTheBottomBar() {
        assertEquals(
            listOf(true, true, true, true),
            listOf(Route.MailList, Route.Calendar, Route.Contacts, Route.Files).map(BackStack::isRoot),
        )
        assertEquals(
            listOf(false, false, false, false),
            listOf(Route.Contact("c1"), Route.EditContact(null), Route.Away, Route.Settings).map(BackStack::isRoot),
        )
    }

    @Test fun theFormOverAContactGoesBackToTheContact() {
        val contact = Route.Contact("c1")
        val stack = BackStack.push(BackStack.push(BackStack.switchTo(Route.Contacts), contact), Route.EditContact("c1"))
        assertEquals(contact, BackStack.pop(stack).last())
    }

    @Test fun aTargetGoesOverAContactForm() {
        val stack = listOf(Route.MailList, Route.Contacts, Route.EditContact(null))
        val shown = BackStack.showOver(stack, BackStack.forReminder("e7", null))
        assertEquals(stack + Route.Event("e7", null), shown)
    }

    @Test fun savingAChangedContactShowsTheContactAgain() {
        val stack = listOf(Route.MailList, Route.Contacts, Route.Contact("c1"), Route.EditContact("c1"))
        assertEquals(listOf(Route.MailList, Route.Contacts, Route.Contact("c1")), BackStack.afterContactSaved(stack))
    }

    @Test fun savingANewContactLeavesTheList() =
        assertEquals(BackStack.switchTo(Route.Contacts), BackStack.afterContactSaved(BackStack.switchTo(Route.Contacts) + Route.EditContact(null)))

    @Test fun theAwayMessageIsAScreenOverSettings() =
        assertEquals(listOf(Route.MailList, Route.Settings, Route.Away), BackStack.push(BackStack.push(BackStack.initial, Route.Settings), Route.Away))

    @Test fun aTargetGoesOverTheAwayMessage() {
        val stack = listOf(Route.MailList, Route.Settings, Route.Away)
        val shown = BackStack.showOver(stack, BackStack.forNotification("t", null, "m"))
        assertEquals(stack + Route.Thread("t", null, "m"), shown)
        assertEquals(stack, BackStack.pop(shown))
    }

    @Test fun theAssistantSettingsAreAScreenOverSettings() =
        assertEquals(listOf(Route.MailList, Route.Settings, Route.Assistant), BackStack.push(BackStack.push(BackStack.initial, Route.Settings), Route.Assistant))

    @Test fun aTargetGoesOverTheAssistantSettingsAndTheyAreNotARoot() {
        val stack = listOf(Route.MailList, Route.Settings, Route.Assistant)
        val shown = BackStack.showOver(stack, BackStack.forNotification("t", null, "m"))
        assertEquals(stack + Route.Thread("t", null, "m"), shown)
        assertEquals(false, BackStack.isRoot(Route.Assistant))
    }

    @Test fun theChatIsAScreenOverTheListAndNotARoot() {
        assertEquals(listOf(Route.MailList, Route.AssistantChat), BackStack.push(BackStack.initial, Route.AssistantChat))
        assertEquals(false, BackStack.isRoot(Route.AssistantChat))
        assertEquals(BackStack.initial, BackStack.pop(listOf(Route.MailList, Route.AssistantChat)))
    }

    @Test fun aTargetGoesOverTheChatSoWhatWasTypedIsKept() {
        val stack = listOf(Route.MailList, Route.AssistantChat)
        val shown = BackStack.showOver(stack, BackStack.forNotification("t", null, "m"))
        assertEquals(stack + Route.Thread("t", null, "m"), shown)
        assertEquals(stack, BackStack.pop(shown))
    }

    @Test fun aPrefilledFormIsItsOwnRouteAndGoesWhenTheEntryIsSaved() {
        val prefill = EventPrefill("Dentist", "2026-11-20T09:30:00", allDay = false, isTask = false)
        val form = Route.EditEvent(null, "2026-11-20", prefill = prefill)
        assertEquals(form, Route.EditEvent(null, "2026-11-20", prefill = prefill.copy()))
        assertNotEquals(form, Route.EditEvent(null, "2026-11-20"))
        val stack = listOf(Route.MailList, Route.Thread("t", "mb1", null), form)
        assertEquals(stack.dropLast(1), BackStack.afterEventSaved(stack))
    }

    @Test fun aSwitchOfAccountStartsAtTheList() {
        val deep = listOf(Route.MailList, Route.Thread("t", null, null), Route.Compose("d"))
        assertEquals(BackStack.initial, BackStack.afterAccountSwitch())
        assertNotEquals(deep, BackStack.afterAccountSwitch())
    }

    @Test fun withHomeOnTheStackStartsAtHomeAndBackLeaves() {
        val start = BackStack.start(true)
        assertEquals(listOf(Route.Home), start)
        assertEquals(start, BackStack.pop(start))
    }

    @Test fun withHomeOnOtherTabsSitOnHome() {
        assertEquals(listOf(Route.Home, Route.MailList), BackStack.switchTo(Route.MailList, homeOn = true))
        assertEquals(listOf(Route.Home, Route.Calendar), BackStack.switchTo(Route.Calendar, homeOn = true))
        assertEquals(listOf(Route.Home), BackStack.pop(BackStack.switchTo(Route.Calendar, homeOn = true)))
        assertEquals(listOf(Route.Home), BackStack.switchTo(Route.Home, homeOn = true))
    }

    @Test fun withHomeOnEveryBuiltStackSitsOnHome() {
        val thread = BackStack.forNotification("t", "inbox", "m")
        assertEquals(listOf(Route.Home, Route.MailList) + thread.drop(1), BackStack.withBase(thread, true))
        assertEquals(listOf(Route.Home, Route.Calendar, Route.Event("e", null)), BackStack.withBase(BackStack.forReminder("e", null), true))
        assertEquals(listOf(Route.Home, Route.MailList), BackStack.afterSend(listOf(Route.Compose("d")), "d", true))
        assertEquals(listOf(Route.Home, Route.Calendar), BackStack.afterSend(listOf(Route.Home, Route.Calendar, Route.Compose("d")), "d", true))
        assertEquals(listOf(Route.Home, Route.Calendar), BackStack.withBase(listOf(Route.Home, Route.Calendar), true))
        assertEquals(thread, BackStack.withBase(thread, false))
        // Over a form the stack stays as it is; otherwise Home goes underneath.
        val form = listOf(Route.Home, Route.Compose("d"))
        assertEquals(form, BackStack.showOver(form, BackStack.initial, homeOn = true))
        assertEquals(listOf(Route.Home, Route.MailList), BackStack.showOver(listOf(Route.Home), BackStack.initial, homeOn = true))
    }

    @Test fun withHomeOffTheMailListStaysTheBottom() {
        assertEquals(BackStack.initial, BackStack.switchTo(Route.MailList))
        assertEquals(listOf(Route.MailList, Route.Calendar), BackStack.switchTo(Route.Calendar))
    }

    @Test fun switchingHomeOffPutsWhatWasOverItOnTheMailList() {
        assertEquals(BackStack.initial, BackStack.withoutHome(listOf(Route.Home)))
        assertEquals(listOf(Route.MailList), BackStack.withoutHome(listOf(Route.Home, Route.MailList)))
        assertEquals(listOf(Route.MailList, Route.Calendar), BackStack.withoutHome(listOf(Route.Home, Route.Calendar)))
    }

    @Test fun sendingBarsSitAboveTheBottomControlsOfThreadChatAndAccountManagement() {
        listOf(Route.Thread("t", null, null), Route.AssistantChat, Route.AssistantChatAbout("t"), Route.AccountManagement)
            .forEach { assertEquals(80, BackStack.sendingLiftDp(it)) }
        listOf(Route.Contacts, Route.Notifications, Route.EditContact(null)).forEach { assertEquals(0, BackStack.sendingLiftDp(it)) }
    }
}
