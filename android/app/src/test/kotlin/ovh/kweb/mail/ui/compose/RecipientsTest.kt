package ovh.kweb.mail.ui.compose

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.kweb_core.Address

class RecipientsTest {
    private fun addr(email: String, name: String = "") = Address(name, email)

    // ---- validity: the core's rule ----

    @Test fun aPlainAddressIsValid() = assertTrue(Recipients.isValid("a@b.c"))

    @Test fun anAddressLongerThanAnyServerTakesIsNotValid() {
        assertTrue(Recipients.isValid("a".repeat(64) + "@" + "b".repeat(255)))
        assertFalse(Recipients.isValid("a".repeat(1000) + "@example.org"))
    }

    @Test fun exactlyOneAtSign() {
        assertFalse(Recipients.isValid("ab.c"))
        assertFalse(Recipients.isValid("a@b@c"))
    }

    @Test fun thePartsOnBothSidesMustNotBeEmpty() {
        assertFalse(Recipients.isValid("@b.c"))
        assertFalse(Recipients.isValid("a@"))
        assertFalse(Recipients.isValid("@"))
        assertFalse(Recipients.isValid(""))
    }

    @Test fun noBlanksAnywhere() {
        assertFalse(Recipients.isValid("a b@c.d"))
        assertFalse(Recipients.isValid(" a@b.c"))
        assertFalse(Recipients.isValid("a@b.c "))
        assertFalse(Recipients.isValid("a@b.c\n"))
    }

    @Test fun theCoreAcceptsADomainWithoutADot() = assertTrue(Recipients.isValid("root@localhost"))

    // ---- parse ----

    @Test fun parseTakesAPlainAddress() = assertEquals(addr("a@b.c"), Recipients.parse("  a@b.c  "))

    @Test fun parseTakesNameAndAngleBrackets() =
        assertEquals(addr("ayse@x.org", "Ayşe Demir"), Recipients.parse("Ayşe Demir <ayse@x.org>"))

    @Test fun parseDropsQuotesAroundTheName() = assertEquals(addr("d@x.org", "Doe, John"), Recipients.parse("\"Doe, John\" <d@x.org>"))

    @Test fun parseTakesBracketsWithoutAName() = assertEquals(addr("a@b.c"), Recipients.parse("<a@b.c>"))

    @Test fun parseRefusesWhatIsNotAnAddress() {
        assertNull(Recipients.parse("Ayşe"))
        assertNull(Recipients.parse("Ayşe <ayse>"))
        assertNull(Recipients.parse("Ayşe <ayse@x.org"))
        assertNull(Recipients.parse(""))
    }

    // ---- when typed text becomes chips ----

    @Test fun textWithoutAFinishingKeyStaysText() {
        val c = Recipients.consume("a@b.c")
        assertEquals(emptyList<Address>(), c.accepted)
        assertEquals("a@b.c", c.rest)
        assertFalse(c.rejected)
    }

    @Test fun aCommaFinishesAnAddress() {
        val c = Recipients.consume("a@b.c,")
        assertEquals(listOf(addr("a@b.c")), c.accepted)
        assertEquals("", c.rest)
    }

    @Test fun aSemicolonFinishesAnAddress() = assertEquals(listOf(addr("a@b.c")), Recipients.consume("a@b.c;").accepted)

    @Test fun aBlankAfterAFullAddressFinishesIt() {
        val c = Recipients.consume("a@b.c ")
        assertEquals(listOf(addr("a@b.c")), c.accepted)
        assertEquals("", c.rest)
    }

    @Test fun aBlankAfterAWordThatIsNoAddressIsJustABlank() {
        val c = Recipients.consume("Ayşe ")
        assertEquals(emptyList<Address>(), c.accepted)
        assertEquals("Ayşe ", c.rest)
        assertFalse(c.rejected)
    }

    @Test fun enterFinishesAnAddress() {
        val c = Recipients.consume("a@b.c", enter = true)
        assertEquals(listOf(addr("a@b.c")), c.accepted)
        assertEquals("", c.rest)
    }

    @Test fun enterOnSomethingThatIsNoAddressKeepsItAndSaysSo() {
        val c = Recipients.consume("sel", enter = true)
        assertEquals(emptyList<Address>(), c.accepted)
        assertEquals("sel", c.rest)
        assertTrue(c.rejected)
    }

    @Test fun enterOnNothingDoesNothing() {
        val c = Recipients.consume("  ", enter = true)
        assertEquals(emptyList<Address>(), c.accepted)
        assertEquals("", c.rest)
        assertFalse(c.rejected)
    }

    @Test fun aSeparatorAfterSomethingThatIsNoAddressKeepsItAsText() {
        val c = Recipients.consume("sel,")
        assertEquals(emptyList<Address>(), c.accepted)
        assertEquals("sel", c.rest)
        assertTrue(c.rejected)
    }

    @Test fun manyAddressesAtOnceInThePastedOrder() {
        val c = Recipients.consume("a@b.c, d@e.f; g@h.i")
        assertEquals(listOf(addr("a@b.c"), addr("d@e.f")), c.accepted)
        assertEquals("g@h.i", c.rest)
    }

    @Test fun theWalkStopsAtTheFirstPartThatIsNoAddress() {
        val c = Recipients.consume("a@b.c, oops, d@e.f,")
        assertEquals(listOf(addr("a@b.c")), c.accepted)
        assertEquals("oops, d@e.f", c.rest)
        assertTrue(c.rejected)
    }

