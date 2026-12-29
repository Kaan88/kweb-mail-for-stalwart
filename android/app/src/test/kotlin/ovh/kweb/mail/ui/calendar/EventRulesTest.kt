package ovh.kweb.mail.ui.calendar

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import ovh.kweb.mail.ui.calendar.EventRules.DeleteAsk
import ovh.kweb.mail.ui.calendar.EventRules.DeleteDialogPlan
import ovh.kweb.mail.ui.calendar.EventRules.DeleteGuestNotice
import ovh.kweb.mail.ui.calendar.EventRules.DeleteRoleLookup
import uniffi.kweb_core.DeleteInfo
import uniffi.kweb_core.DeleteRole
import uniffi.kweb_core.Participant
import uniffi.kweb_core.UpdateGuest

class EventRulesTest {
    private fun person(name: String, email: String = "", organizer: Boolean = false, me: Boolean = false, status: String = "accepted") =
        Participant(name, email, status, organizer, me)

    private val boss = UpdateGuest("Boss", "boss@x.org")
    private val zed = UpdateGuest("Zed", "zed@x.org")

    @Test fun anInvitationHasMeAmongTheGuestsAndNotAsOrganizer() {
        val guests = listOf(person("Org", organizer = true), person("Me", me = true))
        assertTrue(EventRules.isInvitation(guests, "needs-action"))
    }

    @Test fun myOwnEventIsNoInvitation() {
        assertFalse(EventRules.isInvitation(listOf(person("Me", organizer = true, me = true)), "accepted"))
    }

    @Test fun myOwnEventWithAnotherAddressOfMineIsNoInvitation() {
        val people = listOf(person("Me", organizer = true, me = true), person("Me too", me = true, status = "needs-action"))
        assertFalse(EventRules.isInvitation(people, "accepted"))
    }

    @Test fun anEventWithoutMeIsNoInvitation() {
        assertFalse(EventRules.isInvitation(listOf(person("Org", organizer = true), person("Other")), null))
        assertFalse(EventRules.isInvitation(listOf(person("Org", organizer = true), person("Me", me = true)), null))
    }

    @Test fun anEntryThatDoesNotRepeatIsDeletedAsItIs() = assertEquals(DeleteAsk.PLAIN, EventRules.deleteAsk(false, null))

    @Test fun anOccurrenceOfARepeatingEventAsksOneOrAll() =
        assertEquals(DeleteAsk.ONE_OR_ALL, EventRules.deleteAsk(true, "2026-11-12T10:00:00"))

    @Test fun aRepeatingEventWithoutAnOccurrenceGoesWholeButAfterWarning() =
        assertEquals(DeleteAsk.WHOLE_SERIES, EventRules.deleteAsk(true, null))

    @Test fun aRecurrenceIdOnAnEntryThatDoesNotRepeatChangesNothing() = assertEquals(DeleteAsk.PLAIN, EventRules.deleteAsk(false, "x"))

    @Test fun guestsAreOrganizerThenMeThenByName() {
        val sorted = EventRules.sorted(listOf(person("Zeynep"), person("ayşe"), person("Me", me = true), person("Org", organizer = true)))
        assertEquals(listOf("Org", "Me", "ayşe", "Zeynep"), sorted.map { it.name })
    }

    @Test fun aGuestWithoutANameIsLabelledByTheAddress() {
        assertEquals("a@example.org", EventRules.label(person("  ", "a@example.org")))
        assertEquals("Ayşe", EventRules.label(person(" Ayşe ", "a@example.org")))
    }

    @Test fun theQuestionNamesEveryGuestHoweverMany() {
        val few = listOf(UpdateGuest("Ann", "ann@x.org"), UpdateGuest("", "b@x.org"))
        assertEquals("Ann (ann@x.org), b@x.org", EventRules.guestNames(few))
        val many = (1..13).map { UpdateGuest("", "g$it@x.org") }
        assertEquals((1..13).joinToString(", ") { "g$it@x.org" }, EventRules.guestNames(many))
    }

    @Test fun deleteDialogBlocksWhilePendingAndOnFailedOrUnknownLookup() {
        assertEquals(DeleteDialogPlan.Checking, EventRules.deleteDialogPlan(DeleteAsk.PLAIN, DeleteRoleLookup.Pending))
        assertEquals(DeleteDialogPlan.CouldNotCheck, EventRules.deleteDialogPlan(DeleteAsk.PLAIN, DeleteRoleLookup.Failed))
        assertEquals(
            DeleteDialogPlan.CouldNotCheck,
            EventRules.deleteDialogPlan(
                DeleteAsk.PLAIN,
                DeleteRoleLookup.Ready(DeleteInfo(DeleteRole.UNKNOWN, emptyList(), null, emptyList())),
            ),
        )
        // Missing or UNKNOWN occurrence role on ONE_OR_ALL also blocks deletion.
        assertEquals(
            DeleteDialogPlan.CouldNotCheck,
            EventRules.deleteDialogPlan(
                DeleteAsk.ONE_OR_ALL,
                DeleteRoleLookup.Ready(DeleteInfo(DeleteRole.ORGANISER, listOf(boss), DeleteRole.UNKNOWN, emptyList())),
            ),
        )
        assertEquals(
            DeleteDialogPlan.CouldNotCheck,
            EventRules.deleteDialogPlan(
                DeleteAsk.ONE_OR_ALL,
                DeleteRoleLookup.Ready(DeleteInfo(DeleteRole.ORGANISER, listOf(boss), null, emptyList())),
            ),
        )
    }

