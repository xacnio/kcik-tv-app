package dev.xacnio.kciktv.mobile.ui.player

import android.animation.Animator
import android.animation.AnimatorListenerAdapter
import android.animation.ValueAnimator
import android.graphics.Color
import android.view.View
import android.view.animation.AccelerateDecelerateInterpolator
import android.view.animation.DecelerateInterpolator
import dev.xacnio.kciktv.mobile.MobilePlayerActivity

/** Drag-down on the player: the video follows the finger and shrinks into the mini player while the rest fades. */
class DragToMiniPlayerManager(private val activity: MobilePlayerActivity) {

    private val binding = activity.binding

    var isDragToMiniActive = false
        private set
    private var dragStartRawX = 0f
    private var dragStartRawY = 0f
    private var isDragging = false
    private var directionLocked = false
    private var isHorizontalGesture = false
    private val DRAG_THRESHOLD = 20f // px

    // Layout measurements cached at drag start
    private var originalVideoWidth = 0
    private var originalVideoHeight = 0
    private var originalVideoTop = 0
    private var screenHeight = 0
    private var screenWidth = 0

    // Must match MiniPlayerManager.
    private val MINI_WIDTH_DP = 200f
    private val MINI_HEIGHT_DP = 112f
    private val MINI_MARGIN_END_DP = 16f
    private val MINI_MARGIN_BOTTOM_DP = 112f

    /** Matches MiniPlayerManager.enterMiniPlayerMode. */
    private val MINI_ELEVATION = 151f

    // Progress (0..1) past which release completes the transition.
    private val COMPLETE_THRESHOLD = 0.35f
    // px/s; a faster downward fling completes regardless of progress.
    private val VELOCITY_THRESHOLD = 800f

    private var lastMoveY = 0f
    private var lastMoveTime = 0L
    private var currentVelocityY = 0f

    fun onTouchDown(rawX: Float, rawY: Float): Boolean {
        // Not in mini player, fullscreen, landscape or theatre mode.
        if (activity.miniPlayerManager.isMiniPlayerMode) return false
        if (activity.isFullscreen) return false
        if (activity.resources.configuration.orientation == android.content.res.Configuration.ORIENTATION_LANDSCAPE) return false
        if (activity.fullscreenToggleManager.isTheatreMode) return false
        if (binding.playerScreenContainer.visibility != View.VISIBLE) return false
        if (!activity.isStreamActiveOrOpening) return false
        // Error overlay showing: nothing to minimize.
        if (activity.isErrorStateActive) return false

        dragStartRawX = rawX
        dragStartRawY = rawY
        lastMoveY = rawY
        lastMoveTime = System.currentTimeMillis()
        currentVelocityY = 0f
        isDragging = false
        directionLocked = false
        isHorizontalGesture = false
        return true
    }

    fun onTouchMove(rawX: Float, rawY: Float): Boolean {
        if (activity.miniPlayerManager.isMiniPlayerMode) return false
        if (activity.isFullscreen) return false
        if (activity.resources.configuration.orientation == android.content.res.Configuration.ORIENTATION_LANDSCAPE) return false
        if (activity.fullscreenToggleManager.isTheatreMode) return false
        if (activity.isErrorStateActive) return false

        val deltaX = rawX - dragStartRawX
        val deltaY = rawY - dragStartRawY

        if (!directionLocked && (kotlin.math.abs(deltaX) > DRAG_THRESHOLD || kotlin.math.abs(deltaY) > DRAG_THRESHOLD)) {
            directionLocked = true
            isHorizontalGesture = kotlin.math.abs(deltaX) > kotlin.math.abs(deltaY)
        }

        if (isHorizontalGesture) return false
        if (deltaY < 0) {
            if (isDragging) {
                updateDragProgress(0f)
            }
            return isDragging
        }

        val now = System.currentTimeMillis()
        val dt = now - lastMoveTime
        if (dt > 0) {
            currentVelocityY = (rawY - lastMoveY) / dt * 1000f // px/sec
        }
        lastMoveY = rawY
        lastMoveTime = now

        if (!isDragging && directionLocked && !isHorizontalGesture && deltaY > DRAG_THRESHOLD) {
            isDragging = true
            isDragToMiniActive = true
            beginDrag()
        }

        if (isDragging) {
            updateDragProgress(deltaY)
            return true
        }

        return false
    }

