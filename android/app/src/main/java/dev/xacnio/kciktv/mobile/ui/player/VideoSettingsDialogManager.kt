package dev.xacnio.kciktv.mobile.ui.player

import android.annotation.SuppressLint
import android.view.View
import android.widget.ImageView
import android.widget.TextView
import androidx.recyclerview.widget.LinearLayoutManager
import androidx.recyclerview.widget.RecyclerView
import com.amazonaws.ivs.player.Quality
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.shared.data.prefs.AppPreferences

class VideoSettingsDialogManager(
    private val activity: MobilePlayerActivity,
    private val prefs: AppPreferences
) {

    class QualityViewHolder(view: View) : RecyclerView.ViewHolder(view) {
        val badge: TextView = view.findViewById(R.id.qualityBadge)
        val label: TextView = view.findViewById(R.id.qualityLabel)
        val bitrate: TextView = view.findViewById(R.id.qualityBitrate)
        val checkmark: ImageView = view.findViewById(R.id.selectedCheck)
        val note: TextView = view.findViewById(R.id.qualityNote)
    }

    /** Maps a stream's vertical resolution to a short tier badge (FHD/HD/SD/LD). */
    private fun qualityTierLabel(height: Int): String = when {
        height >= 2160 -> "4K"
        height >= 1080 -> "FHD"
        height >= 720 -> "HD"
        height >= 480 -> "SD"
        else -> "LD"
    }

    private var currentPanelView: View? = null
    private var popup: dev.xacnio.kciktv.mobile.ui.glass.GlassPopup? = null

    private companion object {
        const val PAGE_ROOT = 0
        const val PAGE_QUALITY = 1
        const val PAGE_SPEED = 2
        const val PAGE_CATCH_UP = 3
    }

    fun isPanelShowing(): Boolean = currentPanelView != null

    fun dismissPanel() {
        popup?.dismiss()
        popup = null
        currentPanelView = null
    }

    private fun dpToPx(dp: Int): Int = (dp * activity.resources.displayMetrics.density).toInt()

    @SuppressLint("InflateParams")
    fun showVideoSettingsDialog() {
        if (currentPanelView != null) return

        val view = activity.layoutInflater.inflate(R.layout.bottom_sheet_video_settings, null)
        currentPanelView = view

        val header = view.findViewById<View>(R.id.videoPanelHeader)
        val headerLine = view.findViewById<View>(R.id.videoPanelHeaderLine)
        val titleText = view.findViewById<TextView>(R.id.videoPanelTitleText)

        val mainView = view.findViewById<View>(R.id.videoSettingsMainView)
        val qualityView = view.findViewById<View>(R.id.qualitySettingsView)
        val speedView = view.findViewById<View>(R.id.speedSettingsView)

        val playMode = activity.vodManager.currentPlaybackMode
        val isVodOrClip = playMode != VodManager.PlaybackMode.LIVE
        val hasAudio = android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.P

        var currentPage = PAGE_ROOT

        fun updateHeader(titleRes: Int, showBack: Boolean) {
            titleText.text = activity.getString(titleRes)
            header.visibility = if (showBack) View.VISIBLE else View.GONE
            headerLine.visibility = header.visibility
        }

        // Page changes resize the glass smoothly and fade the new list in.
        fun animatePage(target: View) {
            // content -> scroll -> glass panel -> scrim: only the menu's own window layer moves.
            (view.parent?.parent?.parent as? android.view.ViewGroup)?.let {
                android.transition.TransitionManager.beginDelayedTransition(it,
                    android.transition.ChangeBounds().setDuration(180)
                        .setInterpolator(android.view.animation.DecelerateInterpolator(2f)))
            }
            target.alpha = 0f
            target.animate().alpha(1f).setDuration(160).setStartDelay(40).start()
        }

        fun navigate(page: Int, animate: Boolean = true) {
            currentPage = page
            if (animate) animatePage(if (page == PAGE_ROOT) mainView else if (page == PAGE_QUALITY) qualityView else speedView)
            when (page) {
                PAGE_ROOT -> {
                    mainView.visibility = View.VISIBLE
                    qualityView.visibility = View.GONE
                    speedView.visibility = View.GONE
                    updateHeader(R.string.settings, false)
                }
                PAGE_QUALITY -> {
                    mainView.visibility = View.GONE
                    qualityView.visibility = View.VISIBLE
                    speedView.visibility = View.GONE
                    updateHeader(R.string.quality_selection, true)
                }
                PAGE_SPEED -> {
                    mainView.visibility = View.GONE
                    qualityView.visibility = View.GONE
                    speedView.visibility = View.VISIBLE
                    updateHeader(R.string.playback_speed_title, true)
                }
                PAGE_CATCH_UP -> {
                    mainView.visibility = View.GONE
                    qualityView.visibility = View.GONE
                    speedView.visibility = View.VISIBLE
                    updateHeader(R.string.setting_catch_up, true)
                }
            }
        }

        header.setOnClickListener {
            if (currentPage != PAGE_ROOT) navigate(PAGE_ROOT)
        }

        val qualityValueText = view.findViewById<TextView>(R.id.videoSettingQualityValue)
        fun updateQualityValue() {
            val currentQuality = activity.ivsPlayer?.quality
            val isAuto = activity.ivsPlayer?.isAutoQualityMode == true
            val userLimit = activity.userSelectedQualityLimit
            qualityValueText.text = when {
                // Audio-only (real or synthesized from the lowest quality) is always pinned, never an ABR cap,
                // so show it regardless of the dynamic quality setting.
                activity.playerManager.isAudioOnlyActive -> activity.getString(R.string.quality_audio_only)
                prefs.dynamicQualityEnabled -> {
                    if (userLimit != null)
                        activity.getString(R.string.auto_quality_with_limit, userLimit.height)
                    else
                        activity.getString(R.string.auto_quality)
                }
                isAuto -> activity.getString(R.string.auto_quality)
                (currentQuality?.height ?: 0) <= 0 -> activity.getString(R.string.quality_audio_only)
                else -> "${currentQuality?.height}p"
            }
        }
        updateQualityValue()

        view.findViewById<View>(R.id.videoSettingQuality).setOnClickListener { navigate(PAGE_QUALITY) }

        view.findViewById<View>(R.id.videoSettingRefresh).setOnClickListener {
            dismissPanel()
            activity.playCurrentChannel()
        }

        view.findViewById<View>(R.id.videoSettingStats).setOnClickListener {
            dismissPanel()
            activity.showPlayerStatsSheet()
        }

        val speedOption = view.findViewById<View>(R.id.videoSettingSpeed)
        val speedValueText = view.findViewById<TextView>(R.id.videoSettingSpeedValue)
        if (isVodOrClip) {
            speedOption.visibility = View.VISIBLE
            val currentSpeed = activity.ivsPlayer?.playbackRate ?: 1.0f
            speedValueText.text = if (currentSpeed == 1.0f) activity.getString(R.string.speed_normal_1x)
                else activity.getString(R.string.speed_x_format, currentSpeed)
            speedOption.setOnClickListener { navigate(PAGE_SPEED) }
        }

        val catchUpOption = view.findViewById<View>(R.id.videoSettingCatchUp)
        val catchUpValueText = view.findViewById<TextView>(R.id.videoSettingCatchUpValue)
        fun catchUpLabel(mode: String) = activity.getString(when (mode) {
            "off" -> R.string.catch_up_off
            "high" -> R.string.catch_up_high
            else -> R.string.catch_up_low
        })
        var showCatchUpPage: () -> Unit = {}
        if (!isVodOrClip) {
            catchUpOption.visibility = View.VISIBLE
            catchUpValueText.text = catchUpLabel(prefs.catchUpMode)
            catchUpOption.setOnClickListener { showCatchUpPage() }
        }

        val audioOption = view.findViewById<View>(R.id.videoSettingAudio)
        if (hasAudio) {
            audioOption.visibility = View.VISIBLE
            audioOption.setOnClickListener {
                dismissPanel()
                activity.customEqDialogManager.showCustomEqDialog()
            }
        }

        val qualityRecycler = view.findViewById<RecyclerView>(R.id.qualityRecyclerView)
        qualityRecycler.layoutManager = LinearLayoutManager(activity)
        val qualities = activity.ivsPlayer?.qualities?.sortedByDescending { it.height } ?: emptyList()
        val realQualities = qualities.filter { it.height > 0 }
        // Not every manifest has a real "audio_only" rendition; one is synthesized then (see
        // PlayerManager.resolveAudioOnlyQuality). isAudioOnly is a separate tag since it shares a Quality.
        val audioOnlyTarget = activity.playerManager.resolveAudioOnlyQuality()
        val qualityItems = mutableListOf<Triple<Quality?, String, Boolean>>()
        qualityItems.add(Triple(null, activity.getString(R.string.auto_quality), false))
        realQualities.forEach { q -> qualityItems.add(Triple(q, "${q.height}p${q.framerate.toInt()}", false)) }
        audioOnlyTarget?.let { qualityItems.add(Triple(it, activity.getString(R.string.quality_audio_only), true)) }

        qualityRecycler.adapter = object : RecyclerView.Adapter<QualityViewHolder>() {
            override fun onCreateViewHolder(parent: android.view.ViewGroup, viewType: Int) =
                QualityViewHolder(activity.layoutInflater.inflate(R.layout.item_quality_option, parent, false))

            override fun onBindViewHolder(holder: QualityViewHolder, position: Int) {
                val (q, label, isAudioOnlyItem) = qualityItems[position]
                holder.label.text = label
                val currentQuality = activity.ivsPlayer?.quality
                val isAutoMode = activity.ivsPlayer?.isAutoQualityMode == true
                val isAudioOnlyActive = activity.playerManager.isAudioOnlyActive
                holder.badge.visibility = View.VISIBLE
                holder.note.visibility = View.GONE
                if (isAudioOnlyItem) {
                    // A real audio_only track (height <= 0) has a meaningful bitrate; a synthetic one is a
                    // video quality with the picture hidden, so its full bitrate would mislead.
                    if (q != null && q.height <= 0) {
                        holder.bitrate.text = String.format("%.1f Mbps", q.bitrate / 1_000_000.0)
                        holder.bitrate.visibility = View.VISIBLE
                    } else {
                        // Too long for the right side: it goes under the label.
                        holder.bitrate.visibility = View.GONE
                        holder.note.text = activity.getString(R.string.quality_audio_only_synthetic, q?.height ?: 0)
                        holder.note.visibility = View.VISIBLE
                    }
                    holder.badge.visibility = View.GONE
                } else if (q != null) {
                    holder.bitrate.text = String.format("%.1f Mbps", q.bitrate / 1_000_000.0)
                    holder.bitrate.visibility = View.VISIBLE
                    holder.badge.text = qualityTierLabel(q.height)
                } else {
                    val liveHeight = currentQuality?.height ?: 0
                    holder.bitrate.text = when {
                        currentQuality == null -> ""
                        isAudioOnlyActive -> activity.getString(R.string.quality_audio_only)
                        else -> "${liveHeight}p"
                    }
                    holder.bitrate.visibility = if (isAutoMode) View.VISIBLE else View.GONE
                    holder.badge.text = "AUTO"
                }
                val userLimit = activity.userSelectedQualityLimit
                val isSelected = when {
                    isAudioOnlyItem -> isAudioOnlyActive
                    q == null -> !isAudioOnlyActive && (if (prefs.dynamicQualityEnabled) userLimit == null else isAutoMode)
                    else -> !isAudioOnlyActive && (
                        if (prefs.dynamicQualityEnabled) q.bitrate == userLimit?.bitrate && q.height == userLimit.height
                        else q.bitrate == currentQuality?.bitrate && q.height == currentQuality.height && !isAutoMode
                    )
                }
                holder.checkmark.visibility = if (isSelected) View.VISIBLE else View.INVISIBLE
                holder.checkmark.imageTintList = android.content.res.ColorStateList.valueOf(prefs.themeColor)
                holder.itemView.setOnClickListener {
                    when {
                        isAudioOnlyItem -> {
                            activity.playerManager.updateAudioOnlyVisual(true)
                            val resolved = activity.playerManager.resolveAudioOnlyQuality()
                            if (resolved != null) {
                                activity.userSelectedQualityLimit = resolved
                                activity.ivsPlayer?.isAutoQualityMode = false
                                activity.ivsPlayer?.quality = resolved
                            }
                            activity.analytics.logFeatureUsed("quality_audio_only")
                        }
                        q == null -> {
                            activity.userSelectedQualityLimit = null
                            activity.ivsPlayer?.isAutoQualityMode = true
                            activity.checkAndApplyQualityLimit()
                            activity.analytics.logFeatureUsed("quality_auto")
                            activity.playerManager.updateAudioOnlyVisual(false)
                        }
                        else -> {
                            activity.userSelectedQualityLimit = q
                            activity.analytics.logFeatureUsed("quality_${q.height}p")
                            if (prefs.dynamicQualityEnabled) {
                                activity.ivsPlayer?.isAutoQualityMode = true
                                activity.ivsPlayer?.setAutoMaxQuality(q)
                                activity.checkAndApplyQualityLimit()
                            } else {
                                activity.ivsPlayer?.isAutoQualityMode = false
                                activity.ivsPlayer?.quality = q
                                activity.checkAndApplyQualityLimit()
                            }
                            activity.playerManager.updateAudioOnlyVisual(false)
                        }
                    }
                    updateQualityValue()
                    when {
                        isAudioOnlyItem -> activity.binding.videoQualityBadge.text = activity.getString(R.string.quality_audio_only)
                        q != null -> activity.binding.videoQualityBadge.text = "${q.height}p${q.framerate.toInt()}"
                    }
                    dismissPanel()
                }
            }

            override fun getItemCount() = qualityItems.size
        }

        val speedRecycler = view.findViewById<RecyclerView>(R.id.speedRecyclerView)
        speedRecycler.layoutManager = LinearLayoutManager(activity)
        val speeds = listOf(0.5f, 0.75f, 1.0f, 1.25f, 1.5f, 2.0f)
        speedRecycler.adapter = object : RecyclerView.Adapter<QualityViewHolder>() {
            override fun onCreateViewHolder(parent: android.view.ViewGroup, viewType: Int) =
                QualityViewHolder(activity.layoutInflater.inflate(R.layout.item_quality_option, parent, false))

            override fun onBindViewHolder(holder: QualityViewHolder, position: Int) {
                val s = speeds[position]
                holder.label.text = if (s == 1.0f) activity.getString(R.string.speed_normal_1x)
                    else activity.getString(R.string.speed_x_format, s)
                holder.bitrate.visibility = View.GONE
                holder.badge.visibility = View.GONE
                val currentSpeed = activity.ivsPlayer?.playbackRate ?: 1.0f
                holder.checkmark.visibility = if (s == currentSpeed) View.VISIBLE else View.INVISIBLE
                holder.checkmark.imageTintList = android.content.res.ColorStateList.valueOf(prefs.themeColor)
                holder.itemView.setOnClickListener {
                    activity.ivsPlayer?.playbackRate = s
                    activity.analytics.logFeatureUsed("playback_speed_${s}x")
                    dismissPanel()
                }
            }

            override fun getItemCount() = speeds.size
        }
        val speedAdapter = speedRecycler.adapter

        // Catch-up modes reuse the speed page's list.
        val catchUpModes = listOf("off", "low", "high")
        val catchUpAdapter = object : RecyclerView.Adapter<RecyclerView.ViewHolder>() {
            override fun getItemCount() = catchUpModes.size + 1
            override fun getItemViewType(position: Int) = if (position == catchUpModes.size) 1 else 0

            override fun onCreateViewHolder(parent: android.view.ViewGroup, viewType: Int): RecyclerView.ViewHolder {
                if (viewType == 1) {
                    val hint = TextView(activity).apply {
                        layoutParams = RecyclerView.LayoutParams(
                            RecyclerView.LayoutParams.MATCH_PARENT, RecyclerView.LayoutParams.WRAP_CONTENT)
                        setPadding(dpToPx(16), dpToPx(10), dpToPx(16), dpToPx(8))
                        setTextColor(0xFF8C9099.toInt())
                        textSize = 12.5f
                        text = activity.getString(R.string.settings_catch_up_hint)
                    }
                    return object : RecyclerView.ViewHolder(hint) {}
                }
                return QualityViewHolder(activity.layoutInflater.inflate(R.layout.item_quality_option, parent, false))
            }

            override fun onBindViewHolder(vh: RecyclerView.ViewHolder, position: Int) {
                val holder = vh as? QualityViewHolder ?: return
                val mode = catchUpModes[position]
                holder.label.text = catchUpLabel(mode)
                holder.bitrate.visibility = View.GONE
                holder.badge.visibility = View.GONE
                holder.checkmark.visibility = if (mode == prefs.catchUpMode) View.VISIBLE else View.INVISIBLE
                holder.checkmark.imageTintList = android.content.res.ColorStateList.valueOf(prefs.themeColor)
                holder.itemView.setOnClickListener {
                    prefs.catchUpMode = mode
                    if (mode == "off") activity.liveCatchUpManager.release()
                    activity.analytics.logFeatureUsed("catch_up_$mode")
                    dismissPanel()
                }
            }
        }
        showCatchUpPage = {
            speedRecycler.adapter = catchUpAdapter
            navigate(PAGE_CATCH_UP)
        }
        speedOption.setOnClickListener {
            speedRecycler.adapter = speedAdapter
            navigate(PAGE_SPEED)
        }

        // A small glass drop-down under the gear button, over the video.
        val anchor = activity.binding.videoSettingsButton
        val glassPopup = dev.xacnio.kciktv.mobile.ui.glass.GlassPopup(
            activity, view, dpToPx(264), activity::glassBackdropSources,
        )
        glassPopup.onDismiss = {
            if (popup === glassPopup) {
                popup = null
                currentPanelView = null
            }
        }
        popup = glassPopup
        navigate(PAGE_ROOT, animate = false)
        glassPopup.showAsDropDown(anchor, dpToPx(4))
    }
}
