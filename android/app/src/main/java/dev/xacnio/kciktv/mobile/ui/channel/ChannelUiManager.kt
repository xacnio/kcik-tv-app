package dev.xacnio.kciktv.mobile.ui.channel

import android.animation.ValueAnimator
import android.graphics.Bitmap
import android.graphics.drawable.Drawable
import android.os.Build
import android.util.Log
import android.view.View
import android.view.animation.AnimationUtils
import android.view.animation.DecelerateInterpolator
import androidx.core.graphics.toColorInt
import androidx.lifecycle.lifecycleScope
import com.bumptech.glide.Glide
import com.bumptech.glide.request.target.CustomTarget
import com.bumptech.glide.request.transition.Transition
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.shared.data.model.ChannelItem
import kotlinx.coroutines.launch
import dev.xacnio.kciktv.mobile.ui.player.VodManager
import dev.xacnio.kciktv.shared.util.FormatUtils

class ChannelUiManager(private val activity: MobilePlayerActivity) {

    private val binding get() = activity.binding
    private val prefs get() = activity.prefs
    private val repository get() = activity.repository
    private val vodManager get() = activity.vodManager
    private val chatConnectionManager get() = activity.chatConnectionManager
    private val chatAdapter get() = activity.chatAdapter
    private var paddingAnimator: ValueAnimator? = null

    companion object {
        private const val TAG = "ChannelUiManager"
    }

    fun updateChannelUI(channel: ChannelItem) {
        binding.infoChannelName.text = channel.username
        binding.infoVerifiedBadge.visibility = if (channel.verified) View.VISIBLE else View.GONE
        binding.infoStreamTitle.text = channel.title ?: "Offline"

        if (!channel.categoryName.isNullOrEmpty()) {
            binding.infoCategoryName.text = channel.categoryName
            binding.infoCategoryName.visibility = View.VISIBLE
        } else {
            binding.infoCategoryName.visibility = View.GONE
        }
        binding.infoMatureBadge.visibility = if (channel.isMature) View.VISIBLE else View.GONE

        binding.infoTagsText.text = buildTagsText(channel)
        binding.infoTagsText.isSelected = true // marquee only scrolls while selected

        binding.viewerCount.text = dev.xacnio.kciktv.shared.util.FormatUtils.formatViewerCount(
            channel.viewerCount.toLong(),
            activity.showFullViewerCount
        )

        binding.viewerCount.setOnClickListener {
            activity.showFullViewerCount = !activity.showFullViewerCount
            activity.viewerCountManager.fetchCurrentViewerCount()
        }

        if (channel.startTimeMillis != null) {
            activity.playbackStatusManager.streamCreatedAtMillis = channel.startTimeMillis
            activity.playbackStatusManager.startUptimeUpdater()
        } else {
            activity.playbackStatusManager.streamCreatedAtMillis = null
            activity.playbackStatusManager.stopUptimeUpdater()
            binding.streamTimeBadge.text = "00:00"
        }
        binding.streamTimeBadge.visibility = View.VISIBLE
        binding.uptimeDivider.visibility = View.VISIBLE

        activity.currentLivestreamId = channel.livestreamId
        activity.viewerCountHandler.removeCallbacks(activity.viewerCountRunnable)
        if (activity.currentLivestreamId != null) {
            activity.viewerCountHandler.post(activity.viewerCountRunnable)
        } else {
            Log.w(TAG, "Not starting viewer count polling: livestreamId is null")
        }

        val pulseAnimation = AnimationUtils.loadAnimation(activity, R.anim.pulse)
        binding.liveDot.startAnimation(pulseAnimation)

        // Marquee only scrolls while selected
        binding.infoStreamTitle.isSelected = true

        binding.videoQualityBadge.text = activity.getString(R.string.quality_loading)

        Glide.with(activity)
            .asBitmap()
            .load(channel.getEffectiveProfilePicUrl())
            .circleCrop()
            .into(object : CustomTarget<Bitmap>() {
                override fun onResourceReady(resource: Bitmap, transition: Transition<in Bitmap>?) {
                    activity.currentProfileBitmap = resource
                    binding.infoProfileImage.setImageBitmap(resource)
                    if (activity.isBackgroundAudioEnabled) activity.showNotification()
                }
                override fun onLoadCleared(placeholder: Drawable?) {
                    activity.currentProfileBitmap = null
                }
            })
    }