    fun onTouchUp(rawY: Float): Boolean {
        if (!isDragging) {
            isDragToMiniActive = false
            return false
        }

        val deltaY = rawY - dragStartRawY
        val maxDrag = screenHeight * 0.6f
        val progress = (deltaY / maxDrag).coerceIn(0f, 1f)

        isDragging = false

        if (progress > COMPLETE_THRESHOLD || currentVelocityY > VELOCITY_THRESHOLD) {
            animateToMiniPlayer(progress)
        } else {
            animateBackToFull(progress)
        }

        return true
    }

    private fun beginDrag() {
        val videoContainer = binding.videoContainer
        originalVideoWidth = videoContainer.width
        originalVideoHeight = videoContainer.height

        if (originalVideoWidth == 0 || originalVideoHeight == 0) {
            isDragging = false
            isDragToMiniActive = false
            return
        }

        val location = IntArray(2)
        videoContainer.getLocationOnScreen(location)
        originalVideoTop = location[1]

        screenHeight = binding.root.height
        screenWidth = binding.root.width

        binding.videoOverlay.visibility = View.GONE
        binding.videoTopBar.visibility = View.GONE
        binding.playPauseOverlay.visibility = View.GONE

        activity.hideOverlay()
        activity.stopProgressUpdater()

        // Keeps background views (like the feed) from overlapping during the drag.
        binding.playerScreenContainer.bringToFront()
        binding.videoContainer.bringToFront()
        // Lift the player subtree above the root-level home header and divider (elevation 30/31dp) so they
        // don't draw over the semi-transparent video. videoContainer is nested, so the container's Z counts.
        binding.playerScreenContainer.translationZ = 40f * activity.resources.displayMetrics.density

        // The surface buffer keeps its size while the frame shrinks: resizing re-creates it and flashes.
        activity.miniPlayerManager.holdSurfaceSize(true)
        // Restore the full display rate now: the mode switch is unseen in motion but flickers at the end.
        activity.playerManager.releasePlaybackRefreshCap()
    }

    private fun updateDragProgress(deltaY: Float) {
        val maxDrag = screenHeight * 0.6f
        val progress = (deltaY / maxDrag).coerceIn(0f, 1f)

        applyProgress(progress)
    }

    /** 0 = full player, 1 = mini player. */
    private fun applyProgress(progress: Float) {
        if (originalVideoWidth == 0 || originalVideoHeight == 0) return

        val density = activity.resources.displayMetrics.density
        val videoContainer = binding.videoContainer

        val miniWidthPx = activity.miniPlayerManager.miniWidthPx().toFloat()
        val miniHeightPx = activity.miniPlayerManager.miniHeightPx().toFloat()

        val scaleX = 1f - progress * (1f - miniWidthPx / originalVideoWidth)
        val scaleY = 1f - progress * (1f - miniHeightPx / originalVideoHeight)
        val scale = kotlin.math.min(scaleX, scaleY)

        videoContainer.scaleX = scale
        videoContainer.scaleY = scale
        // The mini player's shadow grows in, so it doesn't pop in at the end.
        videoContainer.elevation = MINI_ELEVATION * progress
        if (progress > 0f) activity.miniPlayerManager.frameAtScale(scale, progress)
        else activity.miniPlayerManager.applyFrame(false)

        // Pivot at top-right so it scales towards the bottom-right.
        videoContainer.pivotX = originalVideoWidth.toFloat()
        videoContainer.pivotY = 0f

        val marginBottom = activity.miniPlayerManager.miniBottomMarginPx().toFloat()
        // Target is inside the player screen's padding (clear of system bars), so there is no jump at handoff.
        val parent = videoContainer.parent as View
        val targetY = parent.height - parent.paddingBottom - marginBottom - miniHeightPx - videoContainer.top
        videoContainer.translationY = targetY * progress

        val marginEnd = MINI_MARGIN_END_DP * density
        val targetX = (parent.width - parent.paddingRight - marginEnd) - videoContainer.right
        videoContainer.translationX = targetX * progress

        applyFades(progress)
    }

