package ovh.kweb.mail.devcal

import android.accounts.Account
import android.content.ContentResolver
import android.content.Context
import android.content.pm.PackageManager
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.util.Log
import androidx.core.content.ContextCompat
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.ExecutionException
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.TimeoutException
import ovh.kweb.mail.accounts.AccountRecord
import ovh.kweb.mail.accounts.Accounts
import ovh.kweb.mail.background.Background
import ovh.kweb.mail.background.Settings
import uniffi.kweb_core.Exception as CoreException
import uniffi.kweb_core.ProviderException

/**
 * Switching the device calendar on and off for an account, and asking for a sync of it. Everything here is
 * quick and may be called on any thread except [disable], which may wait for a last upload.
 *
 * A sync is asked for: every hour (the periodic sync of the Android account), when the server says its calendars changed
 * ([onCalendarChanged]), when the app comes to the foreground ([onForeground]), by "Sync now" ([syncNow]), and by Android
 * itself about 30 seconds after the user changes an event in a calendar app (the provider asks for an upload).
 */
object DeviceCalendarController {
    private val lastRequest = ConcurrentHashMap<String, Long>()

    /** Accounts with a sync waiting for the end of the gap ([onCalendarChanged]). */
    private val trailing: MutableSet<String> = ConcurrentHashMap.newKeySet()

    /** Accounts being switched off right now: [reconcile] leaves them to [disable]. */
    private val closing: MutableSet<String> = ConcurrentHashMap.newKeySet()

    /** The last upload of switching off runs here, so that it can be given up on after [LAST_UPLOAD_SECONDS]. */
    private val lastUploads = Executors.newCachedThreadPool()

    /** How long switching off waits for the last upload. */
    private const val LAST_UPLOAD_SECONDS = 60L

    fun hasPermission(context: Context): Boolean =
        DeviceCalendarRules.PERMISSIONS.all { ContextCompat.checkSelfPermission(context, it) == PackageManager.PERMISSION_GRANTED }

    /** The Android account of [record] when the device calendar is on and the account still exists. */
    fun accountOf(context: Context, record: AccountRecord): Account? =
        if (Settings.of(context, record).deviceCalendar) DeviceCalendarAccounts.find(context, record.id) else null

    /** Whether Android's own switch for this account's calendar sync is on (the user may switch it off in Android's settings). */
    fun androidSyncOn(context: Context, record: AccountRecord): Boolean {
        val account = DeviceCalendarAccounts.find(context, record.id) ?: return false
        return ContentResolver.getSyncAutomatically(account, DeviceCalendarRules.AUTHORITY)
    }

    /**
     * Turns the device calendar on: the Android account, the schedule, the first sync. The calendar permission must be
     * granted already (false otherwise, and nothing is done). Blocks briefly.
     */
    fun enable(context: Context, record: AccountRecord): Boolean {
        if (!hasPermission(context)) return false
        val settings = Settings.of(context, record)
        val account = DeviceCalendarAccounts.ensure(context, record, Accounts.records.value)
        settings.deviceCalendar = true
        request(account, manual = true)
        return true
    }

    /** How a switching off ended. */
    sealed interface Disabled {
        /** The Android account and its calendars are gone. */
        data object Removed : Disabled

        /** The Android account could not be removed. */
        data object NotRemoved : Disabled

        /**
         * Edits made on the phone could not be sent, so nothing was removed and the device calendar is still on. [waiting]
         * is how many events carry one (0 when that could not be counted); [run] says why the upload did not work. Only
         * [disable] with `force` removes the calendars now, and those edits are then lost.
         */
        data class Waiting(val waiting: Int, val run: DeviceRun) : Disabled
    }

