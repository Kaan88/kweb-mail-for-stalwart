package ovh.kweb.mail.ui

import ovh.kweb.mail.ui.calendar.EventPrefill
import ovh.kweb.mail.ui.folders.FolderAction
import uniffi.kweb_core.Address

/** The screens of the app. The sign-in screen for a signed-out app is not a route. */
sealed interface Route {
    /** The root. Which folder it shows is the state of its view model. */
    data object MailList : Route

    /**
     * One conversation. [mailboxId] is the folder it was opened from (what Archive, Delete and
     * Move act on), null when it was opened from a search. [messageId] is the message to show
     * first, if any.
     */
    data class Thread(
        val threadId: String,
        val mailboxId: String?,
        val messageId: String?,
        /** Conversation view is off: only [messageId] is shown, as a page of its own (no pager). */
        val single: Boolean = false,
    ) : Route

    /** The agenda: a root beside the mail list. */
    data object Calendar : Route

    /** The Home tab (tiles and the sparkle), the first root when the user switched it on: it sits on the mail list like the agenda does. */
    data object Home : Route

    /** Home and attention in Settings: the Home tab, its tiles and what the phone looks out for. */
    data object HomeAttention : Route

    /** One event or task. [recurrenceId] is the occurrence of a repeating event that was opened, if any. */
    data class Event(val eventId: String, val recurrenceId: String?) : Route

    /**
     * The form for a new entry ([eventId] null, [startHint] the day it starts on as "2026-11-12") or for
     * changing one. [account] is the owner's account when it is in a calendar shared with the user (null: the user's own).
     * [prefill] is what a new entry starts with when the assistant found it in a message (the user still saves it himself).
     */
    data class EditEvent(
        val eventId: String?,
        val startHint: String?,
        val account: String? = null,
        val prefill: EventPrefill? = null,
        /** A new start for an entry that is being changed ("YYYY-MM-DDTHH:MM:SS"): the form opens with it, the user saves it himself. */
        val startAt: String? = null,
        /** A place or meeting link the assistant found for the entry that is being changed: the form opens with it, the user saves it himself. */
        val place: String? = null,
    ) : Route

    /** The contacts: the third root beside the mail list and the agenda. */
    data object Contacts : Route

    /** The file storage: the fourth root. Which folder it shows is the state of its view model. */
    data object Files : Route

    /** What other users share with this one: their accounts, each with the kinds it shares. Opened from the folder drawer. */
    data object Shared : Route

    /**
     * The shared folders of one account. Ids of mail, folders, events and contacts are only unique within an
     * account, so every shared route names it ([account] is the JMAP account id of the owner); [owner] is their
     * address, for the title.
     */
    data class SharedFolders(val account: String, val owner: String) : Route

    /** The messages of one shared folder. */
    data class SharedFolder(val account: String, val mailboxId: String) : Route

    /** One message of a shared folder, opened from [mailboxId] (whose rights say what may be done to it). */
    data class SharedMail(val account: String, val mailboxId: String, val messageId: String) : Route

    /** The agenda of the calendars one account shares. */
    data class SharedCalendar(val account: String, val owner: String) : Route

    /** One event of a shared calendar. */
    data class SharedEventView(val account: String, val eventId: String, val recurrenceId: String?) : Route

    /** The contacts of the address books one account shares. */
    data class SharedContacts(val account: String, val owner: String) : Route

    /** One shared contact. */
    data class SharedContactView(val account: String, val contactId: String) : Route

    /** One contact. */
    data class Contact(val contactId: String) : Route

    /**
     * The form for a new contact ([contactId] null) or for changing one; [account] as for [EditEvent]. [prefill]: a new
     * contact starts with this name and address (the address sheet's "Add to contacts"); the user saves it himself.
     */
    data class EditContact(val contactId: String?, val account: String? = null, val prefill: uniffi.kweb_core.Address? = null) : Route

    /** Whom one thing of the user's own is shared with: a mail folder, calendar, address book or file folder [id], called [name]. */
    data class Share(val kind: uniffi.kweb_core.ShareKind, val id: String, val name: String) : Route

    /** The away message, reached from Settings. */
    data object Away : Route

    /** The mail filters, reached from Settings; [fromMessageId] opens the rule editor for a new rule made from that message. */
    data class Filters(val fromMessageId: String? = null) : Route

    /**
     * The folders as a tree with their bells and menus, reached from the folder drawer. [folderId] and [action]
     * (a long press in the drawer) open that folder's rename, move, new-folder or delete dialog at once.
     */
    data class Folders(val folderId: String? = null, val action: FolderAction? = null) : Route

    /** The mail that carries one label ([labelId], called [name]), opened from the folder drawer. */
    data class Label(val labelId: String, val name: String) : Route

    /** The messages held back to be sent later, reached from Settings. */
    data object Scheduled : Route

