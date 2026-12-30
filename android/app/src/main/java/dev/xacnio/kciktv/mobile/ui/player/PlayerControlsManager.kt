package dev.xacnio.kciktv.mobile.ui.player

import android.util.Log
import android.view.View
import androidx.core.app.NotificationManagerCompat
import androidx.core.view.isVisible
import com.amazonaws.ivs.player.Player
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.R

class PlayerControlsManager(private val activity: MobilePlayerActivity) {

    private val binding get() = activity.binding
    private val ivsPlayer get() = activity.ivsPlayer
    private val mainHandler get() = activity.mainHandler
    private val hideOverlayRunnable get() = activity.getHideOverlayRunnable()

    companion object {
        private const val TAG = "PlayerControlsManager"
    }

    fun togglePlayPause() {
        if (binding.errorOverlay.isVisible) return

        ivsPlayer?.let { player ->
            if (player.state == Player.State.PLAYING) {
                player.pause()
                binding.playPauseButton.setImageResource(R.drawable.ic_play_arrow)
            } else {
                player.play()
                binding.playPauseButton.setImageResource(R.drawable.ic_pause)
            }
            mainHandler.removeCallbacks(hideOverlayRunnable)
            mainHandler.postDelayed(hideOverlayRunnable, 3000)
        }
    }

    /** Toggles mute; player.volume is the source of truth for the button, PiP, notification and MediaSession. */
    fun toggleMute() {
        ivsPlayer?.let { player ->
            val newMuted = player.volume != 0f
            activity.isMuted = newMuted
            player.volume = if (newMuted) 0f else 1f
            binding.muteButton.setImageResource(
                if (newMuted) R.drawable.ic_volume_off else R.drawable.ic_volume
            )
            activity.updatePiPUi()
            activity.updateMediaSessionState()
            if (activity.isBackgroundAudioEnabled) activity.showNotification()
        }
    }

    fun stopPlayer() {
        try {
            activity.playerManager.cancelLoadingOperations()
            
            ivsPlayer?.pause()
            // Clear the source so it cannot auto-resume
            try {
                ivsPlayer?.load(android.net.Uri.parse(""))
            } catch (ignore: Exception) {}
            
            activity.currentStreamUrl = null

            activity.viewerCountHandler.removeCallbacks(activity.viewerCountRunnable)
            activity.currentLivestreamId = null
            
            activity.playbackStatusManager.stopUptimeUpdater()
            activity.playbackControlManager.stopProgressUpdater()
            
            activity.chatUiManager.stopFlushing()

            activity.stopBlerpEarnTicker()

            binding.playerView.visibility = View.GONE
            // Detach the PlayerView, not just hide it: the decoder keeps compositing to its Surface
            // until the view is truly detached.
            (binding.playerView.parent as? android.view.ViewGroup)?.removeView(binding.playerView)
            binding.actionBar.visibility = View.GONE
            binding.chatContainer.visibility = View.GONE
            binding.offlineBanner.visibility = View.VISIBLE
            binding.playPauseButton.setImageResource(R.drawable.ic_play_arrow)
            binding.loadingIndicator.visibility = View.GONE
            binding.errorOverlay.visibility = View.GONE

            activity.isBackgroundAudioEnabled = false
            NotificationManagerCompat.from(activity).cancel(activity.NOTIFICATION_ID)

            activity.stopChatWebSocket()

            activity.vodManager.stopVodChatReplay()
            
            activity.dvrPlaybackUrl = null
            activity.dvrVideoUuid = null
        } catch (e: Exception) {
            Log.e(TAG, "Error stopping player", e)
        }
    }
}
