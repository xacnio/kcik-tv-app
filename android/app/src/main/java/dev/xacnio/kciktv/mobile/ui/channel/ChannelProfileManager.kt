package dev.xacnio.kciktv.mobile.ui.channel

import android.content.Intent
import android.graphics.Color
import android.view.View
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.TextView
import android.widget.Toast
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.lifecycle.LifecycleCoroutineScope
import com.bumptech.glide.Glide
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.shared.data.model.*
import dev.xacnio.kciktv.shared.data.prefs.AppPreferences
import dev.xacnio.kciktv.shared.data.repository.ChannelRepository
import dev.xacnio.kciktv.databinding.ActivityMobilePlayerBinding
import dev.xacnio.kciktv.shared.util.dpToPx
import com.google.android.material.tabs.TabLayout
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import dev.xacnio.kciktv.shared.data.model.ChannelClip
import dev.xacnio.kciktv.shared.data.model.ChannelDetailResponse
import dev.xacnio.kciktv.shared.data.model.ChannelItem
import dev.xacnio.kciktv.shared.data.model.ChannelUserMeResponse
import dev.xacnio.kciktv.shared.ui.adapter.ChannelAboutLinkAdapter
import dev.xacnio.kciktv.shared.ui.adapter.ChannelClipAdapter
import dev.xacnio.kciktv.shared.ui.adapter.ChannelVideoAdapter
import dev.xacnio.kciktv.shared.ui.widget.ShimmerLayout
import dev.xacnio.kciktv.mobile.util.MarkdownUtils
import dev.xacnio.kciktv.shared.util.ShimmerDrawable
import dev.xacnio.kciktv.shared.util.TimeUtils
import dev.xacnio.kciktv.databinding.LayoutChannelProfileBinding