    /** The addresses the user sends as, with their names and signatures, reached from Settings. */
    data object Senders : Route

    /** The saved sentence templates of the account, reached from Settings. */
    data object Templates : Route

    /** The account's own tools (name, sign out, masked addresses, security, administration), reached from Settings. */
    data object AccountManagement : Route

    /** The assistant's prompt templates of the account, reached from the chat's prompt picker and the assistant's settings. */
    data object PromptTemplates : Route

    /** The masked addresses of the account, reached from Settings. */
    data object MaskedAddresses : Route

    /** The account's own security (password, two-step codes, app passwords, keys, passkeys, connected apps), reached from Settings. */
    data object AccountSecurity : Route

    /** The settings of the AI assistant, reached from Settings. */
    data object Assistant : Route

    /** The chat with the AI assistant, reached from the mail list's menu. Its conversation lives as long as the screen. */
    data object AssistantChat : Route

    /** The chat opened from a conversation: that conversation is attached as context (the user can take it away). Its own conversation, always a new one. */
    data class AssistantChatAbout(val threadId: String) : Route

    /** A screen a licensed server adds (dashboard, delivery history, recovery, alerts, tenants), opened from the admin home. */
    data class Enterprise(val page: ovh.kweb.mail.ui.enterprise.EnterprisePage, val adminShortcut: Boolean = false) : Route

    data object Search : Route

    data object DeliveryCheck : Route

    /** What notifies and how, per account and per address of the account, reached from Settings and the Delivery check. */
    data object Notifications : Route

    /** Which buttons a mail notification of the account has, reached from Settings. */
    data object NotificationButtons : Route

    /** Version, licence, source and the licences of the libraries, reached from Settings. */
    data object About : Route

    data object Settings : Route

    /** Appearance: colours, light or dark, pure black, reached from Settings. */
    data object Appearance : Route

    /** Swipes and actions: what a swipe does, the delete question, the Undo time of a send, Reply all, reached from Settings. */
    data object Actions : Route

    /** Device calendar: whether the account's own calendars show in the phone's calendar apps, and which, reached from Settings. */
    data object DeviceCalendar : Route

    /** Reading: pictures, the list and the message text, reached from Settings. */
    data object Reading : Route

    /** The senders whose pictures show with no tap, reached from Reading. */
    data object RemoteSenders : Route

    /** The keys and the switch of the encryption feature (S/MIME and OpenPGP), reached from Settings. */
    data object Crypto : Route

    /** One screen of the admin area (server administration), reached from Settings. */
    data class Admin(val screen: ovh.kweb.mail.ui.admin.AdminScreen) : Route

    /**
     * A message being written: the draft the core made, by id. [prefillTo] is a recipient the screen puts
     * in To when it opens a blank new draft (a tap on a contact's address); leaving with nothing else
     * changed throws the draft away.
     */
    data class Compose(val draftId: String, val prefillTo: Address? = null) : Route

    /** Signing in again to the same account (the token was refused). */
    data object SignInAgain : Route

    /** Adding another account (from Settings, the account sheet and the "Send from" sheet). */
    data object AddAccount : Route
}

/** The back stack as plain list operations. It never gets empty: the first entry is the root. */
object BackStack {
    val initial: List<Route> = listOf(Route.MailList)

    /**
     * Pushes [route]; the same route on top twice (a double tap) counts once. So does the same draft: Undo opens it without the
     * recipient it was started with, and a second screen of one draft would close the state both share.
     */
    fun push(stack: List<Route>, route: Route): List<Route> {
        val top = stack.last()
        val sameDraft = top is Route.Compose && route is Route.Compose && top.draftId == route.draftId
        return if (top == route || sameDraft) stack else stack + route
    }

    /**
     * A tap on an entry of the bottom bar: the mail list is the bottom of the stack, the agenda and the
     * contacts sit on it, so system back from either goes to the mail list and then out.
     */
    fun switchTo(root: Route, homeOn: Boolean = false): List<Route> = when {
        // Home on: Home is the bottom of the stack, so Back on Home leaves the app and Back from another tab goes to Home.
        homeOn && root == Route.Home -> listOf(Route.Home)
        homeOn -> listOf(Route.Home, root)
        root == Route.MailList -> initial
        else -> initial + root
    }

    /** Whether a tap on the bottom bar entry of [root] is on the screen already shown (then its list goes to the top). */
    fun isReselect(stack: List<Route>, root: Route): Boolean = isRoot(root) && stack.lastOrNull() == root

    /** The four screens the bottom bar leads to; only they show it. */
    fun isRoot(route: Route): Boolean = route == Route.MailList || route == Route.Home || route == Route.Calendar || route == Route.Contacts || route == Route.Files

