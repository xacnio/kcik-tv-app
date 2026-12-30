package dev.xacnio.kciktv.mobile.ui.player

import android.os.Handler
import android.os.Looper
import android.view.View
import dev.xacnio.kciktv.mobile.MobilePlayerActivity

class PlaybackStatusManager(private val activity: MobilePlayerActivity) {

    private val uptimeHandler = Handler(Looper.getMainLooper())
    var streamCreatedAtMillis: Long? = null
    
    // Set once stream metadata provides the time; the local uptime timer then stays stopped.
    private var isUsingMetadataTime = false

    private val uptimeRunnable = object : Runnable {
        override fun run() {
            updateUptimeDisplay()
            uptimeHandler.postDelayed(this, 1000L)
        }
    }

    fun startUptimeUpdater() {
        if (!isUsingMetadataTime) {
            uptimeHandler.removeCallbacks(uptimeRunnable)
            uptimeHandler.postDelayed(uptimeRunnable, 1000L)
        }
    }

    fun stopUptimeUpdater() {
        uptimeHandler.removeCallbacks(uptimeRunnable)
    }
    
    fun onMetadataTimeReceived(streamTime: Double) {
        activity.binding.streamTimeBadge.text = activity.formatStreamTime(streamTime.toLong())
        activity.binding.streamTimeBadge.visibility = View.VISIBLE
        activity.binding.uptimeDivider.visibility = View.VISIBLE
        
        isUsingMetadataTime = true
        uptimeHandler.removeCallbacks(uptimeRunnable)
    }

    fun updateUptimeDisplay() {
        if (activity.isReturningToLive || activity.isVodPlaying) return
        if (activity.miniPlayerManager.isMiniPlayerMode) return

        val player = activity.ivsPlayer
        val duration = player?.duration ?: 0L
        val position = player?.position ?: 0L
        
        val isDvrActive = activity.dvrPlaybackUrl != null && activity.currentStreamUrl == activity.dvrPlaybackUrl
        
        // Latency from wall-clock time, so a stale player manifest doesn't hide lag.
        val start = streamCreatedAtMillis
        val latencyMs = if (isDvrActive && start != null) {
            val now = System.currentTimeMillis()
            val totalDur = now - start
            (totalDur - position)
        } else {
            if (duration > 0) duration - position else 0
        }

        val isBehindLive = isDvrActive && latencyMs > 10000
        
        if (isBehindLive) {
            val streamStart = streamCreatedAtMillis
            if (streamStart != null) {
                val now = System.currentTimeMillis()
                val totalSeconds = (now - streamStart) / 1000
                
                // Use direct player position for Current time to avoid jitter from duration updates
                val currentSeconds = position / 1000
                
                val currentStr = activity.formatStreamTime(currentSeconds)
                val totalStr = activity.formatStreamTime(totalSeconds)
                activity.binding.streamTimeBadge.text = "$currentStr / $totalStr"
            } else {
                val currentPosSeconds = position / 1000
                val totalDurationSeconds = duration / 1000
                val currentStr = activity.formatStreamTime(currentPosSeconds)
                val totalStr = activity.formatStreamTime(totalDurationSeconds)
                activity.binding.streamTimeBadge.text = "$currentStr / $totalStr"
            }
            
            activity.binding.streamTimeBadge.visibility = View.VISIBLE
            activity.binding.uptimeDivider.visibility = View.GONE
            
            activity.binding.returnToLiveButton.visibility = View.VISIBLE
            activity.binding.returnToLiveButton.setOnClickListener {
                activity.liveDvrManager.returnToLive()
            }
            
            activity.binding.viewerLayout.visibility = View.GONE
            activity.binding.liveDot.visibility = View.GONE 
            
        } else {
            // Caught up to the live edge in DVR (<5s buffer left): switch back to the real live source.
            val bufferLeft = if (duration > 0) duration - position else 0
            
            if (isDvrActive && !activity.isReturningToLive && bufferLeft < 5000 && duration > 30000) {
                 activity.liveDvrManager.returnToLive()
                 return
            }

            activity.binding.returnToLiveButton.visibility = View.GONE
            activity.binding.returnToLiveButton.setOnClickListener(null)

            val streamStart = streamCreatedAtMillis
            if (streamStart != null) {
                val now = System.currentTimeMillis()
                val diffSeconds = (now - streamStart) / 1000
                if (diffSeconds >= -60) {
                     val displaySeconds = if (diffSeconds < 0) 0L else diffSeconds
                     activity.binding.streamTimeBadge.text = activity.formatStreamTime(displaySeconds)
                     activity.binding.streamTimeBadge.visibility = View.VISIBLE
                     activity.binding.uptimeDivider.visibility = View.VISIBLE
                } else {
                     activity.binding.streamTimeBadge.visibility = View.GONE
                     activity.binding.uptimeDivider.visibility = View.GONE
                }
            } else {
                 activity.binding.streamTimeBadge.visibility = View.GONE
                 activity.binding.uptimeDivider.visibility = View.GONE
            }
            
            activity.binding.liveDot.visibility = View.VISIBLE
            activity.binding.viewerLayout.visibility = View.VISIBLE
            // Viewer count has its own 60s timer in MobilePlayerActivity.
        }
    }
}
