package ovh.kweb.mail.ui.crypto

import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import android.os.Handler
import android.os.Looper
import ovh.kweb.mail.R
import ovh.kweb.mail.card.CardReader
import uniffi.kweb_core.CardTransport

private tailrec fun Context.activity(): Activity? = when (this) {
    is Activity -> this
    is ContextWrapper -> baseContext.activity()
    else -> null
}

/**
 * Asks for a security key: its PIN first (when [askPin]), then "hold it to the phone or plug it in" while a
 * [CardReader] waits. The card found is handed to [onCard] with the PIN; the caller runs the core call and answers
 * with [busy] and, if it failed, [error] (the dialog then waits for the card again). The PIN lives in this dialog's
 * state only and goes with it.
 */
@Composable
fun CardPrompt(
    title: String,
    askPin: Boolean,
    busy: Boolean,
    error: String?,
    onCard: (CardTransport, String) -> Unit,
    onDismiss: () -> Unit,
) {
    var pin by remember { mutableStateOf("") }
    var waiting by remember { mutableStateOf(!askPin) }
    val activity = LocalContext.current.activity()
    val listening = waiting && !busy && activity != null
    val readers = remember { mutableListOf<CardReader>() }
    DisposableEffect(Unit) { onDispose { readers.forEach { it.close() } } }
    if (listening) {
        DisposableEffect(activity, error) {
            val main = Handler(Looper.getMainLooper())
            // An earlier card is let go before waiting again.
            readers.forEach { it.close() }
            readers.clear()
            val reader = CardReader(activity!!) { t -> main.post { onCard(t, pin) } }
            readers += reader
            reader.start()
            onDispose { reader.stop() }
        }
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(title) },
        confirmButton = {
            if (!waiting) {
                TextButton(onClick = { waiting = true }, enabled = pin.length >= 6) { Text(stringResource(R.string.card_continue)) }
            }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.cancel)) } },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                if (!waiting) {
                    Text(stringResource(R.string.card_pin_body), style = MaterialTheme.typography.bodyMedium)
                    OutlinedTextField(
                        value = pin,
                        onValueChange = { pin = it.filter(Char::isLetterOrDigit).take(127) },
                        label = { Text(stringResource(R.string.card_pin)) },
                        singleLine = true,
                        visualTransformation = PasswordVisualTransformation(),
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.NumberPassword),
                        modifier = Modifier.semantics { contentDescription = "card_pin" },
                    )
                } else {
                    Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
                        CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
                        Text(
                            stringResource(if (busy) R.string.card_working else R.string.card_waiting),
                            style = MaterialTheme.typography.bodyMedium,
                        )
                    }
                    if (!busy) Text(stringResource(R.string.card_hold_still), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                if (error != null) {
                    Text(error.ifBlank { stringResource(R.string.card_failed) }, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodyMedium)
                    if (askPin && waiting && !busy) {
                        TextButton(onClick = { pin = ""; waiting = false }) { Text(stringResource(R.string.card_new_pin)) }
                    }
                }
            }
        },
    )
}
