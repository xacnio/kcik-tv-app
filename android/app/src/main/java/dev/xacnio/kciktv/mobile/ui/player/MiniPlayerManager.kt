package dev.xacnio.kciktv.mobile.ui.player

import android.annotation.SuppressLint
import android.graphics.Color
import android.view.MotionEvent
import android.view.View
import androidx.constraintlayout.widget.ConstraintLayout
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.R

class MiniPlayerManager(private val activity: MobilePlayerActivity) {

    private val binding = activity.binding
    private val channelProfileManager = activity.channelProfileManager

    var isMiniPlayerMode = false
    var miniPlayerTranslationX = 0f
    var miniPlayerTranslationY = 0f

    private val density = activity.resources.displayMetrics.density
    private val sizePrefs = activity.getSharedPreferences("mini_player", android.content.Context.MODE_PRIVATE)
    private val cornerPx get() = 14f * density
    private val sideMarginPx get() = (16 * density).toInt()
    /** Made once; the layout is near its view limit. */
    private var grip: android.widget.ImageView? = null
    /** Grip or pinch in progress: size follows by scale, layout is applied at the end. */
    private var resizing = false
    private var resizeFrom = 1f

    /** The user's last mini player width (height is 16:9 of it). */
    fun miniWidthPx(): Int {
        val w = (sizePrefs.getFloat("width_dp", 200f) * density).toInt()
        return w.coerceIn(minWidthPx(), maxWidthPx())
    }

    fun miniHeightPx(): Int = miniWidthPx() * 9 / 16

    /** Bottom offset: above the bottom bar, or lower on a channel profile. */
    fun miniBottomMarginPx(): Int = if (channelProfileManager.isChannelProfileVisible) {
        (16 * density).toInt()
    } else {
        (112 * density).toInt()
    }

    private fun minWidthPx() = (150 * density).toInt()
    private fun maxWidthPx(): Int {
        val w = binding.root.width.takeIf { it > 0 } ?: activity.resources.displayMetrics.widthPixels
        return (w - 2 * sideMarginPx).coerceAtLeast(minWidthPx())
    }

    /** It is laid out on the right; translation can move it to the left edge. */
    private fun onLeft(): Boolean = binding.videoContainer.translationX < -binding.videoContainer.width / 2f

    /** Rounded corners (video surface included), a thin light rim and a shadow; off restores the square video. */
    fun applyFrame(on: Boolean, radius: Float = cornerPx, scale: Float = 1f) {
        val vc = binding.videoContainer
        if (on) {
            frameRadius = radius
            if (vc.outlineProvider !== frameOutline) vc.outlineProvider = frameOutline
            vc.clipToOutline = true
            vc.invalidateOutline()
            if (frameRim.cornerRadius != radius) frameRim.cornerRadius = radius
            // The rim keeps its width on screen while the frame is scaled.
            val stroke = (rimPx / scale).toInt().coerceAtLeast(1)
            if (stroke != rimStroke) {
                rimStroke = stroke
                frameRim.setStroke(stroke, 0x3DFFFFFF)
            }
            if (vc.foreground !== frameRim) vc.foreground = frameRim
        } else {
            vc.outlineProvider = android.view.ViewOutlineProvider.BACKGROUND
            vc.clipToOutline = false
            vc.foreground = null
        }
        setSurfaceCorner(if (on) radius else 0f)
    }

    private var frameRadius = 0f
    private val frameOutline = object : android.view.ViewOutlineProvider() {
        override fun getOutline(view: View, outline: android.graphics.Outline) {
            outline.setRoundRect(0, 0, view.width, view.height, frameRadius)
        }
    }
    private val rimPx = 1.2f * activity.resources.displayMetrics.density
    private var rimStroke = rimPx.toInt().coerceAtLeast(1)
    private val frameRim = android.graphics.drawable.GradientDrawable().apply {
        setStroke(rimStroke, 0x3DFFFFFF)
    }
    private var surfaceRadius = -1f

    /** Uses SurfaceView's hidden setCornerRadius. */
    fun setSurfaceCorner(radius: Float) {
        // Each change is a surface transaction, so skip changes that aren't visible.
        if (surfaceRadius >= 0f && kotlin.math.abs(surfaceRadius - radius) < 1.5f && (radius > 0f) == (surfaceRadius > 0f)) return
        surfaceRadius = radius
        val sv = findSurface(binding.playerView) ?: return
        val m = surfaceCorner() ?: return
        runCatching { m.invoke(sv, radius) }
    }

