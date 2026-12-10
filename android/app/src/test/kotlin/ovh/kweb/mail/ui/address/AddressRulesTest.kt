package ovh.kweb.mail.ui.address

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.kweb_core.Address
import uniffi.kweb_core.ContactRow

class AddressRulesTest {
    @Test fun anAddressIsTheSameWhateverItsCaseAndBlanks() {
        assertTrue(AddressRules.holds(listOf("x@y.z", " Bob@Example.ORG "), "bob@example.org"))
        assertFalse(AddressRules.holds(listOf("bob@example.org.uk"), "bob@example.org"))
        assertFalse(AddressRules.holds(emptyList(), "bob@example.org"))
    }

    @Test fun theContactWhoseFirstAddressItIsIsReadFirstAndAtMostThree() {
        val rows = listOf(
            ContactRow("1", "Bobby", "bob@example.org.uk", ""),
            ContactRow("2", "Bob", "BOB@example.org", ""),
            ContactRow("3", "C", "c@x", ""),
            ContactRow("4", "D", "d@x", ""),
        )
        val picked = AddressRules.candidates(rows, "bob@example.org")
        assertEquals("2", picked.first().id)
        assertEquals(AddressRules.CANDIDATES, picked.size)
    }

    @Test fun theOtherAddressesLeaveOutTheOneInUseBlanksAndRepeats() {
        val contact = AddressContact("c", "Bob", listOf("bob@work.org", " BOB@home.org", "", "bob@home.org", "b@x"))
        assertEquals(listOf("bob@work.org", "b@x"), AddressRules.otherAddresses(contact, "bob@home.org"))
        assertEquals(emptyList<String>(), AddressRules.otherAddresses(null, "bob@home.org"))
    }

    @Test fun switchingKeepsTheName() =
        assertEquals(Address("Bob Smith", "bob@work.org"), AddressRules.switched(Address("Bob Smith", "bob@home.org"), " bob@work.org "))

    @Test fun theTitleIsTheNameOrTheAddress() {
        assertEquals("Bob", AddressRules.title(Address(" Bob ", "bob@x")))
        assertEquals("bob@x", AddressRules.title(Address("", "bob@x")))
    }

    @Test fun aNewContactGetsTheNameSplitAtTheFirstBlank() {
        assertEquals("Ada" to "King Lovelace", AddressRules.nameParts(Address("Ada King Lovelace", "ada@x")))
        assertEquals("Ada" to "", AddressRules.nameParts(Address("Ada", "ada@x")))
        assertEquals("" to "", AddressRules.nameParts(Address("", "ada@x")))
        // A name that is only the address is no name.
        assertEquals("" to "", AddressRules.nameParts(Address("ada@x", "ada@x")))
    }

    @Test fun anActionRunsOnlyForTheAccountTheSheetWasOpenedFor() {
        assertEquals(true, AddressRules.sameAccount("a1", "a1"))
        assertEquals(false, AddressRules.sameAccount("a1", "a2"))
    }
}
