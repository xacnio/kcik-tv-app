package dev.xacnio.kciktv.mobile.ui.feed

import android.graphics.Bitmap
import android.graphics.SurfaceTexture
import android.view.LayoutInflater
import android.view.Surface
import android.view.TextureView
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import androidx.recyclerview.widget.RecyclerView
import com.amazonaws.ivs.player.Player
import com.bumptech.glide.Glide
import com.bumptech.glide.load.resource.bitmap.CenterCrop
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.shared.data.model.ChannelItem
import dev.xacnio.kciktv.databinding.LayoutFeedStreamBinding
import jp.wasabeef.glide.transformations.BlurTransformation
import dev.xacnio.kciktv.shared.util.CategoryUtils
import dev.xacnio.kciktv.shared.util.Constants

class StreamFeedAdapter(
    private val streams: MutableList<ChannelItem>,
    private val onStreamClick: (ChannelItem) -> Unit,
    private val onFollowClick: (ChannelItem) -> Unit,
    private val onShareClick: (ChannelItem) -> Unit,
    private val onChannelClick: (ChannelItem) -> Unit,
    private val onMuteToggle: () -> Unit,
    private val onViewAttached: (Int, StreamViewHolder) -> Unit,
    private val onViewDetached: ((Int, StreamViewHolder) -> Unit)? = null
) : RecyclerView.Adapter<StreamFeedAdapter.StreamViewHolder>() {

    override fun onViewAttachedToWindow(holder: StreamViewHolder) {
        super.onViewAttachedToWindow(holder)
        val pos = holder.adapterPosition
        if (pos != RecyclerView.NO_POSITION) {
            onViewAttached(pos, holder)
        }
    }

    override fun onViewDetachedFromWindow(holder: StreamViewHolder) {
        super.onViewDetachedFromWindow(holder)
        val pos = holder.adapterPosition
        if (pos != RecyclerView.NO_POSITION) {
            onViewDetached?.invoke(pos, holder)
        }
    }

    private var isMuted = true

    fun setMuted(muted: Boolean) {
        isMuted = muted
        notifyItemRangeChanged(0, streams.size, "MUTE_UPDATE")
    }
    
    fun getMuted(): Boolean = isMuted

    fun updateStreams(newStreams: List<ChannelItem>) {
        val oldSize = streams.size
        if (oldSize > 0) {
            streams.clear()
            notifyItemRangeRemoved(0, oldSize)
        }
        streams.addAll(newStreams)
        notifyItemRangeInserted(0, newStreams.size)
    }

    fun addStreams(additionalStreams: List<ChannelItem>) {
        val existingIds = streams.map { it.id }.toSet()
        val newUniqueStreams = additionalStreams.filter { it.id !in existingIds }
        if (newUniqueStreams.isNotEmpty()) {
            val startPos = streams.size
            streams.addAll(newUniqueStreams)
            notifyItemRangeInserted(startPos, newUniqueStreams.size)
        }
    }

    override fun onCreateViewHolder(parent: ViewGroup, viewType: Int): StreamViewHolder {
        val binding = LayoutFeedStreamBinding.inflate(
            LayoutInflater.from(parent.context),
            parent,
            false
        )
        return StreamViewHolder(binding)
    }

    override fun onBindViewHolder(holder: StreamViewHolder, position: Int) {
        holder.bind(streams[position])
    }

    override fun onBindViewHolder(holder: StreamViewHolder, position: Int, payloads: MutableList<Any>) {
        if (payloads.contains("MUTE_UPDATE")) {
            // The indicator shows on tap instead
        } else {
            super.onBindViewHolder(holder, position, payloads)
        }
    }

    override fun getItemCount(): Int = streams.size

    inner class StreamViewHolder(
        val binding: LayoutFeedStreamBinding
    ) : RecyclerView.ViewHolder(binding.root) {

        private var currentPlayer: Player? = null
        private var currentSurface: Surface? = null
        private var isPlayerActive = false
        private var isCurrentlyFullscreen = false
        private var videoWidth = 0
        private var videoHeight = 0
        
        private val surfaceTextureListener = object : TextureView.SurfaceTextureListener {
            override fun onSurfaceTextureAvailable(surface: SurfaceTexture, width: Int, height: Int) {
                val s = Surface(surface)
                currentSurface = s
                currentPlayer?.let { player ->
                    player.setSurface(s)
                    binding.feedPlayerTexture.alpha = 1f
                }
            }

            override fun onSurfaceTextureSizeChanged(surface: SurfaceTexture, width: Int, height: Int) {
            }

            override fun onSurfaceTextureDestroyed(surface: SurfaceTexture): Boolean {
                // false keeps the SurfaceTexture alive across recycling (no freeze); detachPlayer() releases it
                return false
            }

            override fun onSurfaceTextureUpdated(surface: SurfaceTexture) {
            }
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
            val frame = { listOf<View>(binding.feedPlayerTexture, binding.lastFrameImage) }
            (binding.visualMuteIndicator as? dev.xacnio.kciktv.mobile.ui.glass.GlassHost)?.glass?.sources = frame
            (binding.playIcon as? dev.xacnio.kciktv.mobile.ui.glass.GlassHost)?.glass?.sources = frame
        }

        init {
            wireGlass(binding.streamPreviewContainer)
            binding.feedPlayerTexture.surfaceTextureListener = surfaceTextureListener
        }
        
        /** In landscape and on portrait tablets the feed is constrained to 9:16, centered. */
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
            } else if (isTablet) {
                val maxWidth = (screenHeight * 9f / 16f).toInt()
                params.width = minOf(maxWidth, screenWidth)
                params.height = FrameLayout.LayoutParams.MATCH_PARENT
                params.gravity = android.view.Gravity.CENTER
            } else {
                params.width = FrameLayout.LayoutParams.MATCH_PARENT
                params.height = FrameLayout.LayoutParams.MATCH_PARENT
                params.gravity = android.view.Gravity.CENTER
            }
            
            wrapper.layoutParams = params
        }

        fun bind(stream: ChannelItem) {
            val context = binding.root.context
            
            applyFeedWidthConstraint()

            val defaultThumb = Constants.Urls.DEFAULT_LIVESTREAM_THUMBNAIL
            val thumbUrl = stream.thumbnailUrl ?: defaultThumb
            
            Glide.with(context)
                .asBitmap()
                .load(thumbUrl)
                .error(Glide.with(context).asBitmap().load(defaultThumb))
                .into(object : com.bumptech.glide.request.target.CustomTarget<Bitmap>() {
                    override fun onResourceReady(resource: Bitmap, transition: com.bumptech.glide.request.transition.Transition<in Bitmap>?) {
                        if (videoWidth == 0 || videoHeight == 0) {
                            updateVideoSize(resource.width, resource.height)
                        }
                    }
                    override fun onLoadCleared(placeholder: android.graphics.drawable.Drawable?) {}
                })

            Glide.with(context)
                .load(thumbUrl)
                .transform(CenterCrop(), BlurTransformation(25, 3))
                .error(Glide.with(context).load(defaultThumb).transform(CenterCrop(), BlurTransformation(25, 3)))
                .into(binding.backgroundImage)
            binding.streamThumbnail.visibility = View.GONE

            val avatarUrl = stream.getEffectiveProfilePicUrl()
            Glide.with(context)
                .load(avatarUrl)
                .circleCrop()
                .into(binding.channelAvatar)
            binding.channelName.text = stream.username.ifEmpty { stream.slug }
            binding.streamTitle.text = stream.title ?: context.getString(R.string.live_now)
            
            binding.categoryName.text = stream.categoryName ?: context.getString(R.string.unknown_category)
            
            val iconRes = dev.xacnio.kciktv.shared.util.CategoryUtils.getCategoryIcon(stream.categorySlug)
            binding.categoryIcon.setImageResource(iconRes)
            binding.categoryIcon.imageTintList = android.content.res.ColorStateList.valueOf(android.graphics.Color.parseColor("#53FC18"))

            val viewers = stream.viewerCount
            binding.viewersCount.text = when {
                viewers >= 1000000 -> String.format("%.1fM", viewers / 1000000.0)
                viewers >= 1000 -> String.format("%.1fK", viewers / 1000.0)
                else -> viewers.toString()
            }

            binding.liveBadge.visibility = if (stream.isLive) View.VISIBLE else View.GONE
            
            // Reset on rebind: the ViewHolder may be recycled
            currentPlayer?.setSurface(null)
            currentPlayer = null
            currentSurface = null
            isPlayerActive = false
            
            binding.feedPlayerTexture.visibility = View.GONE
            binding.feedPlayerTexture.alpha = 1f
            binding.lastFrameImage.visibility = View.GONE
            binding.playOverlay.visibility = View.GONE
            binding.playOverlay.visibility = View.GONE
            binding.visualMuteIndicator.visibility = View.GONE
            binding.streamEndedText.visibility = View.GONE

            binding.streamPreviewContainer.setOnClickListener {
                onMuteToggle()
                showMuteIndicator()
            }
            
            binding.streamPreviewContainer.setOnLongClickListener {
                onStreamClick(stream)
                true
            }

            binding.channelAvatar.setOnClickListener {
                onChannelClick(stream)
            }

            binding.channelName.setOnClickListener {
                onChannelClick(stream)
            }

            binding.btnFollow.setOnClickListener {
                onFollowClick(stream)
            }

            binding.btnShare.setOnClickListener {
                onShareClick(stream)
            }

            binding.btnMore.setOnClickListener {
                onStreamClick(stream)
            }
        }
        
        fun showMuteIndicator() {
            val indicator = binding.visualMuteIndicator
            indicator.setImageResource(if (isMuted) R.drawable.ic_volume_off else R.drawable.ic_volume_on)
            indicator.visibility = View.VISIBLE
            indicator.alpha = 0f
            indicator.animate()
                .alpha(1f)
                .setDuration(150)
                .withEndAction {
                    indicator.postDelayed({
                        indicator.animate()
                            .alpha(0f)
                            .setDuration(150)
                            .withEndAction {
                                indicator.visibility = View.GONE
                            }
                            .start()
                    }, 400)
                }
                .start()
        }

        fun showLoading() {
            binding.feedLoadingSpinner.visibility = View.VISIBLE
            binding.playOverlay.visibility = View.GONE
            binding.streamEndedText.visibility = View.GONE
        }

        fun hideLoading() {
            binding.feedLoadingSpinner.visibility = View.GONE
        }

        fun showPlayer() {
            isPlayerActive = true
            binding.feedPlayerTexture.alpha = 1f
            binding.feedPlayerTexture.visibility = View.VISIBLE
            binding.lastFrameImage.visibility = View.GONE
            binding.playOverlay.visibility = View.GONE
            binding.streamEndedText.visibility = View.GONE
        }

        fun showThumbnail() {
            isPlayerActive = false
            binding.feedPlayerTexture.visibility = View.GONE
            binding.lastFrameImage.visibility = View.GONE
            binding.playOverlay.visibility = View.GONE
            binding.streamEndedText.visibility = View.GONE
        }

        fun showStreamEnded() {
            binding.streamEndedText.visibility = View.VISIBLE
            binding.feedLoadingSpinner.visibility = View.GONE
            binding.playOverlay.visibility = View.GONE
        }

        /** Cached last frame, shown at once when returning to this stream. */
        fun showLastFrame(bitmap: Bitmap?) {
            if (bitmap != null && !bitmap.isRecycled) {
                binding.lastFrameImage.setImageBitmap(bitmap)
                binding.lastFrameImage.visibility = View.VISIBLE
                // Keep texture hidden until player is ready
                binding.feedPlayerTexture.visibility = View.GONE
            }
        }

        /** Null when the TextureView isn't available or has no content. */
        fun captureCurrentFrame(): Bitmap? {
            return try {
                if (binding.feedPlayerTexture.isAvailable && isPlayerActive) {
                    binding.feedPlayerTexture.bitmap?.let { originalBitmap ->
                        // A copy: the original bitmap may be reused
                        originalBitmap.copy(Bitmap.Config.ARGB_8888, false)
                    }
                } else {
                    null
                }
            } catch (e: Exception) {
                null
            }
        }

        fun attachPlayer(player: Player) {
            if (currentPlayer != player) {
                currentPlayer?.setSurface(null)
            }
            
            currentPlayer = player
            isPlayerActive = true
            
            binding.feedPlayerTexture.alpha = 1f
            binding.feedPlayerTexture.visibility = View.VISIBLE
            binding.lastFrameImage.visibility = View.GONE
            binding.playOverlay.visibility = View.GONE
            binding.streamEndedText.visibility = View.GONE
            
            if (binding.feedPlayerTexture.isAvailable) {
                val newSurface = Surface(binding.feedPlayerTexture.surfaceTexture)
                currentSurface = newSurface
                player.setSurface(newSurface)
            }
        }

        /** Gives a preload player a surface while keeping the texture invisible. */
        fun prepareForPreload(player: Player) {
            if (currentPlayer != player) {
                currentPlayer?.setSurface(null)
            }
            
            currentPlayer = player
            binding.feedPlayerTexture.alpha = 0f
            binding.feedPlayerTexture.visibility = View.VISIBLE
            
            if (binding.feedPlayerTexture.isAvailable) {
                val newSurface = Surface(binding.feedPlayerTexture.surfaceTexture)
                currentSurface = newSurface
                player.setSurface(newSurface)
                // Don't release old Surface - it shares SurfaceTexture
            }
        }

        /** Lent to the player transition it plays on in the flying drop; given back it returns paused. */
        fun videoSource(): dev.xacnio.kciktv.mobile.ui.player.PlayerTransition.VideoSource? {
            val player = currentPlayer ?: return null
            val tex = binding.feedPlayerTexture
            if (!isPlayerActive || tex.visibility != View.VISIBLE || !tex.isAvailable || player.state != Player.State.PLAYING) return null
            return dev.xacnio.kciktv.mobile.ui.player.PlayerTransition.VideoSource(
                tex,
                { player.quality?.let { q -> if (q.width > 0 && q.height > 0) q.width to q.height else null } },
                { s ->
                    if (s != null) {
                        player.setSurface(s)
                    } else {
                        if (currentPlayer === player) player.setSurface(currentSurface)
                        player.pause()
                    }
                },
            )
        }

        fun detachPlayer() {
            currentPlayer?.setSurface(null)
            currentPlayer = null
            currentSurface?.release()
            currentSurface = null
            isPlayerActive = false
            binding.feedPlayerTexture.visibility = View.GONE
        }

        fun isReady(): Boolean = binding.feedPlayerTexture.isAvailable
        
        fun setFollowingState(isFollowing: Boolean) {
             val context = binding.root.context
             binding.btnFollow.visibility = View.VISIBLE
             binding.followBtnSpinner.visibility = View.GONE
             
             if (isFollowing) {
                 binding.btnFollow.text = context.getString(R.string.following_status)
                 binding.btnFollow.setIconResource(R.drawable.ic_check)
             } else {
                 binding.btnFollow.text = context.getString(R.string.follow)
                 binding.btnFollow.setIconResource(R.drawable.ic_heart_outline)
             }
        }
        
        fun setFollowLoading(isLoading: Boolean) {
            if (isLoading) {
                binding.btnFollow.visibility = View.INVISIBLE
                binding.followBtnSpinner.visibility = View.VISIBLE
            } else {
                binding.btnFollow.visibility = View.VISIBLE
                binding.followBtnSpinner.visibility = View.GONE
            }
        }
        
        fun updateVideoSize(width: Int, height: Int) {
            if (width > 0 && height > 0) {
                this.videoWidth = width
                this.videoHeight = height
                setScaleMode(isCurrentlyFullscreen)
            }
        }

        /** true fills the screen (center crop); false fits: centered in portrait, a card under the header in landscape. */
        fun setScaleMode(fullscreen: Boolean) {
            isCurrentlyFullscreen = fullscreen
            val container = binding.streamPreviewContainer
            val params = container.layoutParams as? androidx.constraintlayout.widget.ConstraintLayout.LayoutParams ?: return
            
            val resources = container.context.resources
            val displayMetrics = resources.displayMetrics
            val density = displayMetrics.density
            // Under the header (8dp + 40dp under the status bar) with a gap, see layout_stream_feed
            val defaultTopMargin = (62 * density).toInt() + statusInset
            val sideMargin = (10 * density).toInt()
            
            val ratio = if (videoWidth > 0 && videoHeight > 0) {
                videoWidth.toFloat() / videoHeight.toFloat()
            } else {
                16f / 9f
            }
            val isPortrait = ratio < 1.0f

            if (fullscreen) {
                // Fill: cover the full screen height (center crop)
                val screenHeight = displayMetrics.heightPixels
                
                val targetWidth = (screenHeight * ratio).toInt()
                
                params.width = targetWidth
                params.height = screenHeight
                
                params.topToTop = androidx.constraintlayout.widget.ConstraintLayout.LayoutParams.PARENT_ID
                params.bottomToBottom = androidx.constraintlayout.widget.ConstraintLayout.LayoutParams.PARENT_ID
                params.startToStart = androidx.constraintlayout.widget.ConstraintLayout.LayoutParams.PARENT_ID
                params.endToEnd = androidx.constraintlayout.widget.ConstraintLayout.LayoutParams.PARENT_ID
                
                params.dimensionRatio = null
                params.topMargin = 0
                params.marginStart = 0
                params.marginEnd = 0
                setCardCorners(container, 0f)
            } else {
                params.topToTop = androidx.constraintlayout.widget.ConstraintLayout.LayoutParams.PARENT_ID
                params.startToStart = androidx.constraintlayout.widget.ConstraintLayout.LayoutParams.PARENT_ID
                params.endToEnd = androidx.constraintlayout.widget.ConstraintLayout.LayoutParams.PARENT_ID
                
                params.width = 0 // Match constraints
                params.height = 0 // Match constraints (ratio)
                
                if (videoWidth > 0 && videoHeight > 0) {
                     params.dimensionRatio = "H,${videoWidth}:${videoHeight}"
                } else {
                     params.dimensionRatio = "H,16:9"
                }

                if (isPortrait) {
                    // Portrait: centered vertically, no top margin
                    params.bottomToBottom = androidx.constraintlayout.widget.ConstraintLayout.LayoutParams.PARENT_ID
                    params.topMargin = 0
                    params.marginStart = 0
                    params.marginEnd = 0
                    setCardCorners(container, 0f)
                } else {
                    // Landscape: a rounded card under the header
                    params.bottomToBottom = androidx.constraintlayout.widget.ConstraintLayout.LayoutParams.UNSET
                    params.topMargin = defaultTopMargin
                    params.marginStart = sideMargin
                    params.marginEnd = sideMargin
                    setCardCorners(container, 14 * density)
                }
            }
            
            container.layoutParams = params
        }
        
        fun applyInsetsPadding(statusBarHeight: Int, navBarHeight: Int) {
            val density = binding.root.context.resources.displayMetrics.density
            // The video's top margin follows the status bar; setScaleMode owns it
            statusInset = statusBarHeight
            setScaleMode(isCurrentlyFullscreen)

            val bottom = (20 * density).toInt() + navBarHeight
            binding.bottomInfoContainer.let { container ->
                val params = container.layoutParams as? androidx.constraintlayout.widget.ConstraintLayout.LayoutParams
                params?.bottomMargin = bottom
                container.layoutParams = params
            }

            binding.actionsContainer.let { container ->
                val params = container.layoutParams as? androidx.constraintlayout.widget.ConstraintLayout.LayoutParams
                params?.bottomMargin = bottom
                container.layoutParams = params
            }
        }

        private var statusInset = 0

        /** Rounds the video card; 0 makes it a plain rectangle again (fill mode, vertical video). */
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
    }
}