    /** Title, category, tags and mature badge only; called on the WebSocket's LivestreamUpdated. */
    fun updateStreamMetadata(channel: ChannelItem) {
        binding.infoStreamTitle.text = channel.title ?: "Offline"

        if (!channel.categoryName.isNullOrEmpty()) {
            binding.infoCategoryName.text = channel.categoryName
            binding.infoCategoryName.visibility = View.VISIBLE
        } else {
            binding.infoCategoryName.visibility = View.GONE
        }

        binding.infoMatureBadge.visibility = if (channel.isMature) View.VISIBLE else View.GONE

        binding.infoTagsText.text = buildTagsText(channel)
    }

    private fun buildTagsText(channel: ChannelItem): String {
        val combined = mutableListOf<String>()
        channel.language?.let { code ->
            combined.add(activity.getLanguageName(code))
        }
        channel.tags?.let { combined.addAll(it) }
        return combined.take(5).joinToString(" • ")
    }

    fun updatePlaybackUI() {
        val mode = vodManager.currentPlaybackMode
        val isLive = mode == dev.xacnio.kciktv.mobile.ui.player.VodManager.PlaybackMode.LIVE
        val isVod = mode == dev.xacnio.kciktv.mobile.ui.player.VodManager.PlaybackMode.VOD

        if (!isLive) {
            chatConnectionManager.disconnect()

            chatAdapter.clearMessages()

            // Read-only chat replay
            binding.chatContainer.visibility = View.VISIBLE
            binding.chatInputRoot.visibility = View.GONE

            binding.chatOverlayContainer.visibility = View.GONE
            binding.pinnedGiftsBlur.visibility = View.GONE
            binding.blerpButtonContainer.visibility = View.GONE
            // Blerp only credits presence on a live channel
            activity.stopBlerpEarnTicker()
            binding.pollContainer.visibility = View.GONE
            binding.predictionContainer.visibility = View.GONE

            binding.liveDot.visibility = View.GONE
            binding.viewerLayout.visibility = View.GONE
            binding.viewerLayout.setOnClickListener(null)
            binding.viewerLayout.isClickable = false

            binding.clipButtonContainer.visibility = if (isVod) View.VISIBLE else View.GONE

            // Quality is selectable for VOD only
            binding.videoQualityBadge.visibility = View.VISIBLE
            binding.videoQualityBadge.isEnabled = !mode.equals(dev.xacnio.kciktv.mobile.ui.player.VodManager.PlaybackMode.CLIP)
            binding.videoQualityBadge.alpha = if (isVod) 1.0f else 0.8f

            binding.videoSettingsButton.visibility = View.VISIBLE // for speed control

            activity.viewerCountHandler.removeCallbacks(activity.viewerCountRunnable)
            activity.playbackStatusManager.stopUptimeUpdater()
            
            binding.uptimeDivider.visibility = View.GONE
        } else {
            binding.chatContainer.visibility = View.VISIBLE
            binding.chatInputRoot.visibility = View.VISIBLE
            binding.liveDot.visibility = View.VISIBLE
            binding.viewerLayout.visibility = View.VISIBLE
            binding.uptimeDivider.visibility = View.VISIBLE
            binding.streamTimeBadge.visibility = View.VISIBLE

            binding.clipButtonContainer.visibility = View.VISIBLE
            binding.videoQualityBadge.visibility = View.VISIBLE
            binding.videoSettingsButton.visibility = View.VISIBLE

            vodManager.stopVodChatReplay()

            // Back on the live stream, so resume earning points
            activity.ensureBlerpEarnTicker()
        }
    }

