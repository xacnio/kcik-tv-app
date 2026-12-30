package dev.xacnio.kciktv.mobile.ui.home.featured

import android.os.Handler
import android.os.Looper
import android.view.View
import android.widget.FrameLayout
import android.widget.ImageButton
import android.widget.ImageView
import android.widget.LinearLayout
import androidx.recyclerview.widget.RecyclerView
import androidx.viewpager2.widget.ViewPager2
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.shared.data.model.ChannelItem

class FeaturedHeroController(private val activity: MobilePlayerActivity) {

    private val mainHandler = Handler(Looper.getMainLooper())

    private var pager: ViewPager2? = null
    private var indicators: LinearLayout? = null
    private var prevBtn: ImageView? = null
    private var nextBtn: ImageView? = null
    private var chatContainer: FrameLayout? = null

    private var adapter: FeaturedHeroAdapter? = null
    val previewPlayer = HeroPreviewPlayer(activity)
    var chatPreview: HeroChatPreview? = null

    private var currentPosition = 0
    private var isBound = false
    private var isMuted = true
    private var thumbnailOnlyMode = false
    private var isUserDragging = false

    private val autoAdvanceRunnable = Runnable {
        val p = pager ?: return@Runnable
        val count = adapter?.itemCount ?: 0
        if (count > 1) {
            val next = (currentPosition + 1) % count
            p.setCurrentItem(next, true)
        }
        scheduleAutoAdvance()
    }

    private val pageChangeCallback = object : ViewPager2.OnPageChangeCallback() {
        override fun onPageSelected(position: Int) {
            currentPosition = position
            updateIndicators(position)
            resetAutoAdvanceTimer()
            if (isUserDragging) {
                // User swipe: defer until the current layout pass is done
                pager?.post { attachPlayerToPage(position) }
            } else {
                // Programmatic/auto-advance: start the stream as the animation begins
                attachPlayerToPage(position)
            }
            scheduleChatSwitch(position)
        }

        override fun onPageScrollStateChanged(state: Int) {
            if (state == ViewPager2.SCROLL_STATE_DRAGGING) {
                isUserDragging = true
                previewPlayer.pause()
                mainHandler.removeCallbacks(autoAdvanceRunnable)
            } else if (state == ViewPager2.SCROLL_STATE_IDLE) {
                isUserDragging = false
                if (!thumbnailOnlyMode) {
                    // Always re-attach: on wrap-around the target ViewHolder may not exist yet at onPageSelected.
                    attachPlayerToPage(currentPosition)
                    val count = adapter?.itemCount ?: 0
                    if (count > 1) {
                        val next = adapter?.getChannel((currentPosition + 1) % count)
                        if (next != null) previewPlayer.preloadNext(next.playbackUrl)
                    }
                }
                scheduleAutoAdvance()
            }
        }
    }

    // Debounce chat connection on fast swipe
    private var pendingChatPosition = -1
    private val chatSwitchRunnable = Runnable {
        val pos = pendingChatPosition
        // Covered (another stream on): the paused chat under the cover stays as it is.
        if (pos < 0 || thumbnailOnlyMode) return@Runnable
        val channel = adapter?.getChannel(pos) ?: return@Runnable
        chatPreview?.switchTo(channel.chatroomId, channel.id.toLongOrNull())
    }

