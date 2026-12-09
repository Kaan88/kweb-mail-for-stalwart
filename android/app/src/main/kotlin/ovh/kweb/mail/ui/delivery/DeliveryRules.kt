package ovh.kweb.mail.ui.delivery

import ovh.kweb.mail.background.CheckRecord
import ovh.kweb.mail.background.DeliveryMode

enum class AgeUnit { Seconds, Minutes, Hours, Days }

/** A whole number of [unit]s, rounded down. */
data class Age(val count: Int, val unit: AgeUnit)

/** "Last push N ago". */
object LastPush {
    /** How long ago the server last sent anything, given in Unix seconds. Never negative. */
    fun age(lastEventAtSeconds: Long, nowMillis: Long): Age {
        val seconds = (nowMillis / 1000 - lastEventAtSeconds).coerceAtLeast(0)
        return when {
            seconds < 60 -> Age(seconds.toInt(), AgeUnit.Seconds)
            seconds < 3600 -> Age((seconds / 60).toInt(), AgeUnit.Minutes)
            seconds < 86_400 -> Age((seconds / 3600).toInt(), AgeUnit.Hours)
            else -> Age((seconds / 86_400).coerceAtMost(Int.MAX_VALUE.toLong()).toInt(), AgeUnit.Days)
        }
    }
}

/** The 15-minute safety check of the Delivery check screen. */
object SafetyCheck {
    /** The job runs every 15 minutes; Android may run it a little late, so twice that is the limit. */
    const val LATE_AFTER_MILLIS = 35 * 60 * 1000L

    /** True when the last check went well and is recent. No check yet is not on time. */
    fun isOnTime(last: CheckRecord?, nowMillis: Long): Boolean =
        last != null && last.error == null && nowMillis - last.atMillis < LATE_AFTER_MILLIS
}

/** The battery row of the Delivery check screen. */
object BatteryRule {
    /**
     * Whether the row is in order. The exemption keeps the permanent connection alive; an account on push through
     * Google has none to keep (Google's urgent push wakes the app, also in idle), so without the exemption nothing
     * is late there and the row is not a fault. That holds only while the push really works ([pushWorking]: the
     * subscription is registered) and Android does not keep the app from running in the background altogether
     * ([backgroundRestricted]: the user or the phone maker restricted it), where Google does not deliver either.
     */
    fun isOk(exempt: Boolean, mode: DeliveryMode, pushWorking: Boolean, backgroundRestricted: Boolean): Boolean =
        exempt || (mode == DeliveryMode.Google && pushWorking && !backgroundRestricted)
}

/** What to do when the user taps the notification permission row, or whether to ask on arrival. */
object NotificationFix {
    enum class Step { AskPermission, OpenSettings }

    private const val RUNTIME_PERMISSION_SDK = 33

    /** `Manifest.permission.POST_NOTIFICATIONS`, spelled out because the constant is new in API 33. */
    const val PERMISSION = "android.permission.POST_NOTIFICATIONS"

    /**
     * Before Android 13 there is no permission to ask for, and when it is granted the switch that is
     * off is the app's own in the system settings. After a permanent denial Android shows no dialog
     * (the request returns at once), which is recognised by: asked before, and no rationale to show.
     */
    fun nextStep(sdk: Int, permissionGranted: Boolean, askedBefore: Boolean, canShowRationale: Boolean): Step = when {
        sdk < RUNTIME_PERMISSION_SDK || permissionGranted -> Step.OpenSettings
        askedBefore && !canShowRationale -> Step.OpenSettings
        else -> Step.AskPermission
    }

    /** The one-time request when the Inbox first opens. */
    fun shouldAskOnArrival(sdk: Int, permissionGranted: Boolean, askedBefore: Boolean): Boolean =
        sdk >= RUNTIME_PERMISSION_SDK && !permissionGranted && !askedBefore

    /**
     * The Inbox's bar that says notifications are off and leads to the Delivery check: only once the one-time request
     * was answered (before Android 13 there is none, the app's switch in the system settings is what is off), and not
     * after the user closed it. [enabled]: the app may post notifications at all.
     */
    fun showsOffBar(sdk: Int, enabled: Boolean, askedBefore: Boolean, closed: Boolean): Boolean =
        !enabled && !closed && (sdk < RUNTIME_PERMISSION_SDK || askedBefore)
}

/** What signing out would lose: mail that never reached the server. */
data class Unsent(val messages: Int, val drafts: Int) {
    val any: Boolean get() = messages > 0 || drafts > 0
}

object SignOutRules {
    /**
     * The messages held back or waiting, and the drafts that exist only on this phone. A held
     * message is also stored as a draft: it counts once, as a message.
     */
    fun unsent(pending: List<uniffi.kweb_core.PendingSend>, drafts: List<uniffi.kweb_core.Draft>): Unsent {
        val held = pending.map { it.draftId }.toSet()
        return Unsent(pending.size, drafts.count { it.serverId == null && it.id !in held })
    }
}

/** After push through Google was switched on for one account: the other accounts that still keep the connection. */
object OtherAccounts {
    data class Other(val id: String, val label: String, val mode: DeliveryMode)

    /**
     * The accounts to offer the same switch for: every account but [currentId] that is in connection mode. While one of
     * them stays there the always-on entry stays, which is what switching on was meant to end.
     */
    fun toOffer(currentId: String, accounts: List<Other>): List<Other> =
        accounts.filter { it.id != currentId && it.mode == DeliveryMode.Connection }
}