    fun updateContextualChannelInfo(username: String, verified: Boolean, followers: Int, isFollowing: Boolean) {
        // One verified mark: the badge next to the name (not also a span in the text).
        val sb = username
        binding.infoVerifiedBadge.visibility = if (verified) View.VISIBLE else View.GONE
        binding.infoChannelName.text = sb

        activity.currentIsFollowing = isFollowing
        activity.updateFollowButtonState()
    }

    fun fetchChannelFollowStatus(channelSlug: String) {
        val token = prefs.authToken ?: return

        activity.lifecycleScope.launch {
            try {
                repository.getChannelUserMe(channelSlug, token).onSuccess { data ->
                    val isFollowing = data.isFollowing ?: false
                    activity.currentIsFollowing = isFollowing
                    activity.runOnUiThread {
                        activity.updateFollowButtonState()
                    }
                }
            } catch (e: Exception) {
                Log.e(TAG, "Failed to fetch follow status: ${e.message}")
            }
        }
    }

    private var panelAnimator: ValueAnimator? = null

    /** Clip-reveals infoPanel and actionBar top to bottom as one surface, padding in sync; resumes interrupted runs. */
    fun animatePanelsIn(showInfoPanel: Boolean, showActionBar: Boolean) {
        panelAnimator?.cancel()
        paddingAnimator?.cancel()

        val infoPanel = binding.infoPanel
        val actionBar = binding.actionBar

        val infoPanelWasHidden = infoPanel.visibility == View.GONE
        val actionBarWasHidden = actionBar.visibility == View.GONE

        if (showInfoPanel) {
            infoPanel.alpha = 1f
            infoPanel.translationY = 0f
            if (infoPanelWasHidden) {
                // Zero-height clip before showing prevents a one-frame flash
                infoPanel.clipBounds = android.graphics.Rect(0, 0, Int.MAX_VALUE, 0)
            }
            infoPanel.visibility = View.VISIBLE
        }
        if (showActionBar) {
            actionBar.alpha = 1f
            actionBar.translationY = 0f
            if (actionBarWasHidden) {
                actionBar.clipBounds = android.graphics.Rect(0, 0, Int.MAX_VALUE, 0)
            }
            actionBar.visibility = View.VISIBLE
        }

        if (!showInfoPanel && !showActionBar) return

        // After layout, so heights are measured
        binding.root.post {
            val infoPanelH = if (showInfoPanel) infoPanel.measuredHeight else 0
            val infoPanelW = if (showInfoPanel) infoPanel.measuredWidth else 0
            val actionBarH = if (showActionBar) actionBar.measuredHeight else 0
            val actionBarW = if (showActionBar) actionBar.measuredWidth else 0
            val totalHeight = infoPanelH + actionBarH

            if (totalHeight == 0) {
                if (showInfoPanel) infoPanel.clipBounds = null
                if (showActionBar) actionBar.clipBounds = null
                return@post
            }

            // wasHidden keeps fresh panels from reading as fully revealed
            val currentInfoRevealed = when {
                !showInfoPanel || infoPanelH == 0 -> 0
                infoPanelWasHidden -> 0 // just became visible, start from zero
                infoPanel.clipBounds != null -> infoPanel.clipBounds!!.bottom // mid-animation
                else -> infoPanelH // already fully visible (no clip)
            }
            val currentActionRevealed = when {
                !showActionBar || actionBarH == 0 -> 0
                actionBarWasHidden -> 0
                actionBar.clipBounds != null -> actionBar.clipBounds!!.bottom
                else -> actionBarH
            }
            val currentTotalRevealed = currentInfoRevealed + currentActionRevealed

            if (currentTotalRevealed >= totalHeight) {
                if (showInfoPanel) infoPanel.clipBounds = null
                if (showActionBar) actionBar.clipBounds = null
                return@post
            }

            val startPadding = activity.chatDock.topInset
            val targetPadding = infoPanelH + actionBarH

            panelAnimator = ValueAnimator.ofInt(currentTotalRevealed, totalHeight).apply {
                addUpdateListener { anim ->
                    val revealed = anim.animatedValue as Int

                    // InfoPanel reveals first, then actionBar
                    if (showInfoPanel && infoPanelH > 0) {
                        val infoRevealed = kotlin.math.min(revealed, infoPanelH)
                        infoPanel.clipBounds = android.graphics.Rect(0, 0, infoPanelW, infoRevealed)
                    }

                    if (showActionBar && actionBarH > 0) {
                        val actionRevealed = kotlin.math.max(0, revealed - infoPanelH)
                        actionBar.clipBounds = android.graphics.Rect(0, 0, actionBarW, actionRevealed)
                    }

                    // Padding follows the reveal, except in theatre and phone side-chat modes
                    val isSideChat = try { activity.fullscreenToggleManager.isSideChatVisible } catch (e: Exception) { false }
                    val isTablet = activity.resources.getBoolean(R.bool.is_tablet)
                    val sideChatOverride = (isSideChat && !isTablet) // phone side chat gets no padding
                    
                    if (!activity.fullscreenToggleManager.isTheatreMode) {
                        val fraction = anim.animatedFraction
                        val currentPad = if (sideChatOverride) 0 else {
                            startPadding + ((targetPadding - startPadding) * fraction).toInt()
                        }
                        
                        activity.chatDock.setTopInset(currentPad)

                        if (activity.chatUiManager.isChatAutoScrollEnabled) {
                            val count = activity.chatUiManager.chatAdapter.itemCount
                            if (count > 0) binding.chatRecyclerView.scrollToPosition(count - 1)
                        }
                    }
                }
                addListener(object : android.animation.AnimatorListenerAdapter() {
                    override fun onAnimationEnd(animation: android.animation.Animator) {
                        if (showInfoPanel) infoPanel.clipBounds = null
                        if (showActionBar) actionBar.clipBounds = null
                        activity.overlayManager.updateChatOverlayMargin()
                    }
                })
                duration = 350
                interpolator = DecelerateInterpolator()
                start()
            }
        }
    }

