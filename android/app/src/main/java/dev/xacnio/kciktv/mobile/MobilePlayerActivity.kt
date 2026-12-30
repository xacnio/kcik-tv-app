package dev.xacnio.kciktv.mobile

import android.annotation.SuppressLint
import android.content.Context
import android.content.Intent
import android.content.pm.ActivityInfo
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.util.Log
import android.view.View
import android.view.WindowManager
import android.view.inputmethod.EditorInfo
import android.widget.AdapterView
import android.widget.ArrayAdapter
import android.widget.Toast
import dev.xacnio.kciktv.shared.util.TimeUtils
import dev.xacnio.kciktv.shared.util.DateParseUtils
import dev.xacnio.kciktv.shared.util.FormatUtils
import dev.xacnio.kciktv.shared.util.Constants
import dev.xacnio.kciktv.shared.util.dpToPx
import dev.xacnio.kciktv.shared.data.util.PreloadCache
import android.widget.FrameLayout
import android.widget.TextView
import android.widget.LinearLayout
import android.widget.ImageView
import android.widget.GridLayout
import android.widget.Button
import android.widget.ProgressBar
import androidx.appcompat.app.AlertDialog
import com.google.android.material.bottomsheet.BottomSheetDialog
import androidx.recyclerview.widget.GridLayoutManager
import androidx.recyclerview.widget.RecyclerView
import android.view.ViewGroup
import android.webkit.JavascriptInterface
import androidx.annotation.RequiresApi
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.IntentFilter
import android.content.res.Configuration
import android.content.res.ColorStateList
import android.graphics.Bitmap
import android.graphics.Color
import android.app.NotificationChannel
import android.app.NotificationManager
import android.os.Build
import android.support.v4.media.session.MediaSessionCompat
import android.support.v4.media.session.PlaybackStateCompat
import android.support.v4.media.MediaMetadataCompat
import androidx.media.app.NotificationCompat as MediaNotificationCompat
import androidx.fragment.app.FragmentActivity
import androidx.lifecycle.lifecycleScope
import dev.xacnio.kciktv.mobile.ui.following.FollowingManager
import androidx.recyclerview.widget.LinearLayoutManager

import com.amazonaws.ivs.player.Player

import okhttp3.MediaType.Companion.toMediaType
import okhttp3.RequestBody.Companion.toRequestBody
import com.amazonaws.ivs.player.Quality
import com.bumptech.glide.Glide
import com.google.android.material.bottomsheet.BottomSheetBehavior
import dev.xacnio.kciktv.shared.ui.chat.ChatRulesManager
import dev.xacnio.kciktv.mobile.ui.chat.ChatStateManager
import dev.xacnio.kciktv.mobile.ui.chat.ChatUiManager
import dev.xacnio.kciktv.mobile.ui.chat.MentionsManager
import dev.xacnio.kciktv.shared.data.model.ChannelItem
import dev.xacnio.kciktv.shared.data.model.ChatMessage
import dev.xacnio.kciktv.shared.data.model.ChatSender
import dev.xacnio.kciktv.shared.data.model.Emote
import dev.xacnio.kciktv.shared.data.model.EmoteCategory
import dev.xacnio.kciktv.shared.data.model.BanItem
import dev.xacnio.kciktv.shared.data.model.PinnedGift
import dev.xacnio.kciktv.mobile.ui.clip.ClipManager
import dev.xacnio.kciktv.mobile.ui.chat.OverlayManager
import dev.xacnio.kciktv.mobile.ui.chat.ModActionsManager
import dev.xacnio.kciktv.mobile.ui.chat.ChatSettingsSheetManager
import dev.xacnio.kciktv.shared.data.repository.ChannelRepository
import dev.xacnio.kciktv.shared.data.model.ChannelVideo
import dev.xacnio.kciktv.shared.data.model.ChatHistoryResponse
import dev.xacnio.kciktv.shared.data.model.ChatIdentityResponse
import dev.xacnio.kciktv.shared.data.model.ChatIdentityBadge
import dev.xacnio.kciktv.shared.data.model.ChannelClip
import dev.xacnio.kciktv.shared.data.model.ChannelClipsResponse
import dev.xacnio.kciktv.shared.data.prefs.AppPreferences
import dev.xacnio.kciktv.databinding.ActivityMobilePlayerBinding
import dev.xacnio.kciktv.shared.ui.adapter.ChatAdapter
import dev.xacnio.kciktv.shared.ui.adapter.MobileChannelAdapter
import dev.xacnio.kciktv.shared.ui.adapter.UserHistoryAdapter
import dev.xacnio.kciktv.shared.util.ShimmerDrawable
import kotlinx.coroutines.launch
import androidx.core.view.WindowInsetsControllerCompat
import androidx.core.view.WindowInsetsCompat
import androidx.constraintlayout.widget.ConstraintLayout
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.NotificationCompat
import android.app.PictureInPictureParams
import android.util.Rational
import kotlinx.coroutines.async
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.coroutines.Deferred
import com.bumptech.glide.load.resource.bitmap.CenterCrop
import androidx.core.view.ViewCompat
import androidx.core.view.isVisible
import androidx.core.graphics.toColorInt
import androidx.core.net.toUri
import com.bumptech.glide.request.target.CustomTarget
import com.bumptech.glide.request.transition.Transition
import android.graphics.drawable.Drawable

import android.net.ConnectivityManager
import android.net.NetworkCapabilities

import dev.xacnio.kciktv.shared.analytics.AnalyticsManager
import dev.xacnio.kciktv.mobile.ui.account.AccountPopupManager
import dev.xacnio.kciktv.mobile.ui.auth.AuthManager
import dev.xacnio.kciktv.mobile.ui.browse.BrowseClipsManager
import dev.xacnio.kciktv.mobile.ui.browse.BrowseManager
import dev.xacnio.kciktv.mobile.ui.channel.ChannelLoadManager
import dev.xacnio.kciktv.mobile.ui.channel.ChannelProfileManager
import dev.xacnio.kciktv.mobile.ui.channel.ChannelUiManager
import dev.xacnio.kciktv.mobile.ui.feed.ClipFeedManager
import dev.xacnio.kciktv.mobile.ui.feed.StreamFeedManager
import dev.xacnio.kciktv.mobile.ui.filter.LanguageFilterManager
import dev.xacnio.kciktv.mobile.ui.home.HomeScreenManager
import dev.xacnio.kciktv.mobile.ui.search.SearchUiManager
import dev.xacnio.kciktv.mobile.ui.settings.SettingsPanelManager
import dev.xacnio.kciktv.mobile.ui.settings.WhatsNewSheetManager
import dev.xacnio.kciktv.mobile.ui.sheet.BottomSheetManager
import dev.xacnio.kciktv.mobile.ui.sheet.MessageActionsSheetManager
import dev.xacnio.kciktv.mobile.ui.sheet.UserActionsSheetManager
import dev.xacnio.kciktv.shared.data.api.RetrofitClient
import dev.xacnio.kciktv.shared.data.model.ChannelDetailResponse
import dev.xacnio.kciktv.shared.data.model.TopCategory
import dev.xacnio.kciktv.shared.data.repository.UpdateRepository
import dev.xacnio.kciktv.shared.ui.adapter.SearchResultAdapter
import dev.xacnio.kciktv.mobile.ui.chat.ChatConnectionManager
import dev.xacnio.kciktv.mobile.ui.chat.ChatIdentityManager
import dev.xacnio.kciktv.mobile.ui.chat.ChatInputStateManager
import dev.xacnio.kciktv.mobile.ui.chat.ChatModerationManager
import dev.xacnio.kciktv.mobile.ui.chat.ChatReplyManager
import dev.xacnio.kciktv.mobile.ui.chat.ChatSystemMessageManager
import dev.xacnio.kciktv.shared.ui.chat.EmoteComboManager
import dev.xacnio.kciktv.mobile.ui.chat.EmotePanelManager
import dev.xacnio.kciktv.shared.ui.chat.FloatingEmoteManager
import dev.xacnio.kciktv.mobile.ui.chat.PollTimerManager
import dev.xacnio.kciktv.mobile.ui.chat.QuickEmoteBarManager
import dev.xacnio.kciktv.mobile.ui.player.CustomEqDialogManager
import dev.xacnio.kciktv.mobile.ui.player.FullscreenManager
import dev.xacnio.kciktv.mobile.ui.player.FullscreenToggleManager
import dev.xacnio.kciktv.mobile.ui.player.InfoPanelManager
import dev.xacnio.kciktv.mobile.ui.player.LiveDvrManager
import dev.xacnio.kciktv.mobile.ui.player.LoyaltyPointsManager
import dev.xacnio.kciktv.shared.ui.player.MediaSessionHelper
import dev.xacnio.kciktv.mobile.ui.player.MediaSessionManager
import dev.xacnio.kciktv.mobile.ui.player.MiniPlayerManager
import dev.xacnio.kciktv.mobile.ui.player.MobilePlayerBroadcastManager
import dev.xacnio.kciktv.mobile.ui.player.MobilePlayerListener
import dev.xacnio.kciktv.mobile.ui.player.PipManager
import dev.xacnio.kciktv.mobile.ui.player.PipStateManager
import dev.xacnio.kciktv.mobile.ui.player.PlaybackControlManager
import dev.xacnio.kciktv.mobile.ui.player.PlaybackNotificationManager
import dev.xacnio.kciktv.mobile.ui.player.PlaybackStatusManager
import dev.xacnio.kciktv.mobile.ui.player.PlayerControlsManager
import dev.xacnio.kciktv.mobile.ui.player.PlayerGestureManager
import dev.xacnio.kciktv.mobile.ui.player.PlayerManager
import dev.xacnio.kciktv.mobile.ui.player.PlayerStatsSheetManager
import dev.xacnio.kciktv.mobile.ui.player.ScreenshotManager
import dev.xacnio.kciktv.mobile.ui.player.VideoSettingsDialogManager
import dev.xacnio.kciktv.mobile.ui.player.ViewerCountManager
import dev.xacnio.kciktv.mobile.ui.player.VodManager
import dev.xacnio.kciktv.mobile.ui.player.WebViewManager
import dev.xacnio.kciktv.mobile.ui.session.ChannelSessionManager
import dev.xacnio.kciktv.mobile.ui.state.LoadingStateManager
import dev.xacnio.kciktv.mobile.ui.chat.ChatEventHandler
import dev.xacnio.kciktv.mobile.ui.player.OverlayControlManager
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.BuildConfig

/** Portrait-first phone UI: player on top, chat below, landscape fullscreen. */
class MobilePlayerActivity : FragmentActivity() {

    // Search is absent on purpose: it's an overlay above any screen, never a screen itself.
    enum class AppScreen {
        HOME,
        BROWSE,
        CATEGORY_DETAILS,
        FOLLOWING,
        CHATS,
        CHANNEL_PROFILE,
        STREAM_FEED,
        CLIP_FEED,
        COLLECTIBLES,
        DROPS,
        REWARDS_HUB
    }

    internal lateinit var binding: ActivityMobilePlayerBinding
    internal lateinit var prefs: AppPreferences
    internal val repository = ChannelRepository()
    private val updateRepository = dev.xacnio.kciktv.shared.data.repository.UpdateRepository()
    internal var currentAppTypeface: android.graphics.Typeface? = null
    
    internal val analytics: AnalyticsManager by lazy { AnalyticsManager.getInstance(this) }

    internal lateinit var playerManager: dev.xacnio.kciktv.mobile.ui.player.PlayerManager
    internal var ivsPlayer: Player?
        get() = if (::playerManager.isInitialized) playerManager.ivsPlayer else null
        set(value) { if (::playerManager.isInitialized) playerManager.ivsPlayer = value }

    internal var isMuted = false
    private var manualMaxQuality: Quality?
        get() = if (::playerManager.isInitialized) playerManager.manualMaxQuality else null
        set(value) { if (::playerManager.isInitialized) playerManager.manualMaxQuality = value }
    internal var userSelectedQualityLimit: Quality?
        get() = if (::playerManager.isInitialized) playerManager.userSelectedQualityLimit else null
        set(value) { if (::playerManager.isInitialized) playerManager.userSelectedQualityLimit = value }

    internal var dvrPlaybackUrl: String? = null
    internal var dvrVideoUuid: String? = null
    internal var currentVodTitle: String? = null
    internal var currentDvrTitle: String? = null
    private var forcedQualityLimit: String?
        get() = if (::playerManager.isInitialized) playerManager.forcedQualityLimit else null
        set(value) { if (::playerManager.isInitialized) playerManager.forcedQualityLimit = value }

    internal lateinit var chatEventHandler: dev.xacnio.kciktv.mobile.ui.chat.ChatEventHandler
    internal lateinit var chatConnectionManager: dev.xacnio.kciktv.mobile.ui.chat.ChatConnectionManager
    private var currentChatroomId: Long? = null
    internal val sentMessageRefs = java.util.Collections.synchronizedList(mutableListOf<String>())
    private var currentUserSender: dev.xacnio.kciktv.shared.data.model.ChatSender?
        get() = chatStateManager.currentUserSender
        set(value) { chatStateManager.currentUserSender = value }
    internal var currentChatErrorMessage: String? = null // survives PiP
    internal var isChatPausedForLowBattery = false
    internal var chatWasDisconnected = false
    private var keepingChatAliveInBackground = false

    internal var allChannels = mutableListOf<ChannelItem>()
    internal var currentChannel: ChannelItem? = null
    internal val chatAdapter get() = chatUiManager.chatAdapter
    internal var currentChannelIndex = -1
    internal val isFullscreen: Boolean
        get() = if (::fullscreenManager.isInitialized) fullscreenManager.isFullscreen else false
    internal lateinit var chatUiManager: dev.xacnio.kciktv.mobile.ui.chat.ChatUiManager
    internal lateinit var clipManager: dev.xacnio.kciktv.mobile.ui.clip.ClipManager
    internal lateinit var channelProfileManager: dev.xacnio.kciktv.mobile.ui.channel.ChannelProfileManager
    internal lateinit var followingManager: FollowingManager
    internal lateinit var browseManager: dev.xacnio.kciktv.mobile.ui.browse.BrowseManager
    internal lateinit var browseClipsManager: dev.xacnio.kciktv.mobile.ui.browse.BrowseClipsManager
    internal lateinit var homeScreenManager: dev.xacnio.kciktv.mobile.ui.home.HomeScreenManager
    internal lateinit var searchUiManager: dev.xacnio.kciktv.mobile.ui.search.SearchUiManager
    internal lateinit var miniPlayerManager: dev.xacnio.kciktv.mobile.ui.player.MiniPlayerManager
    internal lateinit var dragToMiniPlayerManager: dev.xacnio.kciktv.mobile.ui.player.DragToMiniPlayerManager
    internal lateinit var streamFeedManager: dev.xacnio.kciktv.mobile.ui.feed.StreamFeedManager
    internal lateinit var clipFeedManager: dev.xacnio.kciktv.mobile.ui.feed.ClipFeedManager
    internal lateinit var vodManager: dev.xacnio.kciktv.mobile.ui.player.VodManager
    internal lateinit var overlayManager: dev.xacnio.kciktv.mobile.ui.chat.OverlayManager
    internal lateinit var emoteComboManager: dev.xacnio.kciktv.shared.ui.chat.EmoteComboManager
    internal lateinit var floatingEmoteManager: dev.xacnio.kciktv.shared.ui.chat.FloatingEmoteManager
    internal lateinit var quickEmoteBarManager: dev.xacnio.kciktv.mobile.ui.chat.QuickEmoteBarManager
    internal lateinit var chatModerationManager: dev.xacnio.kciktv.mobile.ui.chat.ChatModerationManager
    internal lateinit var settingsPanelManager: dev.xacnio.kciktv.mobile.ui.settings.SettingsPanelManager
    internal lateinit var emotePanelManager: dev.xacnio.kciktv.mobile.ui.chat.EmotePanelManager
    internal lateinit var chatIdentityManager: dev.xacnio.kciktv.mobile.ui.chat.ChatIdentityManager
    internal lateinit var authManager: dev.xacnio.kciktv.mobile.ui.auth.AuthManager
    internal lateinit var screenshotManager: dev.xacnio.kciktv.mobile.ui.player.ScreenshotManager
    internal lateinit var customEqDialogManager: dev.xacnio.kciktv.mobile.ui.player.CustomEqDialogManager
    internal lateinit var fullscreenManager: dev.xacnio.kciktv.mobile.ui.player.FullscreenManager
    internal lateinit var videoSettingsDialogManager: dev.xacnio.kciktv.mobile.ui.player.VideoSettingsDialogManager
    internal lateinit var playerStatsSheetManager: dev.xacnio.kciktv.mobile.ui.player.PlayerStatsSheetManager
    internal lateinit var loyaltyPointsManager: dev.xacnio.kciktv.mobile.ui.player.LoyaltyPointsManager
    internal lateinit var webViewManager: dev.xacnio.kciktv.mobile.ui.player.WebViewManager
    internal lateinit var dailyRewardManager: dev.xacnio.kciktv.mobile.ui.reward.DailyRewardManager
    internal lateinit var collectiblesManager: dev.xacnio.kciktv.mobile.ui.collectibles.CollectiblesManager
    internal lateinit var rewardsHubManager: dev.xacnio.kciktv.mobile.ui.rewards.RewardsHubManager
    internal lateinit var dropsManager: dev.xacnio.kciktv.mobile.ui.drops.DropsManager
    // A flip means the auth WebView's KPSDK session was set up for another identity;
    // see WebViewManager.resetForAuthStateChange.
    private var lastKnownLoggedIn: Boolean = false
    private var lastKnownActiveAccountId: Long = 0L
    internal var isHomeScreenVisible = true
    internal val isSettingsVisible: Boolean
        get() = if (::settingsPanelManager.isInitialized) settingsPanelManager.isSettingsVisible else false
    internal var isErrorStateActive = false
    internal var showFullViewerCount = false
    internal var cachedUserLevel: dev.xacnio.kciktv.shared.data.model.UserLevelData? = null
    internal var cachedStreakDays: Int? = null
    internal val chatStateManager: dev.xacnio.kciktv.mobile.ui.chat.ChatStateManager by lazy {
        dev.xacnio.kciktv.mobile.ui.chat.ChatStateManager(this, prefs)
    }
    internal val chatRulesManager: dev.xacnio.kciktv.shared.ui.chat.ChatRulesManager by lazy {
        dev.xacnio.kciktv.shared.ui.chat.ChatRulesManager(this, binding.bottomSheetCoordinator, lifecycleScope, repository, prefs)
    }
    internal val broadcastManager: dev.xacnio.kciktv.mobile.ui.player.MobilePlayerBroadcastManager by lazy {
        dev.xacnio.kciktv.mobile.ui.player.MobilePlayerBroadcastManager(this)
    }
    internal val chatInputStateManager: dev.xacnio.kciktv.mobile.ui.chat.ChatInputStateManager by lazy {
        dev.xacnio.kciktv.mobile.ui.chat.ChatInputStateManager(this)
    }
    internal val playerGestureManager: dev.xacnio.kciktv.mobile.ui.player.PlayerGestureManager by lazy {
        dev.xacnio.kciktv.mobile.ui.player.PlayerGestureManager(this)
    }

    internal val playbackControlManager: dev.xacnio.kciktv.mobile.ui.player.PlaybackControlManager by lazy {
        dev.xacnio.kciktv.mobile.ui.player.PlaybackControlManager(this, binding, mainHandler)
    }

    internal var miniPlayerTranslationX = 0f
    internal var miniPlayerTranslationY = 0f
    internal var currentLoyaltyPoints: Int
        get() = if (::loyaltyPointsManager.isInitialized) loyaltyPointsManager.currentLoyaltyPoints else 0
        set(value) { if (::loyaltyPointsManager.isInitialized) loyaltyPointsManager.currentLoyaltyPoints = value }

    internal var nextCursor: String? = null
    internal var isLoadingMore = false

    private var bottomNavIsVisible = true
    private var bottomNavScrollListenerAttached = false
    private var bottomNavLastScrollY = 0

    // Height + its own bottom margin, so the translated container fully clears the screen edge.
    private fun bottomNavOffscreenOffset(): Float {
        val container = binding.bottomNavContainer
        val bottomMargin = (container.layoutParams as? ConstraintLayout.LayoutParams)?.bottomMargin ?: 0
        val height = container.height.coerceAtLeast(56.dpToPx(resources))
        val buffer = 16.dpToPx(resources)
        return (height + bottomMargin + buffer).toFloat()
    }

    internal var currentIsFollowing = false
    internal var isSubscribedToCurrentChannel = false
    internal var isSubscriptionEnabled = true
    internal var isModeratorOrOwner = false
    internal var isChannelOwner = false // Can always change title/category even offline
    internal var isBannedFromCurrentChannel = false
    internal var isCheckingBanStatus = false
    internal var lastMessageSentMillis: Long
        get() = chatStateManager.lastMessageSentMillis
        set(value) { chatStateManager.lastMessageSentMillis = value }
    internal var isPermanentBan = false
    internal var timeoutExpirationMillis: Long = 0
    
    internal var previousScreenId: Int = R.id.homeScreenContainer
    
