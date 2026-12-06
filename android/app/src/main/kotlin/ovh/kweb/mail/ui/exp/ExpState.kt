package ovh.kweb.mail.ui.exp

import android.content.Context
import android.os.Build
import androidx.compose.runtime.compositionLocalOf
import com.kyant.backdrop.backdrops.LayerBackdrop
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import ovh.kweb.mail.ui.UiPrefs

/** The experimental effects (branch exp/fancy-ui). Every switch is off by default. */
data class ExpSettings(
    val frost: Boolean = false,
    val shared: Boolean = false,
    val expressive: Boolean = false,
    val glass: Boolean = false,
) {
    /** How the bars and sheets are drawn on this Android version. */
    val chrome: Chrome
        get() = when {
            glass && Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU -> Chrome.Glass
            (glass || frost) && Build.VERSION.SDK_INT >= Build.VERSION_CODES.S -> Chrome.Frost
            glass || frost -> Chrome.Translucent
            else -> Chrome.Plain
        }

    /** The bars float over the content (content scrolls behind them). */
    val overlay: Boolean get() = chrome != Chrome.Plain
}

enum class Chrome { Plain, Translucent, Frost, Glass }

object ExpState {
    private val state = MutableStateFlow(ExpSettings())
    val settings: StateFlow<ExpSettings> get() = state

    fun load(context: Context) {
        val p = UiPrefs(context)
        // For checks from a computer: files/exp_flags.txt lists the effects to switch on (words: frost shared expressive glass).
        val forced = java.io.File(context.filesDir, "exp_flags.txt").takeIf { it.isFile }?.readText()?.trim()?.split(Regex("[ ,]+"))?.toSet()
        fun flag(key: String) = if (forced != null) key in forced else p.expFlag(key)
        state.value = ExpSettings(flag("frost"), flag("shared"), flag("expressive"), flag("glass"))
    }

    fun set(context: Context, key: String, on: Boolean) {
        UiPrefs(context).setExpFlag(key, on)
        load(context)
    }
}

val LocalExp = compositionLocalOf { ExpSettings() }

/** The recorded content of the screen, which the bars and sheets look through; null when no effect is on. */
val LocalBackdropLayer = compositionLocalOf<LayerBackdrop?> { null }
