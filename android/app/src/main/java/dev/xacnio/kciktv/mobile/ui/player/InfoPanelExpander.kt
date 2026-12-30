package dev.xacnio.kciktv.mobile.ui.player

import android.animation.ValueAnimator
import android.text.Editable
import android.text.TextUtils
import android.text.TextWatcher
import android.view.View
import android.view.ViewGroup
import android.view.animation.PathInterpolator
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.mobile.MobilePlayerActivity

/** Stream info panel under the video: compact by default; swipe down or the chevron shows the full title and tags.
 *  The chat's top follows the panel height frame by frame while it opens. */
class InfoPanelExpander(private val activity: MobilePlayerActivity) {

    private val binding get() = activity.binding
    private val density = activity.resources.displayMetrics.density
    private val ease = PathInterpolator(0.2f, 0f, 0f, 1f)
    private var animator: ValueAnimator? = null
    private var lastHeight = 0

    var expanded = false
        private set

    fun install() {
        binding.infoPanelContent.onSwipe = { down -> if (down != expanded) toggle() }
        binding.infoExpandButton.setOnClickListener { toggle() }
        binding.infoExpandButton.contentDescription = activity.getString(R.string.info_panel_more)

        // New tags (another channel, a stream update) show or hide with the open panel.
        binding.infoTagsText.addTextChangedListener(object : TextWatcher {
            override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
            override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {}
            override fun afterTextChanged(s: Editable?) = applyState()
        })

        // The title changing its line count resizes the open panel: move the chat along.
        binding.infoPanel.addOnLayoutChangeListener { v, _, top, _, bottom, _, _, _, _ ->
            val h = bottom - top
            if (h == lastHeight) return@addOnLayoutChangeListener
            lastHeight = h
            if (animator?.isRunning == true || v.clipBounds != null || h == 0) return@addOnLayoutChangeListener
            activity.channelUiManager.updateChatPaddingForPanels()
        }
        addDownloadChip()
        applyState()
    }

    /** The open panel's "Download" chip (a VOD or a clip). */
    private var downloadChip: android.widget.TextView? = null

    private fun addDownloadChip() {
        val parent = binding.infoPanelContent
        val chip = android.widget.TextView(activity).apply {
            id = View.generateViewId()
            text = activity.getString(R.string.download_action)
            textSize = 11.5f
            setTextColor(android.graphics.Color.WHITE)
            typeface = android.graphics.Typeface.create("sans-serif-medium", android.graphics.Typeface.NORMAL)
            background = androidx.core.content.ContextCompat.getDrawable(activity, R.drawable.bg_info_chip)
            gravity = android.view.Gravity.CENTER_VERTICAL
            val icon = androidx.core.content.ContextCompat.getDrawable(activity, R.drawable.ic_download)?.mutate()?.apply {
                val s = (14 * density).toInt()
                setBounds(0, 0, s, s)
                setTint(0xFF53FC18.toInt())
            }
            setCompoundDrawablesRelative(icon, null, null, null)
            compoundDrawablePadding = (5 * density).toInt()
            setPadding((10 * density).toInt(), (5 * density).toInt(), (12 * density).toInt(), (5 * density).toInt())
            visibility = View.GONE
            setOnClickListener { dev.xacnio.kciktv.mobile.download.DownloadsUi.startFromPlayer(activity) }
        }
        val lp = androidx.constraintlayout.widget.ConstraintLayout.LayoutParams(
            ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT
        ).apply {
            startToStart = binding.infoChannelName.id
            topToBottom = binding.infoTagsText.id
            topMargin = (8 * density).toInt()
        }
        parent.addView(chip, lp)
        downloadChip = chip
    }

    fun refresh() = applyState()

    fun toggle() {
        val panel = binding.infoPanel
        if (panel.visibility != View.VISIBLE || panel.width == 0) {
            expanded = !expanded
            applyState()
            return
        }
        animator?.cancel()
        val from = panel.height
        expanded = !expanded
        applyState(snapChevron = false)
        panel.measure(
            View.MeasureSpec.makeMeasureSpec(panel.width, View.MeasureSpec.EXACTLY),
            View.MeasureSpec.makeMeasureSpec(0, View.MeasureSpec.UNSPECIFIED),
        )
        val to = panel.measuredHeight
        binding.infoExpandButton.animate().rotation(if (expanded) 180f else 0f)
            .setDuration(260).setInterpolator(ease).start()
        if (from == to) return

        setHeight(from)
        animator = ValueAnimator.ofInt(from, to).apply {
            duration = 280
            interpolator = ease
            addUpdateListener {
                val h = it.animatedValue as Int
                setHeight(h)
                followChat(h)
            }
            addListener(object : android.animation.AnimatorListenerAdapter() {
                private var cancelled = false
                override fun onAnimationCancel(animation: android.animation.Animator) { cancelled = true }
                override fun onAnimationEnd(animation: android.animation.Animator) {
                    if (cancelled) return
                    setHeight(ViewGroup.LayoutParams.WRAP_CONTENT)
                    activity.channelUiManager.updateChatPaddingForPanels()
                }
            })
            start()
        }
    }

    private fun applyState(snapChevron: Boolean = true) {
        val title = binding.infoStreamTitle
        if (expanded) {
            title.isSingleLine = false
            title.maxLines = 6
            title.ellipsize = TextUtils.TruncateAt.END
        } else {
            title.isSingleLine = true
            title.ellipsize = TextUtils.TruncateAt.END
        }
        val tags = binding.infoTagsText
        tags.visibility = if (expanded && !tags.text.isNullOrBlank()) View.VISIBLE else View.GONE
        // Managers are created after the panel at startup; treat as live until then.
        val recorded = runCatching { activity.vodManager.currentPlaybackMode != VodManager.PlaybackMode.LIVE }.getOrDefault(false)
        downloadChip?.visibility = if (expanded && recorded) View.VISIBLE else View.GONE
        if (snapChevron) {
            binding.infoExpandButton.animate().cancel()
            binding.infoExpandButton.rotation = if (expanded) 180f else 0f
        }
    }

    private fun setHeight(h: Int) {
        val lp = binding.infoPanel.layoutParams
        if (lp.height != h) {
            lp.height = h
            binding.infoPanel.layoutParams = lp
        }
    }

    /** The chat's top under the panels, as [ChannelUiManager.updateChatPaddingForPanels] sets it. */
    private fun followChat(infoHeight: Int) {
        val ftm = activity.fullscreenToggleManager
        if (ftm.isTheatreMode) return
        val isTablet = activity.resources.getBoolean(R.bool.is_tablet)
        if (ftm.isSideChatVisible && !isTablet) return
        if (binding.infoPanel.clipBounds != null) return
        val bar = binding.actionBar
        val barH = if (bar.visibility == View.VISIBLE && bar.alpha > 0f && bar.clipBounds == null) {
            bar.height.takeIf { it > 0 } ?: (52 * density).toInt()
        } else 0
        activity.chatDock.setTopInset(infoHeight + barH)
    }
}