    internal var currentScreen: AppScreen = AppScreen.HOME
    internal var screenBeforePlayer: AppScreen = AppScreen.HOME

    fun setCurrentScreen(screen: AppScreen) {
        val navVisibility = when (screen) {
            AppScreen.HOME,
            AppScreen.BROWSE,
            AppScreen.FOLLOWING,
            AppScreen.CHATS -> View.VISIBLE
            else -> View.GONE
        }
        // The Chats tab is shown by ChatsScreenManager.show(); any other screen puts it away.
        if (screen != AppScreen.CHATS && ::binding.isInitialized) chatsScreenManager.hide()
        binding.bottomNavContainer.visibility = navVisibility
        binding.bottomNavGradient.visibility = navVisibility
        if (navVisibility == View.VISIBLE) {
            bottomNavLastScrollY = 0
            showBottomNav(animated = false)
        }
            
        if (currentScreen != screen) {
            android.util.Log.d("MobilePlayerNav", "State Change: $currentScreen -> $screen")
            currentScreen = screen
            syncHeaderGlass()

            // Close (not just hide) search so it can't reappear over the wrong screen.
            if (::searchUiManager.isInitialized) searchUiManager.closeSearch()
            
            analytics.logScreenView(screen.name)
            
            val navIndex = when (screen) {
                AppScreen.HOME -> 0
                AppScreen.BROWSE, AppScreen.CATEGORY_DETAILS -> 1
                AppScreen.FOLLOWING -> 2
                AppScreen.CHATS -> 3
                else -> -1
            }
            if (navIndex >= 0) {
                updateNavVisuals(navIndex)
            }
        }
    }

    // translationY only — gradient is left untouched, stays pinned to the bottom edge.
    private fun showBottomNav(animated: Boolean = true) {
        if (binding.bottomNavContainer.visibility != View.VISIBLE) return
        bottomNavIsVisible = true
        val container = binding.bottomNavContainer
        container.animate().cancel()
        if (animated) {
            container.animate().translationY(0f).setDuration(180L)
                .setInterpolator(android.view.animation.DecelerateInterpolator()).start()
        } else {
            container.translationY = 0f
        }
    }

    private fun hideBottomNav(animated: Boolean = true) {
        if (binding.bottomNavContainer.visibility != View.VISIBLE) return
        bottomNavIsVisible = false
        val container = binding.bottomNavContainer
        val target = bottomNavOffscreenOffset()
        container.animate().cancel()
        if (animated) {
            container.animate().translationY(target).setDuration(180L)
                .setInterpolator(android.view.animation.AccelerateInterpolator()).start()
        } else {
            container.translationY = target
        }
    }

    // Home/Browse re-clear their own scroll listeners on data load, so they call this from
    // inside those listeners instead of one attached here directly (see setupBottomNavScrollBehavior).
    internal fun handleBottomNavScroll(currentScrollY: Int) {
        if (currentScreen == AppScreen.HOME || currentScreen == AppScreen.FOLLOWING || currentScreen == AppScreen.CHATS) {
            updateHeaderGlass(currentScrollY)
        }
        if (binding.bottomNavContainer.visibility != View.VISIBLE) return

        val deltaY = currentScrollY - bottomNavLastScrollY
        bottomNavLastScrollY = currentScrollY

        when {
            deltaY > 8 && currentScrollY > 12 && bottomNavIsVisible -> hideBottomNav()
            deltaY < -8 && !bottomNavIsVisible -> showBottomNav()
            currentScrollY <= 0 && !bottomNavIsVisible -> showBottomNav()
        }
    }

    // The title bar is clear at the top of a page (the logo floats over it) and turns to glass,
    // with its hairline, once content scrolls beneath it; the logo eases a little smaller then.
    private var headerPresenceTarget = -1f
    private var headerPresenceAnim: android.animation.ValueAnimator? = null

    internal fun updateHeaderGlass(scrollY: Int, animate: Boolean = true) {
        if (!::binding.isInitialized) return
        val target = if (scrollY > 4 * resources.displayMetrics.density) 1f else 0f
        if (target == headerPresenceTarget) return
        headerPresenceTarget = target
        headerPresenceAnim?.cancel()
        if (!animate || binding.mobileHeader.visibility != View.VISIBLE) {
            applyHeaderPresence(target)
            return
        }
        headerPresenceAnim = android.animation.ValueAnimator.ofFloat(binding.mobileHeader.glass.presence, target).apply {
            duration = 240L
            interpolator = android.view.animation.PathInterpolator(0.2f, 0f, 0f, 1f)
            addUpdateListener { applyHeaderPresence(it.animatedValue as Float) }
            start()
        }
    }

    private fun applyHeaderPresence(p: Float) {
        binding.mobileHeader.glass.presence = p
        val logo = binding.kickLogo
        logo.pivotX = 0f
        logo.pivotY = logo.height / 2f
        val scale = 1f - 0.1f * p
        logo.scaleX = scale
        logo.scaleY = scale
    }

    private fun syncHeaderGlass() {
        if (!::binding.isInitialized) return
        val y = when (currentScreen) {
            AppScreen.HOME -> binding.homeScreenContainer.homeScrollView.scrollY
            AppScreen.FOLLOWING -> binding.followingScreenContainer.followingScrollView.scrollY
            AppScreen.CHATS -> binding.chatsScreenContainer.chatsScrollView.scrollY
            AppScreen.BROWSE -> 0
            else -> Int.MAX_VALUE
        }
        updateHeaderGlass(y, animate = binding.mobileHeader.visibility == View.VISIBLE)
    }

    private fun scrollCurrentPageToTop() {
        when (currentScreen) {
            AppScreen.HOME -> binding.homeScreenContainer.homeScrollView.smoothScrollTo(0, 0)
            AppScreen.FOLLOWING -> binding.followingScreenContainer.followingScrollView.smoothScrollTo(0, 0)
            AppScreen.CHATS -> chatsScreenManager.scrollToTop()
            AppScreen.BROWSE -> {
                val b = binding.browseScreenContainer
                listOf(b.browseLiveChannelsRecycler, b.browseCategoriesRecycler, b.browseClipsRecycler)
                    .firstOrNull { it.visibility == View.VISIBLE }
                    ?.smoothScrollToPosition(0)
            }
            else -> Unit
        }
    }

    private fun setupBottomNavScrollBehavior() {
        if (bottomNavScrollListenerAttached) return
        bottomNavScrollListenerAttached = true

        // Fallback for when there's no featured hero to attach HomeScreenManager's own listener.
        val homeScrollView = binding.homeScreenContainer.homeScrollView
        homeScrollView.setOnScrollChangeListener { _, _, scrollY, _, _ ->
            handleBottomNavScroll(scrollY)
        }

        val followingScrollView = binding.followingScreenContainer.followingScrollView
        followingScrollView.setOnScrollChangeListener { _, _, scrollY, _, _ ->
            handleBottomNavScroll(scrollY)
        }

        binding.chatsScreenContainer.chatsScrollView.setOnScrollChangeListener { _, _, scrollY, _, _ ->
            handleBottomNavScroll(scrollY)
        }

        val searchResultsRecyclerView = binding.searchContainer.findViewById<RecyclerView>(R.id.searchResultsRecyclerView)
        searchResultsRecyclerView?.addOnScrollListener(object : RecyclerView.OnScrollListener() {
            override fun onScrolled(recyclerView: RecyclerView, dx: Int, dy: Int) {
                super.onScrolled(recyclerView, dx, dy)
                handleBottomNavScroll(recyclerView.computeVerticalScrollOffset())
            }
        })

        val searchHistoryRecyclerView = binding.searchContainer.findViewById<RecyclerView>(R.id.searchHistoryRecyclerView)
        searchHistoryRecyclerView?.addOnScrollListener(object : RecyclerView.OnScrollListener() {
            override fun onScrolled(recyclerView: RecyclerView, dx: Int, dy: Int) {
                super.onScrolled(recyclerView, dx, dy)
                handleBottomNavScroll(recyclerView.computeVerticalScrollOffset())
            }
        })
    }

    internal var homeDataLoaded = false
    internal var userMeJob: kotlinx.coroutines.Job? = null
    internal var followingDataLoaded = false
    internal var returnToProfileSlug: String? = null
    private var lastBackPressTime: Long = 0

    /** Where a picked WireGuard `.conf` goes (the settings sheet that asked for it). */
    internal var onWireGuardConfPicked: ((android.net.Uri?) -> Unit)? = null
    internal val wireGuardConfPicker = registerForActivityResult(
        androidx.activity.result.contract.ActivityResultContracts.OpenDocument()
    ) { uri ->
        val to = onWireGuardConfPicked
        onWireGuardConfPicked = null
        to?.invoke(uri)
    }
    
    /** A device's link code scanned (encrypted messages → Devices → Link a device). */
    internal val secureLinkScanner = registerForActivityResult(
        androidx.activity.result.contract.ActivityResultContracts.StartActivityForResult()
    ) { r ->
        val code = r.data?.getStringExtra(dev.xacnio.kciktv.mobile.ui.settings.qr.QRScannerActivity.EXTRA_RESULT)
        if (r.resultCode == RESULT_OK && code != null) {
            if (dev.xacnio.kciktv.mobile.ui.chats.SecureKeyTransfer.looksLikeKey(code)) dev.xacnio.kciktv.mobile.ui.chats.SecureKeyTransfer.onKeyScanned(this, code)
            else dev.xacnio.kciktv.mobile.ui.chats.SecureInbox.onLinkScanned(this, code)
        }
    }

    internal fun setForcedQualityLimit(limit: String?) {
        forcedQualityLimit = limit
        checkAndApplyQualityLimit()
    }

    internal fun checkAndApplyQualityLimit() {
        playerManager.checkAndApplyQualityLimit()
    }
    
    internal var currentChannelBans: List<dev.xacnio.kciktv.shared.data.model.BanItem> = emptyList()

    private var currentBrowseCategoryPage = 1
    private var isBrowseCategoriesLoading = false
    private var hasMoreBrowseCategories = true
    private var browseCategoriesList = mutableListOf<dev.xacnio.kciktv.shared.data.model.TopCategory>()
    private var browseCategoriesAdapter: RecyclerView.Adapter<*>? = null

    private var nextBrowseLiveCursor: String? = null
    private var isBrowseLiveLoading = false
    private var hasMoreBrowseLive = true
    private var browseLiveChannelsList = mutableListOf<ChannelItem>()
    private var browseLiveAdapter: RecyclerView.Adapter<*>? = null

    internal var shouldSeekToLiveEdge: Boolean
        get() = if (::playerManager.isInitialized) playerManager.shouldSeekToLiveEdge else false
        set(value) { if (::playerManager.isInitialized) playerManager.shouldSeekToLiveEdge = value }
    internal var isReturningToLive = false
    
    internal val mentionMessages: MutableList<dev.xacnio.kciktv.shared.data.model.ChatMessage>
        get() = mentionsManager.mentionMessages
    internal var lastSeenMentionCount: Int
        get() = mentionsManager.lastSeenMentionCount
        set(value) { mentionsManager.lastSeenMentionCount = value }
    private var isEmoteConverting = false

    /** sw720dp; R.bool.is_tablet misreports when the window is portrait on Windows. */
    internal fun isTabletOrLargeWindow(): Boolean {
        return resources.configuration.smallestScreenWidthDp >= 720
    }

    /** True when system auto-rotate is on (rotation lock off). */
    internal fun isRotationAllowed(): Boolean {
        val autoRotateEnabled = android.provider.Settings.System.getInt(
            contentResolver,
            android.provider.Settings.System.ACCELEROMETER_ROTATION,
            0
        ) == 1
        
        return autoRotateEnabled
    }
    
    /** Sensor orientation if auto-rotate is on, else portrait on phones and unchanged on tablets. */
    internal fun setAllowedOrientation() {
        if (isRotationAllowed()) {
            requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_USER
        } else {
            if (!isTabletOrLargeWindow()) {
                requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_PORTRAIT
            }
        }
    }

    internal fun updateTimeoutOverlayContent() {
        if (!isBannedFromCurrentChannel || isPermanentBan) return
        
        val remaining = timeoutExpirationMillis - System.currentTimeMillis()
        if (remaining <= 0) return

        val seconds = (remaining / 1000) % 60
        val minutes = (remaining / (1000 * 60)) % 60
        val hours = (remaining / (1000 * 60 * 60))
        val timeStr = String.format(java.util.Locale.US, "%02d:%02d:%02d", hours, minutes, seconds)
        
        runOnUiThread {
            binding.chatBannedText.text = getString(R.string.chat_timeout_remaining_format, timeStr)
        }
    }

    internal fun parseIsoDate(isoString: String?): Long = DateParseUtils.parseIsoDate(isoString)

    internal var currentSort = "featured" // featured, viewer_count_desc, viewer_count_asc
    private var isBrowseGridMode: Boolean
        get() = prefs.mobileLayoutMode == "grid"
        set(value) { prefs.mobileLayoutMode = if (value) "grid" else "list" }
    internal var currentChatroom: dev.xacnio.kciktv.shared.data.model.ChatroomInfo? = null
    internal var currentStreamUrl: String? = null
    internal var currentBlerpUrl: String? = null
    internal var currentPoll: dev.xacnio.kciktv.shared.data.model.PollData?
        get() = chatStateManager.currentPoll
        set(value) { chatStateManager.currentPoll = value }
    internal lateinit var pollTimerManager: dev.xacnio.kciktv.mobile.ui.chat.PollTimerManager
    
    private var currentPrediction: dev.xacnio.kciktv.shared.data.model.PredictionData?
        get() = chatStateManager.currentPrediction
        set(value) { chatStateManager.currentPrediction = value }
        
    internal var cachedBlerpFragment: BlerpBottomSheetFragment? = null
    internal val blerpCleanupHandler = Handler(Looper.getMainLooper())
    internal val blerpCleanupRunnable = Runnable {
// Log.d(TAG, "Cleaning up cached Blerp WebView (3 mins inactive)")
        cachedBlerpFragment?.let {
            if (!it.isVisible) {
                it.dismissAllowingStateLoss()
                cachedBlerpFragment = null
            }
        }
    }
    
    fun startBlerpCleanupTimer() {
        blerpCleanupHandler.removeCallbacks(blerpCleanupRunnable)
        blerpCleanupHandler.postDelayed(blerpCleanupRunnable, 180_000L)
    }

    /** Native soundboard sheet behind the Blerp button. */
    internal val blerpNativeSheet by lazy { dev.xacnio.kciktv.mobile.ui.blerp.BlerpNativeSheet(this) }

    /** Blerp's web page: the soundboard by default, or [page] (sign-in, a sound, a purchase points can't cover). */
    fun openBlerpWebSheet(page: String? = null) {
        // The sheet holds the Blerp session: only Blerp's own pages may open in it
        val safePage = page?.takeIf { dev.xacnio.kciktv.shared.util.UrlSafety.isBlerpSite(it) }
        val url = safePage ?: currentBlerpUrl ?: return
        blerpCleanupHandler.removeCallbacks(blerpCleanupRunnable)
        val cached = cachedBlerpFragment
        if (cached != null && safePage != null && cached.arguments?.getString("url") != safePage) {
            // A different page opens in a fresh sheet; the cached one keeps the soundboard.
            if (cached.isAdded) cached.dismissAllowingStateLoss()
            cachedBlerpFragment = null
        }
        if (cachedBlerpFragment == null) {
            cachedBlerpFragment = BlerpBottomSheetFragment.newInstance(url)
        }
        cachedBlerpFragment?.let { fragment ->
            if (!fragment.isAdded) {
                fragment.show(supportFragmentManager, "blerp_sheet")
            }
        }
    }

    fun cancelBlerpCleanupTimer() {
        blerpCleanupHandler.removeCallbacks(blerpCleanupRunnable)
    }

    internal var currentBlerpOwnerId: String? = null
    internal var currentBlerpPointsDisabled = false
    // Reward cadence reported by the channel (standardMS)
    internal var currentBlerpStandardMs: Long? = null
    private var blerpEarnJob: kotlinx.coroutines.Job? = null

    fun updateBlerpPointsBadge(points: Int?) {
        runOnUiThread {
            if (points == null || currentBlerpPointsDisabled) {
                binding.blerpPointsBadge.visibility = View.GONE
            } else {
                binding.blerpPointsBadge.text = dev.xacnio.kciktv.shared.util.FormatUtils.formatViewerCount(points)
                binding.blerpPointsBadge.visibility = View.VISIBLE
            }
        }
    }

    /** Highlights the Blerp button while a manual reward is waiting to be claimed in the sheet. */
    fun updateBlerpManualRewardHint(available: Boolean) {
        val show = available && !currentBlerpPointsDisabled
        runOnUiThread {
            binding.blerpButton.setBackgroundResource(
                if (show) R.drawable.bg_item_ripple_green else R.drawable.bg_item_ripple
            )
            // Dark icon reads against the bright background
            binding.blerpButton.imageTintList = android.content.res.ColorStateList.valueOf(
                if (show) 0xFF000000.toInt() else 0xFFFFFFFF.toInt()
            )
        }
    }

    /** Mirrors Blerp's watch-time reward (one tick per standardMS); always restarts, so call on channel change. */
    fun startBlerpEarnTicker(channelOwnerId: String) {
        stopBlerpEarnTicker()
        if (!prefs.blerpEnabled) return
        // Nothing to earn if the streamer turned channel points off
        if (currentBlerpPointsDisabled) return
        // Without a session there is no viewer to credit
        if (prefs.savedBlerpCookies.isNullOrEmpty()) return

        blerpEarnJob = lifecycleScope.launch {
            var nextDelayMs = currentBlerpStandardMs ?: Constants.Blerp.EARN_INTERVAL_MS
            var failures = 0
            while (true) {
                // Earn after the interval, not before: the points are for watch time
                kotlinx.coroutines.delay(nextDelayMs)

                nextDelayMs = when (val result = repository.earnBlerpPoints(channelOwnerId, prefs.savedBlerpCookies)) {
                    is dev.xacnio.kciktv.shared.data.api.BlerpEarnResult.Earned -> {
                        failures = 0
                        result.totalPoints?.let { updateBlerpPointsBadge(it) }
                        updateBlerpManualRewardHint(result.showManualButton)
                        result.intervalMs?.also { currentBlerpStandardMs = it }
                            ?: currentBlerpStandardMs
                            ?: Constants.Blerp.EARN_INTERVAL_MS
                    }
                    // Beat the cooldown; wait out what's left plus a margin
                    is dev.xacnio.kciktv.shared.data.api.BlerpEarnResult.TooEarly -> {
                        failures = 0
                        result.retryAfterMs + Constants.Blerp.EARN_RETRY_MARGIN_MS
                    }
                    dev.xacnio.kciktv.shared.data.api.BlerpEarnResult.Failed -> {
                        // Expired session or a dead endpoint won't fix itself, so stop retrying
                        if (++failures >= Constants.Blerp.EARN_MAX_FAILURES) {
                            Log.w(TAG, "Blerp earn giving up after $failures failures")
                            return@launch
                        }
                        currentBlerpStandardMs ?: Constants.Blerp.EARN_INTERVAL_MS
                    }
                }
            }
        }
    }

    /** Lets the native panel re-query the channel if the viewer went to sign in. */
    fun onBlerpWebClosed() {
        blerpNativeSheet.onWebClosed()
    }

    /** Resumes only if idle, so returning from VOD keeps accumulated watch time. */
    fun ensureBlerpEarnTicker() {
        if (blerpEarnJob?.isActive == true) return
        currentBlerpOwnerId?.let { startBlerpEarnTicker(it) }
    }

    fun stopBlerpEarnTicker() {
        blerpEarnJob?.cancel()
        blerpEarnJob = null
    }

    internal val activeBottomSheets = mutableListOf<com.google.android.material.bottomsheet.BottomSheetDialog>()

    internal val mainHandler = Handler(Looper.getMainLooper())
    internal val hideOverlayRunnable = Runnable { 
        hideOverlay()
        stopProgressUpdater()
    }
    private val hideStatusRunnable = Runnable { 
        if (::binding.isInitialized) binding.chatStatusContainer.visibility = View.GONE 
    }
    internal val startMarqueeRunnable = Runnable {
        if (::binding.isInitialized) binding.infoStreamTitle.isSelected = true 
    }
    
    internal val liveCatchUpManager: dev.xacnio.kciktv.mobile.ui.player.LiveCatchUpManager by lazy {
        dev.xacnio.kciktv.mobile.ui.player.LiveCatchUpManager(this)
    }

    internal val playbackStatusManager: dev.xacnio.kciktv.mobile.ui.player.PlaybackStatusManager by lazy {
        dev.xacnio.kciktv.mobile.ui.player.PlaybackStatusManager(this)
    }

    internal var currentLivestreamId: Long? = null
    internal val viewerCountHandler = Handler(Looper.getMainLooper())
    private val VIEWER_COUNT_INTERVAL = 60_000L
    internal val viewerCountRunnable = object : Runnable {
        override fun run() {
            fetchCurrentViewerCount()
            viewerCountHandler.postDelayed(this, VIEWER_COUNT_INTERVAL)
        }
    }

