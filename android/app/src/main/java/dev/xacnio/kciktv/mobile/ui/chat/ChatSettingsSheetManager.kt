package dev.xacnio.kciktv.mobile.ui.chat

import dev.xacnio.kciktv.shared.ui.chat.ChatRulesManager
import dev.xacnio.kciktv.shared.data.model.ChannelItem

import android.animation.AnimatorListenerAdapter
import android.animation.ValueAnimator
import android.annotation.SuppressLint
import android.graphics.Color
import android.util.Log
import android.view.View
import android.view.animation.DecelerateInterpolator
import android.widget.FrameLayout
import android.widget.GridLayout
import android.widget.ImageButton
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.SeekBar
import android.widget.TextView
import androidx.appcompat.widget.SwitchCompat
import androidx.recyclerview.widget.RecyclerView
import com.bumptech.glide.Glide
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.shared.data.model.ChatIdentityBadge
import dev.xacnio.kciktv.shared.data.model.UserLevelData
import dev.xacnio.kciktv.shared.data.prefs.AppPreferences

import kotlinx.coroutines.CoroutineScope
import dev.xacnio.kciktv.shared.data.repository.ChannelRepository
import kotlinx.coroutines.launch

class ChatSettingsSheetManager(
    private val activity: MobilePlayerActivity,
    private val prefs: AppPreferences,
    private val chatRulesManager: ChatRulesManager,
    private val chatUiManager: ChatUiManager,
    private val chatStateManager: ChatStateManager,
    private val repository: ChannelRepository,
    private val lifecycleScope: CoroutineScope
) {
    private var profileSelectedBadges = mutableListOf<String>()
    private var profileSelectedBadgesV2 = mutableListOf<String>()
    private var availableBadgesV2 = mutableListOf<dev.xacnio.kciktv.shared.data.model.ChatIdentityBadgeV2>()
    private var profileSelectedColor: String = "#53fc18"
    internal var hasProfileChanges: Boolean = false
    private var currentIdentityChannelId: Long = 0L
    private var availableProfileBadges = mutableListOf<ChatIdentityBadge>()
    private var isProfileIdentityLoaded = false

    private val profileColors = ChatIdentityManager.PROFILE_COLORS

    private var currentTextSize: Float = 14f
    private var currentEmoteScale: Float = 1.0f
    private var showTimestamps = false
    private var showSeconds = false

    private var currentPanelView: View? = null
    private var scrimView: View? = null
    private var pendingRulesChannel: ChannelItem? = null
    private var pendingLeaderboard = false

    private companion object {
        const val PAGE_ROOT = 0
        const val PAGE_PROFILE = 1
        const val PAGE_CHAT_SETTINGS = 2
        const val PAGE_HIGHLIGHTS = 3
        const val PAGE_ANIMATIONS = 4
        const val PAGE_BATTERY = 5
    }

    fun isPanelShowing(): Boolean = currentPanelView != null

    /** A panel inflated ahead of time, while the app was idle (the layout is large). */
    private var preInflated: View? = null
    private var warmUpQueued = false

    /**
     * Inflates the next panel when the main thread goes idle, so tapping the settings button
     * does not pay for the inflation (~1600 lines of layout) in the frame it should animate in.
     */
    @SuppressLint("InflateParams")
    fun warmUp() {
        if (preInflated != null || warmUpQueued) return
        warmUpQueued = true
        android.os.Looper.myQueue().addIdleHandler {
            warmUpQueued = false
            if (preInflated == null && !activity.isFinishing && !activity.isDestroyed) {
                try {
                    preInflated = activity.layoutInflater.inflate(R.layout.bottom_sheet_chat_settings, null)
                } catch (e: Exception) {
                    Log.w("ChatSettings", "pre-inflate failed: ${e.javaClass.simpleName}")
                }
            }
            false
        }
    }

    fun dismissPanel() {
        val view = currentPanelView ?: return
        if (view.getTag(R.id.chatSettingsPanelRoot) == true) return
        view.setTag(R.id.chatSettingsPanelRoot, true)
        if (hasProfileChanges) saveProfileIdentity()
        scrimView?.let { scrim ->
            scrim.isClickable = false
            scrim.animate().alpha(0f).setDuration(200).withEndAction {
                (scrim.parent as? android.view.ViewGroup)?.removeView(scrim)
            }.start()
        }
        scrimView = null
        view.animate().cancel()
        glassOf(view)?.frozen = true
        setDockFrozen(false)
        view.animate()
            .translationY(view.height.toFloat() + dpToPx(16))
            .setDuration(200)
            .setInterpolator(android.view.animation.AccelerateInterpolator(1.4f))
            .withEndAction {
                (view.parent as? android.view.ViewGroup)?.removeView(view)
                currentPanelView = null
                warmUp()
            }.start()
        pendingRulesChannel?.let { channel ->
            chatRulesManager.forceShowRules(channel)
            pendingRulesChannel = null
        }
        if (pendingLeaderboard) {
            pendingLeaderboard = false
            activity.leaderboardSheetManager.show()
        }
    }

    @SuppressLint("InflateParams")
    internal fun showChatSettingsSheet(startOnProfile: Boolean = false) {
        if (currentPanelView != null) return

        val view = preInflated?.also { preInflated = null }
            ?: activity.layoutInflater.inflate(R.layout.bottom_sheet_chat_settings, null)
        currentPanelView = view
        var profileReady = false

        val panelBackButton = view.findViewById<ImageButton>(R.id.panelBackButton)
        val panelBackSpacer = view.findViewById<View>(R.id.panelBackSpacer)
        val panelTitleText = view.findViewById<TextView>(R.id.panelTitleText)
        val btnDismiss = view.findViewById<View>(R.id.btnDismissSettings)

        val rootMenu = view.findViewById<View>(R.id.chatSettingsRootMenu)
        val profileView = view.findViewById<View>(R.id.profileViewContainer)
        val chatSettingsView = view.findViewById<View>(R.id.chatSettingsViewContainer)
        val mainScrollView = view.findViewById<View>(R.id.mainSettingsScrollView)
        val highlightContainer = view.findViewById<View>(R.id.highlightSettingsScrollView)
        val animContainer = view.findViewById<View>(R.id.animationSettingsContainer)
        val batteryContainer = view.findViewById<View>(R.id.batterySettingsContainer)

        currentTextSize = prefs.chatTextSize
        currentEmoteScale = prefs.chatEmoteSize
        showTimestamps = prefs.chatShowTimestamps
        showSeconds = prefs.chatShowSeconds

        hasProfileChanges = false
        isProfileIdentityLoaded = false
        availableProfileBadges.clear()
        availableBadgesV2.clear()
        profileSelectedBadgesV2.clear()

        var currentPage = PAGE_ROOT

        fun updateHeader(titleRes: Int, showBack: Boolean) {
            panelTitleText.text = activity.getString(titleRes)
            panelBackButton.visibility = if (showBack) View.VISIBLE else View.GONE
            panelBackSpacer.visibility = if (showBack) View.GONE else View.VISIBLE
        }

        val pages = view.findViewById<View>(R.id.chatSettingsPages)

        fun navigate(page: Int) {
            fun depth(p: Int) = when (p) {
                PAGE_ROOT -> 0
                PAGE_HIGHLIGHTS, PAGE_ANIMATIONS -> 2
                else -> 1
            }
            val forward = depth(page) > depth(currentPage)
            val first = pages.getTag(R.id.chatSettingsPages) == null
            pages.setTag(R.id.chatSettingsPages, true)
            currentPage = page
            // One height on every page (the panel does not jump around); the pages slide in.
            if (!first) {
                val dx = dpToPx(24).toFloat() * (if (forward) 1 else -1)
                pages.animate().cancel()
                pages.alpha = 0f
                pages.translationX = dx
                pages.animate().alpha(1f).translationX(0f).setDuration(200)
                    .setInterpolator(DecelerateInterpolator()).start()
            }
            when (page) {
                PAGE_ROOT -> {
                    rootMenu.visibility = View.VISIBLE
                    profileView.visibility = View.GONE
                    chatSettingsView.visibility = View.GONE
                    updateHeader(R.string.chat_settings_title, false)
                }
                PAGE_PROFILE -> {
                    if (!profileReady) {
                        profileReady = true
                        setupProfileSettings(view)
                    }
                    rootMenu.visibility = View.GONE
                    profileView.visibility = View.VISIBLE
                    chatSettingsView.visibility = View.GONE
                    updateHeader(R.string.chat_identity_title, true)
                }
                PAGE_CHAT_SETTINGS -> {
                    rootMenu.visibility = View.GONE
                    profileView.visibility = View.GONE
                    chatSettingsView.visibility = View.VISIBLE
                    mainScrollView.visibility = View.VISIBLE
                    highlightContainer.visibility = View.GONE
                    animContainer.visibility = View.GONE
                    batteryContainer.visibility = View.GONE
                    updateHeader(R.string.chat_appearance_title, true)
                }
                PAGE_HIGHLIGHTS -> {
                    mainScrollView.visibility = View.GONE
                    highlightContainer.visibility = View.VISIBLE
                    animContainer.visibility = View.GONE
                    batteryContainer.visibility = View.GONE
                    updateHeader(R.string.chat_setting_highlights, true)
                }
                PAGE_ANIMATIONS -> {
                    mainScrollView.visibility = View.GONE
                    highlightContainer.visibility = View.GONE
                    animContainer.visibility = View.VISIBLE
                    batteryContainer.visibility = View.GONE
                    updateHeader(R.string.setting_chat_animation, true)
                    setupAnimationSettings(view)
                }
                PAGE_BATTERY -> {
                    // Reached directly from the root menu, so toggle the outer containers too.
                    rootMenu.visibility = View.GONE
                    profileView.visibility = View.GONE
                    chatSettingsView.visibility = View.VISIBLE
                    mainScrollView.visibility = View.GONE
                    highlightContainer.visibility = View.GONE
                    animContainer.visibility = View.GONE
                    batteryContainer.visibility = View.VISIBLE
                    updateHeader(R.string.battery_saver_settings, true)
                    setupBatterySettings(view)
                }
            }
        }

        panelBackButton.setOnClickListener {
            when (currentPage) {
                PAGE_PROFILE -> {
                    if (hasProfileChanges) saveProfileIdentity()
                    navigate(PAGE_ROOT)
                }
                PAGE_CHAT_SETTINGS -> navigate(PAGE_ROOT)
                PAGE_HIGHLIGHTS -> navigate(PAGE_CHAT_SETTINGS)
                PAGE_ANIMATIONS -> navigate(PAGE_CHAT_SETTINGS)
                PAGE_BATTERY -> navigate(PAGE_ROOT)
            }
        }

        btnDismiss.setOnClickListener { dismissPanel() }

        val btnProfile = view.findViewById<View>(R.id.btnMenuProfile)
        val menuProfileAvatar = view.findViewById<android.widget.ImageView>(R.id.menuProfileAvatar)
        val menuProfileIconFallback = view.findViewById<View>(R.id.menuProfileIconFallback)

        if (!prefs.isLoggedIn) {
            btnProfile.isEnabled = false
            btnProfile.alpha = 0.4f
        } else {
            btnProfile.isEnabled = true
            btnProfile.alpha = 1.0f
            btnProfile.setOnClickListener { navigate(PAGE_PROFILE) }

            val picUrl = if (prefs.profilePic.isNullOrEmpty()) {
                uniffi.kciktv_mobile.defaultAvatarUrl(prefs.username ?: "")
            } else prefs.profilePic

            Glide.with(activity)
                .load(picUrl)
                .circleCrop()
                .placeholder(R.drawable.default_avatar)
                .into(menuProfileAvatar)

            menuProfileAvatar.visibility = View.VISIBLE
            menuProfileIconFallback.visibility = View.GONE
        }

        val btnSwitchAccount = view.findViewById<View>(R.id.btnMenuSwitchAccount)
        if (prefs.isLoggedIn && prefs.getAccounts().size > 1) {
            btnSwitchAccount.visibility = View.VISIBLE
            btnSwitchAccount.setOnClickListener {
                dismissPanel()
                dev.xacnio.kciktv.mobile.ui.sheet.AccountSwitcherSheetManager(activity).show()
            }
        } else {
            btnSwitchAccount.visibility = View.GONE
        }

        view.findViewById<View>(R.id.btnMenuChatSettings).setOnClickListener {
            navigate(PAGE_CHAT_SETTINGS)
        }

        view.findViewById<View>(R.id.btnMenuChatRules).setOnClickListener {
            pendingRulesChannel = activity.currentChannel
            dismissPanel()
        }

        view.findViewById<View>(R.id.btnMenuLeaderboard).apply {
            visibility = if (activity.currentChannel != null) View.VISIBLE else View.GONE
            setOnClickListener {
                pendingLeaderboard = true
                dismissPanel()
            }
        }

        // The identity page (32 swatches, badge lists, two requests) is built on first visit.

        val themeColor = prefs.themeColor
        val themeColorStateList = android.content.res.ColorStateList(
            arrayOf(intArrayOf(android.R.attr.state_checked), intArrayOf()),
            intArrayOf(themeColor, 0xFF333333.toInt())
        )
        val thumbColorStateList = android.content.res.ColorStateList(
            arrayOf(intArrayOf(android.R.attr.state_checked), intArrayOf()),
            intArrayOf(themeColor, 0xFFFFFFFF.toInt())
        )

        val switchTimestamps = view.findViewById<SwitchCompat>(R.id.switchTimestamps)
        val switchSeconds = view.findViewById<SwitchCompat>(R.id.switchSeconds)
        val containerSeconds = view.findViewById<View>(R.id.containerSeconds)
        val textSeconds = view.findViewById<TextView>(R.id.textSeconds)
        val seekBarMessageSize = view.findViewById<SeekBar>(R.id.seekBarMessageSize)
        val textValueMessageSize = view.findViewById<TextView>(R.id.textValueMessageSize)
        val seekBarEmoteSize = view.findViewById<SeekBar>(R.id.seekBarEmoteSize)
        val textValueEmoteSize = view.findViewById<TextView>(R.id.textValueEmoteSize)
        val switchPinnedGifts = view.findViewById<SwitchCompat>(R.id.switchPinnedGifts)
        val switchChatLeaderboard = view.findViewById<SwitchCompat>(R.id.switchChatLeaderboard)
        val switchChatAutoFold = view.findViewById<SwitchCompat>(R.id.switchChatAutoFold)
        val switchEmoteCombo = view.findViewById<SwitchCompat>(R.id.switchEmoteCombo)
        val switchFloatingEmotes = view.findViewById<SwitchCompat>(R.id.switchFloatingEmotes)

        listOf(switchTimestamps, switchSeconds, switchPinnedGifts, switchChatLeaderboard, switchChatAutoFold, switchEmoteCombo, switchFloatingEmotes).forEach { switch ->
            switch.trackTintList = themeColorStateList
            switch.thumbTintList = thumbColorStateList
        }

        seekBarMessageSize.progressTintList = android.content.res.ColorStateList.valueOf(themeColor)
        seekBarMessageSize.thumbTintList = android.content.res.ColorStateList.valueOf(themeColor)
        seekBarEmoteSize.progressTintList = android.content.res.ColorStateList.valueOf(themeColor)
        seekBarEmoteSize.thumbTintList = android.content.res.ColorStateList.valueOf(themeColor)

        // Message Size Slider (10sp to 30sp)
        val minSize = 10
        seekBarMessageSize.max = 20
        seekBarMessageSize.progress = (currentTextSize - minSize).toInt().coerceIn(0, 20)
        textValueMessageSize.text = "${currentTextSize.toInt()}sp"

        seekBarMessageSize.setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
            override fun onProgressChanged(seekBar: SeekBar?, progress: Int, fromUser: Boolean) {
                val size = (minSize + progress).toFloat()
                textValueMessageSize.text = "${size.toInt()}sp"
                currentTextSize = size
                if (fromUser) chatUiManager.chatAdapter.setChatTextSize(size)
            }
            override fun onStartTrackingTouch(seekBar: SeekBar?) {}
            override fun onStopTrackingTouch(seekBar: SeekBar?) {
                prefs.chatTextSize = currentTextSize
                chatUiManager.chatAdapter.setChatTextSize(currentTextSize)
            }
        })

        // Emote Size Slider (1.0x to 3.0x)
        seekBarEmoteSize.max = 20
        seekBarEmoteSize.progress = ((currentEmoteScale - 1.0f) * 10).toInt().coerceIn(0, 20)
        textValueEmoteSize.text = String.format("%.1fx", currentEmoteScale)

        seekBarEmoteSize.setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
            override fun onProgressChanged(seekBar: SeekBar?, progress: Int, fromUser: Boolean) {
                val scale = 1.0f + (progress / 10.0f)
                textValueEmoteSize.text = String.format("%.1fx", scale)
                currentEmoteScale = scale
                if (fromUser) chatUiManager.chatAdapter.setChatEmoteSize(scale)
            }
            override fun onStartTrackingTouch(seekBar: SeekBar?) {}
            override fun onStopTrackingTouch(seekBar: SeekBar?) {
                prefs.chatEmoteSize = currentEmoteScale
                chatUiManager.chatAdapter.setChatEmoteSize(currentEmoteScale)
            }
        })

        val textChatAnimationValue = view.findViewById<TextView>(R.id.textChatAnimationValue)
        textChatAnimationValue.text = getChatAnimationValue()
        view.findViewById<View>(R.id.btnChatAnimation).setOnClickListener {
            navigate(PAGE_ANIMATIONS)
        }

        view.findViewById<View>(R.id.btnMenuBattery).setOnClickListener {
            navigate(PAGE_BATTERY)
        }

        switchTimestamps.isChecked = showTimestamps
        switchSeconds.isChecked = showSeconds

        fun updateSecondsEnabledState() {
            val isEnabled = switchTimestamps.isChecked
            switchSeconds.isEnabled = isEnabled
            containerSeconds.alpha = if (isEnabled) 1.0f else 0.5f
            textSeconds.alpha = if (isEnabled) 1.0f else 0.5f
        }
        updateSecondsEnabledState()

        switchTimestamps.setOnCheckedChangeListener { _, isChecked ->
            showTimestamps = isChecked
            prefs.chatShowTimestamps = isChecked
            chatUiManager.chatAdapter.setShowTimestamps(isChecked)
            updateSecondsEnabledState()
        }

        switchSeconds.setOnCheckedChangeListener { _, isChecked ->
            showSeconds = isChecked
            prefs.chatShowSeconds = isChecked
            chatUiManager.chatAdapter.setShowSeconds(isChecked)
        }

        // Fold the input away after a while
        switchChatAutoFold.isChecked = prefs.chatAutoFoldInput
        switchChatAutoFold.setOnCheckedChangeListener { _, isChecked ->
            prefs.chatAutoFoldInput = isChecked
            activity.chatDock.autoFold = isChecked
        }

        // Leaderboard chips above the chat
        switchChatLeaderboard.isChecked = prefs.showChatLeaderboard
        switchChatLeaderboard.setOnCheckedChangeListener { _, isChecked ->
            prefs.showChatLeaderboard = isChecked
            activity.leaderboardSheetManager.onStripSettingChanged()
        }

        switchPinnedGifts.isChecked = prefs.showPinnedGifts
        switchPinnedGifts.setOnCheckedChangeListener { _, isChecked ->
            prefs.showPinnedGifts = isChecked
            if (isChecked) activity.overlayManager.updatePinnedGiftsUI()
            else activity.binding.pinnedGiftsScroll.visibility = View.GONE
        }

        switchEmoteCombo.isChecked = prefs.emoteComboEnabled
        switchEmoteCombo.setOnCheckedChangeListener { _, isChecked ->
            prefs.emoteComboEnabled = isChecked
            if (!isChecked) activity.emoteComboManager.clear()
        }

        switchFloatingEmotes.isChecked = prefs.floatingEmotesEnabled
        switchFloatingEmotes.setOnCheckedChangeListener { _, isChecked ->
            prefs.floatingEmotesEnabled = isChecked
            if (!isChecked) activity.floatingEmoteManager.clear()
        }

        // Low Battery Mode (master) is wired in setupBatterySettings() on the Battery page.

        view.findViewById<View>(R.id.btnHighlightedMessages).setOnClickListener {
            navigate(PAGE_HIGHLIGHTS)
        }

        val switchHighlightOwn = view.findViewById<SwitchCompat>(R.id.switchHighlightOwn)
        val switchHighlightMentions = view.findViewById<SwitchCompat>(R.id.switchHighlightMentions)
        val switchHighlightMods = view.findViewById<SwitchCompat>(R.id.switchHighlightMods)
        val switchHighlightVips = view.findViewById<SwitchCompat>(R.id.switchHighlightVips)
        val switchHighlightOg = view.findViewById<SwitchCompat>(R.id.switchHighlightOg)
        val switchHighlightUseNameColor = view.findViewById<SwitchCompat>(R.id.switchHighlightUseNameColor)
        val switchHighlightBackground = view.findViewById<SwitchCompat>(R.id.switchHighlightBackground)
        val switchVibrateOnMentions = view.findViewById<SwitchCompat>(R.id.switchVibrateOnMentions)
        val switchSoundOnMentions = view.findViewById<SwitchCompat>(R.id.switchSoundOnMentions)
        val switchNotifyOnMentions = view.findViewById<SwitchCompat>(R.id.switchNotifyOnMentions)
        val switchNickDetection = view.findViewById<SwitchCompat>(R.id.switchNickDetection)

        switchHighlightOwn.isChecked = prefs.highlightOwnMessages
        switchHighlightMentions.isChecked = prefs.highlightMentions
        switchHighlightMods.isChecked = prefs.highlightMods
        switchHighlightVips.isChecked = prefs.highlightVips
        switchHighlightOg.isChecked = prefs.highlightOg
        switchHighlightUseNameColor.isChecked = prefs.chatUseNameColorForHighlight
        switchHighlightBackground.isChecked = prefs.highlightFillBackground
        switchVibrateOnMentions.isChecked = prefs.vibrateOnMentions
        switchSoundOnMentions.isChecked = prefs.soundOnMentions
        switchNotifyOnMentions.isChecked = prefs.notifyOnMentions
        switchNickDetection.isChecked = prefs.nickDetectionEnabled

        listOf(switchHighlightOwn, switchHighlightMentions, switchHighlightMods, switchHighlightVips, switchHighlightOg, switchHighlightUseNameColor, switchHighlightBackground, switchVibrateOnMentions, switchSoundOnMentions, switchNotifyOnMentions, switchNickDetection).forEach { switch ->
            switch.trackTintList = themeColorStateList
            switch.thumbTintList = thumbColorStateList
        }

        switchVibrateOnMentions.setOnCheckedChangeListener { _, isChecked ->
            prefs.vibrateOnMentions = isChecked
        }

        switchSoundOnMentions.setOnCheckedChangeListener { _, isChecked ->
            prefs.soundOnMentions = isChecked
        }

        switchNotifyOnMentions.setOnCheckedChangeListener { _, isChecked ->
            prefs.notifyOnMentions = isChecked
            // Ask for the notification permission when enabling (Android 13+).
            if (isChecked && android.os.Build.VERSION.SDK_INT >= 33 &&
                activity.checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS) != android.content.pm.PackageManager.PERMISSION_GRANTED) {
                activity.requestPermissions(arrayOf(android.Manifest.permission.POST_NOTIFICATIONS), 101)
            }
        }

        switchNickDetection.setOnCheckedChangeListener { _, isChecked ->
            prefs.nickDetectionEnabled = isChecked
        }

        val onHighlightUpdate = {
            prefs.highlightOwnMessages = switchHighlightOwn.isChecked
            prefs.highlightMentions = switchHighlightMentions.isChecked
            prefs.highlightMods = switchHighlightMods.isChecked
            prefs.highlightVips = switchHighlightVips.isChecked
            prefs.highlightOg = switchHighlightOg.isChecked
            prefs.chatUseNameColorForHighlight = switchHighlightUseNameColor.isChecked
            prefs.highlightFillBackground = switchHighlightBackground.isChecked
            chatUiManager.chatAdapter.setHighlightSettings(
                prefs.highlightOwnMessages,
                prefs.highlightMentions,
                prefs.highlightMods,
                prefs.highlightVips,
                prefs.highlightOg,
                prefs.chatUseNameColorForHighlight,
                prefs.highlightFillBackground
            )
        }

        switchHighlightOwn.setOnCheckedChangeListener { _, _ -> onHighlightUpdate() }
        switchHighlightMentions.setOnCheckedChangeListener { _, _ -> onHighlightUpdate() }
        switchHighlightMods.setOnCheckedChangeListener { _, _ -> onHighlightUpdate() }
        switchHighlightVips.setOnCheckedChangeListener { _, _ -> onHighlightUpdate() }
        switchHighlightOg.setOnCheckedChangeListener { _, _ -> onHighlightUpdate() }
        switchHighlightUseNameColor.setOnCheckedChangeListener { _, _ -> onHighlightUpdate() }
        switchHighlightBackground.setOnCheckedChangeListener { _, _ -> onHighlightUpdate() }

        // Added to chatContainer so it renders above the pinned message overlay (a later sibling).
        val container = activity.binding.chatContainer

        // Full-container scrim behind the panel: a tap outside dismisses it.
        val scrim = View(activity).apply {
            layoutParams = androidx.constraintlayout.widget.ConstraintLayout.LayoutParams(0, 0).apply {
                topToTop = androidx.constraintlayout.widget.ConstraintLayout.LayoutParams.PARENT_ID
                bottomToBottom = androidx.constraintlayout.widget.ConstraintLayout.LayoutParams.PARENT_ID
                startToStart = androidx.constraintlayout.widget.ConstraintLayout.LayoutParams.PARENT_ID
                endToEnd = androidx.constraintlayout.widget.ConstraintLayout.LayoutParams.PARENT_ID
            }
            isClickable = true
            isFocusable = true
            elevation = dpToPx(15).toFloat()
            setBackgroundColor(0x59000000)
            setOnClickListener { dismissPanel() }
        }
        container.addView(scrim)
        scrimView = scrim

        val panelHeight = computePanelHeight()
        val margin = dpToPx(8)
        val lp = androidx.constraintlayout.widget.ConstraintLayout.LayoutParams(
            androidx.constraintlayout.widget.ConstraintLayout.LayoutParams.MATCH_PARENT,
            panelHeight
        )
        lp.bottomToBottom = androidx.constraintlayout.widget.ConstraintLayout.LayoutParams.PARENT_ID
        lp.startToStart = androidx.constraintlayout.widget.ConstraintLayout.LayoutParams.PARENT_ID
        lp.endToEnd = androidx.constraintlayout.widget.ConstraintLayout.LayoutParams.PARENT_ID
        lp.setMargins(margin, 0, margin, margin)
        view.layoutParams = lp
        // Consume stray taps on the panel's own (transparent corner) areas so they don't fall
        // through to the scrim and dismiss it.
        view.isClickable = true
        container.addView(view)
        view.elevation = dpToPx(16).toFloat()
        // Real glass: the chat messages behind the card show through it, blurred.
        (view as? dev.xacnio.kciktv.mobile.ui.glass.GlassLinearLayout)?.glass?.sources =
            { listOf<View>(activity.binding.chatListContainer) }

        // Rise from the bottom of the chat; the chat above it dims a little.
        scrim.alpha = 0f
        scrim.animate().alpha(1f).setDuration(220).start()
        view.translationY = panelHeight.toFloat() + margin
        // While sliding, the card keeps the backdrop it recorded first instead of drawing the
        // chat again every frame; it goes live once it rests.
        glassOf(view)?.frozen = true
        // Start once the panel is measured and laid out, so the layout pass does not eat the
        // first frames of the slide.
        view.viewTreeObserver.addOnPreDrawListener(object : android.view.ViewTreeObserver.OnPreDrawListener {
            override fun onPreDraw(): Boolean {
                view.viewTreeObserver.removeOnPreDrawListener(this)
                view.animate()
                    .translationY(0f)
                    .setDuration(280)
                    .setInterpolator(DecelerateInterpolator(2f))
                    .withEndAction {
                        glassOf(view)?.frozen = false
                        setDockFrozen(true)
                    }
                    .start()
                return true
            }
        })

        installDragToDismiss(view, view.findViewById(R.id.chatSettingsHeader))

        if (startOnProfile) navigate(PAGE_PROFILE)
        else navigate(PAGE_ROOT)
    }

    /** About 60% of the chat: fits every page (they scroll) and keeps the newest messages readable. */
    private fun computePanelHeight(): Int {
        val chatH = activity.binding.chatContainer.height.takeIf { it > 0 }
            ?: (activity.resources.displayMetrics.heightPixels * 0.55).toInt()
        val want = (chatH * 0.6f).toInt().coerceIn(dpToPx(300), dpToPx(440))
        val room = chatH - dpToPx(72)
        return if (room >= dpToPx(220)) want.coerceAtMost(room) else (chatH - dpToPx(16)).coerceAtLeast(dpToPx(160))
    }

    /** Pull the header down to close; a short pull springs back. */
    @SuppressLint("ClickableViewAccessibility")
    private fun installDragToDismiss(panel: View, handle: View) {
        var downY = 0f
        var dragging = false
        var tracker: android.view.VelocityTracker? = null
        val slop = android.view.ViewConfiguration.get(activity).scaledTouchSlop
        handle.setOnTouchListener { _, e ->
            when (e.actionMasked) {
                android.view.MotionEvent.ACTION_DOWN -> {
                    downY = e.rawY
                    dragging = false
                    tracker?.recycle()
                    tracker = android.view.VelocityTracker.obtain().also { it.addMovement(e) }
                    true
                }
                android.view.MotionEvent.ACTION_MOVE -> {
                    tracker?.addMovement(e)
                    val dy = e.rawY - downY
                    if (!dragging && dy > slop) dragging = true
                    if (dragging) {
                        glassOf(panel)?.frozen = true
                        panel.translationY = dy.coerceAtLeast(0f)
                    }
                    true
                }
                android.view.MotionEvent.ACTION_UP, android.view.MotionEvent.ACTION_CANCEL -> {
                    tracker?.addMovement(e)
                    tracker?.computeCurrentVelocity(1000)
                    val vy = tracker?.yVelocity ?: 0f
                    tracker?.recycle()
                    tracker = null
                    if (dragging) {
                        if (panel.translationY > panel.height * 0.3f || vy > 1400f) dismissPanel()
                        else panel.animate().translationY(0f).setDuration(200)
                            .setInterpolator(DecelerateInterpolator())
                            .withEndAction { glassOf(panel)?.frozen = false }
                            .start()
                    }
                    dragging = false
                    true
                }
                else -> false
            }
        }
    }

    private fun glassOf(v: View?): dev.xacnio.kciktv.mobile.ui.glass.GlassBackdrop? =
        (v as? dev.xacnio.kciktv.mobile.ui.glass.GlassLinearLayout)?.glass

    /** The dock under the card: covered while the card is up, so it stops re-recording. */
    private fun setDockFrozen(on: Boolean) {
        activity.binding.chatInputRoot.glass.frozen = on
    }

    private fun dpToPx(dp: Int): Int = (dp * activity.resources.displayMetrics.density).toInt()

    private fun setupProfileSettings(view: View) {
        val rvBadges = view.findViewById<RecyclerView>(R.id.rvProfileBadges)
        val gridColors = view.findViewById<GridLayout>(R.id.gridNameColors)
        val previewUsername = view.findViewById<TextView>(R.id.previewUsername)
        val previewBadgeLayout = view.findViewById<LinearLayout>(R.id.previewBadgeLayout)
        val labelGlobalBadges = view.findViewById<TextView>(R.id.labelGlobalBadges)
        val globalBadgesContainer = view.findViewById<LinearLayout>(R.id.globalBadgesContainer)
        val emptyGlobalBadges = view.findViewById<TextView>(R.id.emptyGlobalBadges)
        val emptyChannelBadges = view.findViewById<TextView>(R.id.emptyChannelBadges)
        val profileLevelCard = view.findViewById<View>(R.id.profileLevelCard)
        val profileLevelBadge = view.findViewById<android.widget.ImageView>(R.id.profileLevelBadge)
        val profileLevelText = view.findViewById<TextView>(R.id.profileLevelText)
        val profileLevelProgress = view.findViewById<android.widget.ProgressBar>(R.id.profileLevelProgress)
        val profileLevelProgressText = view.findViewById<TextView>(R.id.profileLevelProgressText)
        val profileWatchTimeText = view.findViewById<TextView>(R.id.profileWatchTimeText)
        val switchRandomNameColor = view.findViewById<SwitchCompat>(R.id.switchRandomNameColor)

        val channelId = activity.currentChannel?.id?.toLongOrNull() ?: 0L
        val userId = prefs.userId
        val token = prefs.authToken

        val themeColor = prefs.themeColor
        switchRandomNameColor.trackTintList = android.content.res.ColorStateList(
            arrayOf(intArrayOf(android.R.attr.state_checked), intArrayOf()),
            intArrayOf(themeColor, 0xFF333333.toInt())
        )
        switchRandomNameColor.thumbTintList = android.content.res.ColorStateList(
            arrayOf(intArrayOf(android.R.attr.state_checked), intArrayOf()),
            intArrayOf(themeColor, 0xFFFFFFFF.toInt())
        )
        switchRandomNameColor.setOnCheckedChangeListener(null)
        switchRandomNameColor.isChecked = prefs.chatRandomizeNameColorOnSend
        switchRandomNameColor.setOnCheckedChangeListener { _, isChecked ->
            prefs.chatRandomizeNameColorOnSend = isChecked
        }

        if (channelId == 0L || userId == 0L || token == null) return
        currentIdentityChannelId = channelId

        // The color may have changed elsewhere (e.g. randomized after sending), so resync from the
        // live identity before highlighting the current one.
        if (!hasProfileChanges) {
            chatStateManager.currentUserSender?.color?.let { profileSelectedColor = it }
        }

        val viewerUsername = prefs.username ?: "User"
        previewUsername.text = viewerUsername
        view.findViewById<TextView>(R.id.profileHeroName)?.text = viewerUsername
        view.findViewById<TextView>(R.id.profileHeroChannel)?.text =
            activity.currentChannel?.let { "@" + it.username.ifBlank { it.slug } } ?: ""
        view.findViewById<ImageView>(R.id.profileHeroAvatar)?.let { avatar ->
            val picUrl = if (prefs.profilePic.isNullOrEmpty()) {
                uniffi.kciktv_mobile.defaultAvatarUrl(viewerUsername)
            } else prefs.profilePic
            Glide.with(activity).load(picUrl).circleCrop()
                .placeholder(R.drawable.default_avatar).into(avatar)
        }

        fun updatePreview() {
            previewUsername.setTextColor(Color.parseColor(profileSelectedColor))
            updatePreviewBadges(previewBadgeLayout, profileSelectedBadges, availableProfileBadges, profileSelectedBadgesV2, availableBadgesV2)
        }

        fun refreshColorGridCheckmarks() {
            val targetColor = try { Color.parseColor(profileSelectedColor) } catch (e: Exception) { null }
            for (i in 0 until gridColors.childCount) {
                val child = gridColors.getChildAt(i) as android.widget.FrameLayout
                val bgColor = child.getChildAt(0).backgroundTintList?.defaultColor
                child.getChildAt(1).visibility = if (targetColor != null && bgColor == targetColor) View.VISIBLE else View.GONE
            }
        }

        // Color grid: 8 swatches a row, stretched over the card's width.
        gridColors.removeAllViews()
        val density = activity.resources.displayMetrics.density
        val panelW = activity.binding.chatContainer.width.takeIf { it > 0 }
            ?: activity.resources.displayMetrics.widthPixels
        // panel margins (2x8) + page padding (2x12) + grid padding (2x8)
        val cell = ((panelW - 56 * density) / 8f).toInt()
        val swatchInset = (cell * 0.14f).toInt()

        profileColors.forEach { color ->
            val parsed = Color.parseColor(color)
            val frame = android.widget.FrameLayout(activity)
            val params = GridLayout.LayoutParams()
            params.width = cell
            params.height = cell
            frame.layoutParams = params
            frame.isClickable = true
            frame.contentDescription = color

            val bg = View(activity)
            bg.layoutParams = android.widget.FrameLayout.LayoutParams(
                android.view.ViewGroup.LayoutParams.MATCH_PARENT,
                android.view.ViewGroup.LayoutParams.MATCH_PARENT
            ).apply { setMargins(swatchInset, swatchInset, swatchInset, swatchInset) }
            bg.setBackgroundResource(R.drawable.bg_rounded_circle)
            bg.backgroundTintList = android.content.res.ColorStateList.valueOf(parsed)
            frame.addView(bg)

            // Chosen: a white ring around the swatch and a check that reads on its colour.
            val light = androidx.core.graphics.ColorUtils.calculateLuminance(parsed) > 0.55
            val check = ImageView(activity)
            check.layoutParams = android.widget.FrameLayout.LayoutParams(
                android.view.ViewGroup.LayoutParams.MATCH_PARENT,
                android.view.ViewGroup.LayoutParams.MATCH_PARENT
            ).apply { val m = (swatchInset * 0.35f).toInt(); setMargins(m, m, m, m) }
            check.setBackgroundResource(R.drawable.bg_color_swatch_ring)
            check.setImageResource(R.drawable.ic_check)
            check.imageTintList = android.content.res.ColorStateList.valueOf(
                if (light) 0xFF0B0C0E.toInt() else Color.WHITE
            )
            val pad = (cell * 0.3f).toInt()
            check.setPadding(pad, pad, pad, pad)
            check.visibility = View.GONE
            frame.addView(check)

            frame.setOnClickListener {
                profileSelectedColor = color
                hasProfileChanges = true
                updatePreview()
                refreshColorGridCheckmarks()
                frame.animate().cancel()
                frame.scaleX = 0.86f
                frame.scaleY = 0.86f
                frame.animate().scaleX(1f).scaleY(1f).setDuration(220)
                    .setInterpolator(android.view.animation.OvershootInterpolator(2.5f)).start()
            }

            gridColors.addView(frame)
        }

        refreshColorGridCheckmarks()

        val adapter = object : RecyclerView.Adapter<ProfileBadgeViewHolder>() {
            override fun onCreateViewHolder(parent: android.view.ViewGroup, viewType: Int): ProfileBadgeViewHolder {
                val v = activity.layoutInflater.inflate(R.layout.item_profile_badge_selection, parent, false)
                return ProfileBadgeViewHolder(v)
            }

            override fun onBindViewHolder(holder: ProfileBadgeViewHolder, position: Int) {
                val badge = availableProfileBadges[position]
                val iv = holder.itemView.findViewById<ImageView>(R.id.ivBadgeIcon)
                val check = holder.itemView.findViewById<View>(R.id.badgeSelectionOverlay)

                val badgeIcon = getBadgeUrl(badge.type, badge.count)
                if (badgeIcon != null) Glide.with(iv).load(badgeIcon).into(iv)

                val isSelected = profileSelectedBadges.contains(badge.type)
                check.visibility = if (isSelected) View.VISIBLE else View.GONE

                val isLocked = badge.type == "broadcaster" || badge.type == "moderator"
                holder.itemView.alpha = if (isLocked) 0.5f else 1.0f

                holder.itemView.setOnClickListener {
                    if (isLocked) return@setOnClickListener
                    if (isSelected) {
                        profileSelectedBadges.remove(badge.type)
                    } else {
                        val total = profileSelectedBadges.size + profileSelectedBadgesV2.size
                        if (total < 4) {
                            badge.type?.let { t -> profileSelectedBadges.add(t) }
                        } else {
                            android.widget.Toast.makeText(activity, activity.getString(R.string.max_badges_reached, 4), android.widget.Toast.LENGTH_SHORT).show()
                        }
                    }
                    hasProfileChanges = true
                    notifyDataSetChanged()
                    updatePreview()
                }
            }

            override fun getItemCount() = availableProfileBadges.size
        }

        rvBadges.layoutManager = androidx.recyclerview.widget.LinearLayoutManager(activity, RecyclerView.HORIZONTAL, false)
        rvBadges.adapter = adapter

        if (!isProfileIdentityLoaded) {
            lifecycleScope.launch {
                try {
                    repository.getChatIdentity(channelId, userId, token).onSuccess { response ->
                        activity.runOnUiThread {
                            val identity = response.data?.identity
                            profileSelectedColor = identity?.color ?: "#53fc18"
                            profileSelectedBadges.clear()
                            identity?.badges?.forEach { badge: ChatIdentityBadge ->
                                if (badge.active == true) badge.type?.let { profileSelectedBadges.add(it) }
                            }

                            availableProfileBadges.clear()
                            identity?.badges?.let { availableProfileBadges.addAll(it) }

                            // Populate selectable global badges from badges_v2
                            val allBadgesV2 = identity?.badgesV2
                                ?.sortedBy { it.sortOrder ?: Int.MAX_VALUE }
                                ?: emptyList()

                            if (allBadgesV2.isNotEmpty()) {
                                availableBadgesV2.clear()
                                availableBadgesV2.addAll(allBadgesV2)
                                profileSelectedBadgesV2.clear()
                                allBadgesV2.filter { it.selected == true }
                                    .mapNotNull { it.name }
                                    .forEach { profileSelectedBadgesV2.add(it) }

                                globalBadgesContainer.removeAllViews()

                                fun refreshGlobalBadgeOverlays() {
                                    for (i in 0 until globalBadgesContainer.childCount) {
                                        val frame = globalBadgesContainer.getChildAt(i) as? FrameLayout ?: continue
                                        val name = frame.tag as? String ?: continue
                                        frame.findViewById<View>(R.id.badgeSelectionOverlay)?.visibility =
                                            if (profileSelectedBadgesV2.contains(name)) View.VISIBLE else View.GONE
                                    }
                                }

                                allBadgesV2.forEach { badge ->
                                    val name = badge.name ?: return@forEach

                                    val item = activity.layoutInflater.inflate(
                                        R.layout.item_profile_badge_selection,
                                        globalBadgesContainer,
                                        false
                                    ) as FrameLayout
                                    item.tag = name

                                    val iv = item.findViewById<ImageView>(R.id.ivBadgeIcon)
                                    val overlay = item.findViewById<View>(R.id.badgeSelectionOverlay)
                                    overlay.visibility = if (profileSelectedBadgesV2.contains(name)) View.VISIBLE else View.GONE

                                    when (name) {
                                        "verified"   -> iv.setImageResource(R.drawable.ic_badge_verified)
                                        "staff"      -> iv.setImageResource(R.drawable.ic_badge_staff)
                                        "og"         -> iv.setImageResource(R.drawable.ic_badge_og)
                                        "sub_gifter" -> iv.setImageResource(
                                            dev.xacnio.kciktv.shared.ui.utils.BadgeRenderUtils
                                                .subGifterBadge(subGifterGiftCount())
                                        )
                                        "sidekick"   -> iv.setImageResource(R.drawable.ic_badge_sidekick)
                                        "bot"        -> iv.setImageResource(R.drawable.ic_badge_bot)
                                        else         -> {
                                            if (!badge.imageUrl.isNullOrEmpty()) {
                                                Glide.with(activity).load(badge.imageUrl).into(iv)
                                            }
                                        }
                                    }

                                    item.setOnClickListener {
                                        if (profileSelectedBadgesV2.contains(name)) {
                                            profileSelectedBadgesV2.remove(name)
                                        } else {
                                            val total = profileSelectedBadges.size + profileSelectedBadgesV2.size
                                            if (total < 4) {
                                                profileSelectedBadgesV2.add(name)
                                            } else {
                                                android.widget.Toast.makeText(activity, activity.getString(R.string.max_badges_reached, 4), android.widget.Toast.LENGTH_SHORT).show()
                                            }
                                        }
                                        hasProfileChanges = true
                                        refreshGlobalBadgeOverlays()
                                        updatePreview()
                                    }

                                    globalBadgesContainer.addView(item)
                                }

                                labelGlobalBadges.visibility = View.VISIBLE
                                globalBadgesContainer.visibility = View.VISIBLE
                                emptyGlobalBadges.visibility = View.GONE
                            } else {
                                labelGlobalBadges.visibility = View.VISIBLE
                                emptyGlobalBadges.visibility = View.VISIBLE
                            }

                            isProfileIdentityLoaded = true
                            adapter.notifyDataSetChanged()
                            emptyChannelBadges.visibility =
                                if (availableProfileBadges.isEmpty()) View.VISIBLE else View.GONE
                            updatePreview()
                            refreshColorGridCheckmarks()
                        }
                    }
                } catch (e: Exception) {
                    Log.e("ChatSettings", "Profile identity error: ${e.message}")
                }
            }
        } else {
            updatePreview()
        }

        if (!token.isNullOrEmpty()) {
            val cached = activity.cachedUserLevel
            if (cached != null) {
                applyLevelData(cached, profileLevelCard, profileLevelBadge, profileLevelText, profileLevelProgress, profileLevelProgressText, profileWatchTimeText)
            }

            lifecycleScope.launch {
                repository.getUserLevel(token).onSuccess { newData ->
                    activity.runOnUiThread {
                        val oldData = activity.cachedUserLevel
                        activity.cachedUserLevel = newData
                        if (oldData == null) {
                            applyLevelData(newData, profileLevelCard, profileLevelBadge, profileLevelText, profileLevelProgress, profileLevelProgressText, profileWatchTimeText)
                        } else {
                            animateLevelUpdate(oldData, newData, profileLevelCard, profileLevelBadge, profileLevelText, profileLevelProgress, profileLevelProgressText, profileWatchTimeText)
                        }
                    }
                }
            }
        }
    }

    private fun updatePreviewBadges(
        layout: LinearLayout,
        selectedTypes: List<String>,
        allBadges: List<ChatIdentityBadge>,
        selectedV2Names: List<String> = emptyList(),
        allBadgesV2: List<dev.xacnio.kciktv.shared.data.model.ChatIdentityBadgeV2> = emptyList()
    ) {
        layout.removeAllViews()
        val size = (20 * activity.resources.displayMetrics.density).toInt()
        val margin = (2 * activity.resources.displayMetrics.density).toInt()

        val entries = mutableListOf<Pair<Int, () -> Unit>>()

        allBadgesV2
            .filter { it.name != null && selectedV2Names.contains(it.name) }
            .forEach { badge ->
                entries.add(Pair(badge.sortOrder ?: Int.MAX_VALUE) {
                    val iv = ImageView(activity)
                    val params = LinearLayout.LayoutParams(size, size)
                    params.setMargins(0, 0, margin, 0)
                    iv.layoutParams = params
                    iv.scaleType = ImageView.ScaleType.FIT_CENTER
                    val drawableRes = when (badge.name) {
                        "verified"   -> R.drawable.ic_badge_verified
                        "staff"      -> R.drawable.ic_badge_staff
                        "og"         -> R.drawable.ic_badge_og
                        "sub_gifter" -> dev.xacnio.kciktv.shared.ui.utils.BadgeRenderUtils
                            .subGifterBadge(subGifterGiftCount())
                        "sidekick"   -> R.drawable.ic_badge_sidekick
                        "bot"        -> R.drawable.ic_badge_bot
                        else         -> null
                    }
                    if (drawableRes != null) {
                        iv.setImageResource(drawableRes)
                        layout.addView(iv)
                    } else if (!badge.imageUrl.isNullOrEmpty()) {
                        Glide.with(iv).load(badge.imageUrl).into(iv)
                        layout.addView(iv)
                    }
                })
            }

        selectedTypes.forEach { type ->
            val badge = allBadges.find { it.type == type }
            entries.add(Pair(badge?.sortOrder ?: Int.MAX_VALUE) {
                val iv = ImageView(activity)
                val params = LinearLayout.LayoutParams(size, size)
                params.setMargins(0, 0, margin, 0)
                iv.layoutParams = params
                val badgeIcon = getBadgeUrl(type, badge?.count)
                Glide.with(iv).load(badgeIcon).into(iv)
                layout.addView(iv)
            })
        }

        entries.sortBy { it.first }
        entries.forEach { it.second() }
    }

    /** badges_v2 carries no gift count, so recover it from the v1 badge list for the same identity. */
    private fun subGifterGiftCount(): Int? =
        availableProfileBadges.find { it.type == "sub_gifter" }?.count

    private fun getBadgeUrl(type: String?, count: Int?): Any? {
        if (type == null) return null
        return when (type) {
            "broadcaster" -> R.drawable.ic_badge_broadcaster
            "moderator" -> R.drawable.ic_badge_moderator
            "vip" -> R.drawable.ic_badge_vip
            "og" -> R.drawable.ic_badge_og
            "verified" -> R.drawable.ic_badge_verified
            "founder" -> R.drawable.ic_badge_founder
            "staff" -> R.drawable.ic_badge_staff
            // The kick.com/badges URL fallback below 404s for these.
            "sub_gifter" -> dev.xacnio.kciktv.shared.ui.utils.BadgeRenderUtils.subGifterBadge(count)
            "sidekick" -> R.drawable.ic_badge_sidekick
            "bot" -> R.drawable.ic_badge_bot
            "subscriber" -> {
                val months = count ?: 1
                chatStateManager.subscriberBadges.keys.filter { it <= months }
                    .maxOrNull()?.let { chatStateManager.subscriberBadges[it] }
                    ?: R.drawable.ic_badge_subscriber_default
            }
            else -> "https://kick.com/badges/$type/default.png"
        }
    }

    private fun saveProfileIdentity() {
        if (!hasProfileChanges) return
        val channelId = currentIdentityChannelId
        val userId = prefs.userId
        val token = prefs.authToken ?: return
        if (channelId == 0L || userId == 0L) return

        val badges = profileSelectedBadges.toList()
        val badgesV2 = profileSelectedBadgesV2.toList()
        val color = profileSelectedColor

        lifecycleScope.launch {
            try {
                repository.updateChatIdentity(channelId, userId, token, badges, badgesV2, color)
                hasProfileChanges = false
                chatStateManager.currentUserSender = chatStateManager.currentUserSender?.copy(color = color)
                Log.d("ChatSettings", "Profile identity saved successfully")
            } catch (e: Exception) {
                Log.e("ChatSettings", "Failed to save profile identity: ${e.message}")
            }
        }
    }

    private fun setupAnimationSettings(view: View) {
        val optionsContainer = view.findViewById<LinearLayout>(R.id.animationOptionsContainer)
        val textChatAnimationValue = view.findViewById<TextView>(R.id.textChatAnimationValue)

        val density = activity.resources.displayMetrics.density
        val paddingH = (16 * density).toInt()
        val paddingV = (12 * density).toInt()

        optionsContainer.removeAllViews()
        val animations = listOf(
            "none" to R.string.animation_none,
            "fade_in" to R.string.animation_fade_in,
            "slide_left" to R.string.animation_slide_left,
            "slide_right" to R.string.animation_slide_right,
            "slide_bottom" to R.string.animation_slide_bottom,
            "scale" to R.string.animation_scale,
            "typewriter" to R.string.animation_typewriter,
            "curtain" to R.string.animation_curtain,
            "flip" to R.string.animation_flip,
            "rotate" to R.string.animation_rotate,
            "zoom_out" to R.string.animation_zoom_out,
            "swing" to R.string.animation_swing
        )

        animations.forEach { (key, nameRes) ->
            val itemLayout = LinearLayout(activity).apply {
                orientation = LinearLayout.HORIZONTAL
                layoutParams = LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT)
                gravity = android.view.Gravity.CENTER_VERTICAL
                minimumHeight = (52 * density).toInt()
                setPadding(paddingH, paddingV, paddingH, paddingV)
                background = activity.getDrawable(R.drawable.bg_item_ripple)
            }

            val textView = TextView(activity).apply {
                text = activity.getString(nameRes)
                textSize = 15f
                setTextColor(if (prefs.chatMessageAnimation == key) Color.WHITE else Color.parseColor("#B3FFFFFF"))
                layoutParams = LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f)
            }

            val checkIcon = ImageView(activity).apply {
                setImageResource(R.drawable.ic_check)
                imageTintList = android.content.res.ColorStateList.valueOf(prefs.themeColor)
                layoutParams = LinearLayout.LayoutParams((20 * density).toInt(), (20 * density).toInt())
                visibility = if (prefs.chatMessageAnimation == key) View.VISIBLE else View.GONE
            }

            itemLayout.addView(textView)
            itemLayout.addView(checkIcon)

            itemLayout.setOnClickListener {
                prefs.chatMessageAnimation = key
                chatUiManager.chatAdapter.setAnimationType(key)
                textChatAnimationValue.text = getChatAnimationValue()

                for (i in 0 until optionsContainer.childCount) {
                    val child = optionsContainer.getChildAt(i) as LinearLayout
                    child.getChildAt(1).visibility = View.GONE
                    (child.getChildAt(0) as TextView).setTextColor(Color.parseColor("#B3FFFFFF"))
                }
                checkIcon.visibility = View.VISIBLE
                textView.setTextColor(Color.WHITE)
            }

            optionsContainer.addView(itemLayout)
        }
    }

    private fun setupBatterySettings(view: View) {
        val themeColor = prefs.themeColor
        val themeColorStateList = android.content.res.ColorStateList(
            arrayOf(intArrayOf(android.R.attr.state_checked), intArrayOf()),
            intArrayOf(themeColor, 0xFF333333.toInt())
        )
        val thumbColorStateList = android.content.res.ColorStateList(
            arrayOf(intArrayOf(android.R.attr.state_checked), intArrayOf()),
            intArrayOf(themeColor, 0xFFFFFFFF.toInt())
        )

        val switchMaster = view.findViewById<SwitchCompat>(R.id.switchLowBatteryMode)
        val switchBadges = view.findViewById<SwitchCompat>(R.id.switchAnimatedBadges)
        val switchChatEmotes = view.findViewById<SwitchCompat>(R.id.switchAnimatedChatEmotes)
        val switchQuickPanel = view.findViewById<SwitchCompat>(R.id.switchAnimatedQuickPanel)
        val switchLimitQuality = view.findViewById<SwitchCompat>(R.id.switchEffectLimitQuality)
        val switchSlowTimers = view.findViewById<SwitchCompat>(R.id.switchEffectSlowTimers)
        val switchShimmer = view.findViewById<SwitchCompat>(R.id.switchEffectShimmer)
        val switchPauseChatPip = view.findViewById<SwitchCompat>(R.id.switchEffectPauseChatPip)
        val fpsOptions = view.findViewById<LinearLayout>(R.id.batteryFpsOptions)
        val refreshOptions = view.findViewById<LinearLayout>(R.id.batteryRefreshOptions)

        listOf(
            switchMaster, switchBadges, switchChatEmotes, switchQuickPanel,
            switchLimitQuality, switchSlowTimers, switchShimmer, switchPauseChatPip
        ).forEach {
            it.trackTintList = themeColorStateList
            it.thumbTintList = thumbColorStateList
        }

        switchMaster.isChecked = prefs.lowBatteryModeEnabled
        switchBadges.isChecked = prefs.subscriberBadgesAnimated
        switchChatEmotes.isChecked = prefs.chatEmotesAnimated
        switchQuickPanel.isChecked = prefs.quickPanelEmotesAnimated
        switchLimitQuality.isChecked = prefs.batterySaverLimitQuality
        switchSlowTimers.isChecked = prefs.batterySaverSlowTimers
        switchShimmer.isChecked = prefs.batterySaverDisableShimmer
        switchPauseChatPip.isChecked = prefs.batterySaverPauseChatInPip

        // Sub-settings only apply while the Battery Saver master is on; FPS/refresh stay adjustable.
        val masterGated = listOf(
            switchBadges, switchChatEmotes,
            switchLimitQuality, switchSlowTimers, switchShimmer, switchPauseChatPip
        )
        fun updateSubTogglesEnabled() {
            val masterOn = switchMaster.isChecked
            masterGated.forEach { sw ->
                sw.isEnabled = masterOn
                (sw.parent as? View)?.alpha = if (masterOn) 1f else 0.4f
            }
            // The quick bar shares the animation master with chat emotes, so it needs both on.
            val quickEnabled = masterOn && switchChatEmotes.isChecked
            switchQuickPanel.isEnabled = quickEnabled
            (switchQuickPanel.parent as? View)?.alpha = if (quickEnabled) 1f else 0.4f
        }
        updateSubTogglesEnabled()

        val density = activity.resources.displayMetrics.density

        // Kick green for selected, yellow for default, grey for unselected.
        val kickGreen = Color.parseColor("#53FC18")
        val defaultYellow = Color.parseColor("#FFD700")
        val chipNormal = Color.parseColor("#AAAAAA")

        // fillColor: solid (selected); strokeColor: bordered (default); neither: bg_ripple_rounded.
        fun makeChipBg(fillColor: Int? = null, strokeColor: Int? = null): android.graphics.drawable.Drawable {
            return if (fillColor != null || strokeColor != null) {
                android.graphics.drawable.GradientDrawable().apply {
                    shape = android.graphics.drawable.GradientDrawable.RECTANGLE
                    cornerRadius = (20 * density)
                    if (fillColor != null) setColor(fillColor)
                    else setColor(android.graphics.Color.TRANSPARENT)
                    if (strokeColor != null) setStroke((2 * density).toInt(), strokeColor)
                }
            } else {
                activity.getDrawable(R.drawable.bg_ripple_rounded)!!
            }
        }

        val fpsDef = 30
        // FPS: independent of the master; applies whenever emotes animate.
        val fpsValues = listOf("15" to 15, "30" to 30, "60" to 60)
        fun renderFpsChips() {
            fpsOptions.removeAllViews()
            val cur = prefs.chatEmoteFps
            fpsValues.forEach { (label, value) ->
                val selected = value == cur
                val isDefault = value == fpsDef && !selected
                val chipBgColor: Int? = when {
                    selected  -> kickGreen
                    else      -> null
                }
                val chipStroke: Int? = when {
                    isDefault -> defaultYellow
                    else      -> null
                }
                val textColor = when {
                    selected  -> Color.BLACK          // solid green chip — dark text
                    isDefault -> defaultYellow        // yellow border chip — yellow text
                    else      -> chipNormal
                }
                val chip = TextView(activity).apply {
                    text = label
                    textSize = 13f
                    setTextColor(textColor)
                    setPadding((14 * density).toInt(), (6 * density).toInt(), (14 * density).toInt(), (6 * density).toInt())
                    val lp = LinearLayout.LayoutParams(
                        LinearLayout.LayoutParams.WRAP_CONTENT,
                        LinearLayout.LayoutParams.WRAP_CONTENT
                    )
                    lp.marginStart = (6 * density).toInt()
                    layoutParams = lp
                    background = makeChipBg(fillColor = chipBgColor, strokeColor = chipStroke)
                    setOnClickListener {
                        prefs.chatEmoteFps = value
                        dev.xacnio.kciktv.shared.ui.utils.EmoteManager.setChatEmoteFps(value)
                        renderFpsChips()
                    }
                }
                fpsOptions.addView(chip)
            }
        }
        renderFpsChips()

        // Chat refresh rate: independent of the master, applied live. With slow timers on, the
        // 1500 ms option is locked (red).
        val refreshDef = 1500L
        val refreshValues = listOf("100" to 100L, "200" to 200L, "500" to 500L, "1000" to 1000L, "1500" to 1500L)
        fun renderRefreshChips() {
            refreshOptions.removeAllViews()
            val cur = prefs.chatRefreshRate
            val slowOn = prefs.lowBatteryModeEnabled && prefs.batterySaverSlowTimers
            refreshValues.forEach { (label, value) ->
                val isLocked1500 = value == 1500L && slowOn
                val selected = value == cur && !isLocked1500
                val isDefault = value == refreshDef && !selected && !isLocked1500
                val chipBgColor: Int? = when {
                    isLocked1500 -> Color.parseColor("#E53935") // red — locked by slow timers
                    selected     -> kickGreen
                    else         -> null
                }
                val chipStroke: Int? = when {
                    isDefault -> defaultYellow
                    else      -> null
                }
                val textColor = when {
                    isLocked1500 -> Color.WHITE    // red solid chip — white text
                    selected     -> Color.BLACK    // green solid chip — dark text
                    isDefault    -> defaultYellow  // yellow border chip — yellow text
                    else         -> chipNormal
                }
                val chip = TextView(activity).apply {
                    text = label
                    textSize = 13f
                    setTextColor(textColor)
                    setPadding((14 * density).toInt(), (6 * density).toInt(), (14 * density).toInt(), (6 * density).toInt())
                    val lp = LinearLayout.LayoutParams(
                        LinearLayout.LayoutParams.WRAP_CONTENT,
                        LinearLayout.LayoutParams.WRAP_CONTENT
                    )
                    lp.marginStart = (6 * density).toInt()
                    layoutParams = lp
                    background = makeChipBg(fillColor = chipBgColor, strokeColor = chipStroke)
                    setOnClickListener {
                        if (isLocked1500) {
                            android.widget.Toast.makeText(
                                activity,
                                activity.getString(R.string.battery_refresh_locked_by_slow_timers),
                                android.widget.Toast.LENGTH_SHORT
                            ).show()
                            return@setOnClickListener
                        }
                        prefs.chatRefreshRate = value
                        chatUiManager.stopFlushing()
                        chatUiManager.startFlushing()
                        renderRefreshChips()
                    }
                }
                refreshOptions.addView(chip)
            }
        }
        renderRefreshChips()

        switchBadges.setOnCheckedChangeListener { _, isChecked ->
            prefs.subscriberBadgesAnimated = isChecked
            dev.xacnio.kciktv.shared.ui.utils.EmoteManager.setBadgesAnimated(isChecked)
        }

        switchChatEmotes.setOnCheckedChangeListener { _, isChecked ->
            prefs.chatEmotesAnimated = isChecked
            dev.xacnio.kciktv.shared.ui.utils.EmoteManager.setChatEmotesAnimated(isChecked)
            // Linked: the quick bar can't animate without chat emotes (shared master), so
            // turning chat emotes off also turns the quick bar off. Its listener applies it.
            if (!isChecked && switchQuickPanel.isChecked) {
                switchQuickPanel.isChecked = false
            }
            updateSubTogglesEnabled()
        }

        switchQuickPanel.setOnCheckedChangeListener { _, isChecked ->
            prefs.quickPanelEmotesAnimated = isChecked
            dev.xacnio.kciktv.shared.ui.utils.EmoteManager.quickPanelEmotesAnimated = isChecked
            // Rebind the quick bar so emotes switch between animated (shared) and static.
            activity.quickEmoteBarManager.updateQuickEmoteBar()
        }

        switchLimitQuality.setOnCheckedChangeListener { _, isChecked ->
            prefs.batterySaverLimitQuality = isChecked
            activity.playerManager.checkAndApplyQualityLimit()
        }

        switchSlowTimers.setOnCheckedChangeListener { _, isChecked ->
            prefs.batterySaverSlowTimers = isChecked
            chatUiManager.stopFlushing()
            chatUiManager.startFlushing()
        }

        switchShimmer.setOnCheckedChangeListener { _, isChecked ->
            prefs.batterySaverDisableShimmer = isChecked
            dev.xacnio.kciktv.shared.ui.utils.EmoteManager.shimmerDisabled =
                prefs.lowBatteryModeEnabled && isChecked
        }

        switchPauseChatPip.setOnCheckedChangeListener { _, isChecked ->
            prefs.batterySaverPauseChatInPip = isChecked
        }

        switchMaster.setOnCheckedChangeListener { _, isChecked ->
            prefs.lowBatteryModeEnabled = isChecked
            chatUiManager.stopFlushing()
            chatUiManager.startFlushing()
            activity.playerManager.checkAndApplyQualityLimit()
            dev.xacnio.kciktv.shared.ui.utils.EmoteManager.applyBatterySettings(
                masterEnabled = isChecked,
                chatEmotes = prefs.chatEmotesAnimated,
                badges = prefs.subscriberBadgesAnimated,
                quickPanel = prefs.quickPanelEmotesAnimated,
                chatEmoteFps = prefs.chatEmoteFps
            )
            dev.xacnio.kciktv.shared.ui.utils.EmoteManager.shimmerDisabled =
                isChecked && prefs.batterySaverDisableShimmer
            updateSubTogglesEnabled()
            activity.quickEmoteBarManager.updateQuickEmoteBar()
        }
    }

    private fun getChatAnimationValue(): String {
        return when (prefs.chatMessageAnimation) {
            "none" -> activity.getString(R.string.animation_none)
            "fade_in" -> activity.getString(R.string.animation_fade_in)
            "slide_left" -> activity.getString(R.string.animation_slide_left)
            "slide_right" -> activity.getString(R.string.animation_slide_right)
            "slide_bottom" -> activity.getString(R.string.animation_slide_bottom)
            "scale" -> activity.getString(R.string.animation_scale)
            "typewriter" -> activity.getString(R.string.animation_typewriter)
            "curtain" -> activity.getString(R.string.animation_curtain)
            "flip" -> activity.getString(R.string.animation_flip)
            "rotate" -> activity.getString(R.string.animation_rotate)
            "zoom_out" -> activity.getString(R.string.animation_zoom_out)
            "swing" -> activity.getString(R.string.animation_swing)
            else -> activity.getString(R.string.animation_none)
        }
    }

    private fun formatWatchTime(totalXp: Int, xpToNextLevel: Int): String {
        val watchedMinutes = totalXp / 2
        val wHours = watchedMinutes / 60
        val wMins = watchedMinutes % 60
        val watchedStr = if (wHours > 0)
            activity.getString(R.string.watch_time_hours_minutes, wHours, wMins)
        else
            activity.getString(R.string.watch_time_minutes, watchedMinutes)

        val remainingMinutes = xpToNextLevel / 2
        val rHours = remainingMinutes / 60
        val rMins = remainingMinutes % 60
        val remainingStr = if (rHours > 0)
            activity.getString(R.string.time_to_level_up_hours_minutes, rHours, rMins)
        else
            activity.getString(R.string.time_to_level_up_minutes, remainingMinutes)

        return "$watchedStr  •  $remainingStr"
    }

    private fun applyLevelData(
        data: UserLevelData,
        levelCard: View,
        badgeView: ImageView,
        levelText: TextView,
        progressBar: ProgressBar,
        progressText: TextView,
        watchTimeText: TextView
    ) {
        levelText.text = activity.getString(R.string.level_format, data.level)
        progressBar.progress = data.progressPercent
        progressText.text = activity.getString(
            R.string.xp_progress_format,
            data.progressXp,
            data.progressXp + data.xpToNextLevel
        )
        watchTimeText.text = formatWatchTime(data.totalXp, data.xpToNextLevel)
        val badgeUrl = data.badge?.imageUrl
        if (!badgeUrl.isNullOrEmpty()) {
            Glide.with(activity).load(badgeUrl).into(badgeView)
        }
        levelCard.visibility = View.VISIBLE
    }

    private fun animateLevelUpdate(
        oldData: UserLevelData,
        newData: UserLevelData,
        levelCard: View,
        badgeView: ImageView,
        levelText: TextView,
        progressBar: ProgressBar,
        progressText: TextView,
        watchTimeText: TextView
    ) {
        levelCard.visibility = View.VISIBLE
        val leveledUp = newData.level > oldData.level

        val badgeUrl = newData.badge?.imageUrl
        if (!badgeUrl.isNullOrEmpty() && badgeUrl != oldData.badge?.imageUrl) {
            Glide.with(activity).load(badgeUrl).into(badgeView)
        }

        progressText.text = activity.getString(
            R.string.xp_progress_format,
            newData.progressXp,
            newData.progressXp + newData.xpToNextLevel
        )
        watchTimeText.text = formatWatchTime(newData.totalXp, newData.xpToNextLevel)

        if (leveledUp) {
            levelText.text = activity.getString(R.string.level_format, newData.level)

            ValueAnimator.ofInt(oldData.progressPercent, 100).apply {
                duration = 400
                interpolator = DecelerateInterpolator()
                addUpdateListener { progressBar.progress = it.animatedValue as Int }
                addListener(object : AnimatorListenerAdapter() {
                    override fun onAnimationEnd(animation: android.animation.Animator) {
                        progressBar.progress = 0
                        ValueAnimator.ofInt(0, newData.progressPercent).apply {
                            duration = 600
                            interpolator = DecelerateInterpolator()
                            addUpdateListener { progressBar.progress = it.animatedValue as Int }
                            start()
                        }
                    }
                })
                start()
            }

            levelText.animate().scaleX(1.35f).scaleY(1.35f).setDuration(200).withEndAction {
                levelText.animate().scaleX(1f).scaleY(1f).setDuration(200).start()
            }.start()
            badgeView.animate().scaleX(1.25f).scaleY(1.25f).setDuration(200).withEndAction {
                badgeView.animate().scaleX(1f).scaleY(1f).setDuration(200).start()
            }.start()
        } else {
            levelText.text = activity.getString(R.string.level_format, newData.level)

            ValueAnimator.ofInt(oldData.progressPercent, newData.progressPercent).apply {
                duration = 600
                interpolator = DecelerateInterpolator()
                addUpdateListener { progressBar.progress = it.animatedValue as Int }
                start()
            }
        }
    }

    private class ProfileBadgeViewHolder(view: View) : RecyclerView.ViewHolder(view)
}
