package dev.xacnio.kciktv.mobile.ui.player

import android.view.View
import com.amazonaws.ivs.player.Player
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.R

class OverlayControlManager(private val activity: MobilePlayerActivity) {

    private val binding get() = activity.binding
    private val miniPlayerManager get() = activity.miniPlayerManager
    private val vodManager get() = activity.vodManager
    private val overlayManager get() = activity.overlayManager
    private val ivsPlayer get() = activity.ivsPlayer
    private val mainHandler get() = activity.mainHandler
    private val hideOverlayRunnable get() = activity.getHideOverlayRunnable()
    private val startMarqueeRunnable get() = activity.startMarqueeRunnable

    fun toggleOverlay() {
        val isVisible = binding.videoOverlay.visibility == View.VISIBLE
        if (isVisible) {
            hideOverlay()
        } else {
            showOverlay()
        }
    }

    /** [showControls] false keeps the center playback controls hidden (brief auto-reveal on channel open). */
    fun showOverlay(showControls: Boolean = true) {
        if (miniPlayerManager.isMiniPlayerMode || activity.isInPictureInPictureMode) return

        binding.videoOverlay.visibility = View.VISIBLE
        binding.videoTopBar.visibility = View.VISIBLE

        if (activity.isErrorStateActive) {
            binding.errorOverlay.visibility = View.VISIBLE
            binding.retryButton.visibility = View.VISIBLE
            binding.playPauseOverlay.visibility = View.GONE
        } else {
            binding.errorOverlay.visibility = View.GONE
            binding.retryButton.visibility = View.GONE
            binding.playPauseOverlay.visibility = if (showControls) View.VISIBLE else View.GONE
        }

        val isTheatreMode = try { activity.fullscreenToggleManager.isTheatreMode } catch (e: Exception) { false }
        val isTablet = activity.resources.getBoolean(R.bool.is_tablet)
        val isSideChatVisible = try { activity.fullscreenToggleManager.isSideChatVisible } catch (e: Exception) { false }

        val showInfoPanel = !isTheatreMode
        val shouldShowActionBar = if (isTheatreMode || (isTablet && isSideChatVisible)) {
             true 
        } else if (activity.isFullscreen) {
             false
        } else {
             vodManager.currentPlaybackMode == VodManager.PlaybackMode.LIVE
        }

        activity.channelUiManager.animatePanelsIn(showInfoPanel, shouldShowActionBar)
        
        if (isTheatreMode && shouldShowActionBar) {
            binding.actionBar.bringToFront()
        }
        
        if (!activity.isFullscreen || isTheatreMode) overlayManager.updatePinnedGiftsUI()
        activity.updateChatOverlayMargin()

        ivsPlayer?.let { player ->
            if (player.state == Player.State.PLAYING) {
                binding.playPauseButton.setImageResource(R.drawable.ic_pause)
            } else {
                binding.playPauseButton.setImageResource(R.drawable.ic_play_arrow)
            }
        }

        // Delay marquee start to allow reading the beginning
        binding.infoStreamTitle.isSelected = false
        binding.infoStreamTitle.removeCallbacks(startMarqueeRunnable)
        binding.infoStreamTitle.postDelayed(startMarqueeRunnable, 1500)
        // Re-enable the tags marquee (hideOverlay disables it).
        binding.infoTagsText.isSelected = true

        mainHandler.removeCallbacks(hideOverlayRunnable)
        mainHandler.postDelayed(hideOverlayRunnable, 3000)
        
        try {
            activity.fullscreenToggleManager.updateSideChatOverlayState(true)
        } catch(e: Exception) {}
    }

    fun hideOverlay() {
        binding.videoOverlay.visibility = View.GONE
        binding.videoTopBar.visibility = View.GONE
        binding.playPauseOverlay.visibility = View.GONE
        binding.errorOverlay.visibility = View.GONE
        binding.retryButton.visibility = View.GONE
        val isTablet = activity.resources.getBoolean(R.bool.is_tablet)
        val isPortrait = activity.resources.configuration.orientation == android.content.res.Configuration.ORIENTATION_PORTRAIT
        val isTheatreMode = try { activity.fullscreenToggleManager.isTheatreMode } catch (e: Exception) { false }

        val isSideChatVisible = try { activity.fullscreenToggleManager.isSideChatVisible } catch (e: Exception) { false }

        // Info panel should be visible on tablets in portrait OR landscape split-view
        val shouldKeepInfoVisible = isTablet && (isPortrait || isSideChatVisible) && !isTheatreMode
        val shouldKeepActionVisible = isTablet && isSideChatVisible

        // Stop marquees. TextView marquee posts a frame callback every ~50ms via Choreographer
        // regardless of visibility, so leaving isSelected=true on a GONE overlay keeps burning CPU.
        binding.infoStreamTitle.isSelected = false
        binding.infoStreamTitle.removeCallbacks(startMarqueeRunnable)
        binding.infoTagsText.isSelected = false

        activity.channelUiManager.animatePanelsOut(
            hideInfoPanel = !shouldKeepInfoVisible,
            hideActionBar = !shouldKeepActionVisible
        )

        activity.updateChatOverlayMargin()
        mainHandler.removeCallbacks(hideOverlayRunnable)
        
        try {
            activity.fullscreenToggleManager.updateSideChatOverlayState(false)
        } catch(e: Exception) {}
    }

    fun handleScreenTap() {
        if (binding.playPauseOverlay.visibility == View.VISIBLE || binding.videoOverlay.visibility == View.VISIBLE) {
            hideOverlay()
            activity.stopProgressUpdater()
        } else {
            showOverlay()
            activity.startProgressUpdater()
        }
    }
}