    fun bind(rootView: View, channels: List<ChannelItem>) {
        pager = rootView.findViewById(dev.xacnio.kciktv.R.id.heroPager)
        indicators = rootView.findViewById(dev.xacnio.kciktv.R.id.heroIndicators)
        prevBtn = rootView.findViewById(dev.xacnio.kciktv.R.id.heroPrevBtn)
        nextBtn = rootView.findViewById(dev.xacnio.kciktv.R.id.heroNextBtn)
        chatContainer = rootView.findViewById(dev.xacnio.kciktv.R.id.heroChatContainer)

        adapter = FeaturedHeroAdapter(
            activity = activity,
            channels = channels,
            onChannelClick = { channel ->
                // The hero's video keeps playing into the player (or its picture flies there).
                if (!thumbnailOnlyMode && previewPlayer.isShowingVideo) {
                    previewPlayer.beginLend()
                    dev.xacnio.kciktv.mobile.ui.player.PlayerTransition.fromVideo(
                        dev.xacnio.kciktv.mobile.ui.player.PlayerTransition.VideoSource(
                            previewPlayer.textureView,
                            { previewPlayer.videoSize() },
                            { s -> previewPlayer.lend(s) },
                        ),
                        cornerDp = 16f,
                    )
                } else {
                    dev.xacnio.kciktv.mobile.ui.player.PlayerTransition.fromImage(currentPage()?.thumbnail, cornerDp = 16f)
                }
                activity.openChannel(channel)
            },
            onProfileClick = { channel ->
                activity.channelProfileManager.openChannelProfile(channel.slug)
            },
            onFirstBind = { _ ->
                // Post: attaching a View inside onBindViewHolder (during layout) is unsafe.
                pager?.post {
                    retriggerCurrentPage()
                }
            },
            onMuteToggle = { _ ->
                toggleMute()
            }
        )

        val isTablet = activity.resources.getBoolean(dev.xacnio.kciktv.R.bool.is_tablet)

        pager?.apply {
            adapter = this@FeaturedHeroController.adapter
            offscreenPageLimit = 1
            registerOnPageChangeCallback(pageChangeCallback)
        }

        if (isTablet) {
            prevBtn?.visibility = View.VISIBLE
            nextBtn?.visibility = View.VISIBLE
        }
        prevBtn?.setOnClickListener {
            val count = adapter?.itemCount ?: 0
            if (count > 1) pager?.setCurrentItem((currentPosition - 1 + count) % count, true)
            resetAutoAdvanceTimer()
        }
        nextBtn?.setOnClickListener {
            val count = adapter?.itemCount ?: 0
            if (count > 1) pager?.setCurrentItem((currentPosition + 1) % count, true)
            resetAutoAdvanceTimer()
        }

        buildIndicators(channels.size)

        chatContainer?.let { container ->
            chatPreview = HeroChatPreview(
                context = activity,
                container = container,
                isCompact = !isTablet,
                fetchHistory = { channelId ->
                    // getChatHistory takes channelId (numeric channel ID), not chatroomId
                    activity.repository.getChatHistory(channelId).getOrNull()?.messages ?: emptyList()
                }
            )
        }
        chatContainer?.visibility = View.VISIBLE

        isBound = true

        scheduleAutoAdvance()
    }

    fun updateChannels(channels: List<ChannelItem>) {
        adapter?.updateChannels(channels)
        currentPosition = 0
        buildIndicators(channels.size)
        previewPlayer.reset()
        pager?.setCurrentItem(0, false)
    }

    fun currentChannel(): ChannelItem? = adapter?.getChannel(currentPosition)

    fun retriggerCurrentPage(forceChat: Boolean = false) {
        // Post past the notifyDataSetChanged layout pass; until it runs
        // findViewHolderForAdapterPosition returns null (layout position works).
        pager?.post {
            val rv = (pager?.getChildAt(0) as? RecyclerView) ?: return@post
            val vh = rv.findViewHolderForLayoutPosition(currentPosition) as? FeaturedHeroAdapter.PageViewHolder
                ?: return@post
            // Keep the IVS player off the page in thumbnail mode so its surface can't cover the thumbnail.
            if (thumbnailOnlyMode) {
                previewPlayer.detach()
                return@post
            }
            previewPlayer.detach()
            previewPlayer.attachTo(vh.playerContainer)
            updateMuteIcon(vh.muteBtn)
            val channel = adapter?.getChannel(currentPosition) ?: return@post
            if (previewPlayer.isWifi()) previewPlayer.activateOrLoad(channel.playbackUrl)
            chatPreview?.switchTo(channel.chatroomId, channel.id.toLongOrNull(), force = forceChat)
        }
    }

