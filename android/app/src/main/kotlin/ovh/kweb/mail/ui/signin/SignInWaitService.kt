package ovh.kweb.mail.ui.signin

import android.app.Notification
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat
import ovh.kweb.mail.R
import ovh.kweb.mail.background.Background
import ovh.kweb.mail.background.Channels
import ovh.kweb.mail.background.NotificationIntents

/**
 * Keeps the process awake while a ChatGPT sign-in waits for the browser (M14). That sign-in comes back to a listener on
 * 127.0.0.1 in the core, and Android may freeze a process whose screens are all behind the browser: then nobody would
 * answer it (see [SignInReturn]). A short foreground service, with a quiet notification, keeps it running for the few
 * minutes a sign-in takes. If Android ends it anyway, the browser's request waits in the socket and the sign-in
 * finishes once the app is opened again.
 */
class SignInWaitService : Service() {
    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
                startForeground(ID, notification(this), ServiceInfo.FOREGROUND_SERVICE_TYPE_SHORT_SERVICE)
            } else {
                startForeground(ID, notification(this))
            }
        } catch (e: Exception) {
            Log.w(Background.TAG, "the sign-in wait could not go to the foreground: ${e.javaClass.simpleName}")
            stopSelf()
        }
        if (!waiting) {
            stopForeground(STOP_FOREGROUND_REMOVE)
            stopSelf()
        }
        return START_NOT_STICKY
    }

    /** A short service ends after about three minutes: it stops, and the wait goes on without it. */
    override fun onTimeout(startId: Int, fgsType: Int) {
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    companion object {
        /** The notification's id; the app's own ids are below 1000. */
        const val ID = 12

        @Volatile
        private var waiting = false

        /** A sign-in starts waiting for the browser. Call while the app is in front (Android allows the start then). */
        fun begin(context: Context) {
            waiting = true
            try {
                ContextCompat.startForegroundService(context, Intent(context, SignInWaitService::class.java))
            } catch (e: Exception) {
                Log.w(Background.TAG, "the sign-in wait could not start: ${e.javaClass.simpleName}")
            }
        }

        /** The sign-in is over. */
        fun end(context: Context) {
            waiting = false
            context.stopService(Intent(context, SignInWaitService::class.java))
        }

        private fun notification(context: Context): Notification =
            NotificationCompat.Builder(context, Channels.DOWNLOADS)
                .setSmallIcon(R.drawable.ic_stat_mail)
                .setContentTitle(context.getString(R.string.chatgpt_waiting_title))
                .setContentText(context.getString(R.string.chatgpt_waiting_text))
                .setSilent(true)
                .setOngoing(true)
                .setShowWhen(false)
                .setCategory(NotificationCompat.CATEGORY_PROGRESS)
                .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
                .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
                .setContentIntent(NotificationIntents.openAppPlain(context, ID))
                .build()
    }
}
