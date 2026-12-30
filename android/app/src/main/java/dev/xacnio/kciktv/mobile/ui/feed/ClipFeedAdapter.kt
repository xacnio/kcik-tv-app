package dev.xacnio.kciktv.mobile.ui.feed

import android.graphics.Bitmap
import android.graphics.SurfaceTexture
import android.view.LayoutInflater
import android.view.Surface
import android.view.TextureView
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.SeekBar
import androidx.recyclerview.widget.RecyclerView
import com.amazonaws.ivs.player.Player
import com.bumptech.glide.Glide
import com.bumptech.glide.load.resource.bitmap.CenterCrop
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.shared.data.model.ClipPlayDetails
import dev.xacnio.kciktv.databinding.LayoutFeedClipBinding
import jp.wasabeef.glide.transformations.BlurTransformation
import dev.xacnio.kciktv.shared.util.Constants

class ClipFeedAdapter(
    private val clips: MutableList<ClipPlayDetails>,
    private val onClipHold: (Boolean) -> Unit, // true pauses, false resumes
    private val onClipTap: () -> Unit, // toggles mute
    private val onShareClick: (ClipPlayDetails) -> Unit,
    private val onFilterClick: () -> Unit,
    private val onChannelClick: (ClipPlayDetails) -> Unit,
    private val onPlayInPlayerClick: (ClipPlayDetails) -> Unit,
    private val onSeekChanged: (Int, Float) -> Unit,  // position, progress (0-1)
    private val onMoreClick: (ClipPlayDetails) -> Unit,
    private val onScaleToggle: () -> Unit,
    private val onViewAttached: (Int, ClipViewHolder) -> Unit,
    private val onViewDetached: ((Int, ClipViewHolder) -> Unit)? = null
) : RecyclerView.Adapter<ClipFeedAdapter.ClipViewHolder>() {

    private var isMuted = false
    var filterName: String = "Popular Clips"
    var subFilterName: String = "Daily"

    fun setMuted(muted: Boolean) {
        isMuted = muted
    }

    override fun onCreateViewHolder(parent: ViewGroup, viewType: Int): ClipViewHolder {
        val binding = LayoutFeedClipBinding.inflate(
            LayoutInflater.from(parent.context),
            parent,
            false
        )
        return ClipViewHolder(binding)
    }

    override fun onBindViewHolder(holder: ClipViewHolder, position: Int) {
        holder.bind(clips[position])
    }

    override fun onBindViewHolder(holder: ClipViewHolder, position: Int, payloads: MutableList<Any>) {
        if (payloads.contains("MUTE_UPDATE")) {
            holder.updateMuteIcon(isMuted, true)
        } else {
            super.onBindViewHolder(holder, position, payloads)
        }
    }

    override fun getItemCount(): Int = clips.size

    override fun onViewAttachedToWindow(holder: ClipViewHolder) {
        super.onViewAttachedToWindow(holder)
        val position = holder.adapterPosition
        if (position != RecyclerView.NO_POSITION) {
            onViewAttached(position, holder)
        }
    }

    override fun onViewDetachedFromWindow(holder: ClipViewHolder) {
        super.onViewDetachedFromWindow(holder)
        val position = holder.adapterPosition
        if (position != RecyclerView.NO_POSITION) {
            onViewDetached?.invoke(position, holder)
        }
    }

    inner class ClipViewHolder(
        val binding: LayoutFeedClipBinding
    ) : RecyclerView.ViewHolder(binding.root) {

        private var currentPlayer: Player? = null
        private var currentSurface: Surface? = null
        private var isPlayerActive = false
        private var clipDuration: Long = 0
        private var isSeeking = false
        private var isFirstFrameRendered = false
        var isCurrentlyFullscreen = false
        private var isOverlayHidden = false
        private var currentCreatorName: String? = null
        
        private val surfaceTextureListener = object : TextureView.SurfaceTextureListener {
            override fun onSurfaceTextureAvailable(surface: SurfaceTexture, width: Int, height: Int) {
                val s = Surface(surface)
                currentSurface = s
                currentPlayer?.let { player ->
                    player.setSurface(s)
                    binding.clipPlayerTexture.alpha = 1f
                }
                applyScaleTransform()
            }

            override fun onSurfaceTextureSizeChanged(surface: SurfaceTexture, width: Int, height: Int) {
                applyScaleTransform()
            }

            override fun onSurfaceTextureDestroyed(surface: SurfaceTexture): Boolean {
                return false  // Keep alive for recycling
            }

            override fun onSurfaceTextureUpdated(surface: SurfaceTexture) {
                if (!isFirstFrameRendered && isPlayerActive) {
                    isFirstFrameRendered = true
                    binding.root.post {
                        binding.clipThumbnail.visibility = View.GONE
                        binding.lastFrameImage.visibility = View.GONE
                    }
                }
            }
        }
        
        /** true fills the screen (center crop); false fits the width, top aligned. */
        fun setScaleMode(fullscreen: Boolean) {
            isCurrentlyFullscreen = fullscreen
            val iconRes = if (fullscreen) R.drawable.ic_fullscreen_exit else R.drawable.ic_fullscreen
            binding.ivScaleType.setImageResource(iconRes)
            applyScaleTransform()
        }

        /** The glass buttons blur the video and the blurred thumbnail behind them. */
        private fun wireGlass(video: View) {
            val under = { listOf<View>(video, binding.backgroundImage) }
            fun walk(v: View) {
                if (v is dev.xacnio.kciktv.mobile.ui.glass.GlassHost) v.glass.sources = under
                if (v is android.view.ViewGroup) for (i in 0 until v.childCount) walk(v.getChildAt(i))
            }
            walk(binding.root)
            // Those on the video itself: the frame under them (the video is their parent)
            val frame = { listOf<View>(binding.clipPlayerTexture, binding.lastFrameImage) }
            (binding.visualMuteIndicator as? dev.xacnio.kciktv.mobile.ui.glass.GlassHost)?.glass?.sources = frame
            (binding.playIcon as? dev.xacnio.kciktv.mobile.ui.glass.GlassHost)?.glass?.sources = frame
        }

        init {
            wireGlass(binding.clipPreviewContainer)
            binding.clipPlayerTexture.surfaceTextureListener = surfaceTextureListener
            
            var startX = 0f
            var startY = 0f
            var isLongPressActive = false
            var isSwiping = false
            val handler = android.os.Handler(android.os.Looper.getMainLooper())
            val slop = android.view.ViewConfiguration.get(binding.root.context).scaledTouchSlop
            
            val longPressRunnable = Runnable {
                if (!isSwiping) {
                    isLongPressActive = true
                    onClipHold(true)
                    toggleOverlay(false)
                }
            }

            binding.root.setOnTouchListener { v, event ->
                when (event.action) {
                    android.view.MotionEvent.ACTION_DOWN -> {
                        startX = event.x
                        startY = event.y
                        isLongPressActive = false
                        isSwiping = false
                        handler.postDelayed(longPressRunnable, 180)
                    }
                    android.view.MotionEvent.ACTION_MOVE -> {
                        val dx = Math.abs(event.x - startX)
                        val dy = Math.abs(event.y - startY)
                        // 1.5x slop ignores minor jitter
                        if (dx > slop * 1.5f || dy > slop * 1.5f) {
                            if (!isSwiping) {
                                isSwiping = true
                                handler.removeCallbacks(longPressRunnable)
                            }
                        }
                    }
                    android.view.MotionEvent.ACTION_UP, android.view.MotionEvent.ACTION_CANCEL -> {
                        handler.removeCallbacks(longPressRunnable)
                        if (isLongPressActive) {
                            onClipHold(false)
                            isLongPressActive = false
                            toggleOverlay(true)
                        } else if (!isSwiping && event.action == android.view.MotionEvent.ACTION_UP) {
                            onClipTap()
                        }
                        v.performClick()
                    }
                }
                true
            }

            binding.clipSeekBar.setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
                override fun onProgressChanged(seekBar: SeekBar?, progress: Int, fromUser: Boolean) {
                    if (fromUser && clipDuration > 0) {
                        val position = adapterPosition
                        if (position != RecyclerView.NO_POSITION) {
                            onSeekChanged(position, progress / 10000f)
                        }
                    }
                }

                override fun onStartTrackingTouch(seekBar: SeekBar?) {
                    isSeeking = true
                    seekBar?.thumbTintList = android.content.res.ColorStateList.valueOf(android.graphics.Color.parseColor("#53FC18"))
                }

                override fun onStopTrackingTouch(seekBar: SeekBar?) {
                    isSeeking = false
                    seekBar?.thumbTintList = android.content.res.ColorStateList.valueOf(android.graphics.Color.TRANSPARENT)
                }
            })
        }
        
        /** In landscape and on portrait tablets the feed is constrained to 9:16, centered over a background. */
        fun applyFeedWidthConstraint(parentWidth: Int = -1, parentHeight: Int = -1) {
            val context = binding.root.context
            val resources = context.resources
            val displayMetrics = resources.displayMetrics
            
            var screenWidth = parentWidth
            var screenHeight = parentHeight
            
            if (screenWidth <= 0 || screenHeight <= 0) {
                 screenWidth = binding.root.rootView.width
                 screenHeight = binding.root.rootView.height
            }

            if (screenWidth <= 0 || screenHeight <= 0) {
                screenWidth = displayMetrics.widthPixels
                screenHeight = displayMetrics.heightPixels
            }

            val isPortrait = screenHeight > screenWidth
            
            val sw600dp = (600 * displayMetrics.density).toInt()
            val minDimension = minOf(screenWidth, screenHeight)
            val isTablet = minDimension >= sw600dp
            
            val wrapper = binding.feedContentWrapper
            val params = wrapper.layoutParams as? FrameLayout.LayoutParams ?: return
            
            if (!isPortrait) {
                val maxWidth = (screenHeight * 9f / 16f).toInt()
                params.width = minOf(maxWidth, screenWidth)
                params.height = FrameLayout.LayoutParams.MATCH_PARENT
                params.gravity = android.view.Gravity.CENTER
                wrapper.setBackgroundResource(R.drawable.bg_feed_content_wrapper)
            } else if (isTablet) {
                val maxWidth = (screenHeight * 9f / 16f).toInt()
                params.width = minOf(maxWidth, screenWidth)
                params.height = FrameLayout.LayoutParams.MATCH_PARENT
                params.gravity = android.view.Gravity.CENTER
                wrapper.setBackgroundResource(R.drawable.bg_feed_content_wrapper)
            } else {
                params.width = FrameLayout.LayoutParams.MATCH_PARENT
                params.height = FrameLayout.LayoutParams.MATCH_PARENT
                params.gravity = android.view.Gravity.CENTER
                wrapper.background = null
            }
            
            wrapper.layoutParams = params
        }

        fun bind(clip: ClipPlayDetails) {
            val context = binding.root.context
            
            applyFeedWidthConstraint()
            val defaultThumb = Constants.Urls.DEFAULT_LIVESTREAM_THUMBNAIL
            val thumbUrl = clip.thumbnailUrl ?: defaultThumb
            
            Glide.with(context)
                .load(thumbUrl)
                .transform(CenterCrop(), BlurTransformation(25, 3))
                .error(Glide.with(context).load(defaultThumb).transform(CenterCrop(), BlurTransformation(25, 3)))
                .into(binding.backgroundImage)

            Glide.with(context)
                .load(thumbUrl)
                .centerCrop()
                .error(Glide.with(context).load(defaultThumb).centerCrop())
                .into(binding.clipThumbnail)

            clip.channel?.let { channel ->
                Glide.with(context)
                    .load(channel.getEffectiveProfilePicUrl())
                    .circleCrop()
                    .into(binding.channelAvatar)
            }
            binding.channelName.text = clip.channel?.username ?: clip.channel?.slug ?: ""
            binding.clipTitle.text = clip.title ?: context.getString(R.string.untitled_clip)
            if (!clip.creator?.username.isNullOrEmpty()) {
                binding.clipCreator.text = context.getString(R.string.clipped_by, clip.creator?.username)
                binding.clipCreator.visibility = View.VISIBLE
            } else {
                binding.clipCreator.visibility = View.GONE
            }
            currentCreatorName = clip.creator?.username

            val views = clip.views ?: clip.viewCount ?: 0
            binding.viewsCount.text = when {
                views >= 1000000 -> String.format("%.1fM", views / 1000000.0)
                views >= 1000 -> String.format("%.1fK", views / 1000.0)
                else -> views.toString()
            }

            updateMuteIcon(isMuted, false)
            
            currentPlayer?.setSurface(null)
            currentPlayer = null
            currentSurface = null
            isPlayerActive = false
            videoW = 0
            videoH = 0
            videoW = 0
            videoH = 0
            
            val scaleIcon = if (isCurrentlyFullscreen) R.drawable.ic_fullscreen_exit else R.drawable.ic_fullscreen
            binding.ivScaleType.setImageResource(scaleIcon)
            
            binding.ivScaleType.setOnClickListener {
                 onScaleToggle()
            }
            
            binding.clipPlayerTexture.visibility = View.GONE
            binding.clipPlayerTexture.alpha = 1f
            binding.lastFrameImage.visibility = View.GONE
            binding.playOverlay.visibility = View.GONE
            binding.clipSeekBar.progress = 0

            binding.channelAvatar.setOnClickListener {
                onChannelClick(clip)
            }

            binding.channelName.setOnClickListener {
                onChannelClick(clip)
            }

            binding.viewsClickWrapper.setOnClickListener {
                onMoreClick(clip)
            }
            binding.btnShare.setOnClickListener {
                onShareClick(clip)
            }

            binding.btnPlayInPlayer.setOnClickListener {
                onPlayInPlayerClick(clip)
            }

            binding.headerFilterContainer.setOnClickListener {
                onFilterClick()
            }
            binding.headerFilterText.text = filterName
            
            if (subFilterName.isNotEmpty()) {
                binding.headerSubFilterText.text = subFilterName
                binding.headerSubFilterText.visibility = View.VISIBLE
            } else {
                binding.headerSubFilterText.visibility = View.GONE
            }

            binding.btnMore.setOnClickListener {
                onMoreClick(clip)
            }
        }
        
        fun toggleOverlay(visible: Boolean) {
            isOverlayHidden = !visible
            val visibility = if (visible) View.VISIBLE else View.INVISIBLE
            binding.actionsContainer.visibility = visibility
            binding.bottomInfoContainer.visibility = visibility
            binding.headerFilterContainer.visibility = visibility
            binding.ivScaleType.visibility = visibility
            binding.clipSeekBar.visibility = visibility
            binding.timeDisplay.visibility = visibility
            
            binding.root.findViewById<View>(R.id.feedTopGradient)?.visibility = visibility
            binding.root.findViewById<View>(R.id.feedBottomGradient)?.visibility = visibility
        }
        
        private var videoW = 0
        private var videoH = 0

        private fun applyScaleTransform() {
            val params = binding.clipPreviewContainer.layoutParams as androidx.constraintlayout.widget.ConstraintLayout.LayoutParams
            val matrix = android.graphics.Matrix()
            matrix.reset()
            binding.clipPlayerTexture.setTransform(matrix)
            
            val hasDimensions = videoW > 0 && videoH > 0
            
            // The wrapper, not the root: it is narrower on tablets and in landscape
            val wrapperW = binding.feedContentWrapper.width
            val wrapperH = binding.feedContentWrapper.height
            val containerW = if (wrapperW > 0) wrapperW else binding.root.width
            val containerH = if (wrapperH > 0) wrapperH else binding.root.height
            
            val density = binding.root.context.resources.displayMetrics.density
            if (isCurrentlyFullscreen && hasDimensions && containerW > 0 && containerH > 0) {
                 // Fill/cover: the oversized container is centered and clipped
                 params.dimensionRatio = null
                 
                 params.startToStart = androidx.constraintlayout.widget.ConstraintLayout.LayoutParams.PARENT_ID
                 params.endToEnd = androidx.constraintlayout.widget.ConstraintLayout.LayoutParams.PARENT_ID
                 params.topToTop = androidx.constraintlayout.widget.ConstraintLayout.LayoutParams.PARENT_ID
                 params.bottomToBottom = androidx.constraintlayout.widget.ConstraintLayout.LayoutParams.PARENT_ID
                 params.topMargin = 0
                 params.marginStart = 0
                 params.marginEnd = 0
                 setCardCorners(binding.clipPreviewContainer, 0f)
                 
                 val videoRatio = videoW.toFloat() / videoH.toFloat()
                 val containerRatio = containerW.toFloat() / containerH.toFloat()
                 
                 if (containerRatio > videoRatio) {
                     // Container wider: match width, the height overflows (clipped)
                     params.width = containerW
                     params.height = (containerW / videoRatio).toInt()
                 } else {
                     // Container taller: match height, the width overflows (clipped)
                     params.height = containerH
                     params.width = (containerH * videoRatio).toInt()
                 }
            } else {
                // Fit, top aligned
                val vertical = hasDimensions && videoH > videoW
                params.width = if (vertical) androidx.constraintlayout.widget.ConstraintLayout.LayoutParams.MATCH_PARENT else 0
                params.height = 0
                val ratio = if (hasDimensions) "${videoW}:${videoH}" else "16:9"
                params.dimensionRatio = "H,$ratio"
                
                params.startToStart = androidx.constraintlayout.widget.ConstraintLayout.LayoutParams.PARENT_ID
                params.endToEnd = androidx.constraintlayout.widget.ConstraintLayout.LayoutParams.PARENT_ID
                params.topToTop = androidx.constraintlayout.widget.ConstraintLayout.LayoutParams.PARENT_ID
                params.bottomToBottom = androidx.constraintlayout.widget.ConstraintLayout.LayoutParams.UNSET
                
                if (vertical) {
                    // A vertical clip already fills the phone: centred, edge to edge, no card
                    params.bottomToBottom = androidx.constraintlayout.widget.ConstraintLayout.LayoutParams.PARENT_ID
                    params.topMargin = 0
                    params.marginStart = 0
                    params.marginEnd = 0
                    setCardCorners(binding.clipPreviewContainer, 0f)
                } else {
                    // A rounded card under the header (8dp + 40dp under the status bar)
                    params.topMargin = (62 * density).toInt() + statusInset
                    params.marginStart = (10 * density).toInt()
                    params.marginEnd = (10 * density).toInt()
                    setCardCorners(binding.clipPreviewContainer, 14 * density)
                }
            }
            binding.clipPreviewContainer.layoutParams = params
        }
        
        private fun formatDuration(seconds: Int): String {
            val mins = seconds / 60
            val secs = seconds % 60
            return "$mins:${secs.toString().padStart(2, '0')}"
        }

        fun updateMuteIcon(muted: Boolean, showIndicator: Boolean = false) {
            binding.visualMuteIndicator.setImageResource(if (muted) R.drawable.ic_volume_off else R.drawable.ic_volume_on)
            if (showIndicator) {
                showMuteIndicator(muted)
            }
        }

        private fun showMuteIndicator(muted: Boolean) {
            binding.visualMuteIndicator.let { view ->
                view.setImageResource(if (muted) R.drawable.ic_volume_off else R.drawable.ic_volume_on)
                view.visibility = View.VISIBLE
                view.animate().alpha(1f).setDuration(200).withEndAction {
                    view.animate().alpha(0f).setDuration(200).setStartDelay(600).withEndAction {
                        view.visibility = View.GONE
                    }.start()
                }.start()
            }
        }

        fun showLoading() {
            binding.clipLoadingSpinner.visibility = View.VISIBLE
            binding.playOverlay.visibility = View.GONE
        }

        fun hideLoading() {
            binding.clipLoadingSpinner.visibility = View.GONE
        }

        fun showPlayer() {
            isPlayerActive = true
            binding.clipPlayerTexture.alpha = 1f
            binding.clipPlayerTexture.visibility = View.VISIBLE
            binding.playOverlay.visibility = View.GONE
            
            if (isFirstFrameRendered) {
                binding.clipThumbnail.visibility = View.GONE
                binding.lastFrameImage.visibility = View.GONE
            } else {
                binding.clipThumbnail.visibility = View.VISIBLE
            }
        }

        fun showThumbnail() {
            isPlayerActive = false
            binding.clipPlayerTexture.visibility = View.GONE
            binding.clipThumbnail.visibility = View.VISIBLE
            binding.lastFrameImage.visibility = View.GONE
            binding.playOverlay.visibility = View.GONE
        }

        fun showLastFrame(bitmap: Bitmap?) {
            if (bitmap != null && !bitmap.isRecycled) {
                binding.lastFrameImage.setImageBitmap(bitmap)
                binding.lastFrameImage.visibility = View.VISIBLE
                binding.clipPlayerTexture.visibility = View.GONE
            }
        }

        fun captureCurrentFrame(): Bitmap? {
            return try {
                if (binding.clipPlayerTexture.isAvailable && isPlayerActive) {
                    binding.clipPlayerTexture.bitmap?.let { originalBitmap ->
                        originalBitmap.copy(Bitmap.Config.ARGB_8888, false)
                    }
                } else {
                    null
                }
            } catch (e: Exception) {
                null
            }
        }

        fun updateSeekBar(progress: Float) {
            if (!isSeeking) {
                binding.clipSeekBar.progress = (progress * 10000).toInt()
            }
        }

        fun updateTimeDisplay(currentMs: Long, totalMs: Long) {
            this.clipDuration = totalMs
            val currentSecs = (currentMs / 1000).toInt()
            val totalSecs = (totalMs / 1000).toInt()
            val timeText = "${formatDuration(currentSecs)} / ${formatDuration(totalSecs)}"
            binding.timeDisplay.text = timeText
            if (!isOverlayHidden) {
                binding.timeDisplay.visibility = View.VISIBLE
            }
        }

        private val sizeListener = object : Player.Listener() {
            override fun onVideoSizeChanged(width: Int, height: Int) {
                if (width > 0 && height > 0) {
                    videoW = width
                    videoH = height
                    applyScaleTransform()
                }
            }
            override fun onStateChanged(state: Player.State) {}
            override fun onError(exception: com.amazonaws.ivs.player.PlayerException) {}
            override fun onCue(cue: com.amazonaws.ivs.player.Cue) {}
            override fun onDurationChanged(duration: Long) {}
            override fun onMetadata(type: String, data: java.nio.ByteBuffer) {}
            override fun onQualityChanged(quality: com.amazonaws.ivs.player.Quality) {}
            override fun onRebuffering() {}
            override fun onSeekCompleted(duration: Long) {}
        }

        fun attachPlayer(player: Player) {
            if (currentPlayer != player) {
                currentPlayer?.removeListener(sizeListener)
                currentPlayer?.setSurface(null)
            }
            
            currentPlayer = player
            player.addListener(sizeListener)
            
            player.quality.let { quality ->
                if (quality.width > 0 && quality.height > 0) {
                    videoW = quality.width
                    videoH = quality.height
                }
            }
            applyScaleTransform()

            isPlayerActive = true
            isFirstFrameRendered = false
            
            binding.clipPlayerTexture.alpha = 1f
            binding.clipPlayerTexture.visibility = View.VISIBLE
            binding.clipThumbnail.visibility = View.GONE
            binding.lastFrameImage.visibility = View.GONE
            binding.playOverlay.visibility = View.GONE
            
            if (binding.clipPlayerTexture.isAvailable) {
                val newSurface = Surface(binding.clipPlayerTexture.surfaceTexture)
                currentSurface = newSurface
                player.setSurface(newSurface)
            }
        }

        fun prepareForPreload(player: Player) {
            if (currentPlayer != player) {
                currentPlayer?.removeListener(sizeListener)
                currentPlayer?.setSurface(null)
            }
            
            currentPlayer = player
            player.addListener(sizeListener)
            isFirstFrameRendered = false
            
            binding.clipPlayerTexture.alpha = 0f
            binding.clipPlayerTexture.visibility = View.VISIBLE
            
            if (binding.clipPlayerTexture.isAvailable) {
                val newSurface = Surface(binding.clipPlayerTexture.surfaceTexture)
                currentSurface = newSurface
                player.setSurface(newSurface)
            }
        }

        fun detachPlayer() {
            currentPlayer?.removeListener(sizeListener)
            currentPlayer?.setSurface(null)
            currentPlayer = null
            currentSurface?.release()
            currentSurface = null
            isPlayerActive = false
            binding.clipPlayerTexture.visibility = View.GONE
        }

        fun isReady(): Boolean = binding.clipPlayerTexture.isAvailable

        private var statusInset = 0

        /** Rounds the clip card; 0 makes it a plain rectangle again (fill mode, vertical clip). */
        private fun setCardCorners(view: View, radius: Float) {
            if (radius <= 0f) {
                view.clipToOutline = false
                view.outlineProvider = android.view.ViewOutlineProvider.BACKGROUND
                return
            }
            view.outlineProvider = object : android.view.ViewOutlineProvider() {
                override fun getOutline(v: View, outline: android.graphics.Outline) {
                    outline.setRoundRect(0, 0, v.width, v.height, radius)
                }
            }
            view.clipToOutline = true
        }
        
        fun applyInsetsPadding(statusBarHeight: Int, navBarHeight: Int) {
            val density = binding.root.context.resources.displayMetrics.density
            val changed = statusInset != statusBarHeight
            statusInset = statusBarHeight

            binding.ivScaleType.let { view ->
                val params = view.layoutParams as? androidx.constraintlayout.widget.ConstraintLayout.LayoutParams
                params?.topMargin = (8 * density).toInt() + statusBarHeight
                view.layoutParams = params
            }

            // The info and the actions sit on the seek bar, which carries the nav bar
            binding.bottomInfoContainer.let { container ->
                val params = container.layoutParams as? androidx.constraintlayout.widget.ConstraintLayout.LayoutParams
                params?.bottomMargin = (12 * density).toInt()
                container.layoutParams = params
            }

            binding.actionsContainer.let { container ->
                val params = container.layoutParams as? androidx.constraintlayout.widget.ConstraintLayout.LayoutParams
                params?.bottomMargin = (12 * density).toInt()
                container.layoutParams = params
            }
            if (changed) applyScaleTransform()

            binding.clipSeekBar.let { seekBar ->
                val params = seekBar.layoutParams as? androidx.constraintlayout.widget.ConstraintLayout.LayoutParams
                params?.bottomMargin = navBarHeight
                seekBar.layoutParams = params
            }
        }
    }
}
