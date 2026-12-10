package ovh.kweb.mail.ui.contacts

import ovh.kweb.mail.ui.filters.Json

/**
 * A half-filled contact form as text, kept with the screen's saved state so that it is still there when Android ended
 * the process in the background and the user comes back. What the form was opened with is kept too: a save of an
 * existing contact puts only the changes onto the card as it is then.
 */
internal object ContactFormState {
    /** The most text kept; a larger form is not kept rather than make the saved state too big. */
    const val MAX_CHARS = 200_000

    /** [form] and [initial] as text; null when there is nothing to keep (unchanged) or it is too large. */
    fun write(form: ContactForm, initial: ContactForm?): String? {
        if (initial != null && !ContactForms.isChanged(form, initial)) return null
        return Json.write(mapOf("v" to 1L, "form" to map(form), "initial" to initial?.let(::map))).takeIf { it.length <= MAX_CHARS }
    }

    /** The form and what it was opened with, from [text]; null when there is none or it cannot be read. */
    fun read(text: String?): Pair<ContactForm, ContactForm?>? = try {
        text?.let { Json.obj(Json.parse(it)) }?.takeIf { it["v"] == 1L }?.let { m ->
            form(Json.obj(m["form"])!!) to Json.obj(m["initial"])?.let(::form)
        }
    } catch (_: Exception) {
        null
    }

    private fun rows(list: List<FormRow>): List<Map<String, Any?>> = list.map { mapOf("id" to it.id.toLong(), "label" to it.label, "value" to it.value) }

    private fun rows(value: Any?): List<FormRow> =
        Json.arr(value)!!.map { Json.obj(it)!!.let { r -> FormRow((r["id"] as Long).toInt(), r["label"] as String, r["value"] as String) } }

    private fun map(f: ContactForm): Map<String, Any?> = mapOf(
        "addressBookId" to f.addressBookId,
        "givenName" to f.givenName,
        "familyName" to f.familyName,
        "organization" to f.organization,
        "emails" to rows(f.emails),
        "phones" to rows(f.phones),
        "addresses" to rows(f.addresses),
        "notes" to f.notes,
        "loadedName" to f.loadedName,
        "loadedGivenName" to f.loadedGivenName,
        "loadedFamilyName" to f.loadedFamilyName,
    )

    private fun form(m: Map<String, Any?>): ContactForm = ContactForm(
        addressBookId = m["addressBookId"] as String,
        givenName = m["givenName"] as String,
        familyName = m["familyName"] as String,
        organization = m["organization"] as String,
        emails = rows(m["emails"]),
        phones = rows(m["phones"]),
        addresses = rows(m["addresses"]),
        notes = m["notes"] as String,
        loadedName = m["loadedName"] as String,
        loadedGivenName = m["loadedGivenName"] as String,
        loadedFamilyName = m["loadedFamilyName"] as String,
    )
}
