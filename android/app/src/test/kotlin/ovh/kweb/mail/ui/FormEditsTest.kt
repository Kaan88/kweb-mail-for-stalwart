package ovh.kweb.mail.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Test

class FormEditsTest {
    private data class Form(val title: String)

    @Test fun aChangeIsTakenWhileTheFormIsOpen() =
        assertEquals(Form("b"), FormEdits.changed(saving = false, Form("a")) { it.copy(title = "b") })

    @Test fun nothingIsTakenWhileTheFormIsBeingSaved() {
        val form = Form("a")
        assertSame(form, FormEdits.changed(saving = true, form) { it.copy(title = "typed during save") })
    }

    @Test fun noFormNoChange() = assertNull(FormEdits.changed<Form>(saving = false, null) { it.copy(title = "b") })
}
