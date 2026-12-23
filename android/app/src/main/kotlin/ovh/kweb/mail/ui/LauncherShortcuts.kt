package ovh.kweb.mail.ui

import android.app.Activity
import android.content.Intent
import android.os.Bundle
import ovh.kweb.mail.MainActivity

/**
 * Where the launcher's shortcuts arrive. Android starts a shortcut declared in XML with
 * FLAG_ACTIVITY_CLEAR_TASK, which would close the running app's screens with whatever is open in
 * them. This activity shows nothing, takes that flag in a task of its own (an empty taskAffinity)
 * and hands the action to the [MainActivity] that is already there.
 */
class ShortcutActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (LauncherShortcuts.actionOf(intent?.action) != null) {
            startActivity(
                Intent(this, MainActivity::class.java)
                    .setAction(intent.action)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP),
            )
        }
        finish()
    }
}

/** What a launcher shortcut asks the app to open. */
enum class LauncherAction { COMPOSE, SEARCH }

/**
 * Pure rules turning a launcher shortcut intent into a route / back stack update.
 *
 * MainActivity is exported and reachable by other apps, so only the action string is read:
 * recipients, text, files, data URIs and extras are never read from a shortcut intent.
 */
object LauncherShortcuts {
    const val ACTION_COMPOSE = "ovh.kweb.mail.action.COMPOSE"
    const val ACTION_SEARCH = "ovh.kweb.mail.action.SEARCH"

    /** Maps an intent action to a launcher shortcut, or null for any other action. */
    fun actionOf(action: String?): LauncherAction? = when (action) {
        ACTION_COMPOSE -> LauncherAction.COMPOSE
        ACTION_SEARCH -> LauncherAction.SEARCH
        else -> null
    }

    /**
     * The route a launcher shortcut opens once [draftId] has been created for [LauncherAction.COMPOSE].
     * Always a blank new draft (no prefill recipient) or [Route.Search].
     */
    fun routeFor(action: LauncherAction, draftId: String? = null): Route? = when (action) {
        LauncherAction.SEARCH -> Route.Search
        LauncherAction.COMPOSE -> draftId?.takeIf { it.isNotBlank() }?.let { Route.Compose(it, prefillTo = null) }
    }

    /**
     * Pushes [route] onto [stack] (keeping any open Compose draft underneath so nothing being
     * written is lost; pushing Search onto Search is a no-op).
     */
    fun applyRoute(stack: List<Route>, route: Route, homeOn: Boolean): List<Route> =
        BackStack.push(BackStack.withBase(stack, homeOn), route)
}