    /** Reverse of [animatePanelsIn]: clip-hides both panels bottom to top, resuming interrupted runs. */
    fun animatePanelsOut(hideInfoPanel: Boolean, hideActionBar: Boolean) {
        panelAnimator?.cancel()
        paddingAnimator?.cancel()

        val infoPanel = binding.infoPanel
        val actionBar = binding.actionBar

        val infoPanelH = if (hideInfoPanel && infoPanel.visibility != View.GONE) infoPanel.height else 0
        val infoPanelW = if (hideInfoPanel && infoPanel.visibility != View.GONE) infoPanel.width else 0
        val actionBarH = if (hideActionBar && actionBar.visibility != View.GONE) actionBar.height else 0
        val actionBarW = if (hideActionBar && actionBar.visibility != View.GONE) actionBar.width else 0
        val totalHeight = infoPanelH + actionBarH

        if (totalHeight == 0) {
            if (hideInfoPanel) infoPanel.visibility = View.GONE
            if (hideActionBar) actionBar.visibility = View.GONE
            return
        }

        // Continue from the current clip state (no jump)
        val currentInfoRevealed = when {
            !hideInfoPanel || infoPanelH == 0 -> 0
            infoPanel.clipBounds != null -> infoPanel.clipBounds!!.bottom
            else -> infoPanelH // fully visible (no clip)
        }
        val currentActionRevealed = when {
            !hideActionBar || actionBarH == 0 -> 0
            actionBar.clipBounds != null -> actionBar.clipBounds!!.bottom
            else -> actionBarH
        }
        val currentTotalRevealed = currentInfoRevealed + currentActionRevealed

        if (currentTotalRevealed <= 0) {
            if (hideInfoPanel) infoPanel.visibility = View.GONE
            if (hideActionBar) actionBar.visibility = View.GONE
            return
        }

        val startPadding = activity.chatDock.topInset

        panelAnimator = ValueAnimator.ofInt(currentTotalRevealed, 0).apply {
            addUpdateListener { anim ->
                val revealed = anim.animatedValue as Int

                // ActionBar hides first, then infoPanel
                if (hideActionBar && actionBarH > 0) {
                    val actionRevealed = kotlin.math.max(0, revealed - infoPanelH)
                    actionBar.clipBounds = android.graphics.Rect(0, 0, actionBarW, actionRevealed)
                }

                if (hideInfoPanel && infoPanelH > 0) {
                    val infoRevealed = kotlin.math.min(revealed, infoPanelH)
                    infoPanel.clipBounds = android.graphics.Rect(0, 0, infoPanelW, infoRevealed)
                }

                // Padding follows the hide, except in theatre and phone side-chat modes
                val isSideChat = try { activity.fullscreenToggleManager.isSideChatVisible } catch (e: Exception) { false }
                val isTablet = activity.resources.getBoolean(R.bool.is_tablet)
                val sideChatOverride = (isSideChat && !isTablet)
                
                if (!activity.fullscreenToggleManager.isTheatreMode) {
                    val fraction = anim.animatedFraction
                    val currentPad = if (sideChatOverride) 0 else {
                        startPadding + ((0 - startPadding) * fraction).toInt()
                    }
                    
                    activity.chatDock.setTopInset(currentPad)

                    if (activity.chatUiManager.isChatAutoScrollEnabled) {
                        val count = activity.chatUiManager.chatAdapter.itemCount
                        if (count > 0) binding.chatRecyclerView.scrollToPosition(count - 1)
                    }
                }
            }
            addListener(object : android.animation.AnimatorListenerAdapter() {
                override fun onAnimationEnd(animation: android.animation.Animator) {
                    if (hideInfoPanel) {
                        infoPanel.visibility = View.GONE
                        infoPanel.clipBounds = null
                    }
                    if (hideActionBar) {
                        actionBar.visibility = View.GONE
                        actionBar.clipBounds = null
                    }
                    activity.overlayManager.updateChatOverlayMargin()
                }
            })
            duration = 250
            interpolator = DecelerateInterpolator()
            start()
        }
    }

