package ovh.kweb.mail.ui.contacts

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ContactFormStateTest {
    @Test fun aChangedFormComesBackWithWhatItWasOpenedWith() {
        val loaded = ContactForm(
            "book1", "Zoë", "Ünal", "Acme",
            emails = listOf(FormRow(0, "work", "zoe@x.test")),
            phones = listOf(FormRow(0, "", "+49 30 1234")),
            notes = "met at \"the\" fair\nline two",
            loadedName = "Zoë Ünal", loadedGivenName = "Zoë", loadedFamilyName = "Ünal",
        )
        val form = loaded.copy(familyName = "Ünal-Kaya", emails = loaded.emails + FormRow(3, "home", "z@home.test"), addresses = listOf(FormRow(0, "", "Street 1")))
        assertEquals(form to loaded, ContactFormState.read(ContactFormState.write(form, loaded)))
        val blank = ContactForms.blank("book1")
        val typed = blank.copy(givenName = "Ann")
        assertEquals(typed to blank, ContactFormState.read(ContactFormState.write(typed, blank)))
    }

    @Test fun anUnchangedOrUnreadableFormIsNotKept() {
        val blank = ContactForms.blank("book1")
        assertNull(ContactFormState.write(blank, blank))
        assertNull(ContactFormState.read("{\"v\":1}"))
        assertNull(ContactFormState.read("nonsense"))
    }
}
