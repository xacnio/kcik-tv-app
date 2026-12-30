package dev.xacnio.kciktv.mobile.ui.player

import android.os.Handler
import android.os.Looper
import android.util.Log
import android.view.View
import android.widget.Toast
import androidx.lifecycle.lifecycleScope
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.shared.data.repository.ChannelRepository
import kotlinx.coroutines.launch
import dev.xacnio.kciktv.mobile.ui.player.VodManager

class LiveDvrManager(
    private val activity: MobilePlayerActivity,
    private val repository: ChannelRepository
) {
    private val mainHandler = Handler(Looper.getMainLooper())
    private var rewindAccumulator = 0
    
    private val rewindRunnable = Runnable {
        if (activity.ivsPlayer != null) {
            val seekAmount = rewindAccumulator * 1000L
            val currentPos = activity.ivsPlayer?.position ?: 0L
            val targetPos = (currentPos - seekAmount).coerceAtLeast(0)
            
            activity.ivsPlayer?.seekTo(targetPos)
        }
        rewindAccumulator = 0
    }

    private var pendingSeekPosition: Long? = null
    private var pendingRewindSeconds: Int = 0

    fun handleRewindRequest(seekPercentage: Int? = null, seekPositionMs: Long? = null) {
        val vodManager = activity.vodManager
        val dvrPlaybackUrl = activity.dvrPlaybackUrl
        val currentStreamUrl = activity.currentStreamUrl
        
        val currentMode = vodManager.currentPlaybackMode
        val isLiveMode = currentMode == VodManager.PlaybackMode.LIVE
        
        if (seekPositionMs != null) {
             pendingSeekPosition = seekPositionMs
        } else if (seekPercentage != null) {
             val start = activity.playbackStatusManager.streamCreatedAtMillis
             if (start != null) {
                 val now = System.currentTimeMillis()
                 val total = now - start
                 pendingSeekPosition = (total * seekPercentage) / 100
             }
        }
        
        Log.d("LiveDvrManager", "Rewind Request: isLiveMode=$isLiveMode, dvrPlaybackUrl=${dvrPlaybackUrl != null}, currentStreamUrl=$currentStreamUrl")

        if (isLiveMode && dvrPlaybackUrl != null && currentStreamUrl != dvrPlaybackUrl) {
            // Button press: rewind 20s once the DVR stream is up.
            if (seekPercentage == null && seekPositionMs == null) {
                pendingRewindSeconds = 20
            }
            Toast.makeText(activity, activity.getString(R.string.dvr_mode_activating), Toast.LENGTH_SHORT).show()
            
            activity.currentStreamUrl = dvrPlaybackUrl
            
            activity.shouldSeekToLiveEdge = true
            activity.currentDvrTitle = activity.currentChannel?.title ?: activity.binding.infoStreamTitle.text.toString()

            try {
                // No low latency on DVR so it can keep a larger buffer.
                activity.ivsPlayer?.setRebufferToLive(false)
                activity.ivsPlayer?.load(android.net.Uri.parse(dvrPlaybackUrl))
                activity.ivsPlayer?.play()

                if (!activity.fullscreenToggleManager.isTheatreMode) {
                    activity.binding.playerSeekBar.visibility = View.VISIBLE
                }
                activity.binding.playerSeekBar.isEnabled = true
                activity.binding.rewindButton.visibility = View.VISIBLE
                activity.binding.rewindButton.isEnabled = true
                activity.binding.forwardButton.visibility = View.VISIBLE
                activity.binding.forwardButton.isEnabled = true
                
                activity.revealOverlay()
                
            } catch (e: Exception) {
                Log.e("LiveDvrManager", "Failed to load DVR url", e)
                Toast.makeText(activity, activity.getString(R.string.error_occurred), Toast.LENGTH_SHORT).show()
                activity.shouldSeekToLiveEdge = false
            }
        } else if (isLiveMode && dvrPlaybackUrl == null) {
            Toast.makeText(activity, activity.getString(R.string.dvr_not_available), Toast.LENGTH_SHORT).show()
        } else {
            rewindAccumulator += 10
            
            mainHandler.removeCallbacks(rewindRunnable)
            
            activity.showSeekAnimation(-10)
            
            activity.revealOverlay()
            
            mainHandler.postDelayed(rewindRunnable, 600)
        }
    }

    fun returnToLive() {
        val channel = activity.currentChannel ?: return
        
        Toast.makeText(activity, activity.getString(R.string.returning_to_live), Toast.LENGTH_SHORT).show()
        
        // Bypasses VOD checks during the transition.
        activity.isReturningToLive = true
        activity.shouldSeekToLiveEdge = true
        
        activity.binding.rewindButton.visibility = View.VISIBLE
        
        activity.lifecycleScope.launch {
            try {
                val result = repository.getChannelDetails(channel.slug)
                
                result.onSuccess { freshChannelDetail ->
                    activity.runOnUiThread {
                        val freshPlaybackUrl = freshChannelDetail.playbackUrl
                        
                        if (!freshPlaybackUrl.isNullOrEmpty()) {
                            // Must be set before load().
                            activity.currentStreamUrl = freshPlaybackUrl
                            
                            activity.currentChannel = channel.copy(playbackUrl = freshPlaybackUrl)
                            
                            try {
                                activity.ivsPlayer?.setRebufferToLive(true)
                                activity.ivsPlayer?.load(android.net.Uri.parse(freshPlaybackUrl))
                                activity.ivsPlayer?.play()
                                
                                mainHandler.postDelayed({
                                    activity.isReturningToLive = false
                                    // Hides the VOD controls.
                                    activity.updateSeekBarProgress()
                                }, 2000)
                                
                            } catch (e: Exception) {
                                Log.e("LiveDvrManager", "Failed to load fresh URL", e)
                                activity.isReturningToLive = false
                                Toast.makeText(activity, activity.getString(R.string.error_format, e.message), Toast.LENGTH_SHORT).show()
                            }
                        } else {
                            Log.e("LiveDvrManager", "Fresh playback URL is null or empty")
                            activity.isReturningToLive = false
                            Toast.makeText(activity, activity.getString(R.string.live_url_not_found), Toast.LENGTH_SHORT).show()
                        }
                    }
                }.onFailure { error ->
                    Log.e("LiveDvrManager", "Failed to fetch fresh channel data", error)
                    activity.runOnUiThread {
                        activity.isReturningToLive = false
                        if (!channel.playbackUrl.isNullOrEmpty()) {
                            activity.currentStreamUrl = channel.playbackUrl
                            try {
                                activity.ivsPlayer?.load(android.net.Uri.parse(channel.playbackUrl))
                                activity.ivsPlayer?.play()
                            } catch (e: Exception) {
                                Log.e("LiveDvrManager", "Failed to load fallback URL", e)
                                Toast.makeText(activity, activity.getString(R.string.error_format, e.message), Toast.LENGTH_SHORT).show()
                            }
                        } else {
                            Toast.makeText(activity, activity.getString(R.string.live_url_not_found), Toast.LENGTH_SHORT).show()
                        }
                }
            }
        } catch (e: Exception) {
                Log.e("LiveDvrManager", "Exception while returning to live", e)
                activity.runOnUiThread {
                    Toast.makeText(activity, activity.getString(R.string.error_format, e.message), Toast.LENGTH_SHORT).show()
                }
            }
        }
    }

    fun onPlayerPlaying() {
        if (pendingRewindSeconds > 0) {
            activity.shouldSeekToLiveEdge = false
            val duration = activity.ivsPlayer?.duration ?: 0
            if (duration > 0) {
                 val seekPos = (duration - (pendingRewindSeconds * 1000)).coerceAtLeast(0)
                 activity.ivsPlayer?.seekTo(seekPos)
                 pendingRewindSeconds = 0
            }
            pendingSeekPosition = null
            return
        }

        pendingSeekPosition?.let { pos ->
            // Would conflict with the seek-to-live-edge logic.
            activity.shouldSeekToLiveEdge = false 
            
            val duration = activity.ivsPlayer?.duration ?: 0
            if (duration > 0) {
                activity.ivsPlayer?.seekTo(pos.coerceAtMost(duration))
            }
            pendingSeekPosition = null
        }
    }
}
