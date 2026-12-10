package ovh.kweb.mail.ui

import ovh.kweb.mail.ui.calendar.EventPrefill
import ovh.kweb.mail.ui.filters.Json
import uniffi.kweb_core.Address
import uniffi.kweb_core.ShareKind

/**
 * The back stack as text, so that Android can keep it when it ends the app's process in the background and the app
 * comes back where the user was. Only routes that can be opened again from their ids alone are written; a route that
 * cannot ([encode] gives null) ends the saved stack there, so the user lands on the nearest screen below it.
 *
 * Not written, and why: the assistant's chats (their conversation lives only as long as the screen), the sign-in
 * screens (a sign-in in flight cannot be resumed), the admin and Enterprise screens (they act with a key the user
 * unlocked for this run), and the forms of an entry or contact in an account that shares it with the user (nothing of
 * a shared account is kept on the phone). A folder's dialog is not opened again; its screen is.
 */
object RouteCodec {
    private val objects: Map<String, Route> = listOf(
        Route.MailList, Route.Calendar, Route.Home, Route.HomeAttention, Route.Contacts, Route.Files, Route.Shared,
        Route.Away, Route.Scheduled, Route.Senders, Route.Templates, Route.AccountManagement, Route.PromptTemplates,
        Route.MaskedAddresses, Route.AccountSecurity, Route.Assistant, Route.Search, Route.DeliveryCheck,
        Route.Notifications, Route.NotificationButtons, Route.About, Route.Settings, Route.Appearance, Route.Actions,
        Route.DeviceCalendar, Route.Reading, Route.RemoteSenders, Route.Crypto,
    ).associateBy { it.toString() }

    /** [route] as text; null when it is not opened again after the process ended. */
    fun encode(route: Route): String? {
        val fields: Map<String, Any?> = when (route) {
            is Route.Thread -> mapOf("r" to "Thread", "thread" to route.threadId, "mailbox" to route.mailboxId, "message" to route.messageId, "single" to route.single)
            is Route.Event -> mapOf("r" to "Event", "event" to route.eventId, "occurrence" to route.recurrenceId)
            is Route.EditEvent -> {
                if (route.account != null) return null
                mapOf(
                    "r" to "EditEvent", "event" to route.eventId, "startHint" to route.startHint, "startAt" to route.startAt, "place" to route.place,
                    "prefill" to route.prefill?.let { mapOf("title" to it.title, "start" to it.start, "allDay" to it.allDay, "isTask" to it.isTask, "minutes" to it.durationMinutes.toLong()) },
                )
            }
            is Route.Contact -> mapOf("r" to "Contact", "contact" to route.contactId)
            is Route.EditContact -> {
                if (route.account != null) return null
                mapOf("r" to "EditContact", "contact" to route.contactId, "name" to route.prefill?.name, "email" to route.prefill?.email)
            }
            is Route.SharedFolders -> mapOf("r" to "SharedFolders", "account" to route.account, "owner" to route.owner)
            is Route.SharedFolder -> mapOf("r" to "SharedFolder", "account" to route.account, "mailbox" to route.mailboxId)
            is Route.SharedMail -> mapOf("r" to "SharedMail", "account" to route.account, "mailbox" to route.mailboxId, "message" to route.messageId)
            is Route.SharedCalendar -> mapOf("r" to "SharedCalendar", "account" to route.account, "owner" to route.owner)
            is Route.SharedEventView -> mapOf("r" to "SharedEventView", "account" to route.account, "event" to route.eventId, "occurrence" to route.recurrenceId)
            is Route.SharedContacts -> mapOf("r" to "SharedContacts", "account" to route.account, "owner" to route.owner)
            is Route.SharedContactView -> mapOf("r" to "SharedContactView", "account" to route.account, "contact" to route.contactId)
            is Route.Share -> mapOf("r" to "Share", "kind" to route.kind.name, "id" to route.id, "name" to route.name)
            is Route.Filters -> mapOf("r" to "Filters", "message" to route.fromMessageId)
            is Route.Folders -> mapOf("r" to "Folders")
            is Route.Label -> mapOf("r" to "Label", "label" to route.labelId, "name" to route.name)
            is Route.Compose -> mapOf("r" to "Compose", "draft" to route.draftId, "toName" to route.prefillTo?.name, "toEmail" to route.prefillTo?.email)
            is Route.AssistantChat, is Route.AssistantChatAbout, is Route.SignInAgain, is Route.AddAccount, is Route.Admin, is Route.Enterprise -> return null
            else -> objects[route.toString()]?.let { mapOf("r" to route.toString()) } ?: return null
        }
        return Json.write(fields)
    }