    /** Growing back into the full player; that flight finishes the exit. */
    var expanding = false
    private var surfaceHeld = false

    /** Holds the surface buffer at its current size so layout changes only scale it (resizing re-creates
     *  the buffer and the picture flashes). Off: it follows the layout. */
    fun holdSurfaceSize(on: Boolean) {
        val sv = findSurface(binding.playerView) ?: return
        if (on) {
            if (surfaceHeld || sv.width <= 0 || sv.height <= 0) return
            surfaceHeld = true
            sv.holder.setFixedSize(sv.width, sv.height)
        } else {
            if (!surfaceHeld) return
            surfaceHeld = false
            sv.holder.setSizeFromLayout()
        }
    }

    /** The player lays out its surface one pass after its own size changes, so for a frame the old surface
     *  shows cut by the new frame. Call just before the size changes: frames are held until it follows. */
    fun drawWhenSurfaceFollows() {
        val vc = binding.videoContainer
        val sv = findSurface(binding.playerView) ?: return
        if (vc.width <= 0 || vc.height <= 0 || sv.width <= 0 || sv.height <= 0) return
        val rw = sv.width.toFloat() / vc.width
        val rh = sv.height.toFloat() / vc.height
        val fromW = vc.width
        val fromH = vc.height
        var held = 0
        vc.viewTreeObserver.addOnPreDrawListener(object : android.view.ViewTreeObserver.OnPreDrawListener {
            override fun onPreDraw(): Boolean {
                val w = vc.width
                val h = vc.height
                val moved = w != fromW || h != fromH
                val fits = kotlin.math.abs(sv.width - w * rw) < 3f && kotlin.math.abs(sv.height - h * rh) < 3f
                if (w <= 0 || h <= 0 || (moved && fits) || held >= 4) {
                    vc.viewTreeObserver.removeOnPreDrawListener(this)
                    return true
                }
                held++
                // Not laid out at its new size yet: this frame is still the old one.
                if (!moved) return true
                binding.playerView.requestLayout()
                return false
            }
        })
    }

    private fun findSurface(v: View): android.view.SurfaceView? {
        if (v is android.view.SurfaceView) return v
        if (v is android.view.ViewGroup) {
            for (i in 0 until v.childCount) findSurface(v.getChildAt(i))?.let { return it }
        }
        return null
    }

    /** Keeps the frame's corners the same on-screen size while the video is scaled. */
    fun frameAtScale(scale: Float, progress: Float = 1f) {
        if (scale <= 0f) return
        applyFrame(true, cornerPx * progress / scale, scale)
    }