    /**
     * Turns it off. What was changed on the phone and not yet sent goes up first (a minute at most). When that does not work
     * the Android account and its calendars stay, the device calendar stays on, and the answer says why: removing them would
     * lose the edits without a word. With [force] (the user was told) they are removed anyway. Blocks.
     */
    fun disable(context: Context, record: AccountRecord, force: Boolean = false): Disabled {
        closing.add(record.id)
        try {
            val settings = Settings.of(context, record)
            val account = DeviceCalendarAccounts.find(context, record.id)
            // First, so that no queued sync brings anything back while this runs. Should the removal below fail or the
            // process die, [reconcile] finishes it: off with an Android account left over is removed there.
            settings.deviceCalendar = false
            if (account != null) {
                ContentResolver.setSyncAutomatically(account, DeviceCalendarRules.AUTHORITY, false)
                ContentResolver.cancelSync(account, DeviceCalendarRules.AUTHORITY)
                val stuck = if (!force && hasPermission(context)) uploadBeforeRemoval(context, record, account) else null
                if (stuck != null) {
                    // Back as it was: on, syncing, and the calendars with the edits still there.
                    settings.deviceCalendar = true
                    ContentResolver.setSyncAutomatically(account, DeviceCalendarRules.AUTHORITY, true)
                    return stuck
                }
            }
            DeviceCalendarNotices.clear(context, record)
            return if (DeviceCalendarAccounts.remove(context, record.id)) Disabled.Removed else Disabled.NotRemoved
        } finally {
            closing.remove(record.id)
        }
    }

    /** Null when nothing is waiting or it all went up; else what is waiting and why it was not sent. */
    private fun uploadBeforeRemoval(context: Context, record: AccountRecord, account: Account): Disabled.Waiting? {
        var waiting = 0
        try {
            val client = context.contentResolver.acquireContentProviderClient(DeviceCalendarRules.AUTHORITY) ?: return null
            // The run, once started, owns the client and closes it when it ends, even after the wait below gave up.
            var handedOver = false
            try {
                val provider = CalendarContractProvider(client, account)
                // 0 stays 0 when the provider cannot be asked: the upload is tried and a failure of it blocks.
                waiting = try {
                    provider.waitingEdits().also { if (it == 0) return null }
                } catch (e: ProviderException) {
                    0
                }
                val counted = waiting
                val session = Accounts.session(record.id) ?: return Disabled.Waiting(counted, DeviceRun(DeviceRun.Kind.Failed))
                val zone = java.util.TimeZone.getDefault().id
                // A minute at most: a run that takes longer goes on by itself, and nothing is removed under it.
                val job = lastUploads.submit<uniffi.kweb_core.DeviceSyncReport> {
                    try {
                        session.core.deviceCalendarSync(provider, record.id, zone)
                    } finally {
                        client.close()
                    }
                }
                handedOver = true
                val report = try {
                    job.get(LAST_UPLOAD_SECONDS, TimeUnit.SECONDS)
                } catch (e: TimeoutException) {
                    return Disabled.Waiting(counted, DeviceRun(DeviceRun.Kind.Failed))
                } catch (e: ExecutionException) {
                    throw e.cause ?: e
                }
                // A guard may have held deletions back; what matters here is whether every change of the phone's went up.
                return if (DeviceCalendarRules.mayRemove(report.waiting.toInt())) null else Disabled.Waiting(report.waiting.toInt(), DeviceRun.of(report))
            } finally {
                if (!handedOver) client.close()
            }
        } catch (e: CoreException.SignInNeeded) {
            return Disabled.Waiting(waiting, DeviceRun(DeviceRun.Kind.SignIn))
        } catch (e: CoreException.Temporary) {
            return Disabled.Waiting(waiting, DeviceRun(DeviceRun.Kind.Failed))
        } catch (e: Exception) {
            // The class of the error only: its text may be the provider's or the server's own words.
            Log.w(Background.TAG, "the last upload of the device calendar did not work (${e.javaClass.simpleName})")
            return Disabled.Waiting(waiting, DeviceRun(DeviceRun.Kind.Other))
        }
    }