    /** Pushes the chat below the visible infoPanel + actionBar. */
    fun updateChatPaddingForPanels(animate: Boolean = false, forceHideActionBar: Boolean = false, forceHideInfoPanel: Boolean = false) {
        binding.chatContainer.post {
            val density = activity.resources.displayMetrics.density

            val infoPanelHeight = if (!forceHideInfoPanel && binding.infoPanel.visibility == View.VISIBLE) {
                binding.infoPanel.height.takeIf { it > 0 } ?: (68 * density).toInt()
            } else 0

            val actionBarHeight = if (!forceHideActionBar && binding.actionBar.visibility == View.VISIBLE && binding.actionBar.alpha > 0f) {
                binding.actionBar.height.takeIf { it > 0 } ?: (52 * density).toInt()
            } else 0

            // Pinned gifts sit inside the container, so their height isn't added (it would leave a gap).
            // 0 in theatre mode (panels float) and phone side chat (panels reparented above the chat).
            val isSideChat = try { activity.fullscreenToggleManager.isSideChatVisible } catch (e: Exception) { false }
            val isTablet = activity.resources.getBoolean(R.bool.is_tablet)
            
            val targetPadding = if (activity.fullscreenToggleManager.isTheatreMode || (isSideChat && !isTablet)) 0 else {
                infoPanelHeight + actionBarHeight
            }
            val currentPadding = activity.chatDock.topInset

            if (targetPadding == currentPadding) return@post

            if (animate) {
                paddingAnimator?.cancel()
                val animator = ValueAnimator.ofInt(currentPadding, targetPadding)
                paddingAnimator = animator
                
                animator.duration = 300
                animator.interpolator = DecelerateInterpolator()
                animator.addUpdateListener { anim ->
                    val value = anim.animatedValue as Int
                    activity.chatDock.setTopInset(value)
                    if (activity.chatUiManager.isChatAutoScrollEnabled) {
                        val count = activity.chatUiManager.chatAdapter.itemCount
                        if (count > 0) binding.chatRecyclerView.scrollToPosition(count - 1)
                    }
                }
                animator.start()
            } else {
                paddingAnimator?.cancel()
                activity.chatDock.setTopInset(targetPadding)
            }

            activity.overlayManager.updateChatOverlayMargin()
        }
    }
}
