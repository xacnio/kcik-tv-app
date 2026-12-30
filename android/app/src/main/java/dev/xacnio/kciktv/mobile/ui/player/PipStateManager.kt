package dev.xacnio.kciktv.mobile.ui.player

import android.os.Build
import android.util.Log
import android.view.View
import androidx.constraintlayout.widget.ConstraintLayout
import androidx.lifecycle.Lifecycle
import com.amazonaws.ivs.player.Player
import dev.xacnio.kciktv.mobile.MobilePlayerActivity

class PipStateManager(private val activity: MobilePlayerActivity) {

    private companion object {
        const val TAG = "PipStateManager"
    }

    private var wasProfileVisibleBeforePip = false
    private var wasMiniPlayerModeBeforePip = false
    private var wasSettingsVisibleBeforePip = false
    private var wasPredictionVisibleBeforePip = false
    private var wasFullscreenBeforePip = false
    private var wasTheatreModeBeforePip = false

    /** Suppresses auto-fullscreen in onConfigurationChanged right after leaving PiP. */
    var suppressAutoFullscreen = false
        private set

    fun setSuppressAutoFullscreen(value: Boolean) {
        suppressAutoFullscreen = value
    }
    private var screenBeforePip = MobilePlayerActivity.AppScreen.HOME

    var exitedPipMode = false

    var isExplicitAudioSwitch = false

    /** Guards against duplicate enter/exit callbacks. */
    private var isCurrentlyInPipMode = false

    /** Set by PipManager before navigation transitions reset the mini player state. */
    fun setWasMiniPlayerModeBeforePip(wasMini: Boolean) {
        wasMiniPlayerModeBeforePip = wasMini
        Log.d(TAG, "setWasMiniPlayerModeBeforePip: $wasMini")
    }

    fun onPictureInPictureModeChanged(isInPictureInPictureMode: Boolean) {
        if (isInPictureInPictureMode) {
            if (!isCurrentlyInPipMode) {
                enterPipMode()
            }
        } else {
            if (isCurrentlyInPipMode) {
                exitPipMode()
            }
        }
    }

    private fun enterPipMode() {
        isCurrentlyInPipMode = true
        val binding = activity.binding

        wasProfileVisibleBeforePip = activity.channelProfileManager.isChannelProfileVisible
        // May already be set by PipManager (manual leave hint).
        if (!wasMiniPlayerModeBeforePip) {
            wasMiniPlayerModeBeforePip = activity.miniPlayerManager.isMiniPlayerMode
        }
        wasSettingsVisibleBeforePip = activity.isSettingsVisible
        wasPredictionVisibleBeforePip = binding.predictionContainer.visibility == View.VISIBLE
        wasFullscreenBeforePip = activity.isFullscreen
        wasTheatreModeBeforePip = activity.fullscreenToggleManager.isTheatreMode
        screenBeforePip = activity.currentScreen

        Log.d(TAG, "enterPipMode: wasMini=$wasMiniPlayerModeBeforePip, wasFullscreen=$wasFullscreenBeforePip, wasTheatre=$wasTheatreModeBeforePip, screen=$screenBeforePip")

        activity.dismissAllBottomSheets()

        if (activity.isSettingsVisible) {
            activity.settingsPanelManager.hideSettingsPanel()
        }

        binding.mobileHeader.visibility = View.GONE
        binding.bottomNavContainer.visibility = View.GONE
        binding.bottomNavGradient.visibility = View.GONE
        binding.chatContainer.visibility = View.GONE
        
        activity.chatRulesManager.dismiss()
        binding.actionBar.visibility = View.GONE
        binding.channelProfileContainer.root.visibility = View.GONE
        binding.homeScreenContainer.root.visibility = View.GONE
        binding.browseScreenContainer.root.visibility = View.GONE
        binding.followingScreenContainer.root.visibility = View.GONE
        binding.searchContainer.visibility = View.GONE
        binding.bottomSheetCoordinator.visibility = View.GONE
        binding.playPauseOverlay.visibility = View.GONE
        binding.videoOverlay.visibility = View.GONE
        binding.videoTopBar.visibility = View.GONE
        binding.infoPanel.visibility = View.GONE
        binding.pinnedGiftsBlur.visibility = View.GONE
        binding.predictionContainer.visibility = View.GONE
        binding.pollContainer.visibility = View.GONE
        binding.errorOverlay.visibility = View.GONE
        binding.loadingIndicator.visibility = View.GONE

        binding.miniPlayerControls.visibility = View.GONE

        // Ensure video container fills the PiP window instead of being fixed to 16:9
        val videoParams = binding.videoContainer.layoutParams as? ConstraintLayout.LayoutParams
        videoParams?.let {
            it.height = 0
            it.width = 0
            it.bottomToBottom = ConstraintLayout.LayoutParams.PARENT_ID
            it.topToTop = ConstraintLayout.LayoutParams.PARENT_ID
            it.startToStart = ConstraintLayout.LayoutParams.PARENT_ID
            it.endToEnd = ConstraintLayout.LayoutParams.PARENT_ID
            it.dimensionRatio = null
            // Clear all margins that mini player mode might have set
            it.setMargins(0, 0, 0, 0)
            binding.videoContainer.layoutParams = it
        }

        binding.videoContainer.translationX = 0f
        binding.videoContainer.translationY = 0f

        if (activity.ivsPlayer?.state != Player.State.PLAYING) {
            activity.ivsPlayer?.play()
        }

        activity.setForcedQualityLimit("360p")

        // Battery saver: disconnect chat before pauseChatUi so its background-messages divider is
        // suppressed. Every PiP entry path funnels through here.
        if (activity.prefs.lowBatteryModeEnabled && activity.prefs.batterySaverPauseChatInPip) {
            activity.pauseChatForLowBatteryMode()
        }

        activity.chatUiManager.pauseChatUi()
    }