    internal lateinit var playbackNotificationManager: dev.xacnio.kciktv.mobile.ui.player.PlaybackNotificationManager
    internal var isBackgroundAudioEnabled: Boolean
        get() = if (::playbackNotificationManager.isInitialized) playbackNotificationManager.isBackgroundAudioEnabled else false
        set(value) { if (::playbackNotificationManager.isInitialized) playbackNotificationManager.setBackgroundAudioEnabled(value) }
    internal lateinit var mediaSessionManager: dev.xacnio.kciktv.mobile.ui.player.MediaSessionManager
    internal val mediaSessionHelper: dev.xacnio.kciktv.shared.ui.player.MediaSessionHelper?
        get() = if (::mediaSessionManager.isInitialized) mediaSessionManager.mediaSessionHelper else null
    
    internal val liveDvrManager by lazy {
        dev.xacnio.kciktv.mobile.ui.player.LiveDvrManager(this, repository)
    }

    internal fun revealOverlay() = showOverlay()

    private val playerListener = dev.xacnio.kciktv.mobile.ui.player.MobilePlayerListener(this)

    internal var currentProfileBitmap: Bitmap? = null
    internal val PIP_CONTROL_ACTION = "dev.xacnio.kciktv.MOBILE_PIP_CONTROL"
    internal val EXTRA_CONTROL_TYPE = "type"
    internal val CONTROL_TYPE_PLAY_PAUSE = 1
    internal val CONTROL_TYPE_LIVE = 2
    internal val CONTROL_TYPE_AUDIO_ONLY = 3
    internal val CONTROL_TYPE_MUTE = 4
    internal val NOTIFICATION_ID = dev.xacnio.kciktv.mobile.ui.player.PlaybackNotificationManager.NOTIFICATION_ID

    companion object {
        private const val TAG = "MobilePlayerActivity"
    }

    private var profileSelectedBadges = mutableListOf<String>()
    private var profileSelectedColor: String = "#53fc18"
    private var hasProfileChanges: Boolean = false
    private var currentIdentityChannelId: Long = 0L
    
    internal lateinit var pipStateManager: dev.xacnio.kciktv.mobile.ui.player.PipStateManager
    private var exitedPipMode: Boolean
        get() = if (::pipStateManager.isInitialized) pipStateManager.exitedPipMode else false
        set(value) { if (::pipStateManager.isInitialized) pipStateManager.exitedPipMode = value }
    internal var isExplicitAudioSwitch: Boolean
        get() = if (::pipStateManager.isInitialized) pipStateManager.isExplicitAudioSwitch else false
        set(value) { if (::pipStateManager.isInitialized) pipStateManager.isExplicitAudioSwitch = value }

    internal val mentionsManager by lazy {
        dev.xacnio.kciktv.mobile.ui.chat.MentionsManager(this, binding, prefs)
    }

    internal val rewardQueueManager by lazy {
        dev.xacnio.kciktv.mobile.ui.chat.RewardQueueManager(this, binding, prefs)
    }
    
    internal val chatSettingsSheetManager by lazy {
        dev.xacnio.kciktv.mobile.ui.chat.ChatSettingsSheetManager(
            this, prefs, chatRulesManager, chatUiManager, chatStateManager, repository, lifecycleScope
        )
    }

    internal val modActionsManager by lazy {
        dev.xacnio.kciktv.mobile.ui.chat.ModActionsManager(this, repository, prefs, overlayManager)
    }

    internal val activityFeedManager by lazy {
        dev.xacnio.kciktv.mobile.ui.chat.ActivityFeedManager(this)
    }

    internal val modLogManager by lazy {
        dev.xacnio.kciktv.mobile.ui.chat.ModLogManager(this)
    }

    /** Session-scoped record of who has chatted. */
    internal val activeChattersStore by lazy {
        dev.xacnio.kciktv.mobile.ui.chat.ActiveChattersStore()
    }

    internal val activeChattersManager by lazy {
        dev.xacnio.kciktv.mobile.ui.chat.ActiveChattersManager(this)
    }

    internal val infoPanelManager by lazy {
        dev.xacnio.kciktv.mobile.ui.player.InfoPanelManager(this)
    }

    internal val accountPopupManager by lazy {
        dev.xacnio.kciktv.mobile.ui.account.AccountPopupManager(this)
    }

    internal val languageFilterManager by lazy {
        dev.xacnio.kciktv.mobile.ui.filter.LanguageFilterManager(this)
    }

    internal val pipManager by lazy {
        dev.xacnio.kciktv.mobile.ui.player.PipManager(this)
    }

    internal val chatReplyManager by lazy {
        dev.xacnio.kciktv.mobile.ui.chat.ChatReplyManager(this)
    }

    internal lateinit var fullscreenToggleManager: dev.xacnio.kciktv.mobile.ui.player.FullscreenToggleManager

    internal val chatSystemMessageManager by lazy {
        dev.xacnio.kciktv.mobile.ui.chat.ChatSystemMessageManager(this)
    }

    internal val playerControlsManager by lazy {
        dev.xacnio.kciktv.mobile.ui.player.PlayerControlsManager(this)
    }

    internal val loadingStateManager by lazy {
        dev.xacnio.kciktv.mobile.ui.state.LoadingStateManager(this)
    }

    internal val viewerCountManager by lazy {
        dev.xacnio.kciktv.mobile.ui.player.ViewerCountManager(this)
    }

    internal val overlayControlManager by lazy {
        OverlayControlManager(this)
    }

    internal val channelUiManager by lazy {
        dev.xacnio.kciktv.mobile.ui.channel.ChannelUiManager(this)
    }

    internal val bottomSheetManager by lazy {
        dev.xacnio.kciktv.mobile.ui.sheet.BottomSheetManager(this)
    }

    internal val messageActionsSheetManager by lazy {
        dev.xacnio.kciktv.mobile.ui.sheet.MessageActionsSheetManager(this)
    }

    internal val leaderboardSheetManager by lazy {
        dev.xacnio.kciktv.mobile.ui.chat.LeaderboardSheetManager(this)
    }

    internal val userActionsSheetManager by lazy {
        dev.xacnio.kciktv.mobile.ui.sheet.UserActionsSheetManager(this)
    }

    internal val channelLoadManager by lazy {
        dev.xacnio.kciktv.mobile.ui.channel.ChannelLoadManager(this)
    }

    override fun attachBaseContext(newBase: Context) {
        val prefs = AppPreferences(newBase)
        val savedLang = prefs.language
        
        val locale = if (savedLang == "system" || savedLang.isEmpty()) {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.N) {
                android.content.res.Resources.getSystem().configuration.locales.get(0)
            } else {
                @Suppress("DEPRECATION")
                android.content.res.Resources.getSystem().configuration.locale
            }
        } else {
            java.util.Locale(savedLang)
        }
        
        java.util.Locale.setDefault(locale)
        // Only override the locale; copying the full config would freeze orientation and size
        val config = android.content.res.Configuration()
        config.setLocale(locale)
        
