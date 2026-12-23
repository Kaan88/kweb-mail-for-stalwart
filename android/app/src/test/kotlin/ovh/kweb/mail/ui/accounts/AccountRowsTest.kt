package ovh.kweb.mail.ui.accounts

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import ovh.kweb.mail.accounts.AccountRecord

class AccountRowsTest {
    private fun record(id: String, user: String, server: String = "https://mail.kweb.ovh") =
        AccountRecord(id, false, user, server, "j-$id", 0)

    @Test
    fun rowsFollowTheRegistryAndMarkTheActiveOne() {
        val rows = AccountRows.build(
            listOf(record("a", "kaan"), record("b", "bob", "https://mail.example.org:8443")),
            activeId = "b",
            unread = mapOf("a" to 3, "b" to 120),
            needsSignIn = setOf("a"),
        )
        assertEquals(listOf("a", "b"), rows.map { it.id })
        assertEquals(listOf(false, true), rows.map { it.active })
        assertEquals(listOf(true, false), rows.map { it.needsSignIn })
        assertEquals("mail.example.org", rows[1].host)
        assertEquals(listOf(3, 120), rows.map { it.unread })
    }

    @Test
    fun aRowThatNeedsASignInLeadsThereAndAnyOtherIsSwitchedTo() {
        val rows = AccountRows.build(listOf(record("a", "kaan"), record("b", "bob")), "a", emptyMap(), setOf("a"))
        val done = mutableListOf<String>()
        val ui = AccountsUi(rows, onSwitch = { done += "switch $it" }, onAdd = {}, onSignIn = { done += "sign in $it" })
        ui.pick("a")
        ui.pick("b")
        // Where only a choice is made (the share's "send from") there is no way to the sign-in.
        AccountsUi(rows, onSwitch = { done += "choose $it" }, onAdd = {}).pick("a")
        assertEquals(listOf("sign in a", "switch b", "choose a"), done)
    }

    @Test
    fun anUnknownCountStaysUnknown() {
        val rows = AccountRows.build(listOf(record("a", "kaan")), "a", emptyMap(), emptySet())
        assertNull(rows[0].unread)
        assertNull(AccountRows.badge(rows[0].unread))
    }

    @Test
    fun twoEqualLoginsAreToldApart() {
        val rows = AccountRows.build(
            listOf(record("a", "kaan"), record("b", "kaan", "https://mail.example.org")),
            "a", emptyMap(), emptySet(),
        )
        assertEquals("kaan · mail.kweb.ovh", rows[0].label)
        assertEquals("kaan · mail.example.org", rows[1].label)
    }

    @Test
    fun theInitialIsTheFirstLetterOrDigitInCapitals() {
        assertEquals("K", AccountRows.initial("kaan@kweb.ovh"))
        assertEquals("7", AccountRows.initial("_7up"))
        assertEquals("?", AccountRows.initial(""))
        assertEquals("?", AccountRows.initial("--"))
    }

    @Test
    fun theBadgeIsQuietForNoneAndCapsLargeNumbers() {
        assertNull(AccountRows.badge(0))
        assertEquals("1", AccountRows.badge(1))
        assertEquals("99", AccountRows.badge(99))
        assertEquals("99+", AccountRows.badge(100))
    }

    @Test
    fun accountNamesShowOnlyWithSeveralAccounts() {
        assertFalse(AccountRows.showsAccountNames(0))
        assertFalse(AccountRows.showsAccountNames(1))
        assertTrue(AccountRows.showsAccountNames(2))
    }

    @Test
    fun anAccountsColourIsStableAndOneOfThree() {
        for (position in 0..10) {
            val tone = AccountRows.tone(position)
            assertTrue(tone in 0 until AccountRows.TONES)
            assertEquals(tone, AccountRows.tone(position))
        }
        // By place in the list: neighbours never share a colour.
        val rows = AccountRows.build((0 until 7).map { record("id$it", "u$it") }, "id0", emptyMap(), emptySet())
        assertEquals(setOf(0, 1, 2), rows.map { it.tone }.toSet())
        assertTrue(rows.zipWithNext().all { (a, b) -> a.tone != b.tone })
    }

    @Test
    fun theLetterComesFromTheNameWhenSetElseTheAddress() {
        val rows = AccountRows.build(
            listOf(record("a", "kaan@x.org"), record("b", "bob@x.org")), "a", emptyMap(), emptySet(), names = mapOf("b" to "Work"),
        )
        assertEquals(listOf("K", "W"), rows.map { it.initial })
    }

    @Test
    fun theSecondLineIsTheAddressUnlessItRepeatsTheName() {
        val rows = AccountRows.build(
            listOf(record("a", "kaan@x.org"), record("b", "bob@x.org")), "a", emptyMap(), emptySet(), names = mapOf("b" to "Work"),
        )
        assertNull(AccountRows.secondLine(rows[0]))
        assertEquals("bob@x.org", AccountRows.secondLine(rows[1]))
    }

    @Test
    fun twoAccountsWithTheSameLoginOnDifferentServersDifferInTheSecondLine() {
        val rows = AccountRows.build(
            listOf(record("a", "bob"), record("b", "bob", "https://mail.example.org")), "a", emptyMap(), emptySet(),
            names = mapOf("a" to "Work", "b" to "Private"),
        )
        assertEquals(listOf("bob · mail.kweb.ovh", "bob · mail.example.org"), rows.map { it.second })
        // Unnamed, the name already holds the host: the line is the login alone.
        val plain = AccountRows.build(listOf(record("a", "bob"), record("b", "bob", "https://mail.example.org")), "a", emptyMap(), emptySet())
        assertEquals(listOf("bob", "bob"), plain.map { it.second })
    }

    @Test
    fun twoAccountsWithTheSameFirstLetterGetTwoLetters() {
        val rows = AccountRows.build(
            listOf(record("a", "mail@kweb.ovh"), record("b", "marie@example.org"), record("c", "bob@example.org")),
            activeId = "a",
            unread = emptyMap(),
            needsSignIn = emptySet(),
        )
        assertEquals(listOf("MK", "ME", "B"), rows.map { it.initial })
    }

    @Test
    fun twoLettersComeFromTwoWordsOrTheFirstTwoLetters() {
        assertEquals("WP", AccountRows.twoLetters("Work private"))
        assertEquals("MK", AccountRows.twoLetters("mail@kweb.ovh"))
        assertEquals("7U", AccountRows.twoLetters("_7up"))
        assertEquals("?", AccountRows.twoLetters("--"))
    }

    @Test
    fun aLoneAccountKeepsOneLetter() {
        assertEquals(mapOf("mail@kweb.ovh" to "M"), AccountRows.disambiguate(listOf("mail@kweb.ovh")))
    }
}