    /** The route [text] names; null when it is not one [encode] writes (an older or broken text). */
    fun decode(text: String): Route? = try {
        val m = Json.obj(Json.parse(text)) ?: return null
        fun s(key: String): String = m[key] as? String ?: throw IllegalArgumentException(key)
        fun o(key: String): String? = m[key] as? String
        when (val name = m["r"] as? String) {
            "Thread" -> Route.Thread(s("thread"), o("mailbox"), o("message"), m["single"] == true)
            "Event" -> Route.Event(s("event"), o("occurrence"))
            "EditEvent" -> Route.EditEvent(
                eventId = o("event"),
                startHint = o("startHint"),
                prefill = Json.obj(m["prefill"])?.let {
                    EventPrefill(it["title"] as String, it["start"] as String, it["allDay"] == true, it["isTask"] == true, ((it["minutes"] as? Long) ?: 0L).toInt())
                },
                startAt = o("startAt"),
                place = o("place"),
            )
            "Contact" -> Route.Contact(s("contact"))
            "EditContact" -> Route.EditContact(o("contact"), prefill = o("email")?.let { Address(o("name").orEmpty(), it) })
            "SharedFolders" -> Route.SharedFolders(s("account"), s("owner"))
            "SharedFolder" -> Route.SharedFolder(s("account"), s("mailbox"))
            "SharedMail" -> Route.SharedMail(s("account"), s("mailbox"), s("message"))
            "SharedCalendar" -> Route.SharedCalendar(s("account"), s("owner"))
            "SharedEventView" -> Route.SharedEventView(s("account"), s("event"), o("occurrence"))
            "SharedContacts" -> Route.SharedContacts(s("account"), s("owner"))
            "SharedContactView" -> Route.SharedContactView(s("account"), s("contact"))
            "Share" -> Route.Share(ShareKind.valueOf(s("kind")), s("id"), s("name"))
            "Filters" -> Route.Filters(o("message"))
            "Folders" -> Route.Folders()
            "Label" -> Route.Label(s("label"), s("name"))
            "Compose" -> Route.Compose(s("draft"), o("toEmail")?.let { Address(o("toName").orEmpty(), it) })
            null -> null
            else -> objects[name]
        }
    } catch (_: Exception) {
        null
    }

    /** The stack as it is kept: each route as text, up to the first one that is not kept (the nearest safe screen). */
    fun encodeStack(stack: List<Route>): List<String> {
        val out = ArrayList<String>()
        for (route in stack) out += encode(route) ?: break
        return out
    }

    /**
     * The stack to show again: the kept one, read up to the first route that cannot be read, when it was kept for
     * [activeAccount] (never another account's screens) and starts at a root; null otherwise (the app starts as usual).
     */
    fun decodeStack(saved: List<String>?, savedAccount: String?, activeAccount: String): List<Route>? {
        if (saved.isNullOrEmpty() || savedAccount != activeAccount) return null
        val stack = ArrayList<Route>()
        for (text in saved) stack += decode(text) ?: break
        val first = stack.firstOrNull() ?: return null
        return if (first == Route.MailList || first == Route.Home) stack else null
    }
}