    /** The player's own parts fade out, the screen behind fades in. */
    private fun applyFades(progress: Float) {
        // Chat, action bar etc. fade faster than the drag.
        val fadeAlpha = (1f - progress * 2.5f).coerceIn(0f, 1f)

        binding.chatContainer.alpha = fadeAlpha
        if (binding.actionBar.visibility == View.VISIBLE) {
            binding.actionBar.alpha = fadeAlpha
        }
        if (binding.infoPanel.visibility == View.VISIBLE) {
            binding.infoPanel.alpha = fadeAlpha
        }
        binding.loadingIndicator.alpha = fadeAlpha

        if (binding.pinnedGiftsBlur.visibility == View.VISIBLE) {
            binding.pinnedGiftsBlur.alpha = fadeAlpha
        }

        if (progress > 0.1f) {
            val bgAlpha = ((progress - 0.1f) / 0.3f).coerceIn(0f, 1f)

            // Header and bottom nav only if not going to a channel profile or feed.
            val isGoingToProfile = activity.channelProfileManager.isChannelProfileVisible
                    || activity.screenBeforePlayer == MobilePlayerActivity.AppScreen.CHANNEL_PROFILE
            
            val isStreamFeedActive = try { activity.streamFeedManager.isFeedActive } catch (e: Exception) { false }
            val isClipFeedActive = try { activity.clipFeedManager.isFeedActive } catch (e: Exception) { false }
            
            val isGoingToFeed = activity.screenBeforePlayer == MobilePlayerActivity.AppScreen.STREAM_FEED
                    || activity.screenBeforePlayer == MobilePlayerActivity.AppScreen.CLIP_FEED
                    || isStreamFeedActive || isClipFeedActive
            
            val isGoingToCategoryDetails = activity.screenBeforePlayer == MobilePlayerActivity.AppScreen.CATEGORY_DETAILS
                    || binding.categoryDetailsContainer.root.visibility == View.VISIBLE

            if (!isGoingToProfile && !isGoingToFeed && !isGoingToCategoryDetails) {
                if (binding.mobileHeader.visibility != View.VISIBLE) {
                    binding.mobileHeader.visibility = View.VISIBLE
                    binding.mobileHeader.alpha = 0f
                }
                layered(binding.mobileHeader)
                binding.mobileHeader.alpha = bgAlpha
            } else {
                // Keep the header hidden for profile, feed or category details.
                 if (binding.mobileHeader.visibility == View.VISIBLE) {
                     binding.mobileHeader.visibility = View.GONE
                 }
            }

            if (binding.bottomNavContainer.visibility != View.VISIBLE && !isGoingToProfile && !isGoingToFeed) {
                binding.bottomNavContainer.visibility = View.VISIBLE
                binding.bottomNavContainer.alpha = 0f
            }
            // The bar itself stays hidden: it flows back in as liquid once the mini player is set.
            if (!isGoingToProfile && !isGoingToFeed) binding.bottomNavContainer.alpha = 0f

            if (binding.bottomNavGradient.visibility != View.VISIBLE && !isGoingToProfile && !isGoingToFeed) {
                binding.bottomNavGradient.visibility = View.VISIBLE
                binding.bottomNavGradient.alpha = 0f
            }
            if (!isGoingToProfile && !isGoingToFeed) binding.bottomNavGradient.alpha = bgAlpha

            // Check active feeds first so home doesn't flash before the feed.
            val bgView: View? = if (isStreamFeedActive) {
                activity.streamFeedManager.feedRootView
            } else if (isClipFeedActive) {
                activity.clipFeedManager.feedRootView
            } else {
                when (activity.screenBeforePlayer) {
                    MobilePlayerActivity.AppScreen.STREAM_FEED -> activity.streamFeedManager.feedRootView
                    MobilePlayerActivity.AppScreen.CLIP_FEED -> activity.clipFeedManager.feedRootView
                    MobilePlayerActivity.AppScreen.BROWSE -> binding.browseScreenContainer.root
                    MobilePlayerActivity.AppScreen.FOLLOWING -> binding.followingScreenContainer.root
                    MobilePlayerActivity.AppScreen.CHATS -> binding.chatsScreenContainer.root
                    MobilePlayerActivity.AppScreen.CHANNEL_PROFILE -> binding.channelProfileContainer.root
                    MobilePlayerActivity.AppScreen.CATEGORY_DETAILS -> binding.categoryDetailsContainer.root
                    else -> binding.homeScreenContainer.root
                }
            }

            if (bgView != null && bgView.visibility != View.VISIBLE) {
                bgView.visibility = View.VISIBLE
                bgView.alpha = 0f
            }
            if (bgView != null) {
                layered(bgView)
                bgView.alpha = bgAlpha
            }
        }

        val bgAlphaInt = ((1f - progress) * 255).toInt().coerceIn(0, 255)
        binding.playerScreenContainer.setBackgroundColor(Color.argb(bgAlphaInt, 15, 15, 15))
    }

