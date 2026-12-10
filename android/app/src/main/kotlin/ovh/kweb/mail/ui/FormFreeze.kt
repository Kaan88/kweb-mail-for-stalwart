package ovh.kweb.mail.ui

import androidx.compose.runtime.compositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput

/**
 * True while a form is being saved: its text fields are shown disabled. What is typed then would not be in the copy being
 * saved and would be lost when the form closes, so nothing is taken (the view model also ignores changes meanwhile).
 */
val LocalFormFrozen = compositionLocalOf { false }

/** The rule of a form's change: [form] changed by [change], or unchanged (the same object) while it is [saving] or not loaded. */
object FormEdits {
    fun <F : Any> changed(saving: Boolean, form: F?, change: (F) -> F): F? = if (saving || form == null) form else change(form)
}

/** While [frozen], no tap or drag reaches what is inside (switches, menus, pickers); scrolling the form is blocked too. */
fun Modifier.frozenWhile(frozen: Boolean): Modifier = if (!frozen) this else this.pointerInput(Unit) {
    awaitPointerEventScope {
        while (true) {
            awaitPointerEvent(PointerEventPass.Initial).changes.forEach { it.consume() }
        }
    }
}