    fun enterThumbnailMode() {
        if (thumbnailOnlyMode) return
        thumbnailOnlyMode = true
        // Detach (not just pause) so the TextureView surface doesn't cover thumbnails.
        previewPlayer.detach()
        chatPreview?.pause()
        // The chat stays where it is, paused under a frosted cover with a note.
        chatPreview?.setCovered(true)
        setMuteBtnVisibility(View.GONE)
    }

    fun exitThumbnailMode() {
        if (!thumbnailOnlyMode) return
        thumbnailOnlyMode = false
        chatContainer?.visibility = View.VISIBLE
        chatPreview?.setCovered(false)
        setMuteBtnVisibility(View.VISIBLE)
        if (!isBound) return
        // The shared player was detached on enter.
        attachPlayerToPage(currentPosition)
        chatPreview?.reconnect()
    }

    private fun currentPage(): FeaturedHeroAdapter.PageViewHolder? {
        val rv = (pager?.getChildAt(0) as? RecyclerView) ?: return null
        return (rv.findViewHolderForAdapterPosition(currentPosition)
            ?: rv.findViewHolderForLayoutPosition(currentPosition)) as? FeaturedHeroAdapter.PageViewHolder
    }

    private fun setMuteBtnVisibility(visibility: Int) {
        val rv = (pager?.getChildAt(0) as? RecyclerView) ?: return
        val vh = (rv.findViewHolderForAdapterPosition(currentPosition)
            ?: rv.findViewHolderForLayoutPosition(currentPosition)) as? FeaturedHeroAdapter.PageViewHolder
            ?: return
        vh.muteBtn.visibility = visibility
    }

    fun onPause() {
        mainHandler.removeCallbacks(autoAdvanceRunnable)
        mainHandler.removeCallbacks(chatSwitchRunnable)
        previewPlayer.pause()
        chatPreview?.pause()
    }

    fun onResume() {
        if (!isBound) return
        val channel = adapter?.getChannel(currentPosition)
        if (!thumbnailOnlyMode && channel != null && previewPlayer.isWifi()) {
            previewPlayer.loadAndPlay(channel.playbackUrl)
        }
        if (!thumbnailOnlyMode) chatPreview?.reconnect()
        scheduleAutoAdvance()
    }

    // Hero scrolled back into view: reconnects chat without reloading history
    fun onScrollResume() {
        if (!isBound) return
        val channel = adapter?.getChannel(currentPosition)
        if (!thumbnailOnlyMode && channel != null && previewPlayer.isWifi()) {
            previewPlayer.loadAndPlay(channel.playbackUrl)
        }
        if (!thumbnailOnlyMode) chatPreview?.resume()
        scheduleAutoAdvance()
    }

    fun onDestroy() {
        mainHandler.removeCallbacks(autoAdvanceRunnable)
        mainHandler.removeCallbacks(chatSwitchRunnable)
        pager?.unregisterOnPageChangeCallback(pageChangeCallback)
        previewPlayer.release()
        chatPreview?.release()
        isBound = false
    }

    private fun attachPlayerToPage(position: Int) {
        val rv = (pager?.getChildAt(0) as? RecyclerView) ?: return
        val vh = (rv.findViewHolderForAdapterPosition(position)
            ?: rv.findViewHolderForLayoutPosition(position)) as? FeaturedHeroAdapter.PageViewHolder
            ?: return
        if (thumbnailOnlyMode) {
            previewPlayer.detach()
            vh.muteBtn.visibility = View.GONE
            return
        }
        val channel = adapter?.getChannel(position) ?: return
        if (previewPlayer.textureView.parent == vh.playerContainer) {
            if (previewPlayer.isWifi()) previewPlayer.activateOrLoad(channel.playbackUrl)
            return
        }
        previewPlayer.detach()
        previewPlayer.attachTo(vh.playerContainer)
        vh.muteBtn.visibility = View.VISIBLE
        updateMuteIcon(vh.muteBtn)
        if (previewPlayer.isWifi()) previewPlayer.activateOrLoad(channel.playbackUrl)
    }