    @SuppressLint("ClickableViewAccessibility")
    private fun ensureGrip() {
        val g = grip ?: android.widget.ImageView(activity).also { iv ->
            val size = (28 * density).toInt()
            iv.setImageResource(R.drawable.ic_mini_resize)
            iv.setBackgroundResource(R.drawable.circle_bg_translucent)
            val pad = (6 * density).toInt()
            iv.setPadding(pad, pad, pad, pad)
            iv.contentDescription = null
            iv.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
            binding.miniPlayerControls.addView(iv, android.widget.FrameLayout.LayoutParams(size, size).apply {
                gravity = android.view.Gravity.TOP or android.view.Gravity.START
                setMargins((4 * density).toInt(), (4 * density).toInt(), (4 * density).toInt(), 0)
            })
            grip = iv
            var startX = 0f
            var startY = 0f
            iv.setOnTouchListener { v, ev ->
                when (ev.actionMasked) {
                    MotionEvent.ACTION_DOWN -> {
                        v.parent?.requestDisallowInterceptTouchEvent(true)
                        startX = ev.rawX
                        startY = ev.rawY
                        beginResize()
                        true
                    }
                    MotionEvent.ACTION_MOVE -> {
                        val dx = ev.rawX - startX
                        val dy = ev.rawY - startY
                        // Pulled away from the player's far corner: it grows.
                        val out = if (onLeft()) dx else -dx
                        val grow = (out - dy * 16f / 9f) / 2f
                        resizeBy(binding.videoContainer.width + grow)
                        true
                    }
                    MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                        endResize()
                        true
                    }
                    else -> false
                }
            }
        }
        placeControls()
        g.visibility = View.VISIBLE
    }

    /** Grip on the corner facing the screen's middle, close button on the other. */
    private fun placeControls() {
        val left = onLeft()
        grip?.let { g ->
            (g.layoutParams as? android.widget.FrameLayout.LayoutParams)?.let {
                it.gravity = android.view.Gravity.TOP or (if (left) android.view.Gravity.END else android.view.Gravity.START)
                g.layoutParams = it
            }
        }
        (binding.miniPlayerCloseButton.layoutParams as? android.widget.FrameLayout.LayoutParams)?.let {
            it.gravity = android.view.Gravity.TOP or (if (left) android.view.Gravity.START else android.view.Gravity.END)
            binding.miniPlayerCloseButton.layoutParams = it
        }
    }

    private fun beginResize() {
        val vc = binding.videoContainer
        if (vc.width <= 0) return
        resizing = true
        resizeFrom = vc.width.toFloat()
        vc.animate().cancel()
        // Grows away from the corner it is pinned to (the bottom one on its side).
        vc.pivotX = if (onLeft()) 0f else vc.width.toFloat()
        vc.pivotY = vc.height.toFloat()
    }

    /** Resizes by scale only; no layout while the finger moves. */
    private fun resizeBy(widthPx: Float) {
        if (!resizing) return
        val vc = binding.videoContainer
        val w = widthPx.coerceIn(minWidthPx().toFloat(), maxWidthPx().toFloat())
        var s = w / resizeFrom
        // Never past the top of the screen.
        val params = vc.layoutParams as? ConstraintLayout.LayoutParams
        val bottom = (binding.root.height - (params?.bottomMargin ?: 0)).toFloat() + vc.translationY
        val room = bottom - 56f * density
        if (vc.height * s > room) s = room / vc.height
        vc.scaleX = s
        vc.scaleY = s
        frameAtScale(s)
    }

    /** Commits the resized width to the layout and saves it. */
    private fun endResize() {
        if (!resizing) return
        resizing = false
        val vc = binding.videoContainer
        val left = onLeft()
        val w = (vc.width * vc.scaleX).toInt().coerceIn(minWidthPx(), maxWidthPx())
        val h = w * 9 / 16
        drawWhenSurfaceFollows()
        vc.scaleX = 1f
        vc.scaleY = 1f
        val params = vc.layoutParams as? ConstraintLayout.LayoutParams ?: return
        params.width = w
        params.height = h
        vc.layoutParams = params
        if (left) {
            val parentW = (vc.parent as View).width
            vc.translationX = -(parentW - w - 2 * sideMarginPx).toFloat()
            miniPlayerTranslationX = vc.translationX
        }
        applyFrame(true)
        sizePrefs.edit().putFloat("width_dp", w / density).apply()
    }

    companion object {
        private var cornerMethod: java.lang.reflect.Method? = null
        private var cornerTried = false

        /** Hidden API: reflected, with the hidden-api policy lifted through Pine if the plain lookup is refused. */
        @SuppressLint("BlockedPrivateApi")
        private fun surfaceCorner(): java.lang.reflect.Method? {
            if (cornerTried) return cornerMethod
            cornerTried = true
            if (android.os.Build.VERSION.SDK_INT < 30) return null
            fun find() = runCatching {
                android.view.SurfaceView::class.java.getDeclaredMethod("setCornerRadius", Float::class.javaPrimitiveType)
                    .also { it.isAccessible = true }
            }.getOrNull()
            cornerMethod = find() ?: run {
                runCatching { top.canyie.pine.Pine.disableHiddenApiPolicy(true, false) }
                find()
            }
            return cornerMethod
        }
    }

    /** Re-binds touch listeners, which can be lost after PiP. */
    @SuppressLint("ClickableViewAccessibility")
    fun refreshInteractions() {
        if (!isMiniPlayerMode) return
        
        binding.miniPlayerMaximizeArea.setOnTouchListener(null)
        binding.miniPlayerMaximizeArea.setOnClickListener(null)
        binding.miniPlayerCloseButton.setOnClickListener(null)
        binding.miniPlayerControls.setOnTouchListener(null)
        
        // Stops the parent from stealing touches.
        binding.miniPlayerControls.setOnTouchListener { v, _ ->
            v.parent?.requestDisallowInterceptTouchEvent(true)
            false
        }
        
        setupMiniPlayerDraggable()
        
        binding.miniPlayerCloseButton.setOnClickListener {
            closeMiniPlayer()
        }
        
        binding.miniPlayerMaximizeArea.setOnClickListener {
            activity.dragToMiniPlayerManager.animateExpand {
                if (channelProfileManager.isChannelProfileVisible) {
                    // Save the profile slug before closing: maximizing again should return to this
                    // profile, not the stale one from stream start.
                    val profileSlug = channelProfileManager.currentProfileSlug
                    channelProfileManager.closeChannelProfile()
                    activity.exitMiniPlayerMode()
                    if (!profileSlug.isNullOrEmpty()) {
                        activity.returnToProfileSlug = profileSlug
                        activity.screenBeforePlayer = MobilePlayerActivity.AppScreen.CHANNEL_PROFILE
                    }
                } else {
                    activity.exitMiniPlayerMode()
                }
            }
        }
        
        binding.miniPlayerControls.isClickable = true
        binding.miniPlayerControls.isFocusable = true
        binding.miniPlayerMaximizeArea.isClickable = true
        binding.miniPlayerMaximizeArea.isFocusable = true
        binding.miniPlayerCloseButton.isClickable = true
        binding.miniPlayerCloseButton.isEnabled = true
        binding.miniPlayerCloseButton.isFocusable = true
        
        binding.playerScreenContainer.isClickable = false
        binding.playerScreenContainer.isFocusable = false
        
        binding.playerScreenContainer.bringToFront()
        binding.videoContainer.bringToFront()
        binding.miniPlayerControls.bringToFront()
        binding.miniPlayerCloseButton.bringToFront()
    }

    fun closeMiniPlayer() {
        activity.homeScreenManager.exitThumbnailMode()
        activity.stopPlayer()
        
        // Otherwise the split-screen side chat can stay applied.
        activity.fullscreenToggleManager.cleanupSideChat(forceReset = true)

        activity.chatUiManager.resumeChatUi()
        activity.chatUiManager.reset()
        
        binding.playerScreenContainer.visibility = View.GONE
        binding.miniPlayerControls.visibility = View.GONE
        holdSurfaceSize(false)
        binding.videoContainer.translationX = 0f
        binding.videoContainer.translationY = 0f
        binding.videoContainer.scaleX = 1f
        binding.videoContainer.scaleY = 1f
        resizing = false
        applyFrame(false)
        miniPlayerTranslationX = 0f
        miniPlayerTranslationY = 0f
        isMiniPlayerMode = false
        
        activity.currentChannel = null
        
        activity.hideNotification()
        
        // All split-screen constraints must be cleared.
        val params = ConstraintLayout.LayoutParams(0, 0)
        params.dimensionRatio = "16:9"
        params.topToTop = ConstraintLayout.LayoutParams.PARENT_ID
        params.endToEnd = ConstraintLayout.LayoutParams.PARENT_ID
        params.startToStart = ConstraintLayout.LayoutParams.PARENT_ID
        params.endToStart = ConstraintLayout.LayoutParams.UNSET
        binding.videoContainer.layoutParams = params
        
        binding.playerScreenContainer.elevation = 0f
        binding.videoContainer.elevation = 0f
        binding.miniPlayerControls.elevation = 0f
        binding.playerScreenContainer.setBackgroundColor(android.graphics.Color.parseColor("#0f0f0f"))
    }

    @SuppressLint("ClickableViewAccessibility")
    fun enterMiniPlayerMode() {
        activity.chatRoomScreen.setCovered(false)
        activity.secureChatScreen.setCovered(false)
        if (isMiniPlayerMode || activity.currentChannel == null) {
            return
        }
        if (!activity.isStreamActiveOrOpening) return

        activity.fullscreenToggleManager.cleanupSideChat(forceReset = true)

        activity.chatRulesManager.dismiss()

        activity.setForcedQualityLimit("360p")

        // The picture is scaled into the mini frame, not re-created at its size.
        holdSurfaceSize(true)

        binding.miniPlayerControls.visibility = View.VISIBLE
        binding.miniPlayerControls.bringToFront()
        
        // Stops the parent from stealing touches.
        binding.miniPlayerControls.setOnTouchListener { v, _ ->
            v.parent?.requestDisallowInterceptTouchEvent(true)
            false
        }

        val videoContainer = binding.videoContainer
        val width = miniWidthPx()
        val height = miniHeightPx()
        val marginEnd = sideMarginPx
        val marginBottom = miniBottomMarginPx()

        drawWhenSurfaceFollows()
        val params = ConstraintLayout.LayoutParams(width, height)
        params.bottomToBottom = ConstraintLayout.LayoutParams.PARENT_ID
        params.endToEnd = ConstraintLayout.LayoutParams.PARENT_ID
        params.setMargins(0, 0, marginEnd, marginBottom)
        videoContainer.layoutParams = params
        videoContainer.requestLayout()

        // Transparent so the home screen shows behind.
        binding.playerScreenContainer.visibility = View.VISIBLE
        binding.playerScreenContainer.setBackgroundColor(Color.TRANSPARENT)
        
        // Above the bottom nav and header.
        binding.playerScreenContainer.elevation = 150f
        binding.videoContainer.elevation = 151f
        binding.miniPlayerControls.elevation = 152f

        binding.playerScreenContainer.bringToFront()
        
        // The container must not be clickable so touches reach the home screen; its children must be.
        binding.playerScreenContainer.isClickable = false
        binding.playerScreenContainer.isFocusable = false
        binding.videoContainer.isClickable = true
        binding.miniPlayerControls.isClickable = true
        binding.miniPlayerMaximizeArea.isClickable = true
        binding.miniPlayerCloseButton.isClickable = true
        binding.miniPlayerCloseButton.isEnabled = true

        binding.miniPlayerContainer.visibility = View.GONE

        binding.root.post {
            binding.actionBar.visibility = View.GONE
            binding.chatContainer.visibility = View.GONE
            binding.pinnedGiftsBlur.visibility = View.GONE
        }
            
        // Outside the post to avoid racing resumeFeed().
        val isStreamFeedActive = try { activity.streamFeedManager.isFeedActive } catch (e: Exception) { false }
        val isClipFeedActive = try { activity.clipFeedManager.isFeedActive } catch (e: Exception) { false }
        
        val isReturningToFeed = activity.screenBeforePlayer == MobilePlayerActivity.AppScreen.STREAM_FEED || 
                               activity.screenBeforePlayer == MobilePlayerActivity.AppScreen.CLIP_FEED ||
                               isStreamFeedActive || isClipFeedActive
        
            val isGoingToCategoryDetails = activity.screenBeforePlayer == MobilePlayerActivity.AppScreen.CATEGORY_DETAILS
                    || binding.categoryDetailsContainer.root.visibility == View.VISIBLE

            if (!channelProfileManager.isChannelProfileVisible && !isReturningToFeed && !isGoingToCategoryDetails) {
                binding.mobileHeader.visibility = View.VISIBLE
            } else {
                binding.mobileHeader.visibility = View.GONE
            }

        binding.videoOverlay.visibility = View.GONE
        binding.videoTopBar.visibility = View.GONE
        binding.playPauseOverlay.visibility = View.GONE
        binding.loadingOverlay.visibility = View.GONE
        binding.infoPanel.visibility = View.GONE

        // closePlayerToProfile() handles screen visibility.
        if (channelProfileManager.isChannelProfileVisible) {
            binding.homeScreenContainer.root.visibility = View.GONE
        }

        // Translation moves the view but not its touch bounds, so always start at the default corner.
        videoContainer.translationX = 0f
        videoContainer.translationY = 0f
        videoContainer.scaleX = 1f
        videoContainer.scaleY = 1f

        applyFrame(true)
        ensureGrip()

        isMiniPlayerMode = true

        // Mini player floats over the home feed: drop the refresh cap so the feed scrolls at full rate.
        activity.playerManager.releasePlaybackRefreshCap()

        activity.analytics.logMiniPlayerUsed()

        activity.dismissAllBottomSheets()
        
        // After layout settles.
        binding.root.postDelayed({
            if (isMiniPlayerMode) {
                binding.playerScreenContainer.bringToFront()
                binding.miniPlayerControls.bringToFront()
                binding.miniPlayerCloseButton.bringToFront()
            }
        }, 300)

        activity.playbackStatusManager.stopUptimeUpdater()
        activity.playbackControlManager.stopProgressUpdater()
        activity.chatUiManager.stopFlushing()
    }

    fun exitMiniPlayerMode() {
        // The full player covers a chat open on its own; it comes back with the mini player.
        activity.chatRoomScreen.setCovered(true)
        activity.secureChatScreen.setCovered(true)
        if (!isMiniPlayerMode) return
        
        activity.setForcedQualityLimit(null)

        val videoContainer = binding.videoContainer

        drawWhenSurfaceFollows()
        val params = ConstraintLayout.LayoutParams(0, 0)
        params.dimensionRatio = "16:9"
        params.topToTop = ConstraintLayout.LayoutParams.PARENT_ID
        params.endToEnd = ConstraintLayout.LayoutParams.PARENT_ID
        params.startToStart = ConstraintLayout.LayoutParams.PARENT_ID
        params.endToStart = ConstraintLayout.LayoutParams.UNSET
        videoContainer.layoutParams = params

        videoContainer.translationX = 0f
        videoContainer.translationY = 0f
        videoContainer.scaleX = 1f
        videoContainer.scaleY = 1f
        resizing = false
        applyFrame(false)
        if (!expanding) holdSurfaceSize(false)

        binding.playerScreenContainer.elevation = 0f
        binding.videoContainer.elevation = 0f
        binding.miniPlayerControls.elevation = 0f
        binding.playerScreenContainer.setBackgroundColor(Color.parseColor("#0f0f0f"))
        binding.playerScreenContainer.isClickable = true
        binding.playerScreenContainer.isFocusable = true

        binding.miniPlayerControls.visibility = View.GONE

        binding.miniPlayerContainer.visibility = View.GONE
        binding.playerScreenContainer.visibility = View.VISIBLE

        binding.actionBar.visibility = View.GONE
        binding.chatContainer.visibility = View.VISIBLE
        binding.mobileHeader.visibility = View.GONE

        if (!channelProfileManager.isChannelProfileVisible) {
             binding.homeScreenContainer.root.visibility = View.GONE
             binding.browseScreenContainer.root.visibility = View.GONE
             binding.followingScreenContainer.root.visibility = View.GONE
             binding.searchContainer.visibility = View.GONE
             activity.isHomeScreenVisible = false
             
             if (try { activity.streamFeedManager.isFeedVisible } catch(e: Exception) { false }) {
                 activity.streamFeedManager.feedRootView?.visibility = View.GONE
             }
             if (try { activity.clipFeedManager.isFeedVisible } catch(e: Exception) { false }) {
                 activity.clipFeedManager.feedRootView?.visibility = View.GONE
             }
        } else {
             binding.channelProfileContainer.root.visibility = View.VISIBLE
        }

        isMiniPlayerMode = false

        // Back to the content-matched refresh cap; after the grow-back flight when there is one.
        if (!expanding) activity.playerManager.reapplyPlaybackRefreshCap()

        activity.overlayManager.updatePinnedGiftsUI()

        binding.videoContainer.translationX = 0f
        
        binding.bottomNavContainer.visibility = View.GONE
        binding.bottomNavGradient.visibility = View.GONE
        
        activity.playbackStatusManager.startUptimeUpdater()
        activity.playbackControlManager.startProgressUpdater()
        activity.chatUiManager.startFlushing()

        activity.channelUiManager.updateChatPaddingForPanels(false)

        // The 16:9 restore above resets the audio-only placeholder.
        activity.playerManager.updateAudioOnlyVisual(activity.playerManager.isAudioOnlyActive)
    }

    @SuppressLint("ClickableViewAccessibility")
    fun setupMiniPlayerDraggable() {
        val videoContainer = binding.videoContainer
        var initialX = 0f
        var initialY = 0f
        var initialTouchX = 0f
        var initialTouchY = 0f
        var isDragging = false
        val dragThreshold = 10f

        val dragHandle = binding.miniPlayerMaximizeArea

        var pinched = false
        val pinch = android.view.ScaleGestureDetector(activity, object : android.view.ScaleGestureDetector.SimpleOnScaleGestureListener() {
            private var span = 1f
            private var from = 1f
            override fun onScaleBegin(d: android.view.ScaleGestureDetector): Boolean {
                pinched = true
                beginResize()
                span = d.currentSpan.coerceAtLeast(1f)
                from = videoContainer.width.toFloat()
                return true
            }
            override fun onScale(d: android.view.ScaleGestureDetector): Boolean {
                resizeBy(from * d.currentSpan / span)
                return true
            }
            override fun onScaleEnd(d: android.view.ScaleGestureDetector) {
                endResize()
            }
        })

        dragHandle.setOnTouchListener { v, event ->
            if (!isMiniPlayerMode) return@setOnTouchListener false
            pinch.onTouchEvent(event)
            if (event.pointerCount > 1 || pinch.isInProgress) {
                isDragging = false
                v.parent?.requestDisallowInterceptTouchEvent(true)
                return@setOnTouchListener true
            }
            if (pinched) {
                if (event.actionMasked == MotionEvent.ACTION_UP || event.actionMasked == MotionEvent.ACTION_CANCEL) {
                    pinched = false
                }
                if (event.actionMasked != MotionEvent.ACTION_DOWN) return@setOnTouchListener true
                pinched = false
            }

            when (event.action) {
                MotionEvent.ACTION_DOWN -> {
                    initialX = videoContainer.translationX
                    initialY = videoContainer.translationY
                    initialTouchX = event.rawX
                    initialTouchY = event.rawY
                    isDragging = false
                    false
                }
                MotionEvent.ACTION_MOVE -> {
                    val deltaX = event.rawX - initialTouchX
                    val deltaY = event.rawY - initialTouchY

                    if (!isDragging && (kotlin.math.abs(deltaX) > dragThreshold || kotlin.math.abs(deltaY) > dragThreshold)) {
                        isDragging = true
                        videoContainer.parent.requestDisallowInterceptTouchEvent(true)
                    }

                    if (isDragging) {
                        val newTranslationX = initialX + deltaX
                        val newTranslationY = initialY + deltaY

                        val parent = videoContainer.parent as View
                        val density = activity.resources.displayMetrics.density
                        val marginHorizontal = (16 * density).toInt()

                        val maxScrollLeft = -(parent.width - videoContainer.width - 2 * marginHorizontal).toFloat()
                        val boundedTranslationX = Math.max(maxScrollLeft, Math.min(0f, newTranslationX))

                        val params = videoContainer.layoutParams as? ConstraintLayout.LayoutParams
                        val bottomMargin = params?.bottomMargin ?: (16 * density).toInt()
                        val topMarginSafety = (50 * density).toInt()

                        val maxScrollUp = -(parent.height - videoContainer.height - bottomMargin - topMarginSafety).toFloat()
                        val boundedTranslationY = Math.max(maxScrollUp, Math.min(0f, newTranslationY))

                        videoContainer.translationX = boundedTranslationX
                        videoContainer.translationY = boundedTranslationY

                        miniPlayerTranslationX = boundedTranslationX
                        miniPlayerTranslationY = boundedTranslationY

                        true
                    } else {
                        false
                    }
                }
                MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                    if (isDragging) {
                        // Snap to the left or right edge; Y stays where dropped.
                        val parent = videoContainer.parent as View
                        val density = activity.resources.displayMetrics.density
                        val marginHorizontal = (16 * density).toInt()
                        val maxScrollLeft = -(parent.width - videoContainer.width - 2 * marginHorizontal).toFloat()

                        val targetTranslationX = if (videoContainer.translationX < maxScrollLeft / 2) {
                            maxScrollLeft
                        } else {
                            0f
                        }

                        val targetTranslationY = videoContainer.translationY

                        videoContainer.animate()
                            .translationX(targetTranslationX)
                            .translationY(targetTranslationY)
                            .setDuration(200)
                            .withEndAction {
                                miniPlayerTranslationX = targetTranslationX
                                miniPlayerTranslationY = targetTranslationY
                                placeControls()
                            }
                            .start()
                        true
                    } else {
                        // No drag: treat as a tap on the maximize area.
                        if (event.action == MotionEvent.ACTION_UP) {
                            v.performClick()
                        }
                        false
                    }
                }
                else -> false
            }
        }
    }
}
