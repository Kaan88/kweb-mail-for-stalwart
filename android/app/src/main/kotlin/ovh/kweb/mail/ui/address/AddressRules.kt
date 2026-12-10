package ovh.kweb.mail.ui.address

import uniffi.kweb_core.Address
import uniffi.kweb_core.ContactRow

/** The user's own contact that holds an address: its id, its name and all its mail addresses. */
data class AddressContact(val id: String, val name: String, val emails: List<String>)

/** What the address sheet and the recipient chips decide, without Android. */
object AddressRules {
    /** How many contacts found by the address are read in full to see whether one really holds it. */
    const val CANDIDATES = 3

    fun same(a: String, b: String): Boolean = a.trim().equals(b.trim(), ignoreCase = true)

    /** Whether an action chosen in the sheet may still run: the account is the one the sheet was opened for. */
    fun sameAccount(openedFor: String, now: String): Boolean = openedFor == now

    /** Whether [emails] (a contact's) hold [email]: the same address, case and blanks aside. */
    fun holds(emails: List<String>, email: String): Boolean = emails.any { same(it, email) }

    /**
     * The contacts of a search by [email] worth reading in full, best first: the one whose first address is it, then the rest
     * (the search also finds a word of a name or a longer address). At most [CANDIDATES].
     */
    fun candidates(rows: List<ContactRow>, email: String): List<ContactRow> =
        rows.sortedBy { if (same(it.email, email)) 0 else 1 }.take(CANDIDATES)

    /** The contact's other addresses, for switching a recipient: in the contact's order, without [current] and blanks, once each. */
    fun otherAddresses(contact: AddressContact?, current: String): List<String> {
        if (contact == null) return emptyList()
        val seen = HashSet<String>()
        return contact.emails.map { it.trim() }.filter { it.isNotEmpty() && !same(it, current) && seen.add(it.lowercase()) }
    }

    /** The recipient after switching to [email]: the same name, the other address. */
    fun switched(address: Address, email: String): Address = Address(address.name, email.trim())

    /** The name the sheet shows as its title: the name, or the address when there is none. */
    fun title(address: Address): String = address.name.trim().ifEmpty { address.email.trim() }

    /** The name given to a new contact made from [address], split into the form's two fields at the first blank. */
    fun nameParts(address: Address): Pair<String, String> {
        val name = address.name.trim()
        if (name.isEmpty() || same(name, address.email)) return "" to ""
        val cut = name.indexOf(' ')
        return if (cut < 0) name to "" else name.substring(0, cut) to name.substring(cut + 1).trim()
    }
}