    private fun animateToMiniPlayer(
        currentProgress: Float,
        durationMs: Long = ((1f - currentProgress) * 250).toLong().coerceIn(100, 250),
        ease: android.animation.TimeInterpolator = DecelerateInterpolator(),
    ) {
        val animator = ValueAnimator.ofFloat(currentProgress, 1f)
        animator.duration = durationMs
        animator.interpolator = ease

        animator.addUpdateListener { animation ->
            val progress = animation.animatedValue as Float
            applyProgress(progress)
        }

        animator.addListener(object : AnimatorListenerAdapter() {
            override fun onAnimationEnd(animation: Animator) {
                // Hide before resetting alphas so they don't flash for a frame.
                binding.chatContainer.visibility = View.GONE
                binding.actionBar.visibility = View.GONE
                binding.infoPanel.visibility = View.GONE
                binding.loadingIndicator.visibility = View.GONE
                binding.pinnedGiftsBlur.visibility = View.GONE

                // Reset all visual transforms; the frame stays on, the mini player takes it over.
                resetVideoTransforms(keepFrame = true)
                resetAlphas()

                // Same slug fallback as the back handler.
                if (activity.returnToProfileSlug == null && activity.currentChannel != null) {
                    activity.returnToProfileSlug = activity.currentChannel?.slug
                }

                // Enters mini player mode and restores the previous screen.
                activity.closePlayerToProfile()
                if (!activity.miniPlayerManager.isMiniPlayerMode) {
                    // The player closed instead (offline): nothing floats.
                    activity.miniPlayerManager.applyFrame(false)
                    activity.miniPlayerManager.holdSurfaceSize(false)
                }

                // The bottom bar comes back as a drop rising and spreading into it.
                if (binding.bottomNavContainer.visibility == View.VISIBLE) {
                    NavMelt.form(
                        binding.bottomNavContainer,
                        binding.navGlassPill,
                        listOf(binding.btnNavHome, binding.btnNavBrowse, binding.btnNavFollowing, binding.btnNavChats, binding.btnNavSearch)
                            .filter { it.visibility == View.VISIBLE },
                    )
                }

                isDragToMiniActive = false
            }
        })

        animator.start()
    }

    /** Back on the full player: plays the drag-down transition. False if the mini player isn't possible now. */
    fun animateFromBack(): Boolean {
        if (isDragToMiniActive) return true
        if (dev.xacnio.kciktv.mobile.ui.motion.Motion.reduced) return false
        if (!onTouchDown(0f, 0f)) return false
        if (activity.vodManager.currentPlaybackMode == VodManager.PlaybackMode.CLIP &&
            activity.clipFeedManager.isFeedActive
        ) return false
        beginDrag()
        if (originalVideoWidth == 0 || originalVideoHeight == 0) return false
        isDragToMiniActive = true
        animateToMiniPlayer(0f, 380L, android.view.animation.PathInterpolator(0.3f, 0f, 0.1f, 1f))
        return true
    }