    private fun scheduleChatSwitch(position: Int) {
        pendingChatPosition = position
        mainHandler.removeCallbacks(chatSwitchRunnable)
        mainHandler.postDelayed(chatSwitchRunnable, 600)
    }

    private fun scheduleAutoAdvance() {
        if ((adapter?.itemCount ?: 0) <= 1) return
        if (!isMuted) return
        mainHandler.removeCallbacks(autoAdvanceRunnable)
        mainHandler.postDelayed(autoAdvanceRunnable, AUTO_ADVANCE_DELAY_MS)
    }

    private fun resetAutoAdvanceTimer() {
        mainHandler.removeCallbacks(autoAdvanceRunnable)
        scheduleAutoAdvance()
    }

    private fun buildIndicators(count: Int) {
        val container = indicators ?: return
        container.removeAllViews()
        if (count <= 1) {
            container.visibility = View.GONE
            return
        }
        container.visibility = View.VISIBLE
        val dp6 = (6 * activity.resources.displayMetrics.density).toInt()
        val dp8 = (8 * activity.resources.displayMetrics.density).toInt()
        val dp3 = (3 * activity.resources.displayMetrics.density).toInt()
        repeat(count) { i ->
            val dot = View(activity).apply {
                // The current page's dot stretches into a short pill.
                layoutParams = LinearLayout.LayoutParams(if (i == currentPosition) dp6 * 3 else dp6, dp6).apply {
                    marginEnd = dp3
                    marginStart = dp3
                    topMargin = dp8
                    bottomMargin = dp8
                }
                background = activity.getDrawable(
                    if (i == currentPosition) dev.xacnio.kciktv.R.drawable.bg_hero_dot
                    else dev.xacnio.kciktv.R.drawable.bg_hero_dot
                )
                alpha = if (i == currentPosition) 1f else 0.4f
            }
            container.addView(dot)
        }
    }

    private fun updateIndicators(selectedPosition: Int) {
        val container = indicators ?: return
        for (i in 0 until container.childCount) {
            val dot = container.getChildAt(i)
            val isSelected = i == selectedPosition
            dot.background = activity.getDrawable(dev.xacnio.kciktv.R.drawable.bg_hero_dot)
            dot.alpha = if (isSelected) 1f else 0.4f
            val dp6 = (6 * activity.resources.displayMetrics.density).toInt()
            val lp = dot.layoutParams
            val want = if (isSelected) dp6 * 3 else dp6
            if (lp.width != want) {
                lp.width = want
                dot.layoutParams = lp
            }
        }
    }

    private fun toggleMute() {
        isMuted = !isMuted
        previewPlayer.isMuted = isMuted
        if (!isMuted) {
            mainHandler.removeCallbacks(autoAdvanceRunnable)
        } else {
            scheduleAutoAdvance()
        }
        syncMuteIconOnCurrentPage()
    }

    private fun syncMuteIconOnCurrentPage() {
        val rv = (pager?.getChildAt(0) as? RecyclerView) ?: return
        val vh = rv.findViewHolderForAdapterPosition(currentPosition) as? FeaturedHeroAdapter.PageViewHolder
            ?: return
        updateMuteIcon(vh.muteBtn)
    }

    private fun updateMuteIcon(btn: ImageButton) {
        btn.setImageResource(
            if (isMuted) dev.xacnio.kciktv.R.drawable.ic_volume_off
            else dev.xacnio.kciktv.R.drawable.ic_volume_on
        )
    }

    companion object {
        private const val AUTO_ADVANCE_DELAY_MS = 7000L
    }
}
