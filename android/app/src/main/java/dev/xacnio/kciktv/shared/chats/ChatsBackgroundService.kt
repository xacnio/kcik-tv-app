package dev.xacnio.kciktv.shared.chats

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.shared.data.prefs.AppPreferences

/** Foreground service keeping the process (and [ChatsHub]'s socket) alive in the background. No wake lock:
 *  socket traffic wakes the device; Doze may still cut the network unless battery optimization is lifted. */
class ChatsBackgroundService : Service() {

    companion object {
        private const val TAG = "ChatsBackground"
        private const val CHANNEL_ID = "kciktv_background"
        private const val NOTIFICATION_ID = 4210
        private const val ACTION_STOP = "dev.xacnio.kciktv.chats.STOP"
        private const val ACTION_REFRESH = "dev.xacnio.kciktv.chats.REFRESH"

        @Volatile private var running = false

        /** Starts it (only while the app is in sight: Android 12+ forbids starting it from the background). */
        fun start(context: Context) {
            if (running) { refresh(context); return }
            try {
                ContextCompat.startForegroundService(context, Intent(context, ChatsBackgroundService::class.java))
            } catch (e: Exception) {
                Log.w(TAG, "could not start: ${e.javaClass.simpleName}")
            }
        }

        /** The notification's text follows the list. */
        fun refresh(context: Context) {
            if (!running) return
            runCatching {
                context.startService(Intent(context, ChatsBackgroundService::class.java).setAction(ACTION_REFRESH))
            }
        }

        fun stop(context: Context) {
            if (!running) return
            context.stopService(Intent(context, ChatsBackgroundService::class.java))
        }
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_STOP) {
            // "Stop" on the notification turns the mode off.
            AppPreferences(this).backgroundChats = false
            goForeground()
            stopSelf()
            ChatsHub.onSettingsChanged()
            return START_NOT_STICKY
        }
        goForeground()
        if (intent?.action == ACTION_REFRESH) return START_STICKY
        val first = !running
        running = true
        // Started again by the system after the process was let go: bring the socket back.
        if (first) {
            ChatsHub.init(this)
            ChatsHub.reconcile()
            dev.xacnio.kciktv.shared.messenger.SecureMessaging.onServiceStarted(this)
        }
        return START_STICKY
    }

    private fun goForeground() {
        ensureChannel()
        val n = buildNotification()
        val type = if (Build.VERSION.SDK_INT >= 34) ServiceInfo.FOREGROUND_SERVICE_TYPE_REMOTE_MESSAGING else 0
        try {
            ServiceCompat.startForeground(this, NOTIFICATION_ID, n, type)
        } catch (e: Exception) {
            Log.w(TAG, "startForeground failed: ${e.javaClass.simpleName}")
            stopSelf()
        }
    }

    private fun ensureChannel() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
        val nm = getSystemService(NotificationManager::class.java)
        if (nm.getNotificationChannel(CHANNEL_ID) != null) return
        nm.createNotificationChannel(NotificationChannel(
            CHANNEL_ID, getString(R.string.notif_background_channel), NotificationManager.IMPORTANCE_MIN
        ).apply {
            setShowBadge(false)
            setSound(null, null)
            enableVibration(false)
        })
    }

    private fun buildNotification(): android.app.Notification {
        val open = PendingIntent.getActivity(
            this, 0,
            Intent(this, MobilePlayerActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_IMMUTABLE
        )
        val stop = PendingIntent.getService(
            this, 1,
            Intent(this, ChatsBackgroundService::class.java).setAction(ACTION_STOP),
            PendingIntent.FLAG_IMMUTABLE
        )
        return NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(getString(R.string.notif_background_title))
            .setContentText(getString(R.string.notif_background_text, ChatsHub.rooms().size))
            .setContentIntent(open)
            .addAction(0, getString(R.string.notif_background_stop), stop)
            .setOngoing(true)
            .setSilent(true)
            .setShowWhen(false)
            .setPriority(NotificationCompat.PRIORITY_MIN)
            .setCategory(NotificationCompat.CATEGORY_SERVICE)
            .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
            .build()
    }

    override fun onDestroy() {
        running = false
        super.onDestroy()
    }
}