    /** Mini player tapped: grows into the full player while the screen behind fades. [exit] lays out the
     *  full player (hides the screen behind, which is shown again for the flight). */
    fun animateExpand(exit: () -> Unit) {
        val mm = activity.miniPlayerManager
        val vc = binding.videoContainer
        if (isDragToMiniActive || !mm.isMiniPlayerMode || vc.width <= 0 || !vc.isAttachedToWindow ||
            dev.xacnio.kciktv.mobile.ui.motion.Motion.reduced
        ) {
            exit()
            return
        }
        isDragToMiniActive = true
        // Where the mini player is on screen now (dragged, resized or not).
        val at = IntArray(2)
        vc.getLocationInWindow(at)
        val fromX = at[0].toFloat()
        val fromY = at[1].toFloat()
        val fromW = vc.width * vc.scaleX
        val fromH = vc.height * vc.scaleY

        // The bar melts away; its copy is taken now because exit hides it right after.
        val nav = binding.bottomNavContainer
        val melt = if (nav.isShown && nav.alpha > 0f) {
            NavMelt(
                activity.window.decorView as android.view.ViewGroup, nav, binding.navGlassPill,
                listOf(binding.btnNavHome, binding.btnNavBrowse, binding.btnNavFollowing, binding.btnNavChats, binding.btnNavSearch)
                    .filter { it.visibility == View.VISIBLE },
            ).also { it.start() }
        } else null

        mm.expanding = true
        mm.holdSurfaceSize(true)
        exit()
        if (mm.isMiniPlayerMode) {
            // It didn't open (nothing to play): no flight.
            mm.expanding = false
            melt?.restore()
            isDragToMiniActive = false
            return
        }
        // Drawn above the home header while it flies; the screen behind stays for now.
        binding.playerScreenContainer.translationZ = 40f * activity.resources.displayMetrics.density
        applyFades(1f)

        vc.viewTreeObserver.addOnPreDrawListener(object : android.view.ViewTreeObserver.OnPreDrawListener {
            override fun onPreDraw(): Boolean {
                if (vc.viewTreeObserver.isAlive) vc.viewTreeObserver.removeOnPreDrawListener(this)
                val w = vc.width
                val h = vc.height
                if (w <= 0 || h <= 0) {
                    finishExpand(melt)
                    return true
                }
                originalVideoWidth = w
                originalVideoHeight = h
                vc.getLocationInWindow(at)
                val dx = fromX - (at[0] - vc.translationX)
                val dy = fromY - (at[1] - vc.translationY)
                val sx = fromW / w
                val sy = fromH / h
                vc.pivotX = 0f
                vc.pivotY = 0f
                fun place(e: Float) {
                    val k = 1f - e
                    val scale = sx + (1f - sx) * e
                    vc.scaleX = scale
                    vc.scaleY = sy + (1f - sy) * e
                    vc.translationX = dx * k
                    vc.translationY = dy * k
                    if (k > 0f) mm.frameAtScale(scale, k) else mm.applyFrame(false)
                    vc.elevation = MINI_ELEVATION * k
                    applyFades(k)
                }
                place(0f)
                ValueAnimator.ofFloat(0f, 1f).apply {
                    duration = 400L
                    interpolator = android.view.animation.PathInterpolator(0.3f, 0f, 0.1f, 1f)
                    addUpdateListener { place(it.animatedValue as Float) }
                    addListener(object : AnimatorListenerAdapter() {
                        override fun onAnimationEnd(animation: Animator) = finishExpand(melt)
                    })
                    start()
                }
                return true
            }
        })
    }

    private fun finishExpand(melt: NavMelt?) {
        resetVideoTransforms()
        restoreUIState()
        activity.miniPlayerManager.expanding = false
        backToFull()
        melt?.release()
        isDragToMiniActive = false
    }

