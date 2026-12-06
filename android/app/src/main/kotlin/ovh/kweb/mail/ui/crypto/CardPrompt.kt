package ovh.kweb.mail.ui.crypto

import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import android.os.Handler
import android.os.Looper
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
import androidx.compose.runtime.LaunchedEffect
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
import ovh.kweb.mail.R
import ovh.kweb.mail.card.CardReader
import uniffi.kweb_core.CardErrorKind
import uniffi.kweb_core.CardTransport
import uniffi.kweb_core.Exception as CoreException

/** Why a card call failed, as the core said it: its words and its kind (null when it was not the card). */
data class CardProblem(val text: String, val kind: CardErrorKind?)

/** The problem of a failed core call made with a card. */
fun cardProblemOf(e: Exception): CardProblem = when (e) {
    is CoreException.Card -> CardProblem(e.msg, e.kind)
    is CoreException.Invalid -> CardProblem(e.msg, null)
    else -> CardProblem("", null)
}

private tailrec fun Context.activity(): Activity? = when (this) {
    is Activity -> this
    is ContextWrapper -> baseContext.activity()
    else -> null
}

/** Where the prompt is: asking for the PIN, waiting for the key, or stopped until the user acts. */
private enum class Phase { PIN, WAITING, STOPPED }

/**
 * Asks for a security key: its PIN first (when [askPin]), then "hold it to the phone or plug it in" while a
 * [CardReader] waits. The card found is handed to [onCard] once, with the PIN and whether the user agreed to use the
 * last try. Nothing is ever tried again by itself: after a failure ([problem]) the PIN is cleared and the user has to
 * type it again (or tap Try again), and with one try left they must agree first. A blocked key ends here.
 */
@Composable
fun CardPrompt(
    title: String,
    askPin: Boolean,
    busy: Boolean,
    problem: CardProblem?,
    onCard: (CardTransport, String, Boolean) -> Unit,
    onDismiss: () -> Unit,
) {
    var pin by remember { mutableStateOf("") }
    var phase by remember { mutableStateOf(if (askPin) Phase.PIN else Phase.WAITING) }
    var lastTryOk by remember { mutableStateOf(false) }
    // A new failure stops everything; the PIN goes.
    LaunchedEffect(problem) {
        if (problem != null) {
            pin = ""
            phase = Phase.STOPPED
        }
    }
    val activity = LocalContext.current.activity()
    val readers = remember { mutableListOf<CardReader>() }
    DisposableEffect(Unit) { onDispose { readers.forEach { it.close() } } }
    if (phase == Phase.WAITING && !busy && activity != null) {
        DisposableEffect(activity) {
            val main = Handler(Looper.getMainLooper())
            readers.forEach { it.close() }
            readers.clear()
            val reader = CardReader(activity) { t ->
                main.post {
                    // One card, one call: the reader does not come back until the user asks.
                    phase = Phase.STOPPED
                    onCard(t, pin, lastTryOk)
                }
            }
            readers += reader
            reader.start()
            onDispose { reader.stop() }
        }
    }
    val blocked = problem?.kind == CardErrorKind.BLOCKED
    val lastTry = problem?.kind == CardErrorKind.LAST_TRY
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(title) },
        confirmButton = {
            when {
                phase == Phase.PIN -> TextButton(onClick = { phase = Phase.WAITING }, enabled = pin.length >= 6) {
                    Text(stringResource(R.string.card_continue))
                }
                phase == Phase.STOPPED && !busy && !blocked && lastTry -> TextButton(onClick = {
                    lastTryOk = true
                    phase = if (askPin) Phase.PIN else Phase.WAITING
                }) { Text(stringResource(R.string.card_use_last_try)) }
                phase == Phase.STOPPED && !busy && !blocked && problem != null -> TextButton(onClick = {
                    phase = if (askPin) Phase.PIN else Phase.WAITING
                }) { Text(stringResource(if (askPin) R.string.card_new_pin else R.string.card_try_again)) }
                else -> {}
            }
        },
        dismissButton = { TextButton(onClick = onDismiss, enabled = !busy) { Text(stringResource(R.string.cancel)) } },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                when (phase) {
                    Phase.PIN -> {
                        Text(stringResource(if (lastTryOk) R.string.card_pin_last_try else R.string.card_pin_body), style = MaterialTheme.typography.bodyMedium)
                        OutlinedTextField(
                            value = pin,
                            onValueChange = { pin = it.take(127) },
                            label = { Text(stringResource(R.string.card_pin)) },
                            singleLine = true,
                            visualTransformation = PasswordVisualTransformation(),
                            // Any characters a PIN may have; the keyboard starts on text, digits are one tap away.
                            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
                            modifier = Modifier.semantics { contentDescription = "card_pin" },
                        )
                    }
                    Phase.WAITING, Phase.STOPPED -> if (busy || phase == Phase.WAITING) {
                        Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
                            CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
                            Text(
                                stringResource(if (busy) R.string.card_working else R.string.card_waiting),
                                style = MaterialTheme.typography.bodyMedium,
                            )
                        }
                        if (!busy) Text(stringResource(R.string.card_hold_still), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
                if (problem != null && phase == Phase.STOPPED && !busy) {
                    Text(problem.text.ifBlank { stringResource(R.string.card_failed) }, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodyMedium)
                }
            }
        },
    )
}