    @Test fun aCommaInsideQuotesIsPartOfTheName() {
        val c = Recipients.consume("\"Doe, John\" <d@x.org>,")
        assertEquals(listOf(addr("d@x.org", "Doe, John")), c.accepted)
    }

    @Test fun aCommaInsideAngleBracketsDoesNotSplit() {
        val c = Recipients.consume("Name <a@b.c>, ")
        assertEquals(listOf(addr("a@b.c", "Name")), c.accepted)
        assertEquals("", c.rest)
    }

    @Test fun emptyPartsBetweenSeparatorsAreSkipped() {
        val c = Recipients.consume(",, a@b.c,")
        assertEquals(listOf(addr("a@b.c")), c.accepted)
        assertEquals("", c.rest)
    }

    // ---- merging, marking, blocking ----

    @Test fun anAddressAlreadyThereIsNotAddedAgainWhateverTheCase() {
        val merged = Recipients.merge(listOf(addr("A@b.c")), listOf(addr("a@B.C"), addr("d@e.f"), addr("d@e.f")))
        assertEquals(listOf(addr("A@b.c"), addr("d@e.f")), merged)
    }

    @Test fun leftoverTextThatIsNotAnAddressBlocksSending() {
        assertTrue(Recipients.blocksSend("sel"))
        assertFalse(Recipients.blocksSend(""))
        assertFalse(Recipients.blocksSend("   "))
        assertFalse(Recipients.blocksSend("a@b.c"))
    }

    @Test fun textIsMarkedOnlyAfterATryToFinishIt() {
        assertFalse(Recipients.isMarked("sel", rejectedBefore = false))
        assertTrue(Recipients.isMarked("sel", rejectedBefore = true))
        assertFalse(Recipients.isMarked("a@b.c", rejectedBefore = true))
        assertFalse(Recipients.isMarked("", rejectedBefore = true))
    }

    @Test fun switchingAnAddressKeepsItsPlace() {
        val a = Address("A", "a@x")
        val b = Address("B", "b@x")
        val c = Address("C", "c@x")
        assertEquals(listOf(a, Address("B", "b2@x"), c), Recipients.replace(listOf(a, b, c), b, Address("B", "b2@x")))
        // Switched to an address that is already a recipient: the old one just goes.
        assertEquals(listOf(a, c), Recipients.replace(listOf(a, b, c), b, Address("B", "C@x")))
    }

    @Test fun twoChipsWithOneNameShowTheirAddresses() {
        val work = Address("Alex", "alex@work.org")
        val home = Address("alex", "alex@home.org")
        val other = Address("Sam", "sam@x")
        val all = listOf(work, home, other)
        assertEquals("alex@work.org", Recipients.chipLabel(work, all))
        assertEquals("alex@home.org", Recipients.chipLabel(home, all))
        assertEquals("Sam", Recipients.chipLabel(other, all))
        assertEquals("n@x", Recipients.chipLabel(Address("", "n@x"), all))
    }

    @Test fun theArrowKeysMoveTheHighlightAndStopAtTheEnds() {
        assertEquals(1, Recipients.moveHighlight(0, 3, down = true))
        assertEquals(2, Recipients.moveHighlight(2, 3, down = true))
        assertEquals(0, Recipients.moveHighlight(0, 3, down = false))
        assertEquals(0, Recipients.moveHighlight(-1, 3, down = true))
        assertEquals(-1, Recipients.moveHighlight(0, 0, down = true))
    }

    @Test fun enterTakesTheHighlightedSuggestion() {
        val list = listOf(Address("A", "a@x"), Address("B", "b@x"))
        assertEquals(list[1], Recipients.picked(list, 1))
        assertEquals(null, Recipients.picked(list, 5))
        assertEquals(null, Recipients.picked(emptyList(), 0))
    }

    @Test fun aCompleteTypedAddressIsNotReplacedByAPrefixMatch() {
        val list = listOf(Address("John", "john@acme.com"))
        assertEquals(null, Recipients.picked(list, 0, "john@acme.co"))
    }

    @Test fun aHalfTypedNameTakesTheHighlightedRow() {
        val list = listOf(Address("John", "john@acme.com"))
        assertEquals(list[0], Recipients.picked(list, 0, "joh"))
    }

    @Test fun aTypedAddressThatIsASuggestionTakesIt() {
        val list = listOf(Address("Johnny", "john@acme.com.au"), Address("John", "John@Acme.com"))
        assertEquals(list[1], Recipients.picked(list, 0, "john@acme.com"))
    }

    @Test fun typoCheckSkipsOwnDomainsAndDismissedAddresses() {
        val own = setOf("gmial.com", "kweb.ovh")
        val dismissed = setOf(Recipients.dismissKey("Bob@Outlok.com"))
        assertTrue(Recipients.shouldCheckTypo("alice@hotmial.com", own, dismissed))
        assertFalse(Recipients.shouldCheckTypo("someone@gmial.com", own, dismissed))
        assertFalse(Recipients.shouldCheckTypo("bob@outlok.com", own, dismissed))
        assertFalse(Recipients.shouldCheckTypo("BOB@OUTLOK.COM", own, dismissed))
        assertTrue(Recipients.shouldCheckTypo("other@outlok.com", own, dismissed))
        assertFalse(Recipients.shouldCheckTypo("notanaddress", own, dismissed))
    }
}