    private fun animateBackToFull(currentProgress: Float) {
        val animator = ValueAnimator.ofFloat(currentProgress, 0f)
        animator.duration = (currentProgress * 300).toLong().coerceIn(100, 300)
        animator.interpolator = AccelerateDecelerateInterpolator()

        animator.addUpdateListener { animation ->
            val progress = animation.animatedValue as Float
            applyProgress(progress)
        }

        animator.addListener(object : AnimatorListenerAdapter() {
            override fun onAnimationEnd(animation: Animator) {
                resetVideoTransforms()
                restoreUIState()
                backToFull()
                isDragToMiniActive = false
            }
        })

        animator.start()
    }

    private fun cancelDrag() {
        isDragging = false
        isDragToMiniActive = false
        resetVideoTransforms()
        restoreUIState()
        backToFull()
    }

    /** Surface follows its layout again and the display rate fits the stream. */
    private fun backToFull() {
        activity.miniPlayerManager.holdSurfaceSize(false)
        activity.playerManager.reapplyPlaybackRefreshCap()
    }

    private fun resetVideoTransforms(keepFrame: Boolean = false) {
        val videoContainer = binding.videoContainer
        videoContainer.scaleX = 1f
        videoContainer.scaleY = 1f
        videoContainer.translationX = 0f
        videoContainer.translationY = 0f
        if (!keepFrame) {
            activity.miniPlayerManager.applyFrame(false)
            videoContainer.elevation = 0f
        }
        // Undo the drag-start z-lift.
        binding.playerScreenContainer.translationZ = 0f
        if (originalVideoWidth > 0 && originalVideoHeight > 0) {
            videoContainer.pivotX = (originalVideoWidth / 2f)
            videoContainer.pivotY = (originalVideoHeight / 2f)
        }
    }

    /** Fading views draw once into a hardware layer and are only blended; plain alpha would redraw the
     *  whole screen into a fresh layer every frame. */
    private val layers = HashSet<View>()
    private fun layered(v: View) {
        if (layers.add(v)) v.setLayerType(View.LAYER_TYPE_HARDWARE, null)
    }
    private fun unlayer() {
        layers.forEach { it.setLayerType(View.LAYER_TYPE_NONE, null) }
        layers.clear()
    }

    private fun resetAlphas() {
        unlayer()
        binding.chatContainer.alpha = 1f
        binding.actionBar.alpha = 1f
        binding.infoPanel.alpha = 1f
        binding.loadingIndicator.alpha = 1f
        binding.mobileHeader.alpha = 1f
        binding.bottomNavContainer.alpha = 1f
        binding.bottomNavGradient.alpha = 1f
        binding.pinnedGiftsBlur.alpha = 1f
        binding.homeScreenContainer.root.alpha = 1f
        binding.searchContainer.alpha = 1f
        binding.browseScreenContainer.root.alpha = 1f
        binding.followingScreenContainer.root.alpha = 1f
        binding.channelProfileContainer.root.alpha = 1f
        binding.categoryDetailsContainer.root.alpha = 1f
        activity.streamFeedManager.feedRootView?.alpha = 1f
        activity.clipFeedManager.feedRootView?.alpha = 1f
    }

    private fun restoreUIState() {
        resetAlphas()

        binding.playerScreenContainer.setBackgroundColor(Color.parseColor("#0f0f0f"))

        binding.mobileHeader.visibility = View.GONE
        binding.bottomNavContainer.visibility = View.GONE
        binding.bottomNavGradient.visibility = View.GONE

        if (!activity.isHomeScreenVisible) {
            binding.homeScreenContainer.root.visibility = View.GONE
        }
        binding.searchContainer.visibility = View.GONE
        binding.browseScreenContainer.root.visibility = View.GONE
        binding.followingScreenContainer.root.visibility = View.GONE
        binding.categoryDetailsContainer.root.visibility = View.GONE
        // Only hide the channel profile if it was shown just for the drag preview.
        if (!activity.channelProfileManager.isChannelProfileVisible) {
            binding.channelProfileContainer.root.visibility = View.GONE
        }
        
        activity.streamFeedManager.feedRootView?.visibility = View.GONE
        activity.clipFeedManager.feedRootView?.visibility = View.GONE
    }
}