        val localizedContext = newBase.createConfigurationContext(config)
        super.attachBaseContext(localizedContext)
    }

    private fun installFontInflaterFactory() {
        val inflater = android.view.LayoutInflater.from(this)
        if (inflater.factory2 != null) return
        // Clone without factory so we can use it for actual view construction
        // inside the factory callback without recursion.
        val base = inflater.cloneInContext(this)
        androidx.core.view.LayoutInflaterCompat.setFactory2(
            inflater,
            object : android.view.LayoutInflater.Factory2 {
                override fun onCreateView(
                    parent: android.view.View?, name: String,
                    context: android.content.Context, attrs: android.util.AttributeSet
                ): android.view.View? {
                    val prefix = if (!name.contains('.')) "android.widget." else null
                    val view = try {
                        if (android.os.Build.VERSION.SDK_INT >= 29) {
                            base.createView(context, name, prefix, attrs)
                        } else {
                            @Suppress("DEPRECATION") base.createView(name, prefix, attrs)
                        }
                    } catch (_: Exception) { return null }
                    val tf = currentAppTypeface
                    if (tf != null && view is android.widget.TextView && view.tag != "brand_font") {
                        val style = view.typeface?.style ?: android.graphics.Typeface.NORMAL
                        view.typeface = android.graphics.Typeface.create(tf, style)
                    }
                    return view
                }
                override fun onCreateView(name: String, context: android.content.Context, attrs: android.util.AttributeSet): android.view.View? =
                    onCreateView(null, name, context, attrs)
            }
        )
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        // Must be before super.onCreate() so the factory is set before any layout inflation.
        installFontInflaterFactory()
        val fontId = AppPreferences(this).appFont
        if (fontId != "default") {
            currentAppTypeface =
                dev.xacnio.kciktv.shared.ui.font.FontManager.getSystemTypeface(fontId)
                ?: dev.xacnio.kciktv.shared.ui.font.FontManager.getCachedGoogleFont(this, fontId)
        }

        super.onCreate(savedInstanceState)
        dev.xacnio.kciktv.shared.chats.ChatsHub.init(this)
        prefs = AppPreferences(this)
        dev.xacnio.kciktv.shared.data.api.RetrofitClient.refreshProxy(prefs)
        // Debug builds in demo mode (scripts/demo): signed in as the made-up server's user.
        if (dev.xacnio.kciktv.shared.data.api.RetrofitClient.demoMode && !prefs.isLoggedIn) {
            prefs.saveAuth("demo", "demo_user", null, 1000L, "demo_user")
        }

        // Lets floating emotes, combos and chat flush back off when hot; stream quality is untouched.
        dev.xacnio.kciktv.shared.util.ThermalMonitor.start(this)


        binding = ActivityMobilePlayerBinding.inflate(layoutInflater)
        setContentView(binding.root)

        // Force LTR regardless of language; RTL text still renders RTL.
        window.decorView.layoutDirection = View.LAYOUT_DIRECTION_LTR
        
        androidx.core.view.WindowCompat.setDecorFitsSystemWindows(window, false)
        window.navigationBarColor = Color.TRANSPARENT

        // Rotate-style transition: configChanges keeps the activity alive, but the window server still animates.
        try {
            val lp = window.attributes
            lp.rotationAnimation = WindowManager.LayoutParams.ROTATION_ANIMATION_ROTATE
            window.attributes = lp
        } catch (_: Exception) { }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            window.isNavigationBarContrastEnforced = false
        }
        
        androidx.core.view.ViewCompat.setOnApplyWindowInsetsListener(binding.bottomNavContainer) { view, windowInsets ->
            val insets = windowInsets.getInsets(androidx.core.view.WindowInsetsCompat.Type.systemBars())
            val params = view.layoutParams as androidx.constraintlayout.widget.ConstraintLayout.LayoutParams
            // 6dp + the container's 6dp padding (room for the lens to swell past the bar).
            params.bottomMargin = insets.bottom + 6.dpToPx(resources)
            view.layoutParams = params
            windowInsets
        }
        
        androidx.core.view.ViewCompat.setOnApplyWindowInsetsListener(binding.bottomNavGradient) { view, windowInsets ->
            val insets = windowInsets.getInsets(androidx.core.view.WindowInsetsCompat.Type.systemBars())
            val params = view.layoutParams as androidx.constraintlayout.widget.ConstraintLayout.LayoutParams
            params.height = insets.bottom + 100.dpToPx(resources)
            view.layoutParams = params
            windowInsets
        }
        
        androidx.core.view.ViewCompat.setOnApplyWindowInsetsListener(binding.mobileHeader) { view, windowInsets ->
            val insets = windowInsets.getInsets(androidx.core.view.WindowInsetsCompat.Type.systemBars())
            val density = resources.displayMetrics.density
            val extraTop = (8 * density).toInt()
            val extraBottom = (8 * density).toInt()
            
            view.setPadding(view.paddingLeft, insets.top + extraTop, view.paddingRight, extraBottom)
            windowInsets
        }
        
        applyGlassPreference()

        // The glass only needs a backdrop while one of the tab screens is what it lies over: under
        // the full-size player (or on screens with nothing beneath) it skips the work.
        val glassIdle = {
            // In mini player mode the player layer stays full size but transparent over the screens.
            val player = binding.playerScreenContainer
            player.visibility == View.VISIBLE && player.translationY == 0f && player.alpha >= 1f && player.scaleX >= 1f &&
                !(::miniPlayerManager.isInitialized && miniPlayerManager.isMiniPlayerMode)
        }
        // What lies under the glass: the tab screens (siblings of the bars, never their parents).
        val tabScreens = {
            listOf(
                binding.homeScreenContainer.root,
                binding.browseScreenContainer.root,
                binding.followingScreenContainer.root,
                binding.chatsScreenContainer.root,
            )
        }
        listOf(binding.mobileHeader.glass, binding.navGlassPill.glass, binding.btnNavSearch.glass, binding.searchPanel.glass)
            .forEach {
                it.hiddenWhen = glassIdle
                it.sources = tabScreens
            }
        // The bottom bar is thick glass: its edges bend what passes beneath (Android 13+; flat before).
        val density = resources.displayMetrics.density
        binding.navGlassPill.glass.apply {
            refraction = 18f * density
            refractionAmount = 20f * density
        }
        binding.btnNavSearch.glass.apply {
            blurRadius = 16f * density
            refraction = 16f * density
            refractionAmount = 16f * density
        }
        binding.navIndicator.glass.hiddenWhen = glassIdle
        syncHeaderGlass()
        binding.kickLogo.setOnClickListener { scrollCurrentPageToTop() }
        // The chat's input dock and the pinned message are glass over the chat.
        chatDock.install()
        chatDock.autoFold = prefs.chatAutoFoldInput
        infoPanelExpander.install()
        dev.xacnio.kciktv.mobile.ui.motion.Motion.userReduced = prefs.reduceAnimations
        dev.xacnio.kciktv.mobile.download.DownloadsUi.install(this)

        // Home, Browse and Following lie under the glass header: their content starts below it
        // and scrolls up beneath it.
        binding.mobileHeader.addOnLayoutChangeListener { _, _, top, _, bottom, _, _, _, _ ->
            val height = bottom - top
            if (height > 0 && height != underHeaderInset) {
                underHeaderInset = height
                applyUnderHeaderInset(height)
            }
        }

        androidx.core.view.ViewCompat.setOnApplyWindowInsetsListener(binding.playerScreenContainer) { view, windowInsets ->
            val insets = windowInsets.getInsets(androidx.core.view.WindowInsetsCompat.Type.systemBars())
            view.setPadding(view.paddingLeft, insets.top, view.paddingRight, insets.bottom)
            windowInsets
        }
        
        // IME insets so the chat input sits above the keyboard.
        setupChatContainerInsetsListener()
        setupBottomNavScrollBehavior()
        
        ViewCompat.setOnApplyWindowInsetsListener(binding.categoryDetailsContainer.root) { view, windowInsets ->
            val insets = windowInsets.getInsets(WindowInsetsCompat.Type.systemBars())
            view.setPadding(view.paddingLeft, insets.top, view.paddingRight, view.paddingBottom)
            windowInsets
        }

        // Collectibles: it covers the global header, so it owns its own status bar padding
        ViewCompat.setOnApplyWindowInsetsListener(binding.collectiblesContainer.root) { view, windowInsets ->
            val insets = windowInsets.getInsets(WindowInsetsCompat.Type.systemBars())
            view.setPadding(view.paddingLeft, insets.top, view.paddingRight, insets.bottom)
            windowInsets
        }

        // Rewards hub: same as Collectibles
        ViewCompat.setOnApplyWindowInsetsListener(binding.rewardsHubContainer.root) { view, windowInsets ->
            val insets = windowInsets.getInsets(WindowInsetsCompat.Type.systemBars())
            view.setPadding(view.paddingLeft, insets.top, view.paddingRight, insets.bottom)
            windowInsets
        }

        // Drops: same as Collectibles
        ViewCompat.setOnApplyWindowInsetsListener(binding.dropsContainer.root) { view, windowInsets ->
            val insets = windowInsets.getInsets(WindowInsetsCompat.Type.systemBars())
            view.setPadding(view.paddingLeft, insets.top, view.paddingRight, insets.bottom)
            windowInsets
        }

        val bottomPaddingViews = listOf(
            binding.browseScreenContainer.browseCategoriesRecycler,
            binding.browseScreenContainer.browseLiveChannelsRecycler,
            binding.browseScreenContainer.browseClipsRecycler,
            binding.followingScreenContainer.followingContentContainer,
            binding.categoryDetailsContainer.categoryStreamsRecycler,
            binding.categoryDetailsContainer.categoryClipsRecycler,
            binding.homeScreenContainer.homeContentContainer
        )
        
        bottomPaddingViews.forEach { view ->
            ViewCompat.setOnApplyWindowInsetsListener(view) { v, windowInsets ->
                val insets = windowInsets.getInsets(WindowInsetsCompat.Type.systemBars())
                // Clears the floating bottom nav.
                val basePadding = 130.dpToPx(resources) 
                v.setPadding(v.paddingLeft, v.paddingTop, v.paddingRight, basePadding + insets.bottom)
                windowInsets
            }
        }
        
        analytics.initialize()
        
        setAllowedOrientation()
        analytics.setAnalyticsEnabled(prefs.analyticsEnabled)
        analytics.logAppOpen()

        onBackPressedDispatcher.addCallback(this, object : androidx.activity.OnBackPressedCallback(true) {
            override fun handleOnBackPressed() {
                if (::binding.isInitialized && binding.emotePanelContainer.visibility == View.VISIBLE) {
                    emotePanelManager.toggleEmotePanel(false)
                    return
                }

                if (chatSettingsSheetManager.isPanelShowing()) {
                    chatSettingsSheetManager.dismissPanel()
                    return
                }

                if (videoSettingsDialogManager.isPanelShowing()) {
                    videoSettingsDialogManager.dismissPanel()
                    return
                }

                if (isSettingsVisible) {
                    hideSettingsPanel()
                    return
                }

                if (::fullscreenToggleManager.isInitialized) {
                    if (fullscreenToggleManager.isSideChatVisible) {
                        fullscreenToggleManager.hideSideChat()
                        return
                    }
                    if (isFullscreen) {
                        fullscreenToggleManager.exitFullscreen()
                        return
                    }
                }

                isEnabled = false
                onBackPressedDispatcher.onBackPressed()
            }
        })

        setupPlayerControls()

        binding.root.post {
            try {
                fitNavTabs()
                updateNavVisuals(0)

                val navButtons = listOf(binding.btnNavHome, binding.btnNavBrowse, binding.btnNavFollowing, binding.btnNavChats)
                val navIds = listOf(
                    dev.xacnio.kciktv.R.id.nav_home,
                    dev.xacnio.kciktv.R.id.nav_browse,
                    dev.xacnio.kciktv.R.id.nav_following,
                    dev.xacnio.kciktv.R.id.nav_chats
                )
                chatsScreenManager.setup()

                for (i in navButtons.indices) {
                    navButtons[i].setOnClickListener {
                        handleNavigation(navIds[i])
                        isNavigationProgrammatic = true
                        binding.mainBottomNavigation.selectedItemId = navIds[i]
                        isNavigationProgrammatic = false
                    }
                }

                glassNav.pressable(binding.btnNavSearch)
                // Press the selected tab to swell the lens, or drag it along the bar.
                glassNav.attachTouch()

                // Search opens an overlay; it doesn't switch the active tab.
                binding.btnNavSearch.setOnClickListener {
                    searchUiManager.showSearchScreen()
                }
            } catch (e: Exception) {
                e.printStackTrace()
            }
        }

        binding.root.post {
            if (prefs.lastSeenWhatsNewVersion != dev.xacnio.kciktv.BuildConfig.VERSION_NAME) {
                dev.xacnio.kciktv.mobile.ui.settings.WhatsNewSheetManager(this@MobilePlayerActivity, updateRepository).show(isAutoPopup = true)
            }
        }

        var wasKeyboardOrEmoteOpen = false
        binding.root.viewTreeObserver.addOnGlobalLayoutListener {
            val r = android.graphics.Rect()
            binding.root.getWindowVisibleDisplayFrame(r)
            val screenHeight = binding.root.rootView.height
            val keypadHeight = screenHeight - r.bottom
            val isKeyboardOpen = keypadHeight > screenHeight * 0.15
            val isEmotePanelOpen = binding.emotePanelContainer.visibility == View.VISIBLE

            val isOpen = isKeyboardOpen || isEmotePanelOpen
            if (isOpen != wasKeyboardOrEmoteOpen) {
                wasKeyboardOrEmoteOpen = isOpen
                if (isOpen) {
                    if (binding.chatOverlayContainer.visibility != View.GONE) {
                        binding.chatOverlayContainer.visibility = View.GONE
                    }
                } else {
                    if (binding.chatContainer.visibility == View.VISIBLE && binding.chatOverlayContainer.visibility != View.VISIBLE) {
                        binding.chatOverlayContainer.visibility = View.VISIBLE
                    }
                }
            }
        }
        
        chatUiManager = dev.xacnio.kciktv.mobile.ui.chat.ChatUiManager(
            this, binding, prefs, repository, chatStateManager, lifecycleScope
        )
        chatUiManager.setup()
        
        chatStateManager.onSlowModeCountdownUpdate = { remainingSeconds ->
            binding.chatSlowModeCountdown.text = getString(R.string.slow_mode_countdown_format, remainingSeconds)
            binding.chatSlowModeCountdown.visibility = View.VISIBLE
            binding.chatSendButton.isEnabled = false
        }
        chatStateManager.onSlowModeFinished = {
            binding.chatSlowModeCountdown.visibility = View.GONE
            chatInputStateManager.updateInputState()
        }
        
        binding.chatConnectionContainer.setOnClickListener {
            binding.chatConnectionProgress.visibility = View.VISIBLE
            binding.chatConnectionContainer.isClickable = false
            chatConnectionManager.manualReconnect()
        }
        
        chatEventHandler = ChatEventHandler(this, binding, chatUiManager.chatAdapter, chatStateManager)
        setupClickListeners()
        clipManager = dev.xacnio.kciktv.mobile.ui.clip.ClipManager(this, binding, prefs, repository, lifecycleScope)
        channelProfileManager = dev.xacnio.kciktv.mobile.ui.channel.ChannelProfileManager(this, binding, prefs, repository, lifecycleScope)
        followingManager = FollowingManager(this)
        browseManager = dev.xacnio.kciktv.mobile.ui.browse.BrowseManager(this)
        browseClipsManager = dev.xacnio.kciktv.mobile.ui.browse.BrowseClipsManager(this)
        homeScreenManager = dev.xacnio.kciktv.mobile.ui.home.HomeScreenManager(this)
        chatConnectionManager = dev.xacnio.kciktv.mobile.ui.chat.ChatConnectionManager(this)
        searchUiManager = dev.xacnio.kciktv.mobile.ui.search.SearchUiManager(this)
        playbackNotificationManager = dev.xacnio.kciktv.mobile.ui.player.PlaybackNotificationManager(this, prefs)
        playbackNotificationManager.createNotificationChannel()
        playerManager = dev.xacnio.kciktv.mobile.ui.player.PlayerManager(this, binding, prefs, repository, lifecycleScope)
        playerManager.externalListener = playerListener

        miniPlayerManager = dev.xacnio.kciktv.mobile.ui.player.MiniPlayerManager(this)
        dragToMiniPlayerManager = dev.xacnio.kciktv.mobile.ui.player.DragToMiniPlayerManager(this)
        streamFeedManager = dev.xacnio.kciktv.mobile.ui.feed.StreamFeedManager(this)
        clipFeedManager = dev.xacnio.kciktv.mobile.ui.feed.ClipFeedManager(this)
        vodManager = dev.xacnio.kciktv.mobile.ui.player.VodManager(this, repository)
        liveCatchUpManager.start()
        overlayManager = dev.xacnio.kciktv.mobile.ui.chat.OverlayManager(this, repository)
        pollTimerManager = dev.xacnio.kciktv.mobile.ui.chat.PollTimerManager(this, binding, prefs, repository, lifecycleScope, chatStateManager, mainHandler)
        emoteComboManager = dev.xacnio.kciktv.shared.ui.chat.EmoteComboManager(this, binding.emoteComboContainer, prefs)
        floatingEmoteManager = dev.xacnio.kciktv.shared.ui.chat.FloatingEmoteManager(this, binding.floatingEmoteContainer, prefs)
        quickEmoteBarManager = dev.xacnio.kciktv.mobile.ui.chat.QuickEmoteBarManager(this, binding, prefs, mainHandler)
        quickEmoteBarManager.onEmoteSend = { message -> chatUiManager.sendChatMessage(message) }
        quickEmoteBarManager.onEmoteAppend = { emote -> appendEmoteToInput(binding.chatInput, emote) }
        // The folded dock's emote button mirrors the quick bar's first emote.
        chatDock.mini.emotes = { quickEmoteBarManager.shownEmotes() }
        chatDock.mini.onSend = { emote -> quickEmoteBarManager.sendQuick(emote) }
        chatDock.mini.onWrite = { chatDock.write() }
        quickEmoteBarManager.onEmotesChanged = { chatDock.mini.refresh() }
        chatModerationManager = dev.xacnio.kciktv.mobile.ui.chat.ChatModerationManager(this)
        settingsPanelManager = dev.xacnio.kciktv.mobile.ui.settings.SettingsPanelManager(this, binding, prefs, updateRepository)
        pipStateManager = dev.xacnio.kciktv.mobile.ui.player.PipStateManager(this)
        emotePanelManager = dev.xacnio.kciktv.mobile.ui.chat.EmotePanelManager(this, binding, repository, lifecycleScope)
        authManager = dev.xacnio.kciktv.mobile.ui.auth.AuthManager(this, binding, prefs, lifecycleScope)
        chatIdentityManager = dev.xacnio.kciktv.mobile.ui.chat.ChatIdentityManager(repository, prefs, lifecycleScope, chatStateManager) {
            runOnUiThread {
                updateEmoteSubscriptionStatus()
            }
        }
        screenshotManager = dev.xacnio.kciktv.mobile.ui.player.ScreenshotManager(this)
        customEqDialogManager = dev.xacnio.kciktv.mobile.ui.player.CustomEqDialogManager(this, prefs)
        fullscreenManager = dev.xacnio.kciktv.mobile.ui.player.FullscreenManager(this)
        fullscreenToggleManager = dev.xacnio.kciktv.mobile.ui.player.FullscreenToggleManager(this)
        videoSettingsDialogManager = dev.xacnio.kciktv.mobile.ui.player.VideoSettingsDialogManager(this, prefs)
        playerStatsSheetManager = dev.xacnio.kciktv.mobile.ui.player.PlayerStatsSheetManager(this)
        loyaltyPointsManager = dev.xacnio.kciktv.mobile.ui.player.LoyaltyPointsManager(this, prefs)
        webViewManager = dev.xacnio.kciktv.mobile.ui.player.WebViewManager(this, prefs)
        dailyRewardManager = dev.xacnio.kciktv.mobile.ui.reward.DailyRewardManager(this, binding, prefs, repository, lifecycleScope)
        collectiblesManager = dev.xacnio.kciktv.mobile.ui.collectibles.CollectiblesManager(this, binding, prefs, repository, lifecycleScope)
        rewardsHubManager = dev.xacnio.kciktv.mobile.ui.rewards.RewardsHubManager(this, binding, prefs, repository, lifecycleScope)
        dropsManager = dev.xacnio.kciktv.mobile.ui.drops.DropsManager(this, binding, prefs, repository, lifecycleScope)
        mentionsManager.onReplyClick = ::prepareReply
        mentionsManager.onGoToMessageClick = { message -> scrollToRepliedMessage(message.id) }
        playerManager.resetPlayer()
        playerGestureManager.setupPlayerGestureDetector()
        
        webViewManager.setupWebView()
        lastKnownLoggedIn = prefs.isLoggedIn
        if (prefs.isLoggedIn) prefs.commitActiveAccountToList()
        lastKnownActiveAccountId = prefs.activeAccountId

        // Auto sign-out the active account when the API rejects its token with 401.
        dev.xacnio.kciktv.shared.data.api.RetrofitClient.onUnauthorized = { authHeader, url ->
            runOnUiThread { authManager.handleUnauthorized(authHeader, url) }
        }
        setupNotifications()
        quickEmoteBarManager.setupQuickEmoteBar()
        
        searchUiManager.setupSearchListeners()
        setupMediaSession()
        setupPipReceivers()
        miniPlayerManager.setupMiniPlayerDraggable()

        if (prefs.isLoggedIn) {
            lifecycleScope.launch(Dispatchers.IO) {
                try {
                    val authService = dev.xacnio.kciktv.shared.data.api.RetrofitClient.authService
                    val response = authService.getUser("Bearer ${prefs.authToken}")
                    
                    if (response.isSuccessful && response.body() != null) {
                        val user = response.body()!!
                        val slug = user.streamerChannel?.slug ?: user.username ?: ""
                        val pic = user.profilePic
                        
                        prefs.saveAuth(
                            token = prefs.authToken ?: "",
                            user = user.username ?: "User",
                            pic = pic,
                            id = user.id,
                            slug = slug
                        )
                        Log.d(TAG, "✅ Auth Refreshed: ${user.username} (Slug: $slug)")
                    } else if (response.code() == 401) {
                         Log.w(TAG, "⚠️ Session Expired (401)")
                         withContext(Dispatchers.Main) {
                             prefs.clearAuth()
 
                             Toast.makeText(this@MobilePlayerActivity, getString(R.string.session_expired), Toast.LENGTH_SHORT).show()
                         }
                    }
                } catch (e: Exception) {
                    Log.e(TAG, "Auth Refresh Failed", e)
                }
            }
        }

        setupHomeScreen()
        loadHomeScreenData()
        
        binding.miniPlayerCloseButton.setOnClickListener {
            miniPlayerManager.closeMiniPlayer()

            // On a profile, keep its state; elsewhere reset everything.
            if (!channelProfileManager.isChannelProfileVisible) {
                returnToProfileSlug = null
            }

            // Resume the home hero video; it was held back so two IVS decoders don't run at once.
            if (isHomeScreenVisible) homeScreenManager.onHomeShown()
        }

        binding.miniPlayerMaximizeArea.setOnClickListener {
            dragToMiniPlayerManager.animateExpand {
                if (channelProfileManager.isChannelProfileVisible) {
                    // Save the visible profile's slug before closing, so back from the player returns here,
                    // not to the profile the stream started from.
                    val profileSlug = channelProfileManager.currentProfileSlug
                    channelProfileManager.closeChannelProfile()
                    exitMiniPlayerMode()
                    if (!profileSlug.isNullOrEmpty()) {
                        returnToProfileSlug = profileSlug
                        screenBeforePlayer = AppScreen.CHANNEL_PROFILE
                    }
                } else {
                    exitMiniPlayerMode()
                }
            }
        }
        
        if (!BuildConfig.DEBUG && prefs.autoUpdateEnabled) {
            settingsPanelManager.checkForUpdates(isSilent = true)
        }
    }

    internal val isStreamPlaying: Boolean
        get() = ivsPlayer?.state == Player.State.PLAYING

    // Playing or buffering/starting; false only once IDLE or ENDED.
    internal val isStreamActive: Boolean
        get() {
            val state = ivsPlayer?.state ?: return false
            return state != Player.State.IDLE && state != Player.State.ENDED
        }

    /** Also true while a channel is still opening, so leaving the player goes to mini player / PiP. */
    internal val isStreamActiveOrOpening: Boolean
        get() = isStreamActive ||
            (::playerManager.isInitialized && playerManager.isOpening && currentChannel != null && !isErrorStateActive)

    internal fun enterMiniPlayerMode() {
        miniPlayerManager.enterMiniPlayerMode()
        homeScreenManager.enterThumbnailMode()

        // Disconnect chat first so the "Chat paused" message is the only marker
        // (pauseChatUi skips its background divider when already paused for low battery).
        if (prefs.lowBatteryModeEnabled && prefs.batterySaverPauseChatInPip && miniPlayerManager.isMiniPlayerMode) {
            pauseChatForLowBatteryMode()
        }

        chatUiManager.pauseChatUi()
    }

    internal fun exitMiniPlayerMode() {
        val wasInMiniPlayer = miniPlayerManager.isMiniPlayerMode
        
        // Snapshot the screen behind the mini player so back from the maximized player returns to it.
        if (wasInMiniPlayer) {
            when {
                channelProfileManager.isChannelProfileVisible -> {
                    screenBeforePlayer = AppScreen.CHANNEL_PROFILE
                    returnToProfileSlug = channelProfileManager.currentProfileSlug
                }
                browseManager.isCategoryDetailsVisible -> {
                    screenBeforePlayer = AppScreen.CATEGORY_DETAILS
                    returnToProfileSlug = null
                }
                binding.browseScreenContainer.root.visibility == View.VISIBLE -> {
                    screenBeforePlayer = AppScreen.BROWSE
                    returnToProfileSlug = null
                }
                binding.followingScreenContainer.root.visibility == View.VISIBLE -> {
                    screenBeforePlayer = AppScreen.FOLLOWING
                    returnToProfileSlug = null
                }
                binding.chatsScreenContainer.root.visibility == View.VISIBLE -> {
                    screenBeforePlayer = AppScreen.CHATS
                    returnToProfileSlug = null
                }
                else -> {
                    screenBeforePlayer = AppScreen.HOME
                    returnToProfileSlug = null
                }
            }
            Log.d(TAG, "exitMiniPlayerMode: snapshot screenBeforePlayer=$screenBeforePlayer, returnToProfileSlug=$returnToProfileSlug")
        }
        
        miniPlayerManager.exitMiniPlayerMode()
        
        chatUiManager.resumeChatUi()
        
        if (prefs.lowBatteryModeEnabled && wasInMiniPlayer) {
            resumeChatForLowBatteryMode()
        }
    }

    internal fun pauseChatForLowBatteryMode() {
        if (isChatPausedForLowBattery) return
        isChatPausedForLowBattery = true

        chatConnectionManager.unsubscribeFromOnlyChat()

        // Render any messages received just before pausing so the divider lands below them.
        chatUiManager.flushPendingMessages()

        // Added straight to the adapter: handleIncomingMessage drops messages while paused.
        // A divider, not the "Background Messages" marker: nothing is buffered here.
        val pausedDivider = ChatMessage(
            id = "low_battery_pause_${System.currentTimeMillis()}",
            content = getString(R.string.chat_paused_battery_saver),
            sender = ChatSender(0, "", null, null),
            type = dev.xacnio.kciktv.shared.data.model.MessageType.DIVIDER
        )
        runOnUiThread {
            chatUiManager.chatAdapter.addMessages(listOf(pausedDivider))
        }
    }

    internal fun resumeChatForLowBatteryMode() {
        if (!isChatPausedForLowBattery) return
        isChatPausedForLowBattery = false
        
        if (chatConnectionManager.isConnected()) {
            binding.chatConnectionContainer.visibility = View.GONE
        } else {
            // Floating reconnect indicator; hides itself once connected.
            binding.chatConnectionContainer.visibility = View.VISIBLE
            binding.chatConnectionProgress.visibility = View.VISIBLE
            binding.chatConnectionContainer.isClickable = false
        }
        
        chatConnectionManager.subscribeToOnlyChat()

        // Append latest history below (no reload) with a "Load Missed Messages" button for the gap.
        currentChannelId?.let { channelId ->
            chatUiManager.loadHistoryAfterReconnect(channelId)
        }
    }

    private fun setupPipReceivers() {
        broadcastManager.registerReceivers()
    }

    private fun setupMediaSession() {
        mediaSessionManager = dev.xacnio.kciktv.mobile.ui.player.MediaSessionManager(this)
        mediaSessionManager.setupMediaSession()
    }

    internal fun updateMediaSessionState(overrideIsPlaying: Boolean? = null) =
        mediaSessionManager.updateMediaSessionState(overrideIsPlaying)

    internal fun hideNotification() = mediaSessionManager.hideNotification()

    private fun getThemeIconRes(): Int = mediaSessionManager.getThemeIconRes()

    internal fun showNotification(overrideIsPlaying: Boolean? = null, forceService: Boolean = false) =
        mediaSessionManager.showNotification(overrideIsPlaying, forceService = forceService)


    private fun setupPlayer() {
        playerManager.externalListener = playerListener
        playerManager.setupPlayer()
        playerGestureManager.setupPlayerGestureDetector()
    }

    @SuppressLint("ClickableViewAccessibility")

    override fun onConfigurationChanged(newConfig: android.content.res.Configuration) {
        super.onConfigurationChanged(newConfig)
        
        val isTabletLike = isTabletOrLargeWindow()
        
        // Skip if in PiP or just left it; checked before the post to catch early timing.
        val shouldSkipAutoLayout = if (::pipStateManager.isInitialized) {
            isInPictureInPictureMode || pipStateManager.suppressAutoFullscreen || pipStateManager.exitedPipMode
        } else {
            isInPictureInPictureMode
        }
        
        if (shouldSkipAutoLayout) {
            Log.d(TAG, "onConfigurationChanged: Skipping auto-layout (inPiP=$isInPictureInPictureMode, suppress=${if (::pipStateManager.isInitialized) pipStateManager.suppressAutoFullscreen else false}, exited=${if (::pipStateManager.isInitialized) pipStateManager.exitedPipMode else false})")
            if (::pipStateManager.isInitialized && pipStateManager.exitedPipMode) {
                pipStateManager.exitedPipMode = false
            }
            // Still update layout managers even when skipping auto-layout
            if (::followingManager.isInitialized) {
                followingManager.updateLayout(newConfig)
            }
            if (::browseManager.isInitialized) {
                browseManager.updateLayout(newConfig)
            }
            return
        }


        // Decide by newConfig.orientation: view sizes inside post() can still be pre-rotation on some
        // devices, which would re-enter fullscreen right after the user exited it.
        val configIsLandscape = newConfig.orientation == android.content.res.Configuration.ORIENTATION_LANDSCAPE
        
        binding.root.post {
            // Flags may have changed while queued.
            if (::pipStateManager.isInitialized && (pipStateManager.suppressAutoFullscreen || pipStateManager.exitedPipMode)) {
                Log.d(TAG, "onConfigurationChanged POST: Suppressing auto-fullscreen after PiP exit")
                pipStateManager.exitedPipMode = false
            } else {
                if (configIsLandscape) {
                    if (binding.playerScreenContainer.visibility == View.VISIBLE) {
                        if (isTabletLike) {
                            if (::fullscreenToggleManager.isInitialized && !fullscreenToggleManager.isSideChatVisible && !fullscreenToggleManager.isTheatreMode) {
                                fullscreenToggleManager.showSideChat(skipAnimation = true)
                            }
                        } else {
                            if (::fullscreenToggleManager.isInitialized && !isFullscreen && !fullscreenToggleManager.isTheatreMode) {
                                fullscreenToggleManager.enterFullscreen()
                            }
                        }
                    }
                } else {
                    if (::fullscreenToggleManager.isInitialized) {

                        val isSideChatPhysicallyVisible = binding.sideChatContainer.visibility == View.VISIBLE
                        if (fullscreenToggleManager.isSideChatVisible || isSideChatPhysicallyVisible || isFullscreen || fullscreenToggleManager.isTheatreMode) {
                            fullscreenToggleManager.exitFullscreen()


                            if (isSideChatPhysicallyVisible) {
                                fullscreenToggleManager.cleanupSideChat()
                            }
                        }
                    }
                }
            }
            

            if (::followingManager.isInitialized) {
                followingManager.updateLayout(newConfig)
            }
            if (::browseManager.isInitialized) {
                browseManager.updateLayout(newConfig)
            }
        }
        if (::streamFeedManager.isInitialized) {
            streamFeedManager.updateLayout(newConfig)
        }
        if (::clipFeedManager.isInitialized) {
            clipFeedManager.updateLayout(newConfig)
        }
        if (::channelProfileManager.isInitialized) {
            channelProfileManager.updateLayoutsForOrientation(newConfig)
        }
    }

    override fun onPictureInPictureModeChanged(isInPictureInPictureMode: Boolean, newConfig: android.content.res.Configuration) {
        super.onPictureInPictureModeChanged(isInPictureInPictureMode, newConfig)
        
        if (::fullscreenToggleManager.isInitialized) {
            if (isInPictureInPictureMode) {
                 if (fullscreenToggleManager.isSideChatVisible) {
                     fullscreenToggleManager.hideSideChat()
                 }
                 fullscreenToggleManager.onEnterPipMode()
            } else {
                 fullscreenToggleManager.onExitPipMode()
            }
        }
        
        // Set before pipStateManager runs so pending onConfigurationChanged posts see it.
        if (!isInPictureInPictureMode && ::pipStateManager.isInitialized) {
            pipStateManager.setSuppressAutoFullscreen(true)
        }
        
        pipStateManager.onPictureInPictureModeChanged(isInPictureInPictureMode)
    }

    private fun restoreUiFromPip() {
        // Handled by PipStateManager
    }
    
    override fun onPause() {
        super.onPause()
        homeScreenManager.onPause()
        // The VOD's place, kept in memory between the once-a-minute writes.
        if (::vodManager.isInitialized) {
            vodManager.saveWatchProgress()
        }
        if (::clipFeedManager.isInitialized) {
            clipFeedManager.onPause()
        }
        if (::streamFeedManager.isInitialized) {
            streamFeedManager.onPause()
        }
        
        // Refresh PiP params before pause so auto-enter works on Android 12+ (e.g. a chat link starting an intent).
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S && prefs.autoPipEnabled) {
            val isPlaying = ivsPlayer?.state == Player.State.PLAYING
            if (isPlaying && !fullscreenToggleManager.isTheatreMode) {
                updatePiPUi()
            }
        }
    }

    internal fun handleRewindRequest() {
        liveDvrManager.handleRewindRequest()
    }

    internal fun returnToLive() {
        liveDvrManager.returnToLive()
    }

    private fun setupPlayerControls() {
        playbackControlManager.setupPlayerControls()
    }

    internal fun startProgressUpdater() = playbackControlManager.startProgressUpdater()

    internal fun stopProgressUpdater() = playbackControlManager.stopProgressUpdater()

    fun getHideOverlayRunnable() = hideOverlayRunnable

    internal fun updateSeekBarProgress() = playbackControlManager.updateSeekBarProgress()

    internal fun updateChatroomHint(chatroom: dev.xacnio.kciktv.shared.data.model.ChatroomInfo?) {
        currentChatroom = chatroom
        if (chatroom != null) {
            chatStateManager.updateChatroom(chatroom)
        }
        updateChatLoginState()
        
        val isSubscribed = chatStateManager.isSubscribedToCurrentChannel
        val isFollowing = chatStateManager.isFollowingCurrentChannel
        val followingSince = chatStateManager.followingSince
        
        val followDurationMinutes: Long = if (isFollowing && followingSince != null) {
            try {
                val followDate = java.time.ZonedDateTime.parse(followingSince)
                val now = java.time.ZonedDateTime.now()
                java.time.Duration.between(followDate, now).toMinutes()
            } catch (e: Exception) {
                0L
            }
        } else {
            0L
        }
        
        val followersMinDuration = chatroom?.followersMinDuration ?: 0
        val meetsFollowRequirement = isFollowing && (followersMinDuration == 0 || followDurationMinutes >= followersMinDuration)
        
        // Priority: not following > not subscribed > emotes > default.
        val hint = when {
            isModeratorOrOwner -> getString(R.string.chat_hint_default)
            chatroom?.followersMode == true && !meetsFollowRequirement -> {
                if (!isFollowing) {
                    if (followersMinDuration > 0) {
                        getString(R.string.chat_hint_follower_min_duration, followersMinDuration)
                    } else {
                        getString(R.string.chat_hint_followers_only)
                    }
                } else {
                    val remainingMinutes = (followersMinDuration - followDurationMinutes).coerceAtLeast(1)
                    getString(R.string.chat_hint_follower_remaining, remainingMinutes.toInt())
                }
            }
            // Only reached once the follow requirement is met (or inactive).
            chatroom?.subscribersMode == true -> {
                if (isSubscribed) {
                    getString(R.string.chat_hint_default)
                } else {
                    getString(R.string.chat_hint_subscribers_only)
                }
            }
            chatroom?.emotesMode == true -> {
                getString(R.string.chat_hint_emotes_only)
            }
            // Slow mode doesn't block, so it lands here.
            else -> getString(R.string.chat_hint_default)
        }
        binding.chatInput.hint = hint

        // Only while waiting on the follow duration: the countdown posts with no delay and its
        // "met" branch calls updateChatroomHint() again, so running it always spins the main thread.
        val isWaitingForFollowDuration = chatroom?.followersMode == true &&
            isFollowing && followingSince != null &&
            followersMinDuration > 0 && followDurationMinutes < followersMinDuration
        if (isWaitingForFollowDuration) {
            chatInputStateManager.startFollowersCountdown()
        } else {
            chatInputStateManager.stopFollowersCountdown()
        }
        
        chatUiManager.updateChatModeIndicators()
        
        modActionsManager.notifyModActionsUpdate()
    }

    private fun handleChatroomEvent(event: String, data: String? = null) {
        chatEventHandler.handleEvent(event, data)
    }

    internal fun onStreamerIsLive() {
        runOnUiThread {
            currentChannel?.let { loadStreamUrl(it) }
        }
    }

    internal fun onLivestreamUpdated(ls: dev.xacnio.kciktv.shared.data.model.LivestreamUpdatedData) {
        val cat = ls.categories?.firstOrNull()
        val updated = currentChannel?.copy(
            title = ls.sessionTitle ?: currentChannel?.title,
            categoryName = cat?.name ?: currentChannel?.categoryName,
            categorySlug = cat?.slug ?: currentChannel?.categorySlug,
            categoryId = cat?.id ?: currentChannel?.categoryId,
            isMature = ls.isMature ?: currentChannel?.isMature ?: false,
            // The event also fires for title/category changes and may carry an empty tag list.
            tags = ls.tags?.takeIf { it.isNotEmpty() } ?: currentChannel?.tags,
            language = ls.langIso ?: currentChannel?.language
        ) ?: return
        currentChannel = updated
        val idx = currentChannelIndex
        if (idx >= 0 && idx < allChannels.size) {
            allChannels[idx] = updated
        }
        channelUiManager.updateStreamMetadata(updated)
    }

    internal fun updateChatOverlayState() {
        overlayManager.updateChatOverlayState()
    }

    internal fun updatePollUI(poll: dev.xacnio.kciktv.shared.data.model.PollData) {
        overlayManager.updatePollUI(poll)
    }

    private fun startPollTimer() = pollTimerManager.startPollTimer()

    private fun handlePollCompletion(poll: dev.xacnio.kciktv.shared.data.model.PollData) = pollTimerManager.handlePollCompletion(poll)

    internal fun stopPollTimer() = pollTimerManager.stopPollTimer()

    private fun voteInPoll(optionId: Int) = pollTimerManager.voteInPoll(optionId)

    internal fun addSystemMessage(content: String, iconResId: Int? = null) =
        chatSystemMessageManager.addSystemMessage(content, iconResId)

    internal fun addInfoMessage(content: String) = chatSystemMessageManager.addInfoMessage(content)

    internal fun updateChatLoginState() {
        authManager.updateChatLoginState()
    }

    internal fun isUserLockedByChatMode(): Boolean {
        if (isModeratorOrOwner) return false
        
        if (currentChatroom?.subscribersMode == true && !isSubscribedToCurrentChannel) {
            return true
        }
        
        return false
    }

    internal fun updateUserHeaderState() {
        authManager.updateUserHeaderState()
        // Re-check whenever the header is rebuilt, since login state may have changed.
        if (::dailyRewardManager.isInitialized) {
            dailyRewardManager.refreshRewardAvailability()
        }
    }

    private fun updateLoginButtonState() {
    }

    private fun showLanguageFilterDialog() = languageFilterManager.showLanguageFilterDialog()

    private fun setupBottomNavigation() {
        binding.mainBottomNavigation.setOnItemSelectedListener { item ->
             updateNavVisualsById(item.itemId)
             
             if (isNavigationProgrammatic) return@setOnItemSelectedListener true
             
             handleNavigation(item.itemId)
        }
    }

    private fun setupClickListeners() {
        setupBottomNavigation()

        binding.mobileLoginBtn.setOnClickListener {
            startActivity(Intent(this, LoginActivity::class.java))
        }

        binding.mobileSettingsBtn.setOnClickListener {
            settingsPanelManager.showSettingsPanel()
        }
        binding.mobileDailyRewardBtn.setOnClickListener {
            dailyRewardManager.showDailyRewardDialog()
        }
        binding.videoSettingsButton.setOnClickListener {
            showVideoSettingsDialog()
        }
        binding.fullscreenButton.setOnClickListener {
            if (isFullscreen) exitFullscreen() else enterFullscreen()
        }
        binding.fullscreenButton.setOnLongClickListener {
            fullscreenToggleManager.enterTheatreMode()
            true
        }
        
        binding.theatreModeButton.setOnClickListener {
            if (!fullscreenToggleManager.isTheatreMode) {
                fullscreenToggleManager.enterTheatreMode()
            } else {
                fullscreenToggleManager.exitTheatreMode()
            }
        }
        binding.muteButton.setOnClickListener {
            toggleMute()
        }
        binding.videoQualityBadge.setOnClickListener {
            val mode = vodManager.currentPlaybackMode
            // Clips are a single-quality MP4.
            if (mode != dev.xacnio.kciktv.mobile.ui.player.VodManager.PlaybackMode.CLIP) {
                showVideoSettingsDialog()
            }
        }

        binding.retryButton.setOnClickListener {
            playCurrentChannel()
        }
        binding.videoContainer.setOnClickListener {
            toggleOverlay()
        }
        binding.playPauseOverlay.setOnClickListener {
            toggleOverlay()
        }
        binding.playPauseButton.setOnClickListener {
            togglePlayPause()
        }
        binding.mentionsButton.setOnClickListener {
            showMentionsBottomSheet()
        }
        binding.settingsBackButton.setOnClickListener {
            hideSettingsPanel()
        }
        binding.pinnedExpand.setOnClickListener {
            overlayManager.togglePinnedMessageExpansion()
        }
        binding.pinnedClose.setOnClickListener {
            overlayManager.hidePinnedMessageManually()
        }
        binding.restorePinnedMessage.setOnClickListener {
            overlayManager.restorePinnedMessageManually()
        } 
        binding.pollExpand.setOnClickListener {
            overlayManager.togglePollExpansion()
        }
        binding.pollCloseButton.setOnClickListener {
            overlayManager.hidePollManually()
        }
        binding.restorePoll.setOnClickListener {
            overlayManager.restorePollManually()
        }
        binding.predictionCloseButton.setOnClickListener {
            overlayManager.hidePredictionManually()
        }
        binding.restorePrediction.setOnClickListener {
            overlayManager.restorePredictionManually()
        }
        // Long press unpins (moderators/owners only).
        binding.pinnedMessageContainer.setOnLongClickListener {
            if (isModeratorOrOwner && prefs.isLoggedIn) {
                overlayManager.showUnpinConfirmationDialog()
                true
            } else {
                false
            }
        }
        binding.chatErrorClose.setOnClickListener {
            binding.chatErrorContainer.visibility = View.GONE
        }
        binding.chatStatusClose.setOnClickListener {
            binding.chatStatusContainer.visibility = View.GONE
            mainHandler.removeCallbacks(hideStatusRunnable)
        }
        binding.blerpButton.setOnClickListener {
            if (currentBlerpUrl == null) return@setOnClickListener
            val slug = currentChannel?.slug
            if (slug == null) openBlerpWebSheet() else blerpNativeSheet.show(slug)
        }

        binding.activeChattersButton.setOnClickListener {
            activeChattersManager.showSheet()
        }

        binding.activityFeedButton.setOnClickListener {
            val slug = currentChannel?.slug ?: return@setOnClickListener
            activityFeedManager.showActivityFeed(slug)
        }

        binding.modLogButton.setOnClickListener {
            modLogManager.showModLog()
        }

        binding.modMenuButton.setOnClickListener {
            modActionsManager.showModActionsSheet()
        }

        binding.rewardQueueIcon.setOnClickListener {
            rewardQueueManager.showSheet()
        }

    }

    override fun dispatchTouchEvent(ev: android.view.MotionEvent): Boolean {
        // A touch on the chat input area delays the dock from folding away.
        if (ev.action == android.view.MotionEvent.ACTION_DOWN && ::binding.isInitialized) {
            val r = android.graphics.Rect()
            if (binding.chatInputRoot.getGlobalVisibleRect(r) && r.contains(ev.rawX.toInt(), ev.rawY.toInt())) {
                chatDock.onTouchDown(ev.rawX.toInt(), ev.rawY.toInt())
            }
        }
        if (ev.action == android.view.MotionEvent.ACTION_DOWN) {
            try {
                if (::binding.isInitialized && binding.emotePanelContainer.visibility == View.VISIBLE) {
                    val panelRect = android.graphics.Rect()
                    binding.emotePanelContainer.getGlobalVisibleRect(panelRect)

                    val inputRect = android.graphics.Rect()
                    binding.chatInputRoot.getGlobalVisibleRect(inputRect)

                    val x = ev.rawX.toInt()
                    val y = ev.rawY.toInt()

                    if (!panelRect.contains(x, y) && !inputRect.contains(x, y)) {
                        emotePanelManager.toggleEmotePanel(false)
                        return true
                    }
                }
            } catch (e: Exception) {
            }
        }

        return super.dispatchTouchEvent(ev)
    }

    private fun togglePlayPause() = playerControlsManager.togglePlayPause()

    internal fun showAboutDialog() {
        val dialog = dev.xacnio.kciktv.mobile.ui.glass.GlassSheet.dialog(this, R.style.BottomSheetDialogTheme)
        val view = layoutInflater.inflate(R.layout.bottom_sheet_about, null)
        dialog.setContentView(view)

        try {
            val pInfo = packageManager.getPackageInfo(packageName, 0)
            view.findViewById<android.widget.TextView>(R.id.aboutVersionText)?.text = 
                getString(R.string.about_version_format, pInfo.versionName)
        } catch (_: Exception) {}

        val openLink = { url: String ->
            dev.xacnio.kciktv.mobile.util.DialogUtils.showLinkConfirmationDialog(this, url)
        }

        view.findViewById<android.view.View>(R.id.btnRepo)?.setOnClickListener {
            openLink(getString(R.string.url_repo))
        }
        
        view.findViewById<android.view.View>(R.id.btnGithub)?.setOnClickListener {
            openLink(getString(R.string.url_github))
        }
        
        view.findViewById<android.view.View>(R.id.btnCoffee)?.setOnClickListener {
            openLink(getString(R.string.url_coffee))
        }

        dialog.findViewById<android.view.View>(com.google.android.material.R.id.design_bottom_sheet)?.let {
            val behavior = com.google.android.material.bottomsheet.BottomSheetBehavior.from(it)
            behavior.state = com.google.android.material.bottomsheet.BottomSheetBehavior.STATE_EXPANDED
            behavior.skipCollapsed = true
            it.setBackgroundResource(R.drawable.bg_bottom_sheet)
        }

        dialog.show()
    }

    internal fun showSettingsPanel() = settingsPanelManager.showSettingsPanel()
    
    private fun hideSettingsPanel() = settingsPanelManager.hideSettingsPanel()

    private fun showLogoutConfirmDialog() = authManager.showLogoutConfirmDialog()

    internal fun loadChannelBySlug(slug: String) = channelLoadManager.loadChannelBySlug(slug)

    @SuppressLint("InflateParams")
    private fun showVideoSettingsDialog() = videoSettingsDialogManager.showVideoSettingsDialog()

    private fun showQualitySelector() {
    }

    internal fun updateContextualChannelInfo(username: String, verified: Boolean, followers: Int, isFollowing: Boolean) =
        channelUiManager.updateContextualChannelInfo(username, verified, followers, isFollowing)

    internal fun playChannel(channel: ChannelItem, originScreen: AppScreen? = null) {
        // A standalone chat stays open underneath the full player.
        chatRoomScreen.setCovered(true)
        secureChatScreen.setCovered(true)
        fullscreenToggleManager.hasAutoEnteredTheatreMode = false
        Log.d(TAG, "playChannel() called: slug=${channel.slug}, originScreen=$originScreen")
        Log.d(TAG, "  returnToProfileSlug=$returnToProfileSlug, isChannelProfileVisible=${channelProfileManager.isChannelProfileVisible}")
        Log.d(TAG, "  isMiniPlayerMode=${miniPlayerManager.isMiniPlayerMode}, currentChannel=${currentChannel?.slug}")
        
        // returnToProfileSlug was already set by openChannel().
        
        screenBeforePlayer = originScreen ?: currentScreen
        
        if (!returnToCategoryDetails) {
            returnToCategoryDetails = (screenBeforePlayer == AppScreen.CATEGORY_DETAILS) ||
                                     (::browseManager.isInitialized && browseManager.isCategoryDetailsVisible) || 
                                     binding.categoryDetailsContainer.root.visibility == View.VISIBLE
        }
        
        previousScreenId = when {
            ::channelProfileManager.isInitialized && channelProfileManager.isChannelProfileVisible -> R.id.channelProfileContainer
            returnToProfileSlug != null -> R.id.channelProfileContainer
            ::browseManager.isInitialized && browseManager.isCategoryDetailsVisible -> R.id.categoryDetailsContainer
            binding.channelProfileContainer.root.visibility == View.VISIBLE -> R.id.channelProfileContainer
            binding.categoryDetailsContainer.root.visibility == View.VISIBLE -> R.id.categoryDetailsContainer
            binding.browseScreenContainer.root.visibility == View.VISIBLE -> R.id.browseScreenContainer
            binding.followingScreenContainer.root.visibility == View.VISIBLE -> R.id.followingScreenContainer
            binding.chatsScreenContainer.root.visibility == View.VISIBLE -> R.id.chatsScreenContainer
            // The search overlay is skipped on purpose: what matters is the screen underneath it
            else -> R.id.homeScreenContainer
        }

        if (miniPlayerManager.isMiniPlayerMode) exitMiniPlayerMode()
        vodManager.currentPlaybackMode = dev.xacnio.kciktv.mobile.ui.player.VodManager.PlaybackMode.LIVE
        updatePlaybackUI()
        
        playerManager.cancelLoadingOperations()
        
        ivsPlayer?.pause()
        stopChatWebSocket()
        vodManager.stopVodChatReplay()
        viewerCountHandler.removeCallbacks(viewerCountRunnable)
        currentLivestreamId = null
        playbackStatusManager.stopUptimeUpdater()
        playbackControlManager.stopProgressUpdater()
        
        chatUiManager.reset()
        chatUiManager.resumeChatUi()

        // Always start in portrait layout; in landscape, onConfigurationChanged then applies split-screen.
        if (::fullscreenToggleManager.isInitialized) {
             fullscreenToggleManager.cleanupSideChat(forceReset = true)
             fullscreenToggleManager.exitFullscreen(forceCleanReset = true)
             
             // Skip if side chat is already up (exitFullscreen may have just set it).
             if (!fullscreenToggleManager.isSideChatVisible) {
                 val params = binding.videoContainer.layoutParams as ConstraintLayout.LayoutParams
                 params.dimensionRatio = "H,16:9"
                 params.width = 0 
                 params.height = 0
                 params.startToStart = ConstraintLayout.LayoutParams.PARENT_ID
                 params.endToEnd = ConstraintLayout.LayoutParams.PARENT_ID
                 params.topToTop = ConstraintLayout.LayoutParams.PARENT_ID
                 params.bottomToBottom = ConstraintLayout.LayoutParams.PARENT_ID
                 params.verticalBias = 0.0f
                 params.endToStart = ConstraintLayout.LayoutParams.UNSET
                 binding.videoContainer.layoutParams = params
             }
             
             if (isTabletOrLargeWindow()) {
                  binding.root.viewTreeObserver.addOnGlobalLayoutListener(object : android.view.ViewTreeObserver.OnGlobalLayoutListener {
                       override fun onGlobalLayout() {
                            binding.root.viewTreeObserver.removeOnGlobalLayoutListener(this)
                            
                            val rootWidth = binding.root.width
                            val rootHeight = binding.root.height
                            val isActuallyLandscape = rootWidth > rootHeight
                            val isSideChatAlreadyVisible = fullscreenToggleManager.isSideChatVisible
                            Log.d(TAG, "playChannel layout check: isActuallyLandscape=$isActuallyLandscape, isSideChatVisible=$isSideChatAlreadyVisible, root=${rootWidth}x${rootHeight}")
                            
                            if (isActuallyLandscape && !isSideChatAlreadyVisible) {
                                 Log.d(TAG, "playChannel: Calling showSideChat")
                                 fullscreenToggleManager.showSideChat(skipAnimation = true)
                            } else {
                                 Log.d(TAG, "playChannel: NOT calling showSideChat (landscape=$isActuallyLandscape, sideChatVisible=$isSideChatAlreadyVisible)")
                            }
                       }
                  })
             }
        }

        currentChannel = channel
        currentChannelIndex = allChannels.indexOfFirst { it.slug == channel.slug }
        
        emoteComboManager.clear()
        floatingEmoteManager.clear()

        mentionsManager.switchToChannel(channel.slug)

        prefs.lastWatchedChannelSlug = channel.slug
        prefs.saveRecentWatchedSlug(channel.slug)
        
        // actionBar visibility belongs to ChannelUiManager's animations; setting it here breaks them.
        binding.chatContainer.visibility = View.VISIBLE
        
        val wasPlayerVisible = binding.playerScreenContainer.visibility == View.VISIBLE
        binding.playerScreenContainer.visibility = View.VISIBLE
        // Cover the video area the instant the container appears — no gap for a stale frame.
        binding.loadingOverlay.visibility = View.VISIBLE
        binding.loadingOverlay.bringToFront()
        updateNavigationBarColor(true)
        
        val hideOtherScreens = {
            binding.mobileHeader.visibility = View.GONE
            binding.homeScreenContainer.root.visibility = View.GONE
            binding.browseScreenContainer.root.visibility = View.GONE
            binding.followingScreenContainer.root.visibility = View.GONE
            binding.chatsScreenContainer.root.visibility = View.GONE
            binding.searchContainer.visibility = View.GONE
            binding.categoryDetailsContainer.root.visibility = View.GONE
            binding.channelProfileContainer.root.visibility = View.GONE
            if (::channelProfileManager.isInitialized) {
                channelProfileManager.isChannelProfileVisible = false
            }
            binding.bottomNavContainer.visibility = View.GONE
            binding.bottomNavGradient.visibility = View.GONE
            
            if (::streamFeedManager.isInitialized) {
                streamFeedManager.feedRootView?.visibility = View.GONE
            }
            if (::clipFeedManager.isInitialized) {
                clipFeedManager.feedRootView?.visibility = View.GONE
            }
        }
        
        if (!wasPlayerVisible &&
            dev.xacnio.kciktv.mobile.ui.player.PlayerTransition.run(binding.playerScreenContainer, binding.videoContainer, hideOtherScreens, transitionUi())
        ) {
            // The picture it was opened from flies into the video area; the rest unrolls below.
        } else if (!wasPlayerVisible) {
            binding.playerScreenContainer.translationY = resources.displayMetrics.heightPixels.toFloat()
            binding.playerScreenContainer.animate()
                .translationY(0f)
                .setDuration(300)
                .setInterpolator(android.view.animation.DecelerateInterpolator())
                .withEndAction { hideOtherScreens() }
                .start()
        } else {
            dev.xacnio.kciktv.mobile.ui.player.PlayerTransition.drop()
            hideOtherScreens()
        }

        isHomeScreenVisible = false

        analytics.logChannelView()

        showLoading()
        updateChannelUI(channel)

        val thumbUrl = channel.thumbnailUrl ?: Constants.Urls.DEFAULT_LIVESTREAM_THUMBNAIL
        com.bumptech.glide.Glide.with(this)
            .asBitmap()
            .load(thumbUrl)
            .into(object : com.bumptech.glide.request.target.CustomTarget<android.graphics.Bitmap>() {
                override fun onResourceReady(resource: android.graphics.Bitmap, transition: com.bumptech.glide.request.transition.Transition<in android.graphics.Bitmap>?) {
                        if (resource.height > resource.width && !fullscreenToggleManager.isTheatreMode) {
                            fullscreenToggleManager.hasAutoEnteredTheatreMode = true
                            fullscreenToggleManager.updateVideoSize(resource.width, resource.height)
                            fullscreenToggleManager.enterTheatreMode()
                        }
                }
                override fun onLoadCleared(placeholder: android.graphics.drawable.Drawable?) {}
            })
  
        loadStreamUrl(channel)
        
        if (vodManager.currentPlaybackMode == dev.xacnio.kciktv.mobile.ui.player.VodManager.PlaybackMode.LIVE) {
            connectToChat(channel)
        }
        // The ban list (thousands of entries, seconds to download) is never fetched up front: a
        // moderator asks for it from a banned user's card (ChannelLoadManager.banFor).
        fetchChannelFollowStatus(channel.slug)
        
        chatStateManager.isPinnedMessageExpanded = false
        chatStateManager.isPinnedMessageHiddenByManual = false
        binding.restorePinnedMessage.visibility = View.GONE
        updatePinnedMessageUIState()
        
        chatStateManager.currentPrediction = null
        overlayManager.fetchInitialPrediction(channel.slug)
        
        binding.pollContainer.visibility = View.GONE
        binding.restorePoll.visibility = View.GONE
        currentPoll = null
        chatStateManager.isPollHiddenManually = false
        chatStateManager.isPollCompleting = false
        pollTimerManager.stopPollTimer()
        
        // Info panel only; playback controls stay hidden for now.
        showOverlay(showControls = false)

        chatRulesManager.checkAndShowRules(channel)

    }

    internal fun playCurrentChannel() = channelLoadManager.playCurrentChannel()

    private fun fetchCurrentChannelBans(slug: String) = channelLoadManager.fetchCurrentChannelBans(slug)

    private fun fetchChannelFollowStatus(channelSlug: String) = channelUiManager.fetchChannelFollowStatus(channelSlug)

    private fun updateChannelUI(channel: ChannelItem) = channelUiManager.updateChannelUI(channel)

    internal fun updatePlaybackUI() {
        channelUiManager.updatePlaybackUI()
        // The info panel's download chip is there for a VOD or a clip only.
        infoPanelExpander.refresh()
    }

    internal fun stopChatWebSocket() {
        android.util.Log.d("MobilePlayerActivity", "stopChatWebSocket() called")
        chatUiManager.stopFlushing()
        chatConnectionManager.disconnect()
        dev.xacnio.kciktv.shared.chats.ChatsHub.setPlayerChatroom(null)
    }

    internal fun playVideo(video: dev.xacnio.kciktv.shared.data.model.ChannelVideo, channelData: Any, startPositionMs: Long = 0L) {
        if (channelProfileManager.isChannelProfileVisible) {
            val slug = when (channelData) {
                is dev.xacnio.kciktv.shared.data.model.ChannelDetailResponse -> channelData.slug
                is ChannelItem -> channelData.slug
                else -> null
            }
            if (!slug.isNullOrEmpty()) {
                returnToProfileSlug = slug
            }
            screenBeforePlayer = AppScreen.CHANNEL_PROFILE
            previousScreenId = R.id.channelProfileContainer
        } else if (binding.followingScreenContainer.root.visibility == View.VISIBLE) {
            returnToProfileSlug = null
            screenBeforePlayer = AppScreen.FOLLOWING
            previousScreenId = R.id.followingScreenContainer
        } else {
            returnToProfileSlug = null
            if (binding.browseScreenContainer.root.visibility == View.VISIBLE) {
                 screenBeforePlayer = AppScreen.BROWSE
                 previousScreenId = R.id.browseScreenContainer
            }
        }

        dvrPlaybackUrl = null
        
        var pos = startPositionMs
        if (pos == 0L) {
            val videoId = video.uuid ?: video.id?.toString()
            if (videoId != null) {
                val saved = prefs.getVodProgress(videoId)
                if (saved != null) {
                    pos = saved.watchedDuration
                    if (!uniffi.kciktv_mobile.vodResumable(pos, saved.duration)) {
                       pos = 0L
                    }
                }
            }
        }
        
        vodManager.playVideo(video, channelData, pos)
    }

    internal fun playClip(clip: dev.xacnio.kciktv.shared.data.model.ChannelClip, channelData: Any) {
        if (channelProfileManager.isChannelProfileVisible) {
            val slug = when (channelData) {
                is dev.xacnio.kciktv.shared.data.model.ChannelDetailResponse -> channelData.slug
                is ChannelItem -> channelData.slug
                else -> null
            }
            if (!slug.isNullOrEmpty()) {
                returnToProfileSlug = slug
            }
            screenBeforePlayer = AppScreen.CHANNEL_PROFILE
            previousScreenId = R.id.channelProfileContainer
        } else if (binding.followingScreenContainer.root.visibility == View.VISIBLE) {
            returnToProfileSlug = null
            screenBeforePlayer = AppScreen.FOLLOWING
            previousScreenId = R.id.followingScreenContainer
        } else {
            returnToProfileSlug = null
            if (binding.browseScreenContainer.root.visibility == View.VISIBLE) {
                 screenBeforePlayer = AppScreen.BROWSE
                 previousScreenId = R.id.browseScreenContainer
            }
        }

        dvrPlaybackUrl = null
        vodManager.playClip(clip, channelData)
    }

    // Clips count too.
    internal val isVodPlaying: Boolean get() = vodManager.currentPlaybackMode != dev.xacnio.kciktv.mobile.ui.player.VodManager.PlaybackMode.LIVE
    internal val currentVodUuid: String? get() = vodManager.currentVideo?.uuid

    internal fun loadStreamUrl(channel: ChannelItem) {
        playerManager.loadStreamUrl(channel)
    }

    internal val sessionManager = dev.xacnio.kciktv.mobile.ui.session.ChannelSessionManager(this)

    private fun connectToChat(channel: ChannelItem) {
        sessionManager.startChannelSession(channel)
    }

    internal fun rebindCurrentChannelSession() {
        currentChannel?.let { sessionManager.startChannelSession(it) }
    }

    internal fun softRebindForAccountSwitch() {
        sessionManager.reconnectForAccountSwitch()
    }

    /** Marks the current auth identity as handled so onResume doesn't redo a full rebind (reloading chat). */
    internal fun syncKnownAuthState() {
        lastKnownLoggedIn = prefs.isLoggedIn
        lastKnownActiveAccountId = prefs.activeAccountId
    }

    internal val isWebViewManagerReady: Boolean get() = ::webViewManager.isInitialized
    
    private fun setupQuickEmoteBar() = quickEmoteBarManager.setupQuickEmoteBar()

    internal fun updateQuickEmoteBar() = quickEmoteBarManager.updateQuickEmoteBar()

    internal fun addRecentEmote(emote: Emote) = quickEmoteBarManager.addRecentEmote(emote)
    
    private fun updateEmoteSubscriptionStatus() {
        emotePanelManager.updateSubscriptionStatus()
        
        quickEmoteBarManager.updateSubscriptionStatus(chatStateManager.isSubscribedToCurrentChannel)
        
        runOnUiThread {
            quickEmoteBarManager.updateQuickEmoteBar()
        }
    }

    private var seekAnimAccumulator = 0
    private val seekAnimResetRunnable = Runnable { seekAnimAccumulator = 0 }

    internal fun showSeekAnimation(seconds: Int) {
        mainHandler.removeCallbacks(seekAnimResetRunnable)
        
        if ((seconds > 0 && seekAnimAccumulator < 0) || (seconds < 0 && seekAnimAccumulator > 0)) {
            seekAnimAccumulator = 0
        }
        
        seekAnimAccumulator += seconds
        
        val text = if (seekAnimAccumulator > 0) "+${seekAnimAccumulator}s" else "${seekAnimAccumulator}s"
        val view = if (seconds > 0) binding.forwardSeekAnim else binding.rewindSeekAnim
        val otherView = if (seconds > 0) binding.rewindSeekAnim else binding.forwardSeekAnim
        
        otherView.visibility = View.GONE
        otherView.animate().cancel()
        
        view.apply {
            this.text = text
            visibility = View.VISIBLE
            alpha = 1f
            animate().cancel()
            
            animate()
                .alpha(0f)
                .setDuration(600)
                .setStartDelay(500)
                .withEndAction { visibility = View.GONE }
                .start()
        }
        
        mainHandler.postDelayed(seekAnimResetRunnable, 1000)
    }

    private fun togglePinnedMessageExpansion() {
        overlayManager.togglePinnedMessageExpansion()
    }

    internal fun updatePinnedMessageUIState() {
        overlayManager.updatePinnedMessageUIState()
    }

    private fun hidePinnedMessageManually() {
        overlayManager.hidePinnedMessageManually()
    }

    private fun togglePollExpansion() {
        overlayManager.togglePollExpansion()
    }

    internal fun updatePollUIState() {
        overlayManager.updatePollUIState()
    }

    private fun hidePollManually() {
        overlayManager.hidePollManually()
    }

    private fun restorePollManually() {
        overlayManager.restorePollManually()
    }

    private fun showUnpinConfirmationDialog() {
        overlayManager.showUnpinConfirmationDialog()
    }
    
    private fun unpinMessageFromChannel(slug: String) {
        val token = prefs.authToken
        if (token == null) {
            Toast.makeText(this, getString(R.string.login_required), Toast.LENGTH_SHORT).show()
            return
        }
        
        lifecycleScope.launch {
            val result = repository.unpinMessage(slug, token)
            result.onSuccess {
                runOnUiThread {
                    Toast.makeText(this@MobilePlayerActivity, getString(R.string.pin_removed), Toast.LENGTH_SHORT).show()
                    // The server also sends PinnedMessageDeletedEvent.
                    android.transition.TransitionManager.beginDelayedTransition(binding.chatContainer)
                    binding.pinnedMessageContainer.visibility = View.GONE
                    binding.restorePinnedMessage.visibility = View.GONE
                    chatStateManager.isPinnedMessageHiddenByManual = false
                }
            }.onFailure { error ->
                runOnUiThread {
                    Toast.makeText(this@MobilePlayerActivity, getString(R.string.error_format, error.message), Toast.LENGTH_SHORT).show()
                }
            }
        }
    }

    internal fun showOfflineState(bannerUrl: String?, bannerSrc: String?, defaultBannerUrl: String?, bannerSrcset: String? = null) {
        playerManager.showOfflineState(bannerUrl, bannerSrc, defaultBannerUrl, bannerSrcset)
    }

    internal fun updateMentionsBadge() {
        mentionsManager.updateMentionsBadge()
    }

    private fun showMentionsBottomSheet() {
        mentionsManager.showMentionsBottomSheet()
    }

    private fun showAccountPopupMenu(anchor: View) = accountPopupManager.showAccountPopupMenu(anchor)

    internal fun showCollectiblesScreen() = collectiblesManager.show()

    internal fun showDropsScreen() = dropsManager.show()

    internal fun showRewardsHub() = rewardsHubManager.show()

    @SuppressLint("InflateParams")
    internal fun showChatSettingsSheet(startOnProfile: Boolean = false) {
        chatSettingsSheetManager.showChatSettingsSheet(startOnProfile)
    }

    internal fun toggleEmotePanel() {
        emotePanelManager.toggleEmotePanel()
    }

    internal fun appendEmoteToInput(editText: android.widget.EditText, emote: Emote) {
        val name = emote.name
        val editable = editText.text ?: return
        
        val start = editText.selectionStart.coerceAtLeast(0)
        val needsLeadingSpace = start > 0 && editable[start - 1] != ' '
        
        val insertText = (if (needsLeadingSpace) " " else "") + name + " "
        editable.insert(start, insertText)
        
        editText.setSelection((start + insertText.length).coerceAtMost(editable.length))
    }

    internal fun captureVideoScreenshot() = screenshotManager.captureVideoScreenshot()

    internal fun showError(message: String) = loadingStateManager.showError(message)

    internal fun showLoading() = loadingStateManager.showLoading()

    internal fun hideLoading() = loadingStateManager.hideLoading()

    private fun toggleOverlay() = overlayControlManager.toggleOverlay()

    internal fun showOverlay(showControls: Boolean = true) = overlayControlManager.showOverlay(showControls)

    internal fun hideOverlay() = overlayControlManager.hideOverlay()

    internal fun handleScreenTap() = overlayControlManager.handleScreenTap()

    private fun fetchCurrentViewerCount() = viewerCountManager.fetchCurrentViewerCount()

    internal fun formatStreamTime(seconds: Long): String = viewerCountManager.formatStreamTime(seconds)

    internal fun getLocalizedLanguageName(isoCode: String): String =
        languageFilterManager.getLocalizedLanguageName(isoCode)

    private fun enterFullscreen() = fullscreenToggleManager.enterFullscreen()

    private fun exitFullscreen() = fullscreenToggleManager.exitFullscreen()

    private fun toggleMute() = playerControlsManager.toggleMute()

    internal fun formatViewerCount(count: Long): String = viewerCountManager.formatViewerCount(count)

    internal fun getLanguageName(code: String?): String =
        languageFilterManager.getLanguageName(code)

    internal fun restoreSavedCookies() = webViewManager.restoreSavedCookies()
    
    @OptIn(kotlinx.coroutines.ExperimentalCoroutinesApi::class)
    internal suspend fun fetchHistoryViaWebView(channelId: Long, userId: Long, cursor: String?) =
        webViewManager.fetchHistoryViaWebView(channelId, userId, cursor)

    internal fun performFollowViaWebView(slug: String, token: String, isFollow: Boolean) =
        webViewManager.performFollowViaWebView(slug, token, isFollow)

    private fun setupNotifications() {
        try {
            androidx.work.WorkManager.getInstance(applicationContext).cancelUniqueWork("StreamNotificationWork")
        } catch (e: Exception) {
            Log.e(TAG, "Failed to cancel notification work", e)
        }
        
        if (Build.VERSION.SDK_INT >= 33) {
            if (checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS) != android.content.pm.PackageManager.PERMISSION_GRANTED) {
                requestPermissions(arrayOf(android.Manifest.permission.POST_NOTIFICATIONS), 101)
            }
        }
    }
    
    internal fun updateFollowButtonState() = infoPanelManager.updateFollowButtonState()

    private fun setupInfoPanelListeners() = infoPanelManager.setupInfoPanelListeners()

    internal fun followChannel(channel: ChannelItem) = infoPanelManager.followChannel(channel)
    
    internal fun showUnfollowDialog(channel: ChannelItem) = infoPanelManager.showUnfollowDialog(channel)

    override fun onUserLeaveHint() {
        pipManager.handleUserLeaveHint()
        super.onUserLeaveHint()
    }

    private fun enterPipMode(): Boolean = pipManager.enterPipMode()

    internal fun updatePiPUi(overrideIsPlaying: Boolean? = null) = pipManager.updatePiPUi(overrideIsPlaying)

    @RequiresApi(Build.VERSION_CODES.O)
    private fun getPipParams(overrideIsPlaying: Boolean? = null) = pipManager.getPipParams(overrideIsPlaying)

    internal fun dismissAllBottomSheets() = bottomSheetManager.dismissAllBottomSheets()

    internal fun trackBottomSheet(sheet: com.google.android.material.bottomsheet.BottomSheetDialog) =
        bottomSheetManager.trackBottomSheet(sheet)

    override fun onStart() {
        super.onStart()
        // Encrypted messages: relays while the app is on screen.
        dev.xacnio.kciktv.shared.messenger.SecureMessaging.onForeground(this)
        exitedPipMode = false
        
        setForcedQualityLimit(null)
        
        // Restore UI after background audio; PiP is restored by PipStateManager.exitPipMode().
        val isInPip = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.N) isInPictureInPictureMode else false
        if (!isInPip && !miniPlayerManager.isMiniPlayerMode) {
            val shouldShowNav = binding.playerScreenContainer.visibility != View.VISIBLE
            binding.bottomNavContainer.visibility = if (shouldShowNav) View.VISIBLE else View.GONE
            binding.bottomNavGradient.visibility = if (shouldShowNav) View.VISIBLE else View.GONE
            
            if (currentChannel != null) {
                if (binding.chatContainer.visibility != View.VISIBLE) {
                    binding.chatContainer.visibility = View.VISIBLE
                }
                if (binding.playerScreenContainer.visibility == View.VISIBLE) {
                    binding.bottomSheetCoordinator.visibility = View.VISIBLE
                    updateChatroomHint(currentChatroom)
                }
            }
        }
        
        if (keepingChatAliveInBackground) {
            keepingChatAliveInBackground = false
            hideNotification()
        }

        chatUiManager.resumeChatUi()

        // Paired with the cancel in onStop.
        if (currentLivestreamId != null) {
            viewerCountHandler.removeCallbacks(viewerCountRunnable)
            viewerCountHandler.post(viewerCountRunnable)
        }
        
        if (isChatPausedForLowBattery) {
            Log.d(TAG, "Resuming chat after low battery pause")
            resumeChatForLowBatteryMode()
            isChatPausedForLowBattery = false
        }
    }

    override fun onStop() {
        super.onStop()
        dev.xacnio.kciktv.shared.messenger.SecureMessaging.onBackground()

        // PiP window was closed: stop playback.
        if (exitedPipMode) {
            Log.d(TAG, "PiP mode exited explicitely - stopping playback")
            ivsPlayer?.pause()
            isBackgroundAudioEnabled = false
            hideNotification()
            exitedPipMode = false
            return
        }

        playbackStatusManager.stopUptimeUpdater()

        // The badge isn't visible while stopped (PiP, background audio, screen off), so skip the 60s poll;
        // onStart re-posts it.
        viewerCountHandler.removeCallbacks(viewerCountRunnable)

        val isInPip = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.N) isInPictureInPictureMode else false
        if (isInPip && !isExplicitAudioSwitch) return
        
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O && 
            Build.VERSION.SDK_INT < Build.VERSION_CODES.S && 
            prefs.autoPipEnabled) {
            
            // For Android 8-11: Enter PIP mode when going to background
            val isPlaying = ivsPlayer?.state == Player.State.PLAYING
            if (isPlaying && !isInPip) {
                try {
                    if (pipManager.enterPipMode()) return
                } catch (e: Exception) {
                    Log.e(TAG, "Failed to enter PIP in onStop", e)
                }
            }
        }
        
        // Background audio: keep playing and just show the notification.
        val isPlayerActive = ivsPlayer != null && currentStreamUrl != null && 
                             ivsPlayer?.state != Player.State.IDLE && ivsPlayer?.state != Player.State.ENDED
        
        // No background playback unless a player (full or mini) is visible; PiP is handled above.
        val isPlayerVisible = binding.playerScreenContainer.visibility == View.VISIBLE
        
        val shouldKeepPlaying = (prefs.backgroundAudioEnabled || isBackgroundAudioEnabled) &&
                               isPlayerActive && isPlayerVisible

        // Keep the process alive while chat is connected (even offline) so the OS doesn't kill
        // the WebSocket threads; the notification anchors the foreground service.
        val isChatConnected = ::chatConnectionManager.isInitialized && chatConnectionManager.isConnected()
        val shouldKeepChatAlive = !shouldKeepPlaying && currentChannel != null && isChatConnected

        if (shouldKeepPlaying) {
            showNotification()
            setForcedQualityLimit("360p")

            // Battery Saver: disconnect chat before pauseChatUi so its background divider is suppressed.
            if (prefs.lowBatteryModeEnabled && prefs.batterySaverPauseChatInPip) {
                pauseChatForLowBatteryMode()
            }

            // Messages are still received and buffered while the chat UI is paused.
            chatUiManager.pauseChatUi()
        } else if (shouldKeepChatAlive) {
            // Offline or not playing: the foreground service keeps Android from killing the chat/viewer WebSockets.
            keepingChatAliveInBackground = true
            showNotification(forceService = true)
            chatUiManager.pauseChatUi()
        } else {
            if (!isInPip) {
                ivsPlayer?.pause()
                hideNotification()
            }
        }
    }

    override fun onNewIntent(intent: Intent?) {
        super.onNewIntent(intent)
        setIntent(intent)
        if (intent?.getBooleanExtra("open_mentions", false) == true) {
            intent.removeExtra("open_mentions")
            mainHandler.post { mentionsManager.showMentionsBottomSheet() }
        }
        openChannelFromIntent(intent)
        openChatFromIntent(intent)
        openSecureChatFromIntent(intent)
        dev.xacnio.kciktv.mobile.download.DownloadsUi.handleIntent(this, intent)
    }

    /** Opens the stream from a tapped go-live notification. */
    private fun openChannelFromIntent(intent: Intent?, delayMs: Long = 0L) {
        val slug = intent?.getStringExtra(dev.xacnio.kciktv.shared.chats.ChatsHub.EXTRA_OPEN_CHANNEL_SLUG) ?: return
        intent.removeExtra(dev.xacnio.kciktv.shared.chats.ChatsHub.EXTRA_OPEN_CHANNEL_SLUG)
        if (slug.isBlank()) return
        mainHandler.postDelayed({ loadChannelBySlug(slug) }, delayMs)
    }

    /** Opens the conversation from a tapped encrypted-message notification. */
    private fun openSecureChatFromIntent(intent: Intent?, delayMs: Long = 0L) {
        // Message-request notification: open the requests list.
        if (intent?.getBooleanExtra(dev.xacnio.kciktv.shared.messenger.SecureMessaging.EXTRA_OPEN_REQUESTS, false) == true) {
            intent.removeExtra(dev.xacnio.kciktv.shared.messenger.SecureMessaging.EXTRA_OPEN_REQUESTS)
            mainHandler.postDelayed({ dev.xacnio.kciktv.mobile.ui.chats.SecureInbox.show(this) }, delayMs)
            return
        }
        val peer = intent?.getStringExtra(dev.xacnio.kciktv.shared.messenger.SecureMessaging.EXTRA_OPEN_PEER) ?: return
        intent.removeExtra(dev.xacnio.kciktv.shared.messenger.SecureMessaging.EXTRA_OPEN_PEER)
        mainHandler.postDelayed({
            val c = dev.xacnio.kciktv.shared.messenger.SecureMessaging.get(this)?.contact(peer)
            // Contact deleted or blocked since: open the encrypted messages page instead.
            if (c == null) {
                dev.xacnio.kciktv.mobile.ui.chats.SecureInbox.show(this)
                return@postDelayed
            }
            // A full-screen stream moves to the mini player above the conversation.
            if (binding.playerScreenContainer.visibility == android.view.View.VISIBLE &&
                !miniPlayerManager.isMiniPlayerMode && isStreamPlaying
            ) enterMiniPlayerMode()
            secureChatScreen.open(c)
        }, delayMs)
    }

    /** Opens a chat on its own from a mention notification or chat link; the stream keeps playing. */
    private fun openChatFromIntent(intent: Intent?, delayMs: Long = 0L) {
        val slug = intent?.getStringExtra(dev.xacnio.kciktv.shared.chats.ChatsHub.EXTRA_OPEN_CHAT_SLUG) ?: return
        intent.removeExtra(dev.xacnio.kciktv.shared.chats.ChatsHub.EXTRA_OPEN_CHAT_SLUG)
        if (slug.isBlank()) return
        mainHandler.postDelayed({ chatsScreenManager.openRoomBySlug(slug) }, delayMs)
    }

    override fun onResume() {
        super.onResume()
        homeScreenManager.onResume()

        mentionsManager.clearMentionNotifications()

        if (intent?.getBooleanExtra("open_mentions", false) == true) {
            intent?.removeExtra("open_mentions")
            mainHandler.postDelayed({ mentionsManager.showMentionsBottomSheet() }, 600)
        }
        openChannelFromIntent(intent, delayMs = 600)
        openChatFromIntent(intent, delayMs = 600)
        openSecureChatFromIntent(intent, delayMs = 600)
        // Opened from a download notification while the app wasn't running.
        dev.xacnio.kciktv.mobile.download.DownloadsUi.handleIntent(this, intent)

        val isLandscape = resources.configuration.orientation == android.content.res.Configuration.ORIENTATION_LANDSCAPE

        // Let tablets rotate, except right after leaving PiP into fullscreen: SENSOR would snap back to
        // the portrait cached during PiP. suppressAutoFullscreen clears 500 ms after PiP exit.
        val justExitedPipInFullscreen = ::pipStateManager.isInitialized &&
            pipStateManager.suppressAutoFullscreen && isFullscreen
        

        if (!justExitedPipInFullscreen && !isFullscreen) {
            setAllowedOrientation()
        }

        if (!isLandscape && ::fullscreenToggleManager.isInitialized) {
             if (fullscreenToggleManager.isSideChatVisible || binding.sideChatContainer.visibility == View.VISIBLE) {
                  fullscreenToggleManager.cleanupSideChat()
                  fullscreenToggleManager.exitFullscreen()
             }
        }
        
        // onStart may not have run (e.g. resuming from Paused).
        exitedPipMode = false

        // After a login/logout in LoginActivity the auth WebView's KPSDK session would 429 on /follow;
        // resetting it makes the next bridge call reload kick.com/mobile/token with the new cookies.
        val currentLoggedIn = prefs.isLoggedIn
        val currentAccountId = prefs.activeAccountId
        val accountChanged = currentAccountId != lastKnownActiveAccountId && lastKnownActiveAccountId != 0L
        if ((currentLoggedIn != lastKnownLoggedIn || accountChanged) && ::webViewManager.isInitialized) {
            webViewManager.resetForAuthStateChange()
            lastKnownLoggedIn = currentLoggedIn
            lastKnownActiveAccountId = currentAccountId
            cachedUserLevel = null
            cachedStreakDays = null
            updateUserHeaderState()
            updateChatLoginState()
            rebindCurrentChannelSession()
        } else {
            lastKnownLoggedIn = currentLoggedIn
            lastKnownActiveAccountId = currentAccountId
        }

        updateUserHeaderState()
        
        // The notification stays visible for persistent controls.
        // hideNotification()
        // isBackgroundAudioEnabled = false
        
        // Unfocused input lets quick emotes send directly.
        binding.chatInput.clearFocus()
        
        if (::clipFeedManager.isInitialized) {
            clipFeedManager.onResume()
        }
        if (::streamFeedManager.isInitialized) {
            streamFeedManager.onResume()
        }
        
        // onStart may not run (e.g. with background audio), so the chat UI resumes here too.
        if (::chatUiManager.isInitialized && !miniPlayerManager.isMiniPlayerMode) {
            chatUiManager.resumeChatUi()
        }
        
        if (::miniPlayerManager.isInitialized && miniPlayerManager.isMiniPlayerMode) {
            binding.root.postDelayed({
                miniPlayerManager.refreshInteractions()
            }, 200)
        }
        
        if (binding.playerScreenContainer.visibility == View.VISIBLE && currentStreamUrl != null) {
            ivsPlayer?.play()
        }
    }

    override fun onDestroy() {
        if (::chatUiManager.isInitialized) chatUiManager.stopFlushing()
        homeScreenManager.onDestroy()
        if (::binding.isInitialized) chatsScreenManager.release()
        super.onDestroy()

        // Don't deliver thermal callbacks to a torn-down activity.
        dev.xacnio.kciktv.shared.util.ThermalMonitor.stop(this)

        // Stop routing global 401 callbacks to this destroyed activity.
        dev.xacnio.kciktv.shared.data.api.RetrofitClient.onUnauthorized = null

        viewerCountHandler.removeCallbacks(viewerCountRunnable)
        playbackStatusManager.stopUptimeUpdater()
        liveCatchUpManager.stop()
        mainHandler.removeCallbacksAndMessages(null)
        
        try {
            emoteComboManager.clear()
            floatingEmoteManager.clear()
            overlayManager.cleanup()
            chatStateManager.cleanup()
            vodManager.stopVodChatReplay()
            mentionsManager.release()
        } catch (e: Exception) {
            Log.e(TAG, "Error cleaning up managers", e)
        }
        
        broadcastManager.unregisterReceivers()
        try {
        } catch (e: Exception) {
        }
        
        window.clearFlags(android.view.WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        
        ivsPlayer?.removeListener(playerListener)
        ivsPlayer?.release()
        ivsPlayer = null
        
        chatConnectionManager.disconnect()
        mediaSessionHelper?.release()
        hideNotification()
    }

    private fun scrollToBottom() = chatSystemMessageManager.scrollToBottom()

    private fun hideInternalSpinners(view: View) {
        if (view is android.widget.ProgressBar) {
            view.visibility = View.GONE
        } else if (view is android.view.ViewGroup) {
            for (i in 0 until view.childCount) {
                hideInternalSpinners(view.getChildAt(i))
            }
        }
    }

    private fun scrollToRepliedMessage(messageId: String) = chatReplyManager.scrollToRepliedMessage(messageId)

    internal var currentReplyMessageId: String? = null

    private fun prepareReply(message: dev.xacnio.kciktv.shared.data.model.ChatMessage) = chatReplyManager.prepareReply(message)

    private fun cancelReply() = chatReplyManager.cancelReply()

    internal var currentChannelId: Long? = null
    
    private val messageActionsSheet get() = messageActionsSheetManager.messageActionsSheet
    private val selectedMessage get() = messageActionsSheetManager.selectedMessage

    internal fun showMessageActionsSheet(message: dev.xacnio.kciktv.shared.data.model.ChatMessage) =
        messageActionsSheetManager.showMessageActionsSheet(message)

    internal fun showUserActionsSheet(
        sender: dev.xacnio.kciktv.shared.data.model.ChatSender,
        room: dev.xacnio.kciktv.mobile.ui.sheet.UserActionsSheetManager.Room? = null,
    ) = userActionsSheetManager.showUserActionsSheet(sender, room)

    private fun pinMessageToChannel(message: dev.xacnio.kciktv.shared.data.model.ChatMessage) = chatModerationManager.pinMessageToChannel(message)

    private fun deleteMessageFromChat(message: dev.xacnio.kciktv.shared.data.model.ChatMessage) = chatModerationManager.deleteMessageFromChat(message)

    private fun timeoutUserFromChat(username: String, durationMinutes: Int) = chatModerationManager.timeoutUserFromChat(username, durationMinutes)

    private fun showBanConfirmationDialog(username: String) = chatModerationManager.showBanConfirmationDialog(username)

    private fun banUserFromChat(username: String) = chatModerationManager.banUserFromChat(username)

    
    internal fun fetchLoyaltyPoints() = loyaltyPointsManager.fetchLoyaltyPoints()

    internal fun handleChannelPointsEvent(data: String) = loyaltyPointsManager.handleChannelPointsEvent(data)

    internal fun startViewerWebSocket(channelId: String, channelSlug: String, livestreamId: String?) =
        webViewManager.startViewerWebSocket(channelId, channelSlug, livestreamId)
    
    /** For OverlayManager's viewer websocket reconnects. */
    internal fun fetchViewerToken(channelId: String, callback: (String?) -> Unit) =
        webViewManager.fetchViewerToken(channelId, callback)

    private fun setupHomeScreen() {
        binding.homeScreenContainer.root.visibility = View.VISIBLE
        binding.playerScreenContainer.visibility = View.GONE
        isHomeScreenVisible = true
        
        onBackPressedDispatcher.addCallback(this, object : androidx.activity.OnBackPressedCallback(true) {
            override fun handleOnBackPressed() {
                Log.d(TAG, "=== BACK PRESSED (Dispatcher) ===")
                Log.d(TAG, "States: isFullscreen=$isFullscreen, isSettingsVisible=$isSettingsVisible")
                Log.d(TAG, "States: isMiniPlayerMode=${miniPlayerManager.isMiniPlayerMode}, isHomeScreenVisible=$isHomeScreenVisible")
                Log.d(TAG, "States: isChannelProfileVisible=${channelProfileManager.isChannelProfileVisible}")
                Log.d(TAG, "States: returnToProfileSlug=$returnToProfileSlug, currentChannel=${currentChannel?.slug}")
                Log.d(TAG, "States: playerVisible=${binding.playerScreenContainer.visibility == View.VISIBLE}")
                
                when {
                    ::binding.isInitialized && binding.emotePanelContainer.visibility == View.VISIBLE -> {
                        Log.d(TAG, "BACK: Branch -> emotePanelVisible -> close emote panel")
                        emotePanelManager.toggleEmotePanel(false)
                        return@handleOnBackPressed
                    }
                    chatSettingsSheetManager.isPanelShowing() -> {
                        Log.d(TAG, "BACK: Branch -> chatSettingsPanel -> dismiss")
                        chatSettingsSheetManager.dismissPanel()
                        return@handleOnBackPressed
                    }
                    videoSettingsDialogManager.isPanelShowing() -> {
                        Log.d(TAG, "BACK: Branch -> videoSettingsPanel -> dismiss")
                        videoSettingsDialogManager.dismissPanel()
                        return@handleOnBackPressed
                    }
                    fullscreenToggleManager.isSideChatVisible -> {
                        Log.d(TAG, "BACK: Branch -> isSideChatVisible -> hideSideChat()")
                        fullscreenToggleManager.hideSideChat()
                        // One action per press.
                        return@handleOnBackPressed
                    }
                    fullscreenToggleManager.isTheatreMode -> {
                        Log.d(TAG, "BACK: Branch -> isTheatreMode -> exit theatre mode only")
                        fullscreenToggleManager.exitTheatreMode()
                        return@handleOnBackPressed
                    }
                    isFullscreen -> {
                        Log.d(TAG, "BACK: Branch -> isFullscreen -> exitFullscreen()")
                        exitFullscreen()
                        return@handleOnBackPressed
                    }
                    streamFeedManager.isFeedVisible -> {
                        Log.d(TAG, "BACK: Branch -> isFeedVisible -> closeFeed()")
                        streamFeedManager.closeFeed()
                        return@handleOnBackPressed
                    }
                    clipFeedManager.isFeedVisible -> {
                         Log.d(TAG, "BACK: Branch -> isClipFeedVisible -> closeFeed()")
                         clipFeedManager.closeFeed()
                         return@handleOnBackPressed
                    }
                    isSettingsVisible -> {
                        Log.d(TAG, "BACK: Branch -> isSettingsVisible -> hideSettingsPanel()")
                        hideSettingsPanel()
                        return@handleOnBackPressed
                    }
                    collectiblesManager.isVisible -> {
                        Log.d(TAG, "BACK: Branch -> collectiblesVisible -> close()")
                        collectiblesManager.close()
                        return@handleOnBackPressed
                    }
                    dropsManager.isVisible -> {
                        Log.d(TAG, "BACK: Branch -> dropsVisible -> close()")
                        dropsManager.close()
                        return@handleOnBackPressed
                    }
                    rewardsHubManager.isVisible -> {
                        Log.d(TAG, "BACK: Branch -> rewardsHubVisible -> close()")
                        rewardsHubManager.close()
                        return@handleOnBackPressed
                    }
                    searchUiManager.handleBack() -> {
                        Log.d(TAG, "BACK: Branch -> searchUiManager.handleBack() handled it")
                        return@handleOnBackPressed
                    }
                    channelProfileManager.isChannelProfileVisible && !miniPlayerManager.isMiniPlayerMode && binding.playerScreenContainer.visibility != View.VISIBLE -> {
                        Log.d(TAG, "BACK: Branch -> profileVisible (player not visible) -> closeChannelProfile()")
                        channelProfileManager.closeChannelProfile()
                        return@handleOnBackPressed
                    }
                    browseManager.isCategoryDetailsVisible && !channelProfileManager.isChannelProfileVisible && binding.playerScreenContainer.visibility != View.VISIBLE -> {
                        // With the player visible, back goes to mini mode first.
                        Log.d(TAG, "BACK: Branch -> isCategoryDetailsVisible (player not visible) -> closeCategoryDetails()")
                        browseManager.closeCategoryDetails()
                        return@handleOnBackPressed
                    }
                    miniPlayerManager.isMiniPlayerMode -> {
                        Log.d(TAG, "BACK: Branch -> isMiniPlayerMode")
                        if (channelProfileManager.isChannelProfileVisible) {
                             Log.d(TAG, "BACK: isMiniPlayerMode + profileVisible -> close profile, show home, keep mini player")
                             channelProfileManager.closeChannelProfile()
                        } else if (browseManager.isCategoryDetailsVisible) {
                             Log.d(TAG, "BACK: isMiniPlayerMode + categoryVisible -> close category details")
                             browseManager.closeCategoryDetails()

                        } else if (binding.browseScreenContainer.root.visibility == View.VISIBLE) {
                             Log.d(TAG, "BACK: isMiniPlayerMode + browseVisible -> showHomeScreen")
                             showHomeScreen()
                        } else if (binding.followingScreenContainer.root.visibility == View.VISIBLE) {
                             Log.d(TAG, "BACK: isMiniPlayerMode + followingVisible -> showHomeScreen")
                             showHomeScreen()
                        } else if (binding.homeScreenContainer.root.visibility == View.VISIBLE) {
                             Log.d(TAG, "BACK: isMiniPlayerMode + homeVisible -> exit app")
                             isEnabled = false
                             onBackPressedDispatcher.onBackPressed()
                             isEnabled = true
                        } else {
                             Log.d(TAG, "BACK: isMiniPlayerMode + otherScreen -> showHomeScreen()")
                             showHomeScreen()
                        }
                        return@handleOnBackPressed
                    }
                    !isHomeScreenVisible -> {
                        Log.d(TAG, "BACK: Branch -> !isHomeScreenVisible")
                        if (binding.playerScreenContainer.visibility == View.VISIBLE && !miniPlayerManager.isMiniPlayerMode) {
                              Log.d(TAG, "BACK: playerVisible + !miniPlayer")
                              
                              if (vodManager.restorePreviousState()) {
                                  Log.d(TAG, "BACK: Previous state restored")
                                  return@handleOnBackPressed
                              }
                              
                              Log.d(TAG, "BACK: No previous state -> closePlayerToProfile()")
                              if (returnToProfileSlug == null && currentChannel != null) {
                                  returnToProfileSlug = currentChannel?.slug
                              }
                              // Shrinks into the mini player (as the drag down does); else closes.
                              if (!dragToMiniPlayerManager.animateFromBack()) closePlayerToProfile()
                        } 
                        else if (channelProfileManager.isChannelProfileVisible) {
                             Log.d(TAG, "BACK: profileVisible -> closeChannelProfile()")
                             channelProfileManager.closeChannelProfile()
                        }
                        else {
                             Log.d(TAG, "BACK: fallback -> showHomeScreen()")
                             showHomeScreen()
                        }
                        return@handleOnBackPressed
                    }
                    else -> {
                        Log.d(TAG, "BACK: Branch -> else (Home) -> exit check")
                        if (System.currentTimeMillis() - lastBackPressTime < 2000) {
                            isEnabled = false
                            onBackPressedDispatcher.onBackPressed()
                        } else {
                            lastBackPressTime = System.currentTimeMillis()
                            Toast.makeText(this@MobilePlayerActivity, R.string.press_again_to_exit, Toast.LENGTH_SHORT).show()
                        }
                    }
                }
            }
        })
        
        browseManager.setupClickListeners()
        
        val profilePicView = binding.mobileProfilePic
        profilePicView.setOnClickListener {
            showAccountPopupMenu(it)
        }
        
        if (prefs.isLoggedIn) {
            val effectivePic = if (prefs.profilePic.isNullOrEmpty()) {
                uniffi.kciktv_mobile.defaultAvatarUrl(prefs.username ?: "Guest")
            } else {
                prefs.profilePic
            }

            Glide.with(this)
                .load(effectivePic)
                .circleCrop()
                .placeholder(R.drawable.default_avatar)
                .into(profilePicView)
        }
        
        binding.homeScreenContainer.homeCategoriesHeader.setOnClickListener {
            browseManager.showBrowseScreen(1) // Categories tab
        }
        
        binding.homeScreenContainer.homeFollowingHeader.setOnClickListener {
            handleNavigation(R.id.nav_following)
        }
        
        binding.homeScreenContainer.homeSwipeRefresh.setOnRefreshListener {
            loadHomeScreenData()
        }
    }
    
    private fun loadHomeScreenData() = homeScreenManager.loadHomeScreenData()
    
    /** The player screen's parts the opening flight works with (see PlayerTransition). */
    internal fun transitionUi() = dev.xacnio.kciktv.mobile.ui.player.PlayerTransition.Ui(
        loadingCover = binding.loadingOverlay,
        nav = binding.bottomNavContainer,
        navPill = binding.navGlassPill,
        navItems = listOf(binding.btnNavHome, binding.btnNavBrowse, binding.btnNavFollowing, binding.btnNavChats, binding.btnNavSearch)
            .filter { it.visibility == View.VISIBLE },
        avatar = binding.infoProfileImage,
        // The chat waits while the player opens (messages keep coming in, shown right after).
        onBusy = { busy -> if (busy) chatUiManager.stopFlushing() else chatUiManager.startFlushing() },
    )

    internal fun openChannel(channel: ChannelItem) {
        Log.d(TAG, "openChannel() called: slug=${channel.slug}, isLive=${channel.isLive}")
        Log.d(TAG, "  before: returnToProfileSlug=$returnToProfileSlug, isChannelProfileVisible=${channelProfileManager.isChannelProfileVisible}")
        homeScreenManager.onHomeHidden()
        if (::collectiblesManager.isInitialized) collectiblesManager.hide()
        if (::dropsManager.isInitialized) dropsManager.hide()
        if (::rewardsHubManager.isInitialized) rewardsHubManager.hide()
        
        // Return to the profile only when opened from it.
        if (channelProfileManager.isChannelProfileVisible) {
            returnToProfileSlug = channel.slug
            Log.d(TAG, "  set returnToProfileSlug=${channel.slug} (from profile)")
        } else {
            returnToProfileSlug = null
            Log.d(TAG, "  cleared returnToProfileSlug (not from profile)")
        }
        
        if (channel.isLive) {
            Log.d(TAG, "  channel is live -> playChannel()")
            homeScreenManager.enterThumbnailMode()
            playChannel(channel)
        } else {
            Log.d(TAG, "  channel is offline -> openChannelProfile()")
            channelProfileManager.openChannelProfile(channel.slug)
        }
    }

    internal fun closePlayerToProfile() {
        Log.d(TAG, "closePlayerToProfile() called")
        dev.xacnio.kciktv.mobile.ui.player.PlayerTransition.cancel()
        Log.d(TAG, "  previousScreenId=$previousScreenId, returnToProfileSlug=$returnToProfileSlug")
        Log.d(TAG, "  currentChannel=${currentChannel?.slug}")

        // A clip opened from the clip feed: back stops it and returns to the feed (no mini
        // player playing over the feed's own clip).
        if (::clipFeedManager.isInitialized && clipFeedManager.isFeedActive && !miniPlayerManager.isMiniPlayerMode &&
            vodManager.currentPlaybackMode == dev.xacnio.kciktv.mobile.ui.player.VodManager.PlaybackMode.CLIP
        ) {
            Log.d(TAG, "  clip from clip feed -> close player, resume ClipFeed")
            vodManager.stopVodChatReplay()
            miniPlayerManager.closeMiniPlayer()
            clipFeedManager.resumeFeed()
            return
        }

        if (!miniPlayerManager.isMiniPlayerMode) {
            if (isStreamActiveOrOpening) {
                Log.d(TAG, "  entering mini player mode")
                enterMiniPlayerMode()
            } else {
                Log.d(TAG, "  stream offline, closing player screen")
                binding.playerScreenContainer.visibility = View.GONE
                ivsPlayer?.pause()
                stopChatWebSocket()
                hideNotification()
            }
        }
        
        // An active feed wins even if screenBeforePlayer is stale.
        if (::streamFeedManager.isInitialized && streamFeedManager.isFeedActive) {
             Log.d(TAG, "  isFeedActive=true -> returning to StreamFeed")
             streamFeedManager.resumeFeed()
             return
        }
        if (::clipFeedManager.isInitialized && clipFeedManager.isFeedActive) {
             Log.d(TAG, "  isFeedActive=true -> returning to ClipFeed")
             clipFeedManager.resumeFeed()
             return
        }
        
        // Manager state comes first; it's the source of truth.
        var targetScreenId = previousScreenId
        
        if (returnToCategoryDetails) {
            targetScreenId = R.id.categoryDetailsContainer
        } else {
            when (screenBeforePlayer) {
                AppScreen.CATEGORY_DETAILS -> targetScreenId = R.id.categoryDetailsContainer
                AppScreen.BROWSE -> targetScreenId = R.id.browseScreenContainer
                AppScreen.FOLLOWING -> targetScreenId = R.id.followingScreenContainer
                AppScreen.CHATS -> targetScreenId = R.id.chatsScreenContainer
                AppScreen.CHANNEL_PROFILE -> targetScreenId = R.id.channelProfileContainer
                AppScreen.HOME -> targetScreenId = R.id.homeScreenContainer
                else -> {
                     if (::browseManager.isInitialized && browseManager.isCategoryDetailsVisible) {
                        targetScreenId = R.id.categoryDetailsContainer
                     }
                }
            }
        }

        when (targetScreenId) {
            R.id.categoryDetailsContainer -> {
                Log.d(TAG, "  returning to category details")
                
                binding.homeScreenContainer.root.visibility = View.GONE
                binding.followingScreenContainer.root.visibility = View.GONE
                binding.browseScreenContainer.root.visibility = View.GONE
                binding.searchContainer.visibility = View.GONE
                binding.channelProfileContainer.root.visibility = View.GONE
                
                binding.categoryDetailsContainer.root.visibility = View.VISIBLE
                binding.mobileHeader.visibility = View.GONE // Category details has its own header
                
                // Re-hide after layout; mini player animations can show it again.
                binding.mobileHeader.post {
                    if (binding.categoryDetailsContainer.root.visibility == View.VISIBLE) {
                        binding.mobileHeader.visibility = View.GONE
                    }
                }
                
                binding.playerScreenContainer.bringToFront()
                
                if (::browseManager.isInitialized) {
                    browseManager.isCategoryDetailsVisible = true
                }
                setCurrentScreen(AppScreen.CATEGORY_DETAILS)
                
                returnToCategoryDetails = false 
            }
            R.id.browseScreenContainer -> {
                Log.d(TAG, "  returning to browse screen")
                binding.mobileHeader.visibility = View.VISIBLE
                binding.browseScreenContainer.root.visibility = View.VISIBLE
                binding.playerScreenContainer.bringToFront()
                setCurrentScreen(AppScreen.BROWSE)
            }
            R.id.followingScreenContainer -> {
                Log.d(TAG, "  returning to following screen")
                
                binding.homeScreenContainer.root.visibility = View.GONE
                binding.browseScreenContainer.root.visibility = View.GONE
                binding.searchContainer.visibility = View.GONE
                binding.channelProfileContainer.root.visibility = View.GONE
                isHomeScreenVisible = false
                
                binding.mobileHeader.visibility = View.VISIBLE
                binding.followingScreenContainer.root.visibility = View.VISIBLE
                binding.playerScreenContainer.bringToFront()
                
                setCurrentScreen(AppScreen.FOLLOWING)
            }
            R.id.chatsScreenContainer -> {
                Log.d(TAG, "  returning to chats screen")
                chatsScreenManager.show()
                binding.playerScreenContainer.bringToFront()
            }
            R.id.channelProfileContainer -> {
                val slug = returnToProfileSlug ?: currentChannel?.slug
                Log.d(TAG, "  returning to profile, slug=$slug")
                
                if (slug.isNullOrEmpty()) {
                    Log.d(TAG, "  slug is empty -> showHomeScreen()")
                    showHomeScreen()
                    return
                }
                
                if (channelProfileManager.isChannelProfileVisible) {
                    Log.d(TAG, "  profile already visible -> just show container")
                    binding.channelProfileContainer.root.visibility = View.VISIBLE
                    binding.channelProfileContainer.root.bringToFront()
                    binding.playerScreenContainer.bringToFront()
                } else {
                    Log.d(TAG, "  profile not visible -> openChannelProfile($slug)")
                    channelProfileManager.openChannelProfile(slug, isRestore = true)
                }
                returnToProfileSlug = slug
            }
            else -> {
                Log.d(TAG, "  returning to home screen (default)")

                binding.followingScreenContainer.root.visibility = View.GONE
                binding.browseScreenContainer.root.visibility = View.GONE
                binding.searchContainer.visibility = View.GONE
                binding.channelProfileContainer.root.visibility = View.GONE

                binding.mobileHeader.visibility = View.VISIBLE
                binding.homeScreenContainer.root.visibility = View.VISIBLE
                isHomeScreenVisible = true
                binding.playerScreenContainer.bringToFront()

                setCurrentScreen(AppScreen.HOME)
                homeScreenManager.onHomeShown()
            }
        }
    }
    
    internal var isNavigationProgrammatic = false
    internal var returnToCategoryDetails = false

    internal fun showHomeScreen() {
        returnToCategoryDetails = false
        setCurrentScreen(AppScreen.HOME)
        
        if (!miniPlayerManager.isMiniPlayerMode) {
            ivsPlayer?.pause()
            homeScreenManager.exitThumbnailMode()
        }
        
        binding.mobileHeader.visibility = View.VISIBLE
        binding.homeScreenContainer.root.visibility = View.VISIBLE
        binding.browseScreenContainer.root.visibility = View.GONE
        binding.followingScreenContainer.root.visibility = View.GONE
        binding.searchContainer.visibility = View.GONE
        binding.channelProfileContainer.root.visibility = View.GONE
        
        if (::channelProfileManager.isInitialized) {
            channelProfileManager.isChannelProfileVisible = false
        }
        if (::collectiblesManager.isInitialized) {
            collectiblesManager.hide()
        }
        if (::dropsManager.isInitialized) {
            dropsManager.hide()
        }
        if (::rewardsHubManager.isInitialized) {
            rewardsHubManager.hide()
        }

        if (!miniPlayerManager.isMiniPlayerMode) {
            binding.playerScreenContainer.visibility = View.GONE
            updateNavigationBarColor(false)
        }
        isHomeScreenVisible = true
        
        if (binding.mainBottomNavigation.selectedItemId != R.id.nav_home) {
            isNavigationProgrammatic = true
            binding.mainBottomNavigation.selectedItemId = R.id.nav_home
            isNavigationProgrammatic = false
        }
        
        // Pull-to-refresh still reloads.
        if (!homeDataLoaded) {
            loadHomeScreenData()
        } else {
            homeScreenManager.onHomeShown()
        }
    }

    private fun Int.dpToPx(): Int {
        return (this * resources.displayMetrics.density).toInt()
    }
    
    internal fun updateNavigationBarColor(isPlayerScreen: Boolean) {
        if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.Q) {
            window.isNavigationBarContrastEnforced = false
        }

        if (isPlayerScreen) {
            val isTheatre = try { fullscreenToggleManager.isTheatreMode } catch (e: Exception) { false }
            
            if (isTheatre) {
                window.navigationBarColor = Color.BLACK
            } else {
                window.navigationBarColor = Color.BLACK
            }
        } else {
            window.navigationBarColor = Color.TRANSPARENT
        }
    }
    
    internal fun handleNavigation(itemId: Int): Boolean {
        // Keeps tablets from getting stuck in landscape (respects the system rotation lock).
        setAllowedOrientation()

        val fromTab = tabIndexOf(currentScreen)
        val before = visibleTabScreen()
        val handled = navigateTo(itemId)
        val after = visibleTabScreen()
        // The tab that comes in slides from the side of the tab it lies on and fades in.
        if (after != null && after !== before) {
            val toTab = tabIndexOf(currentScreen)
            val direction = if (fromTab < 0 || toTab < 0) 0 else Integer.signum(toTab - fromTab)
            dev.xacnio.kciktv.mobile.ui.glass.ScreenMotion.enter(after, direction)
        }
        return handled
    }

    private fun tabIndexOf(screen: AppScreen): Int = when (screen) {
        AppScreen.HOME -> 0
        AppScreen.BROWSE, AppScreen.CATEGORY_DETAILS -> 1
        AppScreen.FOLLOWING -> 2
        AppScreen.CHATS -> 3
        else -> -1
    }

    private fun visibleTabScreen(): View? = listOf(
        binding.homeScreenContainer.root,
        binding.browseScreenContainer.root,
        binding.followingScreenContainer.root,
        binding.chatsScreenContainer.root,
    ).firstOrNull { it.visibility == View.VISIBLE }

    private fun navigateTo(itemId: Int): Boolean {
        return when (itemId) {
            R.id.nav_home -> {
                showHomeScreen()
                true
            }
            R.id.nav_browse -> {
                if (isHomeScreenVisible) homeScreenManager.onHomeHidden()
                browseManager.showBrowseScreen()
                true
            }
            R.id.nav_following -> {
                if (isHomeScreenVisible) homeScreenManager.onHomeHidden()
                followingManager.showFollowingScreen()
                true
            }
            R.id.nav_chats -> {
                if (isHomeScreenVisible) homeScreenManager.onHomeHidden()
                chatsScreenManager.show()
                true
            }
            R.id.nav_search -> {
                searchUiManager.showSearchScreen()
                true
            }
            else -> false
        }
    }

    fun enterPiPNow() {
        if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.O) {
            try {
                if (ivsPlayer?.state != com.amazonaws.ivs.player.Player.State.PLAYING) return
                
                val width = ivsPlayer?.quality?.width ?: 0
                val height = ivsPlayer?.quality?.height ?: 0
                
                val aspectRatio = if (width > 0 && height > 0) {
                     android.util.Rational(width, height)
                } else {
                     android.util.Rational(16, 9)
                }
                
                val builder = android.app.PictureInPictureParams.Builder()
                    .setAspectRatio(aspectRatio)
                
                if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.S) {
                    builder.setAutoEnterEnabled(true)
                }
                    
                enterPictureInPictureMode(builder.build())
            } catch (e: Exception) {
                Log.e(TAG, "Error entering PiP", e)
            }
        }
    }
    
    private fun toggleFullscreen() = fullscreenToggleManager.toggleFullscreen()

    private fun updateFullscreenButtonState() = fullscreenToggleManager.updateFullscreenButtonState()

    internal fun stopPlayer() = playerControlsManager.stopPlayer()
    
    private fun closeChatWebSocket() {
        chatConnectionManager.disconnect()
    }

    @SuppressLint("InflateParams")
    internal fun showPlayerStatsSheet() = playerStatsSheetManager.showPlayerStatsSheet()
    internal fun updateChatOverlayMargin() {
        binding.root.post {
            try {
                val density = resources.displayMetrics.density
                
                val giftsHeight = if (binding.pinnedGiftsBlur.visibility == View.VISIBLE) {
                    binding.pinnedGiftsBlur.height.takeIf { it > 0 } ?: 0
                } else 0
                
                // infoPanelHeight + actionBarHeight are left out: chatContainer.paddingTop already pushes children down.
                val params = binding.chatOverlayContainer.layoutParams as? ViewGroup.MarginLayoutParams
                if (params != null) {
                    val newMargin = giftsHeight + (8 * density).toInt()
                    if (params.topMargin != newMargin) {
                        params.topMargin = newMargin
                        binding.chatOverlayContainer.layoutParams = params
                    }
                }
            } catch (e: Exception) {
                Log.e(TAG, "Error updating chat overlay margin", e)
            }
        }
    }

    private fun updateNavVisualsById(itemId: Int) {
        val index = when(itemId) {
            dev.xacnio.kciktv.R.id.nav_home -> 0
            dev.xacnio.kciktv.R.id.nav_browse -> 1
            dev.xacnio.kciktv.R.id.nav_following -> 2
            dev.xacnio.kciktv.R.id.nav_chats -> 3
            dev.xacnio.kciktv.R.id.nav_search -> 4
            else -> 0
        }
        updateNavVisuals(index)
    }

    /** Glass on or off (settings): the bars redraw at once, sheets follow from the next one opened. */
    internal fun applyGlassPreference() {
        dev.xacnio.kciktv.mobile.ui.glass.GlassBackdrop.userEnabled = prefs.glassEffectsEnabled
        if (::binding.isInitialized) {
            binding.mobileHeader.invalidate()
            binding.navGlassPill.invalidate()
            binding.btnNavSearch.invalidate()
            binding.searchPanel.invalidate()
        }
    }

    /** Visible screens, in drawing order, for a glass overlay outside this layout to blur; glass bars excluded. */
    internal fun glassBackdropSources(): List<View> {
        val root = binding.root
        val skip = setOf<View>(binding.mobileHeader, binding.bottomNavContainer, binding.searchContainer)
        return (0 until root.childCount).map { root.getChildAt(it) }
            .filter { it.visibility == View.VISIBLE && it !in skip && it.width > 0 }
            .sortedBy { it.z }
    }

    private var underHeaderInset = -1
    private var homeShimmerTop = -1

    private fun applyUnderHeaderInset(height: Int) {
        val home = binding.homeScreenContainer
        home.homeScrollView.clipToPadding = false
        home.homeScrollView.setPadding(home.homeScrollView.paddingLeft, height, home.homeScrollView.paddingRight, home.homeScrollView.paddingBottom)
        val shimmer = home.homeShimmerLayout.root
        if (homeShimmerTop < 0) homeShimmerTop = shimmer.paddingTop
        shimmer.setPadding(shimmer.paddingLeft, homeShimmerTop + height, shimmer.paddingRight, shimmer.paddingBottom)

        val following = binding.followingScreenContainer
        following.followingScrollView.clipToPadding = false
        following.followingScrollView.setPadding(following.followingScrollView.paddingLeft, height, following.followingScrollView.paddingRight, following.followingScrollView.paddingBottom)

        val browse = binding.browseScreenContainer.root
        browse.setPadding(browse.paddingLeft, height, browse.paddingRight, browse.paddingBottom)

        chatsScreenManager.setTopInset(height)

        // The glass refresh button comes out from under the header, not behind it.
        home.homeSwipeRefresh.topInset = height
        following.followingSwipeRefresh.topInset = height
    }

    internal val chatDock by lazy { dev.xacnio.kciktv.mobile.ui.chat.ChatDock(binding) }
    internal val chatsScreenManager by lazy { dev.xacnio.kciktv.mobile.ui.chats.ChatsScreenManager(this) }
    /** A Chats-tab chat on its own screen; the mini player keeps playing above it. */
    internal val chatRoomScreen by lazy { dev.xacnio.kciktv.mobile.ui.chats.ChatRoomScreen(this) }
    internal val secureChatScreen by lazy { dev.xacnio.kciktv.mobile.ui.chats.SecureChatScreen(this) }


    /** Shrinks the tabs on narrow phones so four tabs plus search fit; based on the shortest side, so rotation doesn't change it. */
    private fun fitNavTabs() {
        val d = resources.displayMetrics.density
        // Margins, paddings, the pill's inset and the search button beside it.
        val fixed = 6 + 10 + 5 + 5 + 10 + 56 + 10 + 6 + 4
        val avail = resources.configuration.smallestScreenWidthDp - fixed
        // Icons only, so a compact tab is enough.
        val tabDp = (avail / 4f).coerceIn(54f, 66f)
        val w = (tabDp * d).toInt()
        listOf(binding.btnNavHome, binding.btnNavBrowse, binding.btnNavFollowing, binding.btnNavChats).forEach { tab ->
            if (tab.layoutParams.width != w) tab.layoutParams = tab.layoutParams.also { it.width = w }
        }
        if (binding.navIndicator.layoutParams.width != w) {
            binding.navIndicator.layoutParams = binding.navIndicator.layoutParams.also { it.width = w }
        }
    }
    internal val infoPanelExpander by lazy { dev.xacnio.kciktv.mobile.ui.player.InfoPanelExpander(this) }

    private val glassNav by lazy {
        val tabs = listOf(binding.btnNavHome, binding.btnNavBrowse, binding.btnNavFollowing, binding.btnNavChats)
        dev.xacnio.kciktv.mobile.ui.glass.GlassNavBar(
            lens = binding.navIndicator,
            tabs = tabs,
            icons = listOf(binding.iconNavHome, binding.iconNavBrowse, binding.iconNavFollowing, binding.iconNavChats),
            labels = listOf(binding.textNavHome, binding.textNavBrowse, binding.textNavFollowing, binding.textNavChats),
            search = binding.iconNavSearch,
            accent = { prefs.themeColor },
            backdrop = {
                listOf(
                    binding.homeScreenContainer.root,
                    binding.browseScreenContainer.root,
                    binding.followingScreenContainer.root,
                    binding.chatsScreenContainer.root,
                    binding.navGlassPill,
                    binding.customBottomNav,
                )
            },
            onPick = { tabs[it].performClick() },
        )
    }
    private var navVisualsReady = false

    private fun updateNavVisuals(selectedIndex: Int) {
        try {
            if (!::binding.isInitialized) return
            // The first call places the lens without a slide.
            glassNav.select(selectedIndex, animated = navVisualsReady)
            navVisualsReady = true
        } catch (e: Exception) {
            e.printStackTrace()
        }
    }

    /** Public so FullscreenToggleManager can reinstall it after theatre mode changes. */
    fun setupChatContainerInsetsListener() {
        if (!::binding.isInitialized) return
        
        androidx.core.view.ViewCompat.setOnApplyWindowInsetsListener(binding.chatContainer) { view, windowInsets ->
            val imeInsets = windowInsets.getInsets(androidx.core.view.WindowInsetsCompat.Type.ime())
            // The IME inset includes the nav bar the player container already pads for; subtract it
            // or a nav-bar-tall gap opens above the keyboard.
            val navPadding = binding.playerScreenContainer.paddingBottom
            val bottomPadding = if (imeInsets.bottom > 0) maxOf(0, imeInsets.bottom - navPadding) else 0
            
            view.setPadding(view.paddingLeft, view.paddingTop, view.paddingRight, bottomPadding)
            if (::chatUiManager.isInitialized) view.post { chatUiManager.updateComposeMode() }
            
            windowInsets
        }
    }
}