class ChannelProfileManager(
    private val activity: MobilePlayerActivity,
    private val binding: ActivityMobilePlayerBinding,
    private val prefs: AppPreferences,
    private val repository: ChannelRepository,
    private val lifecycleScope: LifecycleCoroutineScope
) {
    var isChannelProfileVisible = false
    private var loadedProfileSlug: String? = null
    val currentProfileSlug: String? get() = loadedProfileSlug
    private var lastFilterSlug: String? = null
    private var loadedChannel: ChannelDetailResponse? = null

    private var previousContainerId: Int = R.id.homeScreenContainer
    
    private var clipsNextCursor: String? = null
    private var clipsIsLoading = false
    private var clipsCurrentList = mutableListOf<dev.xacnio.kciktv.shared.data.model.ChannelClip>()
    private var clipsAdapter: dev.xacnio.kciktv.shared.ui.adapter.ChannelClipAdapter? = null
    private var currentClipsSort: String = "view"
    private var currentClipsTime: String = "all"
    private var clipsProfileSlug: String? = null
    
    private var openedFromStreamFeed = false
    
    private var openedFromClipFeed = false

    /** Closing it returns to the stream feed. */
    fun openChannelProfileFromFeed(channelSlug: String) {
        openedFromStreamFeed = true
        openedFromClipFeed = false
        openChannelProfile(channelSlug)
    }
    
    /** Closing it returns to the clip feed. */
    fun openChannelProfileFromClipFeed(channelSlug: String) {
        openedFromClipFeed = true
        openedFromStreamFeed = false
        openChannelProfile(channelSlug)
    }

    fun openChannelProfile(channelSlug: String, isRestore: Boolean = false) {
        android.util.Log.d("ChannelProfileManager", "openChannelProfile($channelSlug) called, loadedProfileSlug=$loadedProfileSlug, isChannelProfileVisible=$isChannelProfileVisible, isRestore=$isRestore")
        
        if (!isChannelProfileVisible && !isRestore) {
            // The search overlay is skipped on purpose: what matters is the screen underneath it
            previousContainerId = when {
                binding.chatsScreenContainer.root.visibility == View.VISIBLE -> R.id.chatsScreenContainer
                activity.browseManager.isCategoryDetailsVisible -> R.id.categoryDetailsContainer
                binding.browseScreenContainer.root.visibility == View.VISIBLE -> R.id.browseScreenContainer
                binding.followingScreenContainer.root.visibility == View.VISIBLE -> R.id.followingScreenContainer
                else -> R.id.homeScreenContainer
            }
        }
        
        if (isChannelProfileVisible && loadedProfileSlug == channelSlug) {
            android.util.Log.d("ChannelProfileManager", "  same channel, just ensuring container is visible")
            binding.channelProfileContainer.root.visibility = View.VISIBLE
            binding.channelProfileContainer.root.bringToFront()
            if (binding.playerScreenContainer.visibility == View.VISIBLE) {
                binding.playerScreenContainer.bringToFront()
            }
            binding.mobileHeader.visibility = View.GONE
            binding.homeScreenContainer.root.visibility = View.GONE
            activity.isHomeScreenVisible = false
            return
        }
        
        if (isChannelProfileVisible && loadedProfileSlug != channelSlug) {
            android.util.Log.d("ChannelProfileManager", "  different channel, reloading")
            loadChannelProfile(channelSlug, forceRefresh = true)
            return
        }
        
        android.util.Log.d("ChannelProfileManager", "  fresh open")
        
        isChannelProfileVisible = true
        activity.updateNavigationBarColor(false)
        activity.setCurrentScreen(MobilePlayerActivity.AppScreen.CHANNEL_PROFILE)

        // Mini player only while a stream plays (not for offline channels)
        if (activity.currentChannel != null) {
            if (!activity.miniPlayerManager.isMiniPlayerMode && activity.isStreamPlaying) {
                activity.enterMiniPlayerMode()
            }
            binding.playerScreenContainer.visibility =
                if (activity.miniPlayerManager.isMiniPlayerMode) View.VISIBLE else View.GONE
        } else {
            binding.playerScreenContainer.visibility = View.GONE
        }
        
        // Overrides enterMiniPlayerMode's defaults
        binding.mobileHeader.visibility = View.GONE
        binding.homeScreenContainer.root.visibility = View.GONE
        binding.browseScreenContainer.root.visibility = View.GONE
        binding.followingScreenContainer.root.visibility = View.GONE
        binding.searchContainer.visibility = View.GONE
        binding.categoryDetailsContainer.root.visibility = View.GONE
        activity.isHomeScreenVisible = false
        
        binding.channelProfileContainer.root.visibility = View.VISIBLE
        binding.channelProfileContainer.root.bringToFront()

        // The mini player stays above the profile
        if (binding.playerScreenContainer.visibility == View.VISIBLE) {
            binding.playerScreenContainer.bringToFront()
        }
        
        binding.channelProfileContainer.btnBack.setOnClickListener {
            closeChannelProfile()
        }

        // Push banner buttons below the status bar
        val statusBarHeight = ViewCompat.getRootWindowInsets(activity.window.decorView)
            ?.getInsets(WindowInsetsCompat.Type.statusBars())?.top ?: 0
        if (statusBarHeight > 0) {
            val topMarginPx = statusBarHeight + 12.dpToPx(activity.resources)
            listOf(binding.channelProfileContainer.btnBack, binding.channelProfileContainer.btnMore).forEach { btn ->
                (btn.layoutParams as? android.widget.FrameLayout.LayoutParams)?.topMargin = topMarginPx
                btn.requestLayout()
            }
        }
        setupProfileTopBar(statusBarHeight)
        // The glass refresh button comes out below the status bar.
        binding.channelProfileContainer.root.topInset = statusBarHeight
        
        val swipeRefreshLayout = binding.channelProfileContainer.root
        swipeRefreshLayout.setOnRefreshListener {
            loadChannelProfile(channelSlug, forceRefresh = true)
        }
        
        loadChannelProfile(channelSlug)
    }
    
    fun closeChannelProfile() {
        isChannelProfileVisible = false
        binding.channelProfileContainer.root.visibility = View.GONE
        
        if (openedFromStreamFeed) {
            openedFromStreamFeed = false
            activity.streamFeedManager.resumeFeed()
            activity.setCurrentScreen(MobilePlayerActivity.AppScreen.STREAM_FEED)
            return
        }
        
        if (openedFromClipFeed) {
            openedFromClipFeed = false
            activity.clipFeedManager.resumeFeed()
            activity.setCurrentScreen(MobilePlayerActivity.AppScreen.CLIP_FEED)
            return
        }
        
        when (previousContainerId) {
            R.id.chatsScreenContainer -> activity.chatsScreenManager.show()
            R.id.followingScreenContainer -> {
                binding.followingScreenContainer.root.visibility = View.VISIBLE
                binding.followingScreenContainer.root.bringToFront()
                binding.mobileHeader.visibility = View.VISIBLE
                activity.setCurrentScreen(MobilePlayerActivity.AppScreen.FOLLOWING)
            }
            R.id.browseScreenContainer -> {
                binding.browseScreenContainer.root.visibility = View.VISIBLE
                binding.browseScreenContainer.root.bringToFront()
                binding.mobileHeader.visibility = View.VISIBLE
                activity.setCurrentScreen(MobilePlayerActivity.AppScreen.BROWSE)
            }
            R.id.categoryDetailsContainer -> {
                binding.categoryDetailsContainer.root.visibility = View.VISIBLE
                binding.categoryDetailsContainer.root.bringToFront()
                binding.mobileHeader.visibility = View.GONE
                activity.setCurrentScreen(MobilePlayerActivity.AppScreen.CATEGORY_DETAILS)
            }
            else -> {
                activity.showHomeScreen()
            }
        }
    }
    
    /** Kick withholds this channel from the user's region: a page saying so, as on desktop. */
    private var regionBlockedView: View? = null

    private fun showRegionBlocked() {
        val host = binding.channelProfileContainer.scrollView.parent as? android.widget.FrameLayout ?: return
        val view = regionBlockedView ?: android.view.LayoutInflater.from(activity)
            .inflate(R.layout.layout_region_blocked, host, false).also { v ->
                regionBlockedView = v
                v.findViewById<View>(R.id.regionBack).setOnClickListener { closeChannelProfile() }
                v.findViewById<View>(R.id.regionHome).setOnClickListener {
                    // Home; opened from a feed it goes back to that feed (which is paused under it)
                    previousContainerId = R.id.homeScreenContainer
                    closeChannelProfile()
                }
                host.addView(v)
            }
        // Under the status bar like the profile's own back button
        (view.findViewById<View>(R.id.regionBack).layoutParams as? android.view.ViewGroup.MarginLayoutParams)?.let { lp ->
            lp.topMargin = (12 * activity.resources.displayMetrics.density).toInt() + binding.channelProfileContainer.root.topInset
            view.findViewById<View>(R.id.regionBack).layoutParams = lp
        }
        binding.channelProfileContainer.root.isEnabled = false // no pull-to-refresh behind it
        view.visibility = View.VISIBLE
        view.bringToFront()
        view.alpha = 0f
        view.animate().alpha(1f).setDuration(180).start()
    }

    private fun hideRegionBlocked() {
        val view = regionBlockedView ?: return
        if (view.visibility != View.VISIBLE) return
        view.animate().cancel()
        view.visibility = View.GONE
        binding.channelProfileContainer.root.isEnabled = true
    }

    fun loadChannelProfile(channelSlug: String, forceRefresh: Boolean = false) {
        val swipeRefreshLayout = binding.channelProfileContainer.root
        
        if (channelSlug == loadedProfileSlug && !forceRefresh) {
            swipeRefreshLayout.isRefreshing = false
            return
        }
        
        val layout = binding.channelProfileContainer
        val isSwipeRefresh = swipeRefreshLayout.isRefreshing
        
        if (channelSlug != loadedProfileSlug) {
            layout.scrollView.scrollTo(0, 0)
            layout.channelTabs.getTabAt(0)?.select()
        }
        
        if (channelSlug != loadedProfileSlug) hideRegionBlocked()

        if (!isSwipeRefresh) {
            layout.loadingOverlay.visibility = View.VISIBLE
            layout.loadingOverlay.startShimmer()
        }
        
        lifecycleScope.launch {
            val token = withContext(Dispatchers.IO) {
                prefs.authToken
            }

            try {
                kotlinx.coroutines.coroutineScope {
                    val channelDeferred = async { repository.getChannelDetails(channelSlug) }
                    val livestreamDeferred = async { repository.getLiveStreamDetails(channelSlug) }
                    val userMeDeferred = if (!token.isNullOrEmpty()) {
                        async { repository.getChannelUserMe(channelSlug, token) }
                    } else {
                        null
                    }

                    val channelResult = channelDeferred.await()
                    val livestreamResult = livestreamDeferred.await()
                    val userMeResult = userMeDeferred?.await()

                    withContext(Dispatchers.Main) {
                        if (isSwipeRefresh) {
                            swipeRefreshLayout.isRefreshing = false
                        } else {
                            layout.loadingOverlay.stopShimmer()
                            layout.loadingOverlay.visibility = View.GONE
                        }
                        
                        channelResult.onSuccess { channel ->
                            hideRegionBlocked()
                            loadedProfileSlug = channelSlug
                            val userMe = userMeResult?.getOrNull()
                            val livestreamInfo = livestreamResult.getOrNull()
                            updateChannelProfileUI(channel, userMe, livestreamInfo)
                        }.onFailure { error ->
                            loadedProfileSlug = null // allows a retry
                            if (error is dev.xacnio.kciktv.shared.data.repository.RegionBlockedException) {
                                showRegionBlocked()
                            } else {
                                Toast.makeText(activity, activity.getString(R.string.channel_load_failed, error.message), Toast.LENGTH_SHORT).show()
                            }
                        }
                    }
                }
            } catch (e: Exception) {
                withContext(Dispatchers.Main) {
                    if (isSwipeRefresh) {
                        swipeRefreshLayout.isRefreshing = false
                    } else {
                        layout.loadingOverlay.stopShimmer()
                        layout.loadingOverlay.visibility = View.GONE
                    }
                    loadedProfileSlug = null
                    Toast.makeText(activity, activity.getString(R.string.operation_failed, e.message), Toast.LENGTH_SHORT).show()
                }
            }
        }
    }

    private fun updateChannelProfileUI(
        channel: ChannelDetailResponse, 
        userMe: ChannelUserMeResponse? = null,
        livestreamResponse: LivestreamResponse? = null
    ) {
        loadedChannel = channel
        val layout = binding.channelProfileContainer
        
        Glide.with(activity).load(channel.getEffectiveBannerUrl()).into(layout.channelBanner)
        
        // Also shown small in the glass bar once the banner scrolls away
        Glide.with(activity).load(channel.getEffectiveProfilePicUrl()).into(layout.channelAvatar)
        Glide.with(activity).load(channel.getEffectiveProfilePicUrl()).circleCrop().into(layout.profileTopAvatar)
        layout.profileTopTitle.text = channel.user?.username ?: channel.slug
        
        layout.channelName.text = channel.user?.username ?: channel.slug
        
        layout.verifiedBadge.visibility = if (channel.verified == true) View.VISIBLE else View.GONE
        
        val followerCount = channel.followersCount ?: 0
        val followerText = when {
            followerCount >= 1_000_000 -> String.format(activity.getString(R.string.followers_millions), followerCount / 1_000_000.0)
            followerCount >= 1_000 -> String.format(activity.getString(R.string.followers_thousands), followerCount / 1_000.0)
            else -> activity.getString(R.string.followers_count, followerCount)
        }
        layout.channelSubtitle.text = followerText

        val socialList = layout.socialLinksList
        socialList.removeAllViews()
        var hasSocialLinks = false

        fun addSocialLink(iconRes: Int, rawHandle: String?, baseUrl: String) {
            if (rawHandle.isNullOrBlank()) return
            hasSocialLinks = true
            
            val itemLayout = dev.xacnio.kciktv.mobile.ui.glass.GlassLinearLayout(activity).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = android.view.Gravity.CENTER_VERTICAL
                gravity = android.view.Gravity.CENTER
                // A round glass button, the icon only (the handle shows on a long press).
                glass.cornerRadius = -1f
                glass.fallbackTint = 0x1AFFFFFF
                glass.rim = true
                glass.sheen = true
                foreground = android.graphics.drawable.RippleDrawable(
                    android.content.res.ColorStateList.valueOf(0x33FFFFFF),
                    null,
                    android.graphics.drawable.GradientDrawable().apply {
                        cornerRadius = 999f * activity.resources.displayMetrics.density
                        setColor(Color.WHITE)
                    }
                )
                isClickable = true
                isFocusable = true
                contentDescription = rawHandle
                androidx.appcompat.widget.TooltipCompat.setTooltipText(this, rawHandle)
                setOnClickListener {
                    try {
                        var url = rawHandle
                        if (!url.startsWith("http")) {
                            var cleanHandle = rawHandle.trim()
                            if (baseUrl.contains("tiktok.com") && !cleanHandle.startsWith("@")) {
                                cleanHandle = "@$cleanHandle"
                            }
                            url = baseUrl + cleanHandle
                        }
                        // Handles are streamer-set: open web links only, as a browser would
                        if (!dev.xacnio.kciktv.shared.util.UrlSafety.isHttpUrl(url)) throw IllegalArgumentException("not a web link")
                        val intent = Intent(Intent.ACTION_VIEW, android.net.Uri.parse(url))
                            .addCategory(Intent.CATEGORY_BROWSABLE)
                        activity.startActivity(intent)
                    } catch (e: Exception) {
                        Toast.makeText(activity, activity.getString(R.string.link_open_failed), Toast.LENGTH_SHORT).show()
                    }
                }
            }

            val icon = ImageView(activity).apply {
                layoutParams = LinearLayout.LayoutParams(20.dpToPx(activity.resources), 20.dpToPx(activity.resources))
                setImageResource(iconRes)
                scaleType = ImageView.ScaleType.FIT_CENTER
                imageTintList = android.content.res.ColorStateList.valueOf(Color.WHITE)
            }

            itemLayout.addView(icon)
            val gap = 5.dpToPx(activity.resources)
            val size = 46.dpToPx(activity.resources)
            socialList.addView(itemLayout, com.google.android.flexbox.FlexboxLayout.LayoutParams(size, size)
                .apply { setMargins(gap, gap, gap, gap) })
        }
        
        addSocialLink(R.drawable.ic_social_instagram, channel.user?.instagram, "https://instagram.com/")
        addSocialLink(R.drawable.ic_social_twitter, channel.user?.twitter, "https://twitter.com/")
        addSocialLink(R.drawable.ic_social_youtube, channel.user?.youtube, "https://youtube.com/")
        addSocialLink(R.drawable.ic_social_discord, channel.user?.discord, "https://discord.gg/")
        addSocialLink(R.drawable.ic_social_tiktok, channel.user?.tiktok, "https://tiktok.com/")
        addSocialLink(R.drawable.ic_social_facebook, channel.user?.facebook, "https://facebook.com/")

        layout.socialLinksList.visibility = if (hasSocialLinks) View.VISIBLE else View.GONE

        val lsResponse = livestreamResponse
        val lsDetail = channel.livestream
        
        // The channel's embedded livestream can be stale or null, so the response wins.
        val isLive = (lsResponse?.isLive == true) || (lsDetail?.isLive == true)
        
        layout.profileLiveBadge.visibility = if (isLive) View.VISIBLE else View.GONE
        layout.channelAvatar.strokeColor = android.content.res.ColorStateList.valueOf(
            if (isLive) Color.parseColor("#FF3B30") else androidx.core.content.ContextCompat.getColor(activity, R.color.page_bg)
        )

        if (isLive) {
            layout.liveStreamCard.visibility = View.VISIBLE
            layout.offlineStreamCard.visibility = View.GONE
            
            // Response first, then the channel detail
            val title = lsResponse?.sessionTitle ?: lsDetail?.sessionTitle ?: ""
            val viewers = lsResponse?.viewers ?: lsDetail?.viewerCount ?: 0
            val thumbObj = lsResponse?.thumbnail ?: lsDetail?.thumbnail
            val created = lsResponse?.createdAt ?: lsDetail?.startTime ?: lsDetail?.createdAt
            val tags = lsDetail?.tags ?: lsResponse?.tags
            val mature = lsResponse?.isMature ?: lsDetail?.isMature
            val lang = lsDetail?.langIso
            val cats = lsResponse?.categories ?: lsDetail?.categories
            val playbackUrl =  channel.playbackUrl ?: lsResponse?.playbackUrl

            var thumbUrl = thumbObj?.src ?: thumbObj?.url
            var isBlurredFallback = false

            if (thumbUrl.isNullOrEmpty()) {
                 // Fallback 1: the profile picture, shown blurred
                 thumbUrl = channel.user?.profilePic
                 isBlurredFallback = true
            }
            
            if (thumbUrl.isNullOrEmpty()) {
                 // Fallback 2: the banner
                 thumbUrl = channel.bannerImage?.url ?: channel.bannerImage?.src ?: channel.offlineBannerImage?.src
                 isBlurredFallback = false
            }
            
            if (!thumbUrl.isNullOrEmpty()) {
                val errorFallback = if (!isBlurredFallback && !channel.user?.profilePic.isNullOrEmpty()) {
                    Glide.with(activity).load(channel.user?.profilePic).override(60).centerCrop()
                } else {
                    null
                }

                var request = Glide.with(activity).load(thumbUrl)
                    .centerCrop()
                    .placeholder(dev.xacnio.kciktv.shared.util.ShimmerDrawable(isCircle = false))
                
                if (errorFallback != null) {
                    request = request.error(errorFallback)
                } else {
                    request = request.error(android.R.color.transparent)
                }

                if (isBlurredFallback) {
                    // A low-res load scaled up reads as a blur
                    request = request.override(60) 
                }

                request.into(layout.cardLiveThumbnail)
            }
            
            var startTimeMs = 0L
            if (!created.isNullOrEmpty()) {
                try {
                    val format1 = java.text.SimpleDateFormat("yyyy-MM-dd HH:mm:ss", java.util.Locale.US)
                    format1.timeZone = java.util.TimeZone.getTimeZone("UTC")
                    startTimeMs = format1.parse(created)?.time ?: 0L
                } catch (e: Exception) {}
                
                if (startTimeMs == 0L) {
                    try {
                         val format2 = java.text.SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss.SSS'Z'", java.util.Locale.US)
                         format2.timeZone = java.util.TimeZone.getTimeZone("UTC")
                         startTimeMs = format2.parse(created)?.time ?: 0L
                    } catch (e: Exception) {}
                }
            }
            
            if (startTimeMs > 0) {
                val duration = System.currentTimeMillis() - startTimeMs
                val diff = if (duration < 0) 0 else duration
                val hrs = diff / 3600000
                val mins = (diff % 3600000) / 60000
                layout.cardLiveUptime.text = if (hrs > 0) activity.getString(R.string.uptime_hours_minutes, hrs.toInt(), mins.toInt()) else activity.getString(R.string.uptime_minutes, mins.toInt())
                layout.cardLiveUptime.visibility = View.VISIBLE
            } else {
                layout.cardLiveUptime.visibility = View.GONE
            }

            if (viewers > 0) {
                layout.cardLiveViewers.text = activity.formatViewerCount(viewers.toLong())
                layout.cardLiveViewers.setCompoundDrawablesRelativeWithIntrinsicBounds(
                    androidx.core.content.ContextCompat.getDrawable(activity, R.drawable.ic_viewers_small)?.mutate()?.apply {
                        val sz = 11.dpToPx(activity.resources)
                        setBounds(0, 0, sz, sz)
                        setTint(Color.WHITE)
                    }, null, null, null
                )
                layout.cardLiveViewers.visibility = View.VISIBLE
            } else {
                layout.cardLiveViewers.visibility = View.GONE
            }

            layout.cardLiveTitle.text = title
            layout.cardLiveCategory.text = cats?.firstOrNull()?.name ?: activity.getString(R.string.category_stream)
            
            if (!lang.isNullOrEmpty()) {
                layout.cardLiveLanguage.text = lang.uppercase()
                layout.cardLiveLanguage.visibility = View.VISIBLE
            } else {
               layout.cardLiveLanguage.visibility = View.GONE
            }

            val tagsContainer = layout.cardInfoBadges
            
            // Language and mature views stay at index 0 and 1
            while (tagsContainer.childCount > 2) {
                tagsContainer.removeViewAt(2)
            }

            if (!tags.isNullOrEmpty()) {
                tags.take(3).forEach { tag ->
                     val tagView = TextView(activity).apply {
                        text = tag
                        setTextColor(Color.parseColor("#CCCCCC"))
                        textSize = 10f
                        setPadding(12.dpToPx(activity.resources), 4.dpToPx(activity.resources), 12.dpToPx(activity.resources), 4.dpToPx(activity.resources))
                        setBackgroundResource(R.drawable.bg_tag)
                        includeFontPadding = false
                        gravity = android.view.Gravity.CENTER
                        layoutParams = android.view.ViewGroup.LayoutParams(
                            android.view.ViewGroup.LayoutParams.WRAP_CONTENT,
                            android.view.ViewGroup.LayoutParams.WRAP_CONTENT
                        )
                    }
                    tagsContainer.addView(tagView)
                }
            }
 
            layout.cardLiveMature.visibility = if (mature == true) View.VISIBLE else View.GONE
            
            layout.liveStreamCard.setOnClickListener {
                 val currentSlug = activity.currentChannel?.slug
                 val targetSlug = channel.slug
                 
                 if (currentSlug != null && currentSlug == targetSlug && binding.playerScreenContainer.visibility == View.VISIBLE) {
                     if (activity.miniPlayerManager.isMiniPlayerMode) {
                         activity.miniPlayerManager.exitMiniPlayerMode()
                     }
                     binding.playerScreenContainer.visibility = View.VISIBLE
                     activity.updateNavigationBarColor(true)
                     
                     // So back returns here
                     activity.previousScreenId = R.id.channelProfileContainer
                     activity.returnToProfileSlug = targetSlug
                     
                     // The activity restores it on back
                     isChannelProfileVisible = false
                     binding.channelProfileContainer.root.visibility = View.GONE
                 } else {
                     val item = ChannelItem(
                         id = (channel.id ?: 0).toString(),
                         slug = channel.slug ?: "",
                         username = channel.user?.username ?: channel.slug ?: "",
                         title = title,
                         categoryName = cats?.firstOrNull()?.name,
                         categorySlug = cats?.firstOrNull()?.slug,
                         viewerCount = viewers,
                         isLive = true,
                         profilePicUrl = channel.user?.profilePic,
                         thumbnailUrl = thumbUrl,
                         playbackUrl = playbackUrl,
                         language = lang
                     )
                     
                     activity.returnToProfileSlug = channel.slug
                     activity.playChannel(item)
                 }
            }
        } else {
            layout.liveStreamCard.visibility = View.GONE
            layout.offlineStreamCard.visibility = View.VISIBLE
            
            val offlineBannerUrl = ChannelItem.getBestImageUrl(channel.offlineBannerImage?.src, channel.offlineBannerImage?.srcset)
                ?: channel.offlineBannerImage?.url 
                ?: ChannelItem.getBestImageUrl(channel.bannerImage?.src, channel.bannerImage?.srcset)
                ?: "https://kick.com/img/default-channel-banners/offline-banner.webp"
            
            if (!offlineBannerUrl.isNullOrEmpty()) {
                Glide.with(activity)
                    .load(offlineBannerUrl)
                    .centerCrop()
                    .placeholder(R.color.placeholder_grey)
                    .into(layout.offlineThumbnail)
            }

            layout.btnGoToChat.setOnClickListener {
                activity.runOnUiThread {
                    val item = ChannelItem.fromChannelDetailResponse(channel).copy(isLive = true)
                    val currentSlug = activity.currentChannel?.slug
                    val targetSlug = channel.slug
                    
                    if (currentSlug != null && currentSlug == targetSlug && binding.playerScreenContainer.visibility == View.VISIBLE) {
                        if (activity.miniPlayerManager.isMiniPlayerMode) {
                            activity.miniPlayerManager.exitMiniPlayerMode()
                        }
                        binding.playerScreenContainer.visibility = View.VISIBLE
                        activity.updateNavigationBarColor(true)
                        
                        // So back returns here
                        activity.previousScreenId = R.id.channelProfileContainer
                        activity.returnToProfileSlug = targetSlug
                        
                        // The activity restores it on back
                        isChannelProfileVisible = false
                        binding.channelProfileContainer.root.visibility = View.GONE
                    } else {
                        activity.returnToProfileSlug = channel.slug
                        activity.previousScreenId = R.id.channelProfileContainer
                        
                        // Hide profile BEFORE playing channel
                        isChannelProfileVisible = false
                        binding.channelProfileContainer.root.visibility = View.GONE
                        
                        activity.playChannel(item)
                    }
                }
            }
        }
        
        val isSelf = channel.slug == prefs.userSlug
        if (isSelf) {
            binding.channelProfileContainer.root.findViewById<View>(R.id.btnFollow)?.visibility = View.GONE
        } else {
            binding.channelProfileContainer.root.findViewById<View>(R.id.btnFollow)?.visibility = View.VISIBLE
            val isFollowing = userMe?.isFollowing ?: (channel.following == true)
            activity.currentIsFollowing = isFollowing
            updateChannelProfileFollowButton(isFollowing)
        }

        layout.btnFollow.setOnClickListener {
             val item = ChannelItem.fromChannelDetailResponse(channel)
             if (activity.currentIsFollowing) {
                 activity.showUnfollowDialog(item)
             } else {
                 activity.followChannel(item)
             }
        }

        setupChannelProfileTabs(channel)
        
        channel.slug?.let { 
            loadChannelVideos(it)
            loadChannelClips(it)
        }
    }

    fun updateChannelProfileFollowButton(isFollowing: Boolean) {
        val container = binding.channelProfileContainer.root
        val btnFollowIcon = container.findViewById<ImageView>(R.id.btnFollowIcon)
        val btnFollowLoader = container.findViewById<ProgressBar>(R.id.btnFollowLoader)
        val btnFollowContainer = container.findViewById<View>(R.id.btnFollow)

        val btnFollowText = container.findViewById<TextView>(R.id.btnFollowText)
        // Words and icon read on the accent (dark on a light accent such as Kick green).
        val fg = if (isFollowing) Color.WHITE else readableOn(prefs.themeColor)

        if (btnFollowIcon != null) {
            btnFollowIcon.visibility = View.VISIBLE
            if (isFollowing) {
                btnFollowIcon.setImageResource(R.drawable.ic_check)
            } else {
                btnFollowIcon.setImageResource(R.drawable.ic_person_add)
            }
            btnFollowIcon.imageTintList = android.content.res.ColorStateList.valueOf(fg)
        }
        btnFollowText?.apply {
            visibility = View.VISIBLE
            text = activity.getString(if (isFollowing) R.string.following_status else R.string.follow)
            setTextColor(fg)
        }
        
        btnFollowLoader?.setVisibility(View.GONE)
        
        if (btnFollowContainer != null) {
            btnFollowContainer.setEnabled(true)
            if (isFollowing) {
                 btnFollowContainer.backgroundTintList = android.content.res.ColorStateList.valueOf(Color.parseColor("#26FFFFFF"))
            } else {
                 btnFollowContainer.backgroundTintList = android.content.res.ColorStateList.valueOf(prefs.themeColor)
            }
        }
    }

    fun showChannelProfileFollowLoading() {
        val container = binding.channelProfileContainer.root
        val btnFollowIcon = container.findViewById<ImageView>(R.id.btnFollowIcon)
        val btnFollowLoader = container.findViewById<ProgressBar>(R.id.btnFollowLoader)
        val btnFollowContainer = container.findViewById<View>(R.id.btnFollow)

        btnFollowIcon?.visibility = View.GONE
        container.findViewById<TextView>(R.id.btnFollowText)?.visibility = View.GONE
        btnFollowLoader?.indeterminateTintList = android.content.res.ColorStateList.valueOf(
            if (activity.currentIsFollowing) Color.WHITE else readableOn(prefs.themeColor)
        )
        btnFollowLoader?.setVisibility(View.VISIBLE)
        btnFollowContainer?.setEnabled(false)
    }
    
    /** Black or white, whichever reads on [bg]. */
    private fun readableOn(bg: Int): Int =
        if (androidx.core.graphics.ColorUtils.calculateLuminance(bg) > 0.45) Color.parseColor("#0B0C0E") else Color.WHITE

    /** Glass bar that fades in with the channel name once the banner scrolls away, keeping back in reach. */
    private fun setupProfileTopBar(statusBarHeight: Int) {
        val layout = binding.channelProfileContainer
        val bar = layout.profileTopBar
        bar.setPadding(0, statusBarHeight, 0, 0)
        bar.glass.sources = { listOf<View>(layout.scrollView) }
        layout.profileTopBack.setOnClickListener { closeChannelProfile() }
        layout.btnMore.setOnClickListener { showProfileMenu(it) }
        layout.btnProfileShare.setOnClickListener { shareChannel() }
        layout.profileTopMore.setOnClickListener { showProfileMenu(it) }
        if (profileScrollHooked) return
        profileScrollHooked = true
        layout.scrollView.setOnScrollChangeListener { _: androidx.core.widget.NestedScrollView, _: Int, y: Int, _: Int, _: Int ->
            syncProfileTopBar(y)
        }
        syncProfileTopBar(layout.scrollView.scrollY)
    }

    private var profileScrollHooked = false

    private fun syncProfileTopBar(scrollY: Int) {
        val layout = binding.channelProfileContainer
        val bar = layout.profileTopBar
        val banner = layout.profileBannerFrame.height.takeIf { it > 0 } ?: 210.dpToPx(activity.resources)
        val barH = bar.height.takeIf { it > 0 } ?: 56.dpToPx(activity.resources)
        val start = banner - barH - 24.dpToPx(activity.resources)
        val f = ((scrollY - start) / (24f * activity.resources.displayMetrics.density)).coerceIn(0f, 1f)
        bar.alpha = f
        bar.visibility = if (f > 0f) View.VISIBLE else View.INVISIBLE
    }

    private fun shareChannel() {
        val slug = loadedChannel?.slug ?: loadedProfileSlug ?: return
        val send = Intent(Intent.ACTION_SEND).apply {
            type = "text/plain"
            putExtra(Intent.EXTRA_TEXT, "https://kick.com/$slug")
        }
        activity.startActivity(Intent.createChooser(send, activity.getString(R.string.share_via)))
    }

    /** The banner's ⋮: copy or share the channel's link, on a glass menu over the profile. */
    private fun showProfileMenu(anchor: View) {
        val slug = loadedChannel?.slug ?: loadedProfileSlug ?: return
        val url = "https://kick.com/$slug"
        val d = activity.resources.displayMetrics.density
        val list = LinearLayout(activity).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(0, (6 * d).toInt(), 0, (6 * d).toInt())
        }
        lateinit var popup: dev.xacnio.kciktv.mobile.ui.glass.GlassPopup
        fun row(icon: Int, label: String, action: () -> Unit) {
            val row = LinearLayout(activity).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = android.view.Gravity.CENTER_VERTICAL
                setPadding((16 * d).toInt(), (12 * d).toInt(), (16 * d).toInt(), (12 * d).toInt())
                background = androidx.core.content.ContextCompat.getDrawable(activity, R.drawable.bg_item_ripple)
                setOnClickListener {
                    popup.dismiss()
                    action()
                }
            }
            row.addView(ImageView(activity).apply {
                setImageResource(icon)
                imageTintList = android.content.res.ColorStateList.valueOf(Color.parseColor("#D9FFFFFF"))
            }, LinearLayout.LayoutParams((20 * d).toInt(), (20 * d).toInt()))
            row.addView(TextView(activity).apply {
                text = label
                textSize = 14.5f
                setTextColor(Color.WHITE)
            }, LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT).apply {
                marginStart = (14 * d).toInt()
            })
            list.addView(row, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT))
        }
        row(R.drawable.ic_copy, activity.getString(R.string.copy_link)) {
            val cm = activity.getSystemService(android.content.Context.CLIPBOARD_SERVICE) as android.content.ClipboardManager
            cm.setPrimaryClip(android.content.ClipData.newPlainText("Kick", url))
            if (android.os.Build.VERSION.SDK_INT < android.os.Build.VERSION_CODES.TIRAMISU) {
                Toast.makeText(activity, url, Toast.LENGTH_SHORT).show()
            }
        }
        row(R.drawable.ic_share, activity.getString(R.string.share_via)) { shareChannel() }
        val ch = loadedChannel
        val chatroomId = ch?.chatroom?.id
        if (ch != null && chatroomId != null && !dev.xacnio.kciktv.shared.chats.ChatsHub.contains(slug)) {
            row(R.drawable.ic_nav_chats, activity.getString(R.string.chats_add_to)) {
                activity.chatsScreenManager.addKnown(
                    dev.xacnio.kciktv.shared.chats.ChatsHub.Room(
                        slug = slug,
                        name = ch.user?.username ?: slug,
                        avatar = ch.user?.profilePic,
                        channelId = ch.id ?: 0,
                        chatroomId = chatroomId,
                        verified = ch.verified == true,
                    )
                )
            }
        }
        // An end-to-end encrypted message to the channel's owner (another KCIKTV user).
        val ownerName = ch?.user?.username
        if (ownerName != null && activity.prefs.isLoggedIn && (ch.userId ?: ch.user?.id) != activity.prefs.userId) {
            row(R.drawable.ic_lock, activity.getString(R.string.secure_message_user)) {
                dev.xacnio.kciktv.mobile.ui.chats.SecureInbox.startWith(activity, ownerName)
            }
        }
        popup = dev.xacnio.kciktv.mobile.ui.glass.GlassPopup(
            activity, list, (220 * d).toInt(), { listOf<View>(binding.channelProfileContainer.scrollView) },
        )
        popup.showAsDropDown(anchor, (6 * d).toInt())
    }

    private fun setupChannelProfileTabs(channel: ChannelDetailResponse) {
        val layout = binding.channelProfileContainer
        val tabLayout = layout.channelTabs
        
        tabLayout.removeAllTabs()
        tabLayout.addTab(tabLayout.newTab().setText(activity.getString(R.string.tab_home)))
        tabLayout.addTab(tabLayout.newTab().setText(activity.getString(R.string.tab_about)))
        tabLayout.addTab(tabLayout.newTab().setText(activity.getString(R.string.tab_videos)))
        tabLayout.addTab(tabLayout.newTab().setText(activity.getString(R.string.tab_clips)))
        
        val bioText = channel.user?.bio ?: activity.getString(R.string.no_channel_info)
        dev.xacnio.kciktv.mobile.util.MarkdownUtils.parseAndSetMarkdown(layout.aboutText, bioText)
        loadChannelAbout(channel.slug ?: "")
        
        tabLayout.addOnTabSelectedListener(object : TabLayout.OnTabSelectedListener {
            override fun onTabSelected(tab: TabLayout.Tab?) {
                layout.tabHomeContent.visibility = View.GONE
                layout.tabAboutContent.visibility = View.GONE
                layout.tabVideosContent.visibility = View.GONE
                layout.tabClipsContent.visibility = View.GONE
                
                when (tab?.position) {
                    0 -> layout.tabHomeContent.visibility = View.VISIBLE
                    1 -> layout.tabAboutContent.visibility = View.VISIBLE
                    2 -> layout.tabVideosContent.visibility = View.VISIBLE
                    3 -> layout.tabClipsContent.visibility = View.VISIBLE
                }
            }
            
            override fun onTabUnselected(tab: TabLayout.Tab?) {}
            override fun onTabReselected(tab: TabLayout.Tab?) {}
        })
    }
    
    private fun loadChannelVideos(channelSlug: String) {
        val layout = binding.channelProfileContainer
        val homeRecyclerView = layout.videosRecyclerView 
        val allVideosRecyclerView = layout.allVideosRecyclerView
        val shimmer = layout.allVideosShimmer
        val emptyText = layout.videosEmptyText
        val videosHeader = layout.videosSection.getChildAt(0) // Header layout
        
        setupResponsiveGrid(allVideosRecyclerView)
        val spacing = 8.dpToPx(activity.resources)
        allVideosRecyclerView.setPadding(spacing, spacing, spacing, spacing)
        allVideosRecyclerView.clipToPadding = false
        
        setupResponsiveGrid(homeRecyclerView)

        layout.refreshProfile.setColorSchemeColors(Color.parseColor("#53FC18"))
        layout.refreshProfile.setOnRefreshListener {
            val activeTab = layout.channelTabs.selectedTabPosition
            when (activeTab) {
                0 -> { 
                    loadChannelVideos(channelSlug)
                    loadChannelClips(channelSlug)
                }
                2 -> loadChannelVideos(channelSlug)
                3 -> refreshAllClipsTab(channelSlug)
                else -> layout.refreshProfile.isRefreshing = false
            }
        }

        videosHeader.setOnClickListener {
            layout.channelTabs.getTabAt(2)?.select()
        }

        if (!layout.refreshProfile.isRefreshing) {
            allVideosRecyclerView.visibility = View.GONE
            shimmer.visibility = View.VISIBLE
            shimmer.startShimmer()
            
            try {
                val offlineShimmer = layout.root.findViewById<dev.xacnio.kciktv.shared.ui.widget.ShimmerLayout>(R.id.offlineLastStreamShimmer)
                offlineShimmer?.visibility = View.VISIBLE
                offlineShimmer?.startShimmer()
                layout.offlineLastStreamTime.visibility = View.GONE
            } catch (e: Exception) {}
        }

        lifecycleScope.launch {
            repository.getChannelVideos(channelSlug).onSuccess { videos ->
                withContext(Dispatchers.Main) {
                    layout.refreshProfile.isRefreshing = false
                    shimmer.stopShimmer()
                    shimmer.visibility = View.GONE
                    
                    try {
                        val offlineShimmer = layout.root.findViewById<dev.xacnio.kciktv.shared.ui.widget.ShimmerLayout>(R.id.offlineLastStreamShimmer)
                        offlineShimmer?.stopShimmer()
                        offlineShimmer?.visibility = View.GONE
                        layout.offlineLastStreamTime.visibility = View.VISIBLE
                    } catch (e: Exception) {}

                    if (videos.isEmpty()) {
                        homeRecyclerView.visibility = View.GONE
                        emptyText.visibility = View.VISIBLE
                        allVideosRecyclerView.visibility = View.GONE
                        layout.offlineLastStreamTime.text = activity.getString(R.string.currently_offline)
                    } else {
                        homeRecyclerView.visibility = View.VISIBLE
                        emptyText.visibility = View.GONE
                        
                        val latestVideo = videos.first()
                        val videoCreatedAt = latestVideo.video?.createdAt ?: latestVideo.createdAt
                        val startTime = dev.xacnio.kciktv.shared.util.TimeUtils.parseIso8601ToMillis(videoCreatedAt)
                        
                        android.util.Log.d("ChannelProfile", "Last Stream Calc: Video ID=${latestVideo.id}, RawCreatedAt=${latestVideo.createdAt}, VideoCreatedAt=${latestVideo.video?.createdAt}, StartTime=$startTime, Duration=${latestVideo.duration}")
                        
                        if (startTime != null && layout.offlineStreamCard.visibility == View.VISIBLE) {
                             val duration = (latestVideo.duration ?: 0).toLong()
                             val endTime = startTime + duration
                             
                             android.util.Log.d("ChannelProfile", "Last Stream Calc: EndTime=$endTime, Now=${System.currentTimeMillis()}")
                             
                             val relativeTime = dev.xacnio.kciktv.shared.util.TimeUtils.getRelativeTimeSpan(activity, endTime)
                             android.util.Log.d("ChannelProfile", "Last Stream Calc: Result='$relativeTime'")
                             
                             layout.offlineLastStreamTime.text = activity.getString(R.string.last_stream_time, relativeTime)
                        } else {
                             layout.offlineLastStreamTime.text = activity.getString(R.string.currently_offline)
                        }
                        
                        val homeList = videos.take(6)
                        val homeAdapter = dev.xacnio.kciktv.shared.ui.adapter.ChannelVideoAdapter(homeList, prefs) { video ->
                             val channel = loadedChannel ?: ChannelItem(
                                 "0", channelSlug, channelSlug, video.sessionTitle ?: activity.getString(R.string.video_default_title), 0, null, null, null, null, null, "tr"
                             )
                             activity.playVideo(video.toChannelVideo(), channel)
                        }
                        homeRecyclerView.adapter = homeAdapter
                        
                        allVideosRecyclerView.visibility = View.VISIBLE
                        val allAdapter = dev.xacnio.kciktv.shared.ui.adapter.ChannelVideoAdapter(videos, prefs) { video ->
                             val channel = loadedChannel ?: activity.currentChannel
                             if (channel != null) {
                                 activity.playVideo(video.toChannelVideo(), channel)
                             }
                        }
                        allVideosRecyclerView.adapter = allAdapter
                    }
                }
            }.onFailure {
                 withContext(Dispatchers.Main) {
                    layout.refreshProfile.isRefreshing = false
                    shimmer.stopShimmer()
                    shimmer.visibility = View.GONE
                    
                    try {
                        val offlineShimmer = layout.root.findViewById<dev.xacnio.kciktv.shared.ui.widget.ShimmerLayout>(R.id.offlineLastStreamShimmer)
                        offlineShimmer?.stopShimmer()
                        offlineShimmer?.visibility = View.GONE
                        layout.offlineLastStreamTime.visibility = View.VISIBLE
                        layout.offlineLastStreamTime.text = activity.getString(R.string.currently_offline)
                    } catch (e: Exception) {}

                    homeRecyclerView.visibility = View.GONE
                    emptyText.visibility = View.VISIBLE
                    allVideosRecyclerView.visibility = View.GONE
                }
            }
        }
    }
    
    private fun loadChannelClips(channelSlug: String) {
        val layout = binding.channelProfileContainer
        val homeRecyclerView = layout.clipsRecyclerView // Horizontal in Home Tab
        val allClipsRecyclerView = layout.allClipsRecyclerView // Grid in Clips Tab
        val emptyText = layout.clipsEmptyText
        val clipsHeader = layout.clipsSection.getChildAt(0) // Header layout
        
        setupResponsiveGrid(allClipsRecyclerView)
        val spacing = 8.dpToPx(activity.resources)
        allClipsRecyclerView.setPadding(spacing, spacing, spacing, spacing)
        allClipsRecyclerView.clipToPadding = false
        
        setupResponsiveGrid(homeRecyclerView)

        clipsHeader.setOnClickListener {
            layout.channelTabs.getTabAt(3)?.select()
        }

        setupClipFilters(channelSlug)

        lifecycleScope.launch {
            // Home tab: most viewed of all time
            repository.getChannelClips(channelSlug, sort = "view", time = "all").onSuccess { data ->
                withContext(Dispatchers.Main) {
                    val clips = data.clips
                    if (clips.isEmpty()) {
                        homeRecyclerView.visibility = View.GONE
                        emptyText.visibility = View.VISIBLE
                    } else {
                        homeRecyclerView.visibility = View.VISIBLE
                        emptyText.visibility = View.GONE
                        
                        val homeList = clips.take(12)
                        val adapter = dev.xacnio.kciktv.shared.ui.adapter.ChannelClipAdapter(
                            homeList, 
                            true,
                            onItemClick = { clip -> openClipFeed(homeList, clip, channelSlug) }
                        )
                        homeRecyclerView.adapter = adapter
                    }
                }
            }

            refreshAllClipsTab(channelSlug)
        }
    }

    private fun setupClipFilters(channelSlug: String) {
        val layout = binding.channelProfileContainer
        
        if (lastFilterSlug != channelSlug) {
            layout.chipGroupSort.check(R.id.chipSortPop)
            layout.chipGroupTime.check(R.id.chipTimeAll)
            lastFilterSlug = channelSlug
        }

        // Re-set each time so the listener captures the current channelSlug
        val listener = { _: com.google.android.material.chip.ChipGroup, checkedIds: List<Int> ->
            if (checkedIds.isNotEmpty()) {
                refreshAllClipsTab(channelSlug)
            }
        }

        layout.chipGroupSort.setOnCheckedStateChangeListener(listener)
        layout.chipGroupTime.setOnCheckedStateChangeListener(listener)
    }

    private fun refreshAllClipsTab(channelSlug: String) {
        val layout = binding.channelProfileContainer
        val allClipsRecyclerView = layout.allClipsRecyclerView
        val shimmer = layout.allClipsShimmer

        val sort = when (layout.chipGroupSort.checkedChipId) {
            R.id.chipSortPop -> "view"
            R.id.chipSortNew -> "date"
            else -> "view"
        }
        
        val time = when (layout.chipGroupTime.checkedChipId) {
            R.id.chipTimeDay -> "day"
            R.id.chipTimeWeek -> "week"
            R.id.chipTimeMonth -> "month"
            R.id.chipTimeAll -> "all"
            else -> "all"
        }

        currentClipsSort = sort
        currentClipsTime = time
        clipsProfileSlug = channelSlug

        clipsNextCursor = null
        clipsCurrentList.clear()
        clipsIsLoading = false
        layout.clipsLoadingMore.visibility = View.GONE

        if (!layout.refreshProfile.isRefreshing) {
            allClipsRecyclerView.visibility = View.GONE
            shimmer.visibility = View.VISIBLE
            shimmer.startShimmer()
        }

        lifecycleScope.launch {
            repository.getChannelClips(channelSlug, cursor = null, sort = sort, time = time).onSuccess { data ->
                withContext(Dispatchers.Main) {
                    layout.refreshProfile.isRefreshing = false
                    shimmer.stopShimmer()
                    shimmer.visibility = View.GONE
                    allClipsRecyclerView.visibility = View.VISIBLE

                    clipsCurrentList.addAll(data.clips)
                    clipsNextCursor = data.nextCursor

                    val adapter = dev.xacnio.kciktv.shared.ui.adapter.ChannelClipAdapter(
                        clipsCurrentList, 
                        true,
                        onItemClick = { clip -> openClipFeed(clipsCurrentList, clip, channelSlug) }
                    )
                    clipsAdapter = adapter
                    allClipsRecyclerView.adapter = adapter
                    
                    setupNestedScrollListener(layout)
                }
            }.onFailure {
                withContext(Dispatchers.Main) {
                    layout.refreshProfile.isRefreshing = false
                    shimmer.stopShimmer()
                    shimmer.visibility = View.GONE
                    allClipsRecyclerView.visibility = View.GONE
                }
            }
        }
    }
    
    private fun setupNestedScrollListener(layout: dev.xacnio.kciktv.databinding.LayoutChannelProfileBinding) {
        val nestedScrollView = layout.scrollView
        
        nestedScrollView.setOnScrollChangeListener { v: androidx.core.widget.NestedScrollView, _, scrollY, _, _ ->
            val childHeight = v.getChildAt(0)?.height ?: 0
            val scrollViewHeight = v.height
            val bottomThreshold = 500
            
            if (scrollY + scrollViewHeight >= childHeight - bottomThreshold) {
                val activeTab = layout.channelTabs.selectedTabPosition
                
                // Tab 3 = Clips
                if (activeTab == 3 && !clipsNextCursor.isNullOrEmpty() && !clipsIsLoading) {
                    android.util.Log.d("ChannelProfile", "Scroll triggered loadMoreClips()")
                    loadMoreClips()
                }
            }
        }
    }
    
    private fun loadMoreClips() {
        val slug = clipsProfileSlug ?: return
        if (clipsIsLoading || clipsNextCursor.isNullOrEmpty()) return
        
        clipsIsLoading = true
        val layout = binding.channelProfileContainer
        
        layout.clipsLoadingMore.visibility = View.VISIBLE
        
        lifecycleScope.launch {
            repository.getChannelClips(slug, cursor = clipsNextCursor, sort = currentClipsSort, time = currentClipsTime).onSuccess { data ->
                withContext(Dispatchers.Main) {
                    layout.clipsLoadingMore.visibility = View.GONE
                    
                    val existingIds = clipsCurrentList.map { it.id }.toSet()
                    val newClips = data.clips.filter { it.id !in existingIds }
                    
                    if (newClips.isNotEmpty()) {
                        val startPosition = clipsCurrentList.size
                        clipsCurrentList.addAll(newClips)
                        clipsAdapter?.notifyItemRangeInserted(startPosition, newClips.size)
                    }
                    
                    clipsNextCursor = data.nextCursor
                    clipsIsLoading = false
                }
            }.onFailure {
                withContext(Dispatchers.Main) {
                    layout.clipsLoadingMore.visibility = View.GONE
                    clipsIsLoading = false
                }
            }
        }
    }
    
    private fun loadChannelAbout(channelSlug: String) {
        val layout = binding.channelProfileContainer
        val linksRecyclerView = layout.aboutLinksRecyclerView
        
        lifecycleScope.launch {
            repository.getChannelLinks(channelSlug).onSuccess { links ->
                withContext(Dispatchers.Main) {
                    if (links.isNotEmpty()) {
                        linksRecyclerView.visibility = View.VISIBLE
                        setupResponsiveGrid(linksRecyclerView)
                        val adapter = dev.xacnio.kciktv.shared.ui.adapter.ChannelAboutLinkAdapter(links)
                        linksRecyclerView.adapter = adapter
                    } else {
                        linksRecyclerView.visibility = View.GONE
                    }
                }
            }.onFailure {
                withContext(Dispatchers.Main) {
                    linksRecyclerView.visibility = View.GONE
                }
            }
        }
    }
    private fun openClipFeed(clips: List<dev.xacnio.kciktv.shared.data.model.ChannelClip>, startClip: dev.xacnio.kciktv.shared.data.model.ChannelClip, channelSlug: String) {
        val feedClips = clips.map { clip ->
            dev.xacnio.kciktv.shared.data.model.ClipPlayDetails(
                id = clip.id,
                livestreamId = null,
                categoryId = null,
                channelId = loadedChannel?.id,
                userId = null,
                title = clip.title,
                clipUrl = clip.url,
                thumbnailUrl = clip.thumbnailUrl,
                videoUrl = clip.url,
                views = clip.views,
                viewCount = clip.views,
                duration = clip.duration,
                startedAt = clip.createdAt,
                createdAt = clip.createdAt,
                vodStartsAt = null,
                isMature = false,
                vod = null,
                category = null,
                creator = clip.creator,
                channel = loadedChannel?.let { ch ->
                    dev.xacnio.kciktv.shared.data.model.ClipChannel(
                        id = ch.id ?: 0L,
                        username = ch.user?.username ?: "",
                        slug = ch.slug ?: channelSlug,
                        profilePicture = ch.user?.profilePic
                    )
                } ?: dev.xacnio.kciktv.shared.data.model.ClipChannel(0, channelSlug, channelSlug, null)
            )
        }
        
        val startIndex = feedClips.indexOfFirst { it.id == startClip.id }
        if (startIndex >= 0) {
            activity.clipFeedManager.openFeed(
                feedClips, 
                startIndex, 
                channelSlug = channelSlug, 
                initialCursor = clipsNextCursor,
                sort = currentClipsSort,
                time = currentClipsTime
            )
        }
    }

    private fun setupResponsiveGrid(recyclerView: androidx.recyclerview.widget.RecyclerView, config: android.content.res.Configuration? = null) {
        val widthDp = config?.screenWidthDp ?: activity.resources.configuration.screenWidthDp
        val spanCount = when {
            widthDp >= 1200 -> 4
            widthDp >= 900 -> 3
            widthDp >= 600 -> 2
            else -> 1
        }
        
        val lm = recyclerView.layoutManager
        if (lm !is androidx.recyclerview.widget.GridLayoutManager || lm.spanCount != spanCount) {
            recyclerView.layoutManager = androidx.recyclerview.widget.GridLayoutManager(activity, spanCount)
        }
        recyclerView.isNestedScrollingEnabled = false
    }

    fun updateLayoutsForOrientation(config: android.content.res.Configuration? = null) {
        if (!isChannelProfileVisible) return

        val layout = binding.channelProfileContainer
        setupResponsiveGrid(layout.videosRecyclerView, config)
        setupResponsiveGrid(layout.clipsRecyclerView, config)
        setupResponsiveGrid(layout.aboutLinksRecyclerView, config)
        setupResponsiveGrid(layout.allVideosRecyclerView, config) // Videos Tab
        setupResponsiveGrid(layout.allClipsRecyclerView, config)   // Clips Tab
    }

    fun handleBack(): Boolean {
        android.util.Log.d("ChannelProfileManager", "handleBack() called")
        android.util.Log.d("ChannelProfileManager", "  playerVisible=${binding.playerScreenContainer.visibility == View.VISIBLE}")
        android.util.Log.d("ChannelProfileManager", "  isMiniPlayerMode=${activity.miniPlayerManager.isMiniPlayerMode}")
        android.util.Log.d("ChannelProfileManager", "  isChannelProfileVisible=$isChannelProfileVisible")
        
        if (binding.playerScreenContainer.visibility == View.VISIBLE) {
            android.util.Log.d("ChannelProfileManager", "  -> return false (player visible)")
            return false
        }
        
        if (activity.miniPlayerManager.isMiniPlayerMode) {
            android.util.Log.d("ChannelProfileManager", "  -> return false (miniPlayerMode)")
            return false
        }
        
        if (isChannelProfileVisible) {
            android.util.Log.d("ChannelProfileManager", "  -> closeChannelProfile(), return true")
            closeChannelProfile()
            return true
        }
        
        android.util.Log.d("ChannelProfileManager", "  -> return false (default)")
        return false
    }
}
