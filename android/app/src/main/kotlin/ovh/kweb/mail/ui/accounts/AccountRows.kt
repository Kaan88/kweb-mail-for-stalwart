package ovh.kweb.mail.ui.accounts

import ovh.kweb.mail.accounts.AccountLabels
import ovh.kweb.mail.accounts.AccountRecord

/** One line of the account list: who it is, what is unread in its Inbox and whether it needs attention. */
data class AccountRow(
    val id: String,
    val label: String,
    val host: String,
    /** The account's address (its login). */
    val address: String,
    /** The line under the name in the lists of accounts: the address (with the host where two accounts share a login); null where it would repeat the name. */
    val second: String?,
    val initial: String,
    /** Which of the theme's three accent pairs the round letter takes ([AccountRows.tone]): by place in the list, so neighbours differ. */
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
        val labels = AccountLabels.of(records, names)
        val sharedLogin = records.groupingBy { it.username.lowercase() }.eachCount()
        return records.mapIndexed { index, r ->
            AccountRow(
                id = r.id,
                label = labels[r.id] ?: r.username,
                host = AccountLabels.host(r.serverUrl),
                address = r.username,
                second = secondLine(
                    r.username,
                    labels[r.id] ?: r.username,
                    AccountLabels.host(r.serverUrl).takeIf { (sharedLogin[r.username.lowercase()] ?: 0) > 1 },
                ),
                initial = initial(names[r.id]?.takeIf { it.isNotBlank() } ?: r.username),
                tone = tone(index),
                unread = unread[r.id],
                active = r.id == activeId,
                needsSignIn = r.id in needsSignIn,
            )
        }
    }

    /** The letter in the round picture of an account: the first letter or digit of the login, in capitals. */
    fun initial(username: String): String =
        username.firstOrNull { it.isLetterOrDigit() }?.uppercaseChar()?.toString() ?: "?"

    /** The accent pair of an account's letter: 0 primary, 1 secondary, 2 tertiary, by its place in the list (the registry's order). */
    fun tone(position: Int): Int = position.coerceAtLeast(0) % TONES

    const val TONES = 3

    /**
     * The line under an account's name: its address, with [sharedHost] after it where another account has the same login
     * (so the two differ), and nothing where it would only repeat [label].
     */
    fun secondLine(address: String, label: String, sharedHost: String?): String? {
        if (address.isBlank()) return null
        val line = if (sharedHost != null && !label.contains(sharedHost)) "$address · $sharedHost" else address
        return line.takeIf { it != label }
    }

    fun secondLine(row: AccountRow): String? = row.second

    /** Names of accounts are shown (in notifications, headers, settings) only when there is more than one. */
    fun showsAccountNames(count: Int): Boolean = count > 1

    /** The badge text for an unread count: nothing for none or unknown, "99+" for a large number. */
    fun badge(unread: Int?): String? = when {
        unread == null || unread <= 0 -> null
        unread > 99 -> "99+"
        else -> unread.toString()
    }
}