    /**
     * How far (dp) the sending bars and the snackbar are lifted over [route], so a tap meant for Undo cannot land on a control
     * at the bottom of the screen once the bar goes: the Reply bar of a thread, the prompt row of the assistant's chat
     * (its send and stop buttons) and the sign-out row of the account management.
     */
    fun sendingLiftDp(route: Route): Int = when (route) {
        is Route.Thread, is Route.AssistantChat, is Route.AssistantChatAbout, Route.AccountManagement -> 80
        else -> 0
    }

    /** What the app opens on: the Home tab over the mail list when it is switched on, the mail list otherwise. */
    fun start(homeOn: Boolean): List<Route> = if (homeOn) switchTo(Route.Home, homeOn = true) else initial

    /**
     * With Home on, Home is the bottom of every stack: a stack built without it (a notification, a reminder, a sent message)
     * gets it underneath, and a tab root directly above the mail list replaces that list (Back from the tab then reaches Home).
     */
    fun withBase(stack: List<Route>, homeOn: Boolean): List<Route> {
        if (!homeOn || stack.firstOrNull() == Route.Home) return stack
        val rest = if (stack.size >= 2 && stack[0] == Route.MailList && isRoot(stack[1])) stack.drop(1) else stack
        return listOf(Route.Home) + rest
    }

    /** The Home tab was switched off: it is not a screen any more; what was over it sits on the mail list. */
    fun withoutHome(stack: List<Route>): List<Route> {
        val rest = stack.filter { it != Route.Home }
        return if (rest.firstOrNull() == Route.MailList) rest else initial + rest
    }

    /** The share is gone: back to the shared screen (it reads itself again), or the root when it is not on the stack. */
    fun backToShared(stack: List<Route>): List<Route> {
        val index = stack.indexOfLast { it == Route.Shared }
        return if (index < 0) initial else stack.take(index + 1)
    }

    fun pop(stack: List<Route>): List<Route> = if (stack.size > 1) stack.dropLast(1) else stack

    /** What a tap on the notification of a cached message shows: the message, opened from [mailboxId] (the folder that notified), over the list. */
    fun forNotification(threadId: String, mailboxId: String?, messageId: String): List<Route> =
        initial + Route.Thread(threadId, mailboxId, messageId)

    /** What a tap on the reminder of an event shows: the event over the agenda over the list. */
    fun forReminder(eventId: String, recurrenceId: String?): List<Route> = switchTo(Route.Calendar) + Route.Event(eventId, recurrenceId)

    /**
     * Shows [target] (one of the lists above). While a form or a message being written is on top, the
     * target goes over the current stack instead of replacing it, so back returns to the form and what
     * was typed is not thrown away without the question the screen asks.
     */
    fun showOver(stack: List<Route>, target: List<Route>, homeOn: Boolean = false): List<Route> {
        val top = stack.last()
        val isForm = top is Route.EditEvent || top is Route.EditContact || top is Route.Compose || top == Route.Away || top == Route.Senders || top == Route.Templates || top == Route.PromptTemplates || top == Route.Assistant || top == Route.AssistantChat || top is Route.AssistantChatAbout || top is Route.Filters || top == Route.AccountSecurity || (top is Route.Admin && top.screen.holdsInput)
        if (!isForm) return withBase(target, homeOn)
        return if (target.size > initial.size) push(stack, target.last()) else stack
    }

    /** After an entry was saved: the form and the event screens that showed the old values are gone, the agenda is on top. */
    fun afterEventSaved(stack: List<Route>): List<Route> =
        stack.dropLastWhile { it is Route.EditEvent || it is Route.Event || it is Route.SharedEventView }.ifEmpty { initial }

    /**
     * After a contact was saved: the form is gone. A changed contact shows again (it reads again when it comes
     * up), a new one leaves the list on top.
     */
    fun afterContactSaved(stack: List<Route>): List<Route> = stack.dropLastWhile { it is Route.EditContact }.ifEmpty { initial }

    /** What the Reply button of a notification shows: the new message over the list. */
    /** Another account is shown: its screens start at the list, whatever the old account had open. */
    fun afterAccountSwitch(): List<Route> = initial

    fun forCompose(draftId: String): List<Route> = initial + Route.Compose(draftId)

    /**
     * After the message [draftId] was sent (or left): back to where it was written from (a thread,
     * a contact, another message being written, the list), as the sending bar with Undo is shown
     * over every screen. Only compose screens on top that belong to [draftId] go (for instance, one
     * opened by an Undo over an earlier screen of the same draft), leaving any other draft
     * underneath open; a stack of nothing else is the list.
     */
    fun afterSend(stack: List<Route>, draftId: String, homeOn: Boolean = false): List<Route> =
        withBase(stack.dropLastWhile { it is Route.Compose && it.draftId == draftId }.ifEmpty { initial }, homeOn)
}