    private fun exitPipMode() {
        isCurrentlyInPipMode = false
        
        // resumeChatUi() may return early if onStart() already cleared isChatUiPaused (unlocked while
        // still in PiP), leaving the flush runnable stopped, so startFlushing() is called unconditionally.
        activity.chatUiManager.resumeChatUi()
        activity.chatUiManager.startFlushing()

        if (isExplicitAudioSwitch) {
            exitedPipMode = false
            isExplicitAudioSwitch = false
            // Stay in background-audio state; don't restore the UI.
        } else {
            exitedPipMode = true

            // Handle race condition on some devices
            if (activity.lifecycle.currentState == Lifecycle.State.CREATED) {
                Log.d(TAG, "PiP exited in CREATED state - stopping delayed playback")
                activity.ivsPlayer?.pause()
                activity.isBackgroundAudioEnabled = false
                activity.hideNotification()
            }

            suppressAutoFullscreen = true

            restoreUiFromPip()

            activity.setForcedQualityLimit(null)

            // Clear once the configuration change has settled.
            android.os.Handler(android.os.Looper.getMainLooper()).postDelayed({
                suppressAutoFullscreen = false
            }, 500)
        }
    }

    private fun restoreUiFromPip() {
        val binding = activity.binding
        Log.d(TAG, "restoreUiFromPip: wasMini=$wasMiniPlayerModeBeforePip, screen=$screenBeforePip")

        // screenBeforePip only belongs on top of a mini player; under a full player it would cover it,
        // so keep it hidden. returnToPreviousScreen() restores it when the player closes.
        val restoringFullPlayer = !wasMiniPlayerModeBeforePip && activity.currentChannel != null

        val navVisibility = if (restoringFullPlayer) View.GONE else when (screenBeforePip) {
            MobilePlayerActivity.AppScreen.HOME,
            MobilePlayerActivity.AppScreen.BROWSE,
            MobilePlayerActivity.AppScreen.FOLLOWING,
            MobilePlayerActivity.AppScreen.CHATS -> View.VISIBLE
            else -> View.GONE
        }
        binding.bottomNavContainer.visibility = navVisibility
        binding.bottomNavGradient.visibility = navVisibility

        if (wasPredictionVisibleBeforePip) {
            binding.predictionContainer.visibility = View.VISIBLE
        }

        if (!restoringFullPlayer) {
            when (screenBeforePip) {
                MobilePlayerActivity.AppScreen.HOME -> {
                    binding.homeScreenContainer.root.visibility = View.VISIBLE
                    binding.mobileHeader.visibility = View.VISIBLE
                }
                MobilePlayerActivity.AppScreen.BROWSE -> {
                    binding.browseScreenContainer.root.visibility = View.VISIBLE
                    binding.mobileHeader.visibility = View.VISIBLE
                }
                MobilePlayerActivity.AppScreen.FOLLOWING -> {
                    binding.followingScreenContainer.root.visibility = View.VISIBLE
                    binding.mobileHeader.visibility = View.VISIBLE
                }
                MobilePlayerActivity.AppScreen.CHATS -> {
                    binding.chatsScreenContainer.root.visibility = View.VISIBLE
                    binding.mobileHeader.visibility = View.VISIBLE
                }
                MobilePlayerActivity.AppScreen.CHANNEL_PROFILE -> {
                    binding.channelProfileContainer.root.visibility = View.VISIBLE
                    binding.mobileHeader.visibility = View.VISIBLE
                }
                MobilePlayerActivity.AppScreen.CATEGORY_DETAILS -> {
                    binding.categoryDetailsContainer.root.visibility = View.VISIBLE
                    binding.mobileHeader.visibility = View.GONE
                }
                MobilePlayerActivity.AppScreen.STREAM_FEED -> {
                    activity.streamFeedManager.restoreVisibility()
                    binding.mobileHeader.visibility = View.GONE
                }
                MobilePlayerActivity.AppScreen.CLIP_FEED -> {
                    activity.clipFeedManager.restoreVisibility()
                    binding.mobileHeader.visibility = View.GONE
                }
                MobilePlayerActivity.AppScreen.COLLECTIBLES -> {
                    binding.collectiblesContainer.root.visibility = View.VISIBLE
                    binding.mobileHeader.visibility = View.GONE
                }
                MobilePlayerActivity.AppScreen.DROPS -> {
                    binding.dropsContainer.root.visibility = View.VISIBLE
                    binding.mobileHeader.visibility = View.GONE
                }
                MobilePlayerActivity.AppScreen.REWARDS_HUB -> {
                    binding.rewardsHubContainer.root.visibility = View.VISIBLE
                    binding.mobileHeader.visibility = View.GONE
                }
            }
        }

        if (wasMiniPlayerModeBeforePip) {
            // Reset translation so the touch area matches the visual position after PiP.
            activity.miniPlayerTranslationX = 0f
            activity.miniPlayerTranslationY = 0f
            binding.videoContainer.translationX = 0f
            binding.videoContainer.translationY = 0f
            
            // Reset so enterMiniPlayerMode() runs fully and sets up its touch listeners.
            activity.miniPlayerManager.isMiniPlayerMode = false
            
            activity.enterMiniPlayerMode()
            
            binding.root.postDelayed({
                activity.miniPlayerManager.refreshInteractions()
            }, 100)
        } else if (restoringFullPlayer) {
            binding.mobileHeader.visibility = View.GONE
            binding.playerScreenContainer.visibility = View.VISIBLE
            // Nothing may draw over the player; screens opened earlier were brought to front.
            binding.playerScreenContainer.bringToFront()
            binding.chatContainer.visibility = View.VISIBLE
            binding.bottomSheetCoordinator.visibility = View.VISIBLE
            
            binding.bottomNavContainer.visibility = View.GONE
            binding.bottomNavGradient.visibility = View.GONE

            if (wasTheatreModeBeforePip) {
                val toggleManager = activity.fullscreenToggleManager
                binding.root.post {
                    if (toggleManager.isTheatreMode) {
                        toggleManager.exitTheatreMode()
                    }
                    toggleManager.enterTheatreMode()
                }
            }
            else if (wasFullscreenBeforePip) {
                activity.fullscreenToggleManager.enterFullscreen()
                // Don't restore 16:9 layout - enterFullscreen() sets its own layout
            } else {
                val videoParams = binding.videoContainer.layoutParams as? ConstraintLayout.LayoutParams
                videoParams?.let {
                    it.height = 0
                    it.width = 0
                    it.dimensionRatio = "16:9"
                    it.topToTop = ConstraintLayout.LayoutParams.PARENT_ID
                    it.startToStart = ConstraintLayout.LayoutParams.PARENT_ID
                    it.endToEnd = ConstraintLayout.LayoutParams.PARENT_ID
                    it.bottomToBottom = ConstraintLayout.LayoutParams.UNSET
                    binding.videoContainer.layoutParams = it
                }
            }

            if (activity.prefs.lowBatteryModeEnabled && activity.isChatPausedForLowBattery) {
                activity.resumeChatForLowBatteryMode()
            }

            activity.currentChatErrorMessage?.let { errorMsg ->
                binding.chatErrorText.text = errorMsg
                binding.chatErrorContainer.visibility = View.VISIBLE
            }

            activity.updateChatroomHint(activity.currentChatroom)

            // Re-apply the audio-only visual; the branches above reset the video container layout.
            activity.playerManager.updateAudioOnlyVisual(activity.playerManager.isAudioOnlyActive)

            // The strip over the chat (pinned gifts, the leaderboard chips) was hidden for PiP;
            // fullscreen has no chat to show it over.
            if (!wasFullscreenBeforePip || wasTheatreModeBeforePip) {
                binding.root.post { activity.overlayManager.updatePinnedGiftsUI() }
            }
        }

        if (wasSettingsVisibleBeforePip) {
            activity.settingsPanelManager.showSettingsPanel()
            binding.mobileHeader.visibility = View.GONE
        }

        wasProfileVisibleBeforePip = false
        wasMiniPlayerModeBeforePip = false
        wasSettingsVisibleBeforePip = false
        wasFullscreenBeforePip = false
        wasTheatreModeBeforePip = false

        activity.channelUiManager.updateChatPaddingForPanels(false)
    }
}
