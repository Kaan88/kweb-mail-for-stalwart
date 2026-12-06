package ovh.kweb.mail.ui.accounts

import ovh.kweb.mail.accounts.AccountLabels
import ovh.kweb.mail.accounts.AccountRecord

/** One line of the account list: who it is, what is unread in its Inbox and whether it needs attention. */
data class AccountRow(
    val id: String,
    val label: String,
    /** The login (with the host where two logins are alike) when the user named the account: the line under the name; else null. */
    val login: String?,
    val host: String,
    /** The account's address (its login): the line under the name in the lists of accounts. */
    val address: String,
    val initial: String,
    /** Which of the theme's three accent pairs the round letter takes ([AccountRows.tone]); stable for the account. */
    val tone: Int,
    /** Unread mail in the Inbox; null while it is not known yet. */
    val unread: Int?,
    val active: Boolean,
    /** The account's sign-in is no longer valid: it needs the user. */
    val needsSignIn: Boolean,
)

/** Pure rules of the account list. */
object AccountRows {
    fun build(
        records: List<AccountRecord>,
        activeId: String?,
        unread: Map<String, Int>,
        needsSignIn: Set<String>,
        names: Map<String, String> = emptyMap(),
    ): List<AccountRow> {
        val logins = AccountLabels.of(records)
        val labels = AccountLabels.of(records, names)
        return records.map { r ->
            AccountRow(
                id = r.id,
                label = labels[r.id] ?: r.username,
                login = if (names[r.id].isNullOrBlank()) null else logins[r.id],
                host = AccountLabels.host(r.serverUrl),
                address = r.username,
                initial = initial(names[r.id]?.takeIf { it.isNotBlank() } ?: r.username),
                tone = tone(r.id),
                unread = unread[r.id],
                active = r.id == activeId,
                needsSignIn = r.id in needsSignIn,
            )
        }
    }

    /** The letter in the round picture of an account: the first letter or digit of the login, in capitals. */
    fun initial(username: String): String =
        username.firstOrNull { it.isLetterOrDigit() }?.uppercaseChar()?.toString() ?: "?"

    /** The accent pair of an account's letter: 0 primary, 1 secondary, 2 tertiary, from a stable hash of the account id. */
    fun tone(accountId: String): Int = (accountId.hashCode() and Int.MAX_VALUE) % TONES

    const val TONES = 3

    /** The line under an account's name: its address, left out where it would only repeat the name. */
    fun secondLine(row: AccountRow): String? = row.address.takeIf { it.isNotBlank() && it != row.label }

    /** Names of accounts are shown (in notifications, headers, settings) only when there is more than one. */
    fun showsAccountNames(count: Int): Boolean = count > 1

    /** The badge text for an unread count: nothing for none or unknown, "99+" for a large number. */
    fun badge(unread: Int?): String? = when {
        unread == null || unread <= 0 -> null
        unread > 99 -> "99+"
        else -> unread.toString()
    }
}