    /** "Sync now". */
    fun syncNow(context: Context, record: AccountRecord) {
        accountOf(context, record)?.let { request(it, manual = true) }
    }

    /**
     * The server's calendars changed (push): a sync now, or, within a minute of the last one, one sync when that minute
     * ends, so that the last change of a burst is not left for the hourly sync.
     */
    fun onCalendarChanged(context: Context, record: AccountRecord) {
        val account = accountOf(context, record) ?: return
        val now = System.currentTimeMillis()
        val delay = DeviceCalendarRules.delayFor(lastRequest[record.id] ?: 0L, now)
        if (delay == 0L) {
            lastRequest[record.id] = now
            request(account, manual = false)
            return
        }
        if (!trailing.add(record.id)) return
        val app = context.applicationContext
        Handler(Looper.getMainLooper()).postDelayed({
            trailing.remove(record.id)
            val still = accountOf(app, record) ?: return@postDelayed
            lastRequest[record.id] = System.currentTimeMillis()
            request(still, manual = false)
        }, delay)
    }

    /** The app came to the foreground: every account with the device calendar on asks for a sync (at most one a minute). */
    fun onForeground(context: Context) {
        for (record in Accounts.records.value) onCalendarChanged(context, record)
    }

    /**
     * The app account is gone: its Android account and calendars go too. Called whatever the way it was removed; the core
     * of the account is not needed.
     */
    fun accountRemoved(context: Context, record: AccountRecord) {
        lastRequest.remove(record.id)
        try {
            DeviceCalendarNotices.clear(context, record)
            DeviceCalendarAccounts.remove(context, record.id)
        } catch (e: Exception) {
            Log.w(Background.TAG, "removing the device calendar of a removed account failed (${e.javaClass.simpleName})")
        }
    }

    /**
     * Notices an Android account the user removed in Android's settings: the switch goes off and is not turned on again by
     * the app. Cheap; called when the app starts and comes to the foreground.
     */
    fun reconcile(context: Context) {
        for (record in Accounts.records.value) {
            val settings = Settings.of(context, record)
            val account = DeviceCalendarAccounts.find(context, record.id)
            if (settings.deviceCalendar && account == null) {
                settings.deviceCalendar = false
                DeviceCalendarNotices.clear(context, record)
            } else if (!settings.deviceCalendar && account != null && record.id !in closing) {
                // Switched off, but the Android account is still there (its removal failed, or the app was stopped
                // during it): finish the switching off in the background, the last upload first. With changes that
                // could not be sent it stays, and the next start tries again.
                val app = context.applicationContext
                lastUploads.execute { finishOff(app, record) }
            }
        }
    }

    private fun finishOff(context: Context, record: AccountRecord) {
        if (!closing.add(record.id)) return
        try {
            val settings = Settings.of(context, record)
            val account = DeviceCalendarAccounts.find(context, record.id) ?: return
            if (settings.deviceCalendar) return
            ContentResolver.setSyncAutomatically(account, DeviceCalendarRules.AUTHORITY, false)
            val stuck = if (hasPermission(context)) uploadBeforeRemoval(context, record, account) else null
            // Switched on again meanwhile: the account stays.
            if (stuck == null && !Settings.of(context, record).deviceCalendar) {
                DeviceCalendarNotices.clear(context, record)
                DeviceCalendarAccounts.remove(context, record.id)
            }
        } catch (e: Exception) {
            Log.w(Background.TAG, "finishing the switching off of the device calendar failed (${e.javaClass.simpleName})")
        } finally {
            closing.remove(record.id)
        }
    }

    private fun request(account: Account, manual: Boolean) {
        val extras = Bundle()
        if (manual) {
            extras.putBoolean(ContentResolver.SYNC_EXTRAS_MANUAL, true)
            extras.putBoolean(ContentResolver.SYNC_EXTRAS_EXPEDITED, true)
        }
        ContentResolver.requestSync(account, DeviceCalendarRules.AUTHORITY, extras)
    }
}