    @Test fun deleteDialogProducesTheRightNoticeAndAgreedGuests() {
        val alone = DeleteInfo(DeleteRole.ALONE, emptyList(), null, emptyList())
        assertEquals(
            DeleteDialogPlan.Ready(DeleteGuestNotice.None),
            EventRules.deleteDialogPlan(DeleteAsk.PLAIN, DeleteRoleLookup.Ready(alone)),
        )
        assertEquals(emptyList<String>(), EventRules.agreedGuests(alone, DeleteScope.ALL))

        val guest = DeleteInfo(DeleteRole.GUEST, emptyList(), DeleteRole.GUEST, emptyList())
        assertEquals(
            DeleteDialogPlan.Ready(DeleteGuestNotice.None),
            EventRules.deleteDialogPlan(DeleteAsk.ONE_OR_ALL, DeleteRoleLookup.Ready(guest)),
        )

        val past = DeleteInfo(DeleteRole.ORGANISER_PAST, emptyList(), DeleteRole.ORGANISER_PAST, emptyList())
        assertEquals(
            DeleteDialogPlan.Ready(DeleteGuestNotice.Past),
            EventRules.deleteDialogPlan(DeleteAsk.ONE_OR_ALL, DeleteRoleLookup.Ready(past)),
        )
        assertEquals(emptyList<String>(), EventRules.agreedGuests(past, DeleteScope.ALL))
        assertEquals(emptyList<String>(), EventRules.agreedGuests(past, DeleteScope.THIS_ONE))

        val told = DeleteInfo(DeleteRole.ORGANISER, listOf(boss), null, emptyList())
        assertEquals(
            DeleteDialogPlan.Ready(DeleteGuestNotice.Told(listOf(boss)), guestsChanged = true),
            EventRules.deleteDialogPlan(DeleteAsk.PLAIN, DeleteRoleLookup.Ready(told), guestsChanged = true),
        )
        assertEquals(listOf("boss@x.org"), EventRules.agreedGuests(told, DeleteScope.ALL))

        val seriesOnly = DeleteInfo(DeleteRole.ORGANISER, listOf(boss), DeleteRole.ORGANISER_PAST, emptyList())
        assertEquals(
            DeleteDialogPlan.Ready(DeleteGuestNotice.SeriesOnly(listOf(boss), isPast = true)),
            EventRules.deleteDialogPlan(DeleteAsk.ONE_OR_ALL, DeleteRoleLookup.Ready(seriesOnly)),
        )
        assertEquals(listOf("boss@x.org"), EventRules.agreedGuests(seriesOnly, DeleteScope.ALL))
        assertEquals(emptyList<String>(), EventRules.agreedGuests(seriesOnly, DeleteScope.THIS_ONE))

        // The only guest is on another date: this one is not over, it just has nobody to tell.
        val otherDate = DeleteInfo(DeleteRole.ORGANISER, listOf(boss), DeleteRole.ALONE, emptyList())
        assertEquals(
            DeleteDialogPlan.Ready(DeleteGuestNotice.SeriesOnly(listOf(boss), isPast = false)),
            EventRules.deleteDialogPlan(DeleteAsk.ONE_OR_ALL, DeleteRoleLookup.Ready(otherDate)),
        )
        assertEquals(emptyList<String>(), EventRules.agreedGuests(otherDate, DeleteScope.THIS_ONE))

        val sameGuests = DeleteInfo(DeleteRole.ORGANISER, listOf(boss), DeleteRole.ORGANISER, listOf(boss))
        assertEquals(
            DeleteDialogPlan.Ready(DeleteGuestNotice.Told(listOf(boss))),
            EventRules.deleteDialogPlan(DeleteAsk.ONE_OR_ALL, DeleteRoleLookup.Ready(sameGuests)),
        )

        val diffGuests = DeleteInfo(DeleteRole.ORGANISER, listOf(boss, zed), DeleteRole.ORGANISER, listOf(boss))
        assertEquals(
            DeleteDialogPlan.Ready(DeleteGuestNotice.ToldByScope(listOf(boss), listOf(boss, zed))),
            EventRules.deleteDialogPlan(DeleteAsk.ONE_OR_ALL, DeleteRoleLookup.Ready(diffGuests)),
        )
        assertEquals(listOf("boss@x.org", "zed@x.org"), EventRules.agreedGuests(diffGuests, DeleteScope.ALL))
        assertEquals(listOf("boss@x.org"), EventRules.agreedGuests(diffGuests, DeleteScope.THIS_ONE))
    }
}
