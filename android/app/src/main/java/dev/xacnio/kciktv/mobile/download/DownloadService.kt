package dev.xacnio.kciktv.mobile.download

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat
import dev.xacnio.kciktv.R
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.launch

/** Foreground service that keeps downloads running in the background; notifies once each finishes. */
class DownloadService : Service() {

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    private var watch: Job? = null
    private val notified = HashSet<Long>()
    private var foreground = false

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        ensureChannel(this)
        goForeground(build(DownloadCenter.items.value))
        if (watch == null) {
            watch = scope.launch {
                var last = 0L
                DownloadCenter.items.collectLatest { list ->
                    list.filter { !it.active && it.id !in notified }.forEach { item ->
                        notified += item.id
                        if (item.state == DownloadCenter.State.DONE || item.state == DownloadCenter.State.FAILED) notifyFinished(item)
                    }
                    if (list.none { it.active }) {
                        stopForegroundCompat()
                        stopSelf()
                        return@collectLatest
                    }
                    val now = System.currentTimeMillis()
                    if (now - last < 700) kotlinx.coroutines.delay(700 - (now - last))
                    last = System.currentTimeMillis()
                    getSystemService(NotificationManager::class.java)?.notify(NOTIFICATION_ID, build(list))
                }
            }
        }
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        scope.cancel()
        super.onDestroy()
    }

    private fun goForeground(n: Notification) {
        try {
            if (Build.VERSION.SDK_INT >= 29) {
                startForeground(NOTIFICATION_ID, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
            } else {
                startForeground(NOTIFICATION_ID, n)
            }
            foreground = true
        } catch (e: Exception) {
            android.util.Log.w("DownloadService", "startForeground failed: ${e.javaClass.simpleName}")
        }
    }

    @Suppress("DEPRECATION")
    private fun stopForegroundCompat() {
        if (!foreground) return
        foreground = false
        if (Build.VERSION.SDK_INT >= 24) stopForeground(STOP_FOREGROUND_REMOVE) else stopForeground(true)
    }

    private fun openApp(): PendingIntent? {
        // Targets the phone activity directly; the launcher entry wouldn't carry the extra.
        val launch = Intent(this, dev.xacnio.kciktv.mobile.MobilePlayerActivity::class.java)
        launch.putExtra(EXTRA_OPEN_DOWNLOADS, true)
        launch.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
        return PendingIntent.getActivity(this, 7301, launch, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
    }

    private fun build(list: List<DownloadCenter.Item>): Notification {
        val active = list.filter { it.active }
        val first = active.firstOrNull()
        val b = NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_download)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setSilent(true)
            .setCategory(NotificationCompat.CATEGORY_PROGRESS)
            .setContentIntent(openApp())
        if (first == null) {
            return b.setContentTitle(getString(R.string.downloads_title)).setProgress(0, 0, true).build()
        }
        val title = if (active.size > 1) getString(R.string.downloads_running_count, active.size) else first.title
        val state = when (first.state) {
            DownloadCenter.State.CONVERTING -> getString(R.string.download_converting)
            DownloadCenter.State.QUEUED -> getString(R.string.download_queued)
            else -> formatProgress(this, first)
        }
        b.setContentTitle(title)
            .setContentText(if (active.size > 1) "${first.title} · $state" else state)
        if (first.state == DownloadCenter.State.QUEUED) b.setProgress(0, 0, true)
        else b.setProgress(1000, (first.progress * 1000).toInt(), false)
        return b.build()
    }

    private fun notifyFinished(item: DownloadCenter.Item) {
        val nm = getSystemService(NotificationManager::class.java) ?: return
        val done = item.state == DownloadCenter.State.DONE
        val b = NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_download)
            .setContentTitle(getString(if (done) R.string.download_done else R.string.download_failed))
            .setContentText(item.title)
            .setAutoCancel(true)
            .setOnlyAlertOnce(true)
        val open = if (done) item.output?.let { viewIntent(this, it) } else null
        val pi = if (open != null) {
            PendingIntent.getActivity(this, (item.id % 100000).toInt(), open, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
        } else openApp()
        b.setContentIntent(pi)
        runCatching { nm.notify(NOTIFICATION_ID + 1 + (item.id % 1000).toInt(), b.build()) }
    }

    companion object {
        private const val CHANNEL_ID = "downloads"
        private const val NOTIFICATION_ID = 7300
        const val EXTRA_OPEN_DOWNLOADS = "open_downloads"

        fun start(context: Context) {
            val i = Intent(context, DownloadService::class.java)
            runCatching { ContextCompat.startForegroundService(context, i) }
        }

        fun ensureChannel(context: Context) {
            if (Build.VERSION.SDK_INT < 26) return
            val nm = context.getSystemService(NotificationManager::class.java) ?: return
            if (nm.getNotificationChannel(CHANNEL_ID) != null) return
            nm.createNotificationChannel(
                NotificationChannel(CHANNEL_ID, context.getString(R.string.downloads_title), NotificationManager.IMPORTANCE_LOW)
            )
        }

        /** Opens a saved video in the user's player. */
        fun viewIntent(context: Context, uri: android.net.Uri): Intent? {
            val target = if (uri.scheme == "file") {
                val f = java.io.File(uri.path ?: return null)
                runCatching {
                    androidx.core.content.FileProvider.getUriForFile(context, context.packageName + ".fileprovider", f)
                }.getOrNull() ?: return null
            } else uri
            return Intent(Intent.ACTION_VIEW).apply {
                setDataAndType(target, context.contentResolver.getType(target) ?: "video/*")
                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
            }
        }

        fun formatBytes(v: Long): String = when {
            v >= 1L shl 30 -> String.format(java.util.Locale.US, "%.2f GB", v / (1024.0 * 1024 * 1024))
            v >= 1L shl 20 -> String.format(java.util.Locale.US, "%.1f MB", v / (1024.0 * 1024))
            else -> "${v / 1024} KB"
        }

        fun formatProgress(context: Context, item: DownloadCenter.Item): String {
            val pct = (item.progress * 100).toInt()
            val speed = if (item.speed > 0) " · ${formatBytes(item.speed)}/s" else ""
            return "%$pct · ${formatBytes(item.bytes)}$speed".let {
                if (java.util.Locale.getDefault().language == "tr") it else "$pct% · ${formatBytes(item.bytes)}$speed"
            }
        }
    }
}
