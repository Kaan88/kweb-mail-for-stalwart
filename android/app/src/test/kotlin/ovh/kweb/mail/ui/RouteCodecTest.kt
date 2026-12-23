package ovh.kweb.mail.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import ovh.kweb.mail.ui.calendar.EventPrefill
import ovh.kweb.mail.ui.folders.FolderAction
import uniffi.kweb_core.Address
import uniffi.kweb_core.ShareKind

class RouteCodecTest {
    private fun roundTrip(route: Route) = RouteCodec.decode(RouteCodec.encode(route)!!)

    @Test fun routesThatCanBeOpenedAgainComeBackAsTheyWere() {
        val routes = listOf(
            Route.MailList, Route.Home, Route.Calendar, Route.Settings, Route.Reading, Route.Search, Route.Crypto,
            Route.Thread("t1", "inbox", "m1", single = true),
            Route.Thread("t2", null, null),
            Route.Event("e1", "2026-12-10T09:00:00"),
            Route.EditEvent(null, "2026-12-11", prefill = EventPrefill("Dentist \"Dr\" ö", "2026-12-11T10:00:00", false, false, 45)),
            Route.EditEvent("e1", null, startAt = "2026-12-12T08:00:00", place = "Room 2"),
            Route.EditEvent("e1", null, recurrenceId = "2026-12-10T09:00:00"),
            Route.Contact("c1"),
            Route.EditContact(null),
            Route.EditContact("c1"),
            Route.EditContact(null, prefill = Address("Jane Example", "jane@example.test")),
            Route.Share(ShareKind.CALENDAR, "cal1", "Work"),
            Route.Filters("m1"),
            Route.Label("l1", "Travel"),
            Route.Compose("d1"),
            Route.Compose("d2"),
        )
        routes.forEach { assertEquals(it, roundTrip(it)) }
    }

    @Test fun routesThatCannotBeOpenedAgainAreNotKept() {
        listOf(
            Route.AssistantChat, Route.AssistantChatAbout("t1"), Route.SignInAgain, Route.AddAccount,
            Route.Admin(ovh.kweb.mail.ui.admin.AdminScreen.Home),
            Route.Enterprise(ovh.kweb.mail.ui.enterprise.EnterprisePage.Dashboard),
            // A form of an account that shares its calendar or address book: nothing of it is kept on the phone.
            Route.EditEvent("e1", null, account = "acc2"),
            Route.EditContact("c1", account = "acc2"),
            // The screens of a shared account: not even their ids are kept.
            Route.SharedFolders("acc2", "Bo"), Route.SharedFolder("acc2", "mb"), Route.SharedMail("acc2", "mb", "m9"),
            Route.SharedCalendar("acc2", "Bo"), Route.SharedEventView("acc2", "e2", null),
            Route.SharedContacts("acc2", "Bo"), Route.SharedContactView("acc2", "c2"),
        ).forEach { assertNull(it.toString(), RouteCodec.encode(it)) }
        // A folder's dialog does not open again; its screen does.
        assertEquals(Route.Folders(), roundTrip(Route.Folders("f1", FolderAction.DELETE)))
        assertNull(RouteCodec.decode("not json"))
        assertNull(RouteCodec.decode("{\"r\":\"Thread\"}"))
        assertNull(RouteCodec.decode("{\"r\":\"Nowhere\"}"))
    }

    @Test fun theStackEndsAtTheFirstRouteNotKeptAndOnlyComesBackForItsAccount() {
        val stack = listOf(Route.MailList, Route.Settings, Route.Admin(ovh.kweb.mail.ui.admin.AdminScreen.Home), Route.About)
        val kept = RouteCodec.encodeStack(stack)
        assertEquals(2, kept.size)
        assertEquals(listOf(Route.MailList, Route.Settings), RouteCodec.decodeStack(kept, "a1", "a1"))
        // Never into another account, nor without a root at the bottom.
        assertNull(RouteCodec.decodeStack(kept, "a1", "a2"))
        assertNull(RouteCodec.decodeStack(kept, null, "a1"))
        assertNull(RouteCodec.decodeStack(emptyList(), "a1", "a1"))
        assertNull(RouteCodec.decodeStack(RouteCodec.encodeStack(listOf(Route.Settings)), "a1", "a1"))
        // A text that cannot be read any more ends the stack there.
        val broken = listOf(RouteCodec.encode(Route.Home)!!, RouteCodec.encode(Route.Calendar)!!, "{}", RouteCodec.encode(Route.About)!!)
        assertEquals(listOf(Route.Home, Route.Calendar), RouteCodec.decodeStack(broken, "a1", "a1"))
        // The stack is cut before the first shared route.
        val shared = listOf(Route.MailList, Route.Shared, Route.SharedFolder("acc2", "mb"), Route.SharedMail("acc2", "mb", "m9"))
        assertEquals(listOf(Route.MailList, Route.Shared), RouteCodec.decodeStack(RouteCodec.encodeStack(shared), "a1", "a1"))
        assertNull(RouteCodec.decode("{\"r\":\"SharedMail\",\"account\":\"acc2\",\"mailbox\":\"mb\",\"message\":\"m9\"}"))
        val form = listOf(Route.MailList, Route.Calendar, Route.EditEvent(null, "2026-12-10"))
        assertEquals(form, RouteCodec.decodeStack(RouteCodec.encodeStack(form), "a1", "a1"))
    }

    @Test fun aRecipientPutIntoComposeIsNotKept() {
        // It may come from a shared contact; nothing of a shared account goes into the saved state.
        val text = RouteCodec.encode(Route.Compose("d1", Address("Ann", "ann@example.test")))!!
        assertEquals(false, text.contains("ann@example.test"))
        assertEquals(Route.Compose("d1"), RouteCodec.decode(text))
    }
}
