package ovh.kweb.mail.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class LauncherShortcutsTest {
    @Test fun knownShortcutActionsMapAndOthersAreIgnored() {
        assertEquals(LauncherAction.COMPOSE, LauncherShortcuts.actionOf(LauncherShortcuts.ACTION_COMPOSE))
        assertEquals(LauncherAction.SEARCH, LauncherShortcuts.actionOf(LauncherShortcuts.ACTION_SEARCH))
        assertNull(LauncherShortcuts.actionOf(null))
        assertNull(LauncherShortcuts.actionOf(""))
        assertNull(LauncherShortcuts.actionOf("android.intent.action.MAIN"))
        assertNull(LauncherShortcuts.actionOf("android.intent.action.SEND"))
        assertNull(LauncherShortcuts.actionOf("ovh.kweb.mail.action.OTHER"))
    }

    @Test fun routesOnlyOpenBlankComposeOrSearch() {
        assertEquals(Route.Search, LauncherShortcuts.routeFor(LauncherAction.SEARCH))
        assertEquals(Route.Compose("d42", prefillTo = null), LauncherShortcuts.routeFor(LauncherAction.COMPOSE, "d42"))
        assertNull(LauncherShortcuts.routeFor(LauncherAction.COMPOSE, null))
        assertNull(LauncherShortcuts.routeFor(LauncherAction.COMPOSE, "  "))
    }

    @Test fun applyingShortcutKeepsOpenDraftAndRespectsHomeBase() {
        val withDraft = listOf(Route.MailList, Route.Compose("existing"))
        assertEquals(
            listOf(Route.MailList, Route.Compose("existing"), Route.Compose("fresh")),
            LauncherShortcuts.applyRoute(withDraft, Route.Compose("fresh"), homeOn = false),
        )
        assertEquals(
            listOf(Route.MailList, Route.Compose("existing"), Route.Search),
            LauncherShortcuts.applyRoute(withDraft, Route.Search, homeOn = false),
        )
        // Search on top of Search is not duplicated.
        val alreadySearch = listOf(Route.MailList, Route.Search)
        assertEquals(alreadySearch, LauncherShortcuts.applyRoute(alreadySearch, Route.Search, homeOn = false))
        // With Home on, Home stays underneath the pushed shortcut route.
        assertEquals(
            listOf(Route.Home, Route.MailList, Route.Search),
            LauncherShortcuts.applyRoute(listOf(Route.MailList), Route.Search, homeOn = true),
        )
    }
}
