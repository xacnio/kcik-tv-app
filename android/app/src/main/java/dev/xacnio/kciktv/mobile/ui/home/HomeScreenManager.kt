package dev.xacnio.kciktv.mobile.ui.home

import android.graphics.Color
import android.util.Log
import android.view.View
import android.view.ViewGroup
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import androidx.recyclerview.widget.LinearLayoutManager
import androidx.recyclerview.widget.LinearSnapHelper
import androidx.recyclerview.widget.RecyclerView
import com.bumptech.glide.Glide
import com.bumptech.glide.load.engine.DiskCacheStrategy
import dev.xacnio.kciktv.shared.util.Constants
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.shared.data.model.ChannelItem
import dev.xacnio.kciktv.shared.data.model.TopCategory
import dev.xacnio.kciktv.shared.data.model.BrowseClip
import dev.xacnio.kciktv.shared.data.model.ClipPlayDetails
import dev.xacnio.kciktv.shared.data.model.ClipChannel
import dev.xacnio.kciktv.shared.data.model.ClipCategory
import dev.xacnio.kciktv.shared.data.model.ClipCreator
import dev.xacnio.kciktv.shared.util.ShimmerDrawable
import dev.xacnio.kciktv.shared.util.CategoryUtils
import dev.xacnio.kciktv.shared.util.ThumbnailCacheHelper
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import androidx.lifecycle.lifecycleScope
import dev.xacnio.kciktv.shared.data.util.PreloadCache
import dev.xacnio.kciktv.mobile.ui.home.featured.FeaturedHeroController
import dev.xacnio.kciktv.shared.ui.adapter.LiveStoryAdapter

class HomeScreenManager(private val activity: MobilePlayerActivity) {

    private val binding get() = activity.binding
    private val prefs get() = activity.prefs
    private val repository get() = activity.repository
    private val TAG = "HomeScreenManager"

    private var featuredHero: FeaturedHeroController? = null
    // Desired hero thumbnail state, kept apart so it survives the hero being created lazily
    // after a channel already started (startup quick-play).
    private var heroThumbnailDesired = false
    private var isHomeVisible = false
    private var isHeroScrollVisible = true
    private var scrollListenerAttached = false

    fun loadHomeScreenData() {
        val isSwipeRefreshing = binding.homeScreenContainer.homeSwipeRefresh.isRefreshing
        
        val hasPreloadedData = PreloadCache.categories != null && 
                               PreloadCache.featuredStreams != null && 
                               (!prefs.isLoggedIn || PreloadCache.followingStreams != null)
        
        Log.d("Preload", "HomeScreen - Check: hasPreloaded=$hasPreloadedData (Cats=${PreloadCache.categories != null}, Featured=${PreloadCache.featuredStreams != null}, Following=${PreloadCache.followingStreams != null})")

        if (hasPreloadedData) {
            binding.homeScreenContainer.homeSwipeRefresh.visibility = View.VISIBLE
            binding.homeScreenContainer.homeShimmerLayout.root.visibility = View.GONE
            binding.homeScreenContainer.homeCategoriesSection.visibility = View.VISIBLE
        } 
        else if (!isSwipeRefreshing) {
            binding.homeScreenContainer.homeShimmerLayout.root.visibility = View.VISIBLE
            binding.homeScreenContainer.homeSwipeRefresh.visibility = View.GONE

            val shimmerFollowingSection = binding.homeScreenContainer.homeShimmerLayout.root.findViewById<View>(R.id.shimmerFollowingSection)
            if (shimmerFollowingSection != null) {
                shimmerFollowingSection.visibility = if (prefs.isLoggedIn) View.VISIBLE else View.GONE
            }
            // The round "recently watched" row comes only for a logged-in user with a watch history
            binding.homeScreenContainer.homeShimmerLayout.root.findViewById<View>(R.id.shimmerStoriesSection)?.visibility =
                if (prefs.isLoggedIn && prefs.getRecentWatchedSlugs().isNotEmpty()) View.VISIBLE else View.GONE
        }
        
        activity.lifecycleScope.launch {
            try {
                val catTask = async(Dispatchers.IO) { 
                    PreloadCache.categories?.let { Result.success(it) } ?: repository.getTopCategories() 
                }
                
                val featuredTask = async(Dispatchers.IO) { 
                    PreloadCache.featuredStreams?.let { Result.success(it) } ?: run {
                        val langs = prefs.streamLanguages.toList()
                        repository.getFilteredLiveStreams(languages = if (langs.isNotEmpty()) langs else null, after = null, sort = "featured")
                    }
                }
                
                val followingTask: Deferred<List<ChannelItem>>? = if (prefs.isLoggedIn) {
                    async(Dispatchers.IO) {
                        PreloadCache.followingStreams ?: try {
                            val response = repository.getFollowingLiveStreams(prefs.authToken ?: "")
                            response.getOrNull()?.channels ?: emptyList()
                        } catch (e: Exception) {
                            emptyList<ChannelItem>()
                        }
                    }
                } else null

                val catResult = catTask.await()
                val categories = catResult.getOrNull() ?: emptyList()
                withContext(Dispatchers.Main) {
                    if (categories.isNotEmpty()) {
                        binding.homeScreenContainer.homeCategoriesSection.visibility = View.VISIBLE
                        setupHomeCategoryAdapter(binding.homeScreenContainer.homeCategoriesRecycler, categories)
                        
                        binding.homeScreenContainer.homeDynamicSectionsContainer.removeAllViews()
                        
                        // Staggered to avoid UI jank
                        val sectionsToAdd = categories.filter { !prefs.isCategoryBlocked(it.name) }.take(5)
                        sectionsToAdd.forEachIndexed { index, category ->
                            binding.root.postDelayed({
                                if (!activity.isFinishing && !activity.isDestroyed) {
                                    addCategorySection(category)
                                }
                            }, (index * 50).toLong())
                        }
                    } else {
                        binding.homeScreenContainer.homeCategoriesSection.visibility = View.GONE
                    }
                }

                val featuredResult = featuredTask.await()
                val channels = featuredResult.getOrNull()?.channels ?: emptyList()
                val blocked = prefs.blockedCategories
                val filteredFeatured = channels.filter { !blocked.contains(it.categoryName) }.take(12)
                val topFeatured = filteredFeatured.take(6)

                withContext(Dispatchers.Main) {
                    if (topFeatured.isNotEmpty()) {
                        setupFeaturedHero(topFeatured)
                        binding.homeScreenContainer.homeFeaturedHero.root.visibility = View.VISIBLE
                    } else {
                        binding.homeScreenContainer.homeFeaturedHero.root.visibility = View.GONE
                    }
                }


                followingTask?.await()?.let { followingChannels ->
                    // The following tab shows this list instantly on first open.
                    PreloadCache.followingStreamsForTab = followingChannels
                    val liveFollowingChannels = followingChannels.filter { it.isLive && !blocked.contains(it.categoryName) }

                    // Stories: recently watched channels that are live now, most recent first.
                    val recentSlugs = prefs.getRecentWatchedSlugs()
                    val liveBySlug = liveFollowingChannels.associateBy { it.slug }
                    val storyChannels = recentSlugs
                        .mapNotNull { slug -> liveBySlug[slug] }
                        .distinctBy { it.slug }

                    withContext(Dispatchers.Main) {
                        if (storyChannels.isNotEmpty()) {
                            binding.homeScreenContainer.homeLiveStoriesSection.visibility = View.VISIBLE
                            setupLiveStoriesAdapter(storyChannels)
                        } else {
                            binding.homeScreenContainer.homeLiveStoriesSection.visibility = View.GONE
                        }

                        // Live followed channels, minus those shown as stories
                        if (liveFollowingChannels.isNotEmpty()) {
                            binding.homeScreenContainer.homeFollowingSection.visibility = View.VISIBLE
                            setupHomeChannelAdapter(binding.homeScreenContainer.homeFollowingRecycler, liveFollowingChannels)
                        } else {
                            binding.homeScreenContainer.homeFollowingSection.visibility = View.GONE
                        }
                    }
                }


                if (topFeatured.isNotEmpty()) {
                    val enriched = topFeatured.map { ch ->
                        async(Dispatchers.IO) {
                            val detail = try { repository.getChannelDetails(ch.slug).getOrNull() } catch (_: Exception) { null }
                            // The featured list often carries no category: the channel's live stream has it.
                            val cat = detail?.livestream?.categories?.firstOrNull()
                            if (detail != null) ch.copy(
                                playbackUrl = detail.playbackUrl,
                                chatroomId = detail.chatroom?.id,
                                categoryName = ch.categoryName?.takeIf { it.isNotBlank() } ?: cat?.name,
                                categorySlug = ch.categorySlug ?: cat?.slug,
                            )
                            else ch
                        }
                    }.awaitAll()
                    withContext(Dispatchers.Main) {

                        if (isHomeVisible) {
                            featuredHero?.updateChannels(enriched)
                            featuredHero?.retriggerCurrentPage(forceChat = true)
                        } else {

                            featuredHero?.updateChannels(enriched)
                        }
                    }
                }

                val clipsResponse = try {
                    repository.getBrowseClips(sort = "view", time = "day", cursor = null)
                } catch (e: Exception) {
                    null
                }
                
                val clips = clipsResponse?.clips ?: emptyList()
                withContext(Dispatchers.Main) {
                    if (clips.isNotEmpty()) {
                        binding.homeScreenContainer.homePopularClipsSection.visibility = View.VISIBLE
                        setupHomeClipAdapter(binding.homeScreenContainer.homePopularClipsRecycler, clips.take(12))
                        
                        binding.homeScreenContainer.homePopularClipsHeader.setOnClickListener {
                            activity.browseManager.showBrowseScreen(2) // Clips tab
                        }
                    } else {
                        binding.homeScreenContainer.homePopularClipsSection.visibility = View.GONE
                    }
                }

            } catch (e: Exception) {
                Log.e(TAG, "Failed to load home screen data", e)
            } finally {
                withContext(Dispatchers.Main) {
                    binding.homeScreenContainer.homeSwipeRefresh.isRefreshing = false
                    binding.homeScreenContainer.homeShimmerLayout.root.visibility = View.GONE
                    binding.homeScreenContainer.homeSwipeRefresh.visibility = View.VISIBLE
                    activity.homeDataLoaded = true

                    // Thumbnail while a channel is active (full or mini player), full hero otherwise.
                    if (heroThumbnailDesired) enterThumbnailMode() else exitThumbnailMode()

                    PreloadCache.clear()
                }
            }
        }
    }

    private fun setupFeaturedHero(channels: List<ChannelItem>) {
        val heroRoot = binding.homeScreenContainer.homeFeaturedHero.root
        isHomeVisible = true
        if (featuredHero == null) {
            featuredHero = FeaturedHeroController(activity)
            featuredHero!!.bind(heroRoot, channels)
            // A channel may already be playing (tapped during startup): no preview/chat behind it.
            if (heroThumbnailDesired) featuredHero!!.enterThumbnailMode()
        } else {
            featuredHero!!.updateChannels(channels)
        }
        attachHeroScrollListener(heroRoot)
    }

    private fun attachHeroScrollListener(heroRoot: android.view.View) {
        if (scrollListenerAttached) return
        scrollListenerAttached = true
        val scrollView = binding.homeScreenContainer.homeScrollView
        scrollView.setOnScrollChangeListener { _, _, scrollY, _, _ ->
            val heroVisible = scrollY < heroRoot.height
            if (heroVisible) onHeroScrolledBack() else onHeroScrolledOff()
            // Replaces MobilePlayerActivity's own listener on this view, so relay it too.
            activity.handleBottomNavScroll(scrollY)
        }
    }

    fun enterThumbnailMode() {
        heroThumbnailDesired = true
        featuredHero?.enterThumbnailMode()
    }

    fun exitThumbnailMode() {
        heroThumbnailDesired = false
        featuredHero?.exitThumbnailMode()
    }

    fun onHomeHidden() {
        isHomeVisible = false
        featuredHero?.onPause()
    }

    fun onHomeShown() {
        isHomeVisible = true
        if (isHeroScrollVisible) featuredHero?.onResume()
    }

    fun onPause() {
        featuredHero?.onPause()
    }

    fun onResume() {
        if (isHomeVisible && isHeroScrollVisible) featuredHero?.onResume()
    }

    fun onHeroScrolledOff() {
        if (!isHeroScrollVisible) return
        isHeroScrollVisible = false
        featuredHero?.onPause()
    }

    fun onHeroScrolledBack() {
        if (isHeroScrollVisible) return
        isHeroScrollVisible = true
        if (isHomeVisible) featuredHero?.onScrollResume()
    }

    fun onDestroy() {
        featuredHero?.onDestroy()
        featuredHero = null
        scrollListenerAttached = false
    }

    private fun setupLiveStoriesAdapter(channels: List<ChannelItem>) {
        val recycler = binding.homeScreenContainer.homeLiveStoriesRecycler
        val adapter = LiveStoryAdapter { channel ->
            activity.openChannel(channel)
        }
        recycler.layoutManager = LinearLayoutManager(activity, LinearLayoutManager.HORIZONTAL, false)
        recycler.adapter = adapter
        adapter.submitList(channels)
    }

    private fun setupHomeChannelAdapter(recyclerView: RecyclerView?, channels: List<ChannelItem>) {
        if (recyclerView == null) return
        
        if (recyclerView.layoutManager == null) {
            recyclerView.layoutManager = LinearLayoutManager(activity, LinearLayoutManager.HORIZONTAL, false).apply {
                isItemPrefetchEnabled = false // lazy loading
            }
        }
        
        recyclerView.setItemViewCacheSize(10)
        
        val isTablet = activity.resources.getBoolean(R.bool.is_tablet)
        if (!isTablet && recyclerView.onFlingListener == null) {
            LinearSnapHelper().attachToRecyclerView(recyclerView)
        }
        
        recyclerView.adapter = object : RecyclerView.Adapter<RecyclerView.ViewHolder>() {
            
            inner class ViewHolder(view: View) : RecyclerView.ViewHolder(view) {
                val thumbnail: ImageView = view.findViewById(R.id.channelThumbnail)
                val profilePic: ImageView = view.findViewById(R.id.channelProfilePic)
                val username: TextView = view.findViewById(R.id.channelUsername)
                val category: TextView = view.findViewById(R.id.channelCategory)
                val streamerName: TextView = view.findViewById(R.id.channelStreamerName)
                val viewerCount: TextView = view.findViewById(R.id.viewerCount)
                val tagsContainer: LinearLayout = view.findViewById(R.id.tagsContainer)
            }
            
            override fun onCreateViewHolder(parent: ViewGroup, viewType: Int): RecyclerView.ViewHolder {
                val view = activity.layoutInflater.inflate(R.layout.item_home_channel_card, parent, false)
                return ViewHolder(view)
            }
            
            override fun getItemCount(): Int = channels.size
            
            override fun onBindViewHolder(holder: RecyclerView.ViewHolder, position: Int) {
                if (holder !is ViewHolder) return
                val channel = channels[position]
                
                var thumbnailUrl = channel.thumbnailUrl
                if (thumbnailUrl.isNullOrEmpty()) {
                     thumbnailUrl = "https://images.kick.com/video_thumbnails/${channel.slug}/uuid/fullsize"
                }
                
                val profileUrl = channel.getEffectiveProfilePicUrl()

                val defaultThumb = Constants.Urls.DEFAULT_LIVESTREAM_THUMBNAIL
                
                if (holder.thumbnail.tag != thumbnailUrl) {
                    holder.thumbnail.tag = thumbnailUrl
                    Glide.with(activity)
                        .load(thumbnailUrl)
                        .signature(ThumbnailCacheHelper.getCacheSignature())
                        .placeholder(ShimmerDrawable(isCircle = false))
                        .thumbnail(Glide.with(activity).load(thumbnailUrl).override(50))
                        .error(
                            Glide.with(activity)
                                .load(defaultThumb)
                                .transform(jp.wasabeef.glide.transformations.BlurTransformation(25, 3))
                        )
                        .into(holder.thumbnail)
                }
                
                if (holder.profilePic.tag != profileUrl) {
                    holder.profilePic.tag = profileUrl
                    Glide.with(activity)
                        .load(profileUrl)
                        .circleCrop()
                        .placeholder(R.drawable.default_avatar)
                        .thumbnail(Glide.with(activity).load(profileUrl).override(100))
                        .into(holder.profilePic)
                }
                
                holder.username.text = channel.username
                holder.category.text = CategoryUtils.getLocalizedCategoryName(activity, channel.categoryName, channel.categorySlug)
                holder.streamerName.text = channel.title ?: channel.username
                
                val viewers = channel.viewerCount
                holder.viewerCount.text = activity.getString(R.string.watching_count_label, activity.formatViewerCount(viewers.toLong()))
                
                holder.tagsContainer.removeAllViews()
                
                if (!channel.language.isNullOrEmpty()) {
                    val langView = tagChip(activity.getLanguageName(channel.language))
                    holder.tagsContainer.addView(langView)
                }
                
                channel.tags?.take(2)?.forEach { tag ->
                    val tagView = tagChip(tag)
                    holder.tagsContainer.addView(tagView)
                }

                if (holder.tagsContainer.childCount > 0) {
                    holder.tagsContainer.visibility = View.VISIBLE
                } else {
                    holder.tagsContainer.visibility = View.GONE
                }
                
                holder.itemView.setOnClickListener {
                    activity.openChannel(channel)
                }
                // Held: Kick's short preview of the stream plays over its picture.
                CardPreview.attach(holder.itemView, holder.thumbnail, listOf(holder.streamerName, holder.username, holder.category)) { channel.id.toLongOrNull() }
                
                holder.profilePic.setOnClickListener {
                    activity.channelProfileManager.openChannelProfile(channel.slug)
                }
            }
        }
    }

    /** A small rounded tag under a stream card (language, tags). */
    private fun tagChip(label: String): TextView {
        val d = activity.resources.displayMetrics.density
        return TextView(activity).apply {
            text = label
            setTextColor(Color.parseColor("#CCFFFFFF"))
            textSize = 11f
            maxLines = 1
            ellipsize = android.text.TextUtils.TruncateAt.END
            setPadding((9 * d).toInt(), (3 * d).toInt(), (9 * d).toInt(), (3 * d).toInt())
            setBackgroundResource(R.drawable.bg_badge_chip)
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ).apply { marginEnd = (6 * d).toInt() }
        }
    }

    private fun setupHomeCategoryAdapter(recyclerView: RecyclerView?, categories: List<TopCategory>) {
        if (recyclerView == null) return
        
        if (recyclerView.layoutManager == null) {
            recyclerView.layoutManager = LinearLayoutManager(activity, LinearLayoutManager.HORIZONTAL, false).apply {
                isItemPrefetchEnabled = false // lazy loading
            }
        }
        
        recyclerView.setItemViewCacheSize(10)
        
        if (recyclerView.onFlingListener == null) {
            LinearSnapHelper().attachToRecyclerView(recyclerView)
        }
        
        recyclerView.adapter = object : RecyclerView.Adapter<RecyclerView.ViewHolder>() {
            
            inner class ViewHolder(view: View) : RecyclerView.ViewHolder(view) {
                val image: ImageView = view.findViewById(R.id.categoryImage)
                val blurredBg: ImageView = view.findViewById(R.id.categoryBlurredBg)
                val name: TextView = view.findViewById(R.id.categoryName)
                val viewers: TextView = view.findViewById(R.id.categoryViewers)
            }
            
            override fun onCreateViewHolder(parent: ViewGroup, viewType: Int): RecyclerView.ViewHolder {
                val view = activity.layoutInflater.inflate(R.layout.item_home_category, parent, false)
                return ViewHolder(view)
            }
            
            override fun getItemCount(): Int = categories.size
            
            override fun onBindViewHolder(holder: RecyclerView.ViewHolder, position: Int) {
                if (holder !is ViewHolder) return
                val category = categories[position]
                
                holder.name.text = CategoryUtils.getLocalizedCategoryName(activity, category.name, category.slug)
                holder.viewers.text = activity.getString(R.string.viewer_count_label, activity.formatViewerCount(category.viewers.toLong()))
                
                val url = category.banner?.src
                if (!url.isNullOrEmpty()) {
                    if (holder.image.tag != url) {
                        holder.image.tag = url
                        Glide.with(activity)
                            .load(url)
                            .placeholder(ShimmerDrawable(isCircle = false))
                            .thumbnail(Glide.with(activity).load(url).override(50))
                            .into(holder.image)
                    }
                    
                    val blurTag = "${url}_blur"
                    if (holder.blurredBg.tag != blurTag) {
                        holder.blurredBg.tag = blurTag
                        Glide.with(activity)
                            .load(url)
                            .transform(jp.wasabeef.glide.transformations.BlurTransformation(25, 3))
                            .into(holder.blurredBg)
                    }
                }
                
                holder.itemView.setOnClickListener {
                    activity.browseManager.openCategoryDetails(category)
                }
                CardPreview.attachMarquee(holder.itemView, listOf(holder.name))
            }
        }
    }

    private fun addCategorySection(category: TopCategory) {
        val container = binding.homeScreenContainer.homeDynamicSectionsContainer
        
        val sectionRoot = LinearLayout(activity).apply {
            layoutParams = LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT).apply {
                topMargin = (24 * activity.resources.displayMetrics.density).toInt()
            }
            orientation = LinearLayout.VERTICAL
            visibility = View.GONE // shown once data loads
        }
        
        // Added now, before the data, to keep the section order
        container.addView(sectionRoot)

        val headerLayout = LinearLayout(activity).apply {
            layoutParams = LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT).apply {
                val px16 = (16 * activity.resources.displayMetrics.density).toInt()
                val px8 = (8 * activity.resources.displayMetrics.density).toInt()
                setPadding(px16, px8, px16, px8)
            }
            orientation = LinearLayout.HORIZONTAL
            gravity = android.view.Gravity.CENTER_VERTICAL
            
            isClickable = true
            isFocusable = true
            val outValue = android.util.TypedValue()
            activity.theme.resolveAttribute(android.R.attr.selectableItemBackground, outValue, true)
            setBackgroundResource(outValue.resourceId)
            
            setOnClickListener {
                activity.browseManager.openCategoryDetails(category)
            }
        }
        
        val titleView = TextView(activity).apply {
            text = CategoryUtils.getLocalizedCategoryName(activity, category.name, category.slug)
            setTextColor(Color.WHITE)
            textSize = 20f
            typeface = android.graphics.Typeface.create("sans-serif-medium", android.graphics.Typeface.NORMAL)
            layoutParams = LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f)
        }
        
        val icon = ImageView(activity).apply {
            setImageResource(R.drawable.ic_chevron_right)
            setColorFilter(Color.parseColor("#8C9099"))
            val size = (26 * activity.resources.displayMetrics.density).toInt()
            layoutParams = LinearLayout.LayoutParams(size, size)
        }
        
        headerLayout.addView(titleView)
        headerLayout.addView(icon)
        
        val recycler = RecyclerView(activity).apply {
            layoutParams = LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT)
            clipToPadding = false
            val px16 = (16 * activity.resources.displayMetrics.density).toInt()
            setPadding(px16, 0, px16, 0)
            layoutManager = LinearLayoutManager(activity, LinearLayoutManager.HORIZONTAL, false)
            if (onFlingListener == null) {
                val isTablet = activity.resources.getBoolean(R.bool.is_tablet)
                if (!isTablet) {
                    LinearSnapHelper().attachToRecyclerView(this)
                }
            }
        }

        sectionRoot.addView(headerLayout)
        sectionRoot.addView(recycler)
        
        activity.lifecycleScope.launch(Dispatchers.IO) {
            try {
                val langs = prefs.streamLanguages.toList().takeIf { it.isNotEmpty() }
                val result = repository.getFilteredLiveStreams(
                    categoryId = category.id,
                    languages = langs
                )
                val channels = result.getOrNull()?.channels ?: emptyList()
                
                withContext(Dispatchers.Main) {
                    if (channels.isNotEmpty()) {
                        sectionRoot.visibility = View.VISIBLE
                        setupHomeChannelAdapter(recycler, channels)
                    } else {
                         container.removeView(sectionRoot)
                    }
                }
            } catch (_: Exception) {
            }
        }
    }

    private fun setupHomeClipAdapter(recyclerView: RecyclerView?, clips: List<BrowseClip>) {
        if (recyclerView == null) return
        
        if (recyclerView.layoutManager == null) {
            recyclerView.layoutManager = LinearLayoutManager(activity, LinearLayoutManager.HORIZONTAL, false).apply {
                isItemPrefetchEnabled = false
            }
        }
        
        recyclerView.setItemViewCacheSize(10)
        
        if (recyclerView.onFlingListener == null) {
            LinearSnapHelper().attachToRecyclerView(recyclerView)
        }
        
        recyclerView.adapter = object : RecyclerView.Adapter<RecyclerView.ViewHolder>() {
            
            inner class ViewHolder(view: View) : RecyclerView.ViewHolder(view) {
                val thumbnail: ImageView = view.findViewById(R.id.clipThumbnail)
                val durationBadge: TextView = view.findViewById(R.id.durationBadge)
                val viewCount: TextView = view.findViewById(R.id.viewCount)
                val matureBadge: TextView = view.findViewById(R.id.matureBadge)
                val channelAvatar: ImageView = view.findViewById(R.id.channelAvatar)
                val title: TextView = view.findViewById(R.id.clipTitle)
                val channelName: TextView = view.findViewById(R.id.channelName)
            }
            
            override fun onCreateViewHolder(parent: ViewGroup, viewType: Int): RecyclerView.ViewHolder {
                val view = activity.layoutInflater.inflate(R.layout.item_home_clip_card, parent, false)
                return ViewHolder(view)
            }
            
            override fun getItemCount(): Int = clips.size
            
            override fun onBindViewHolder(holder: RecyclerView.ViewHolder, position: Int) {
                if (holder !is ViewHolder) return
                val clip = clips[position]
                
                holder.title.text = clip.title ?: activity.getString(R.string.video_default_title)
                
                holder.channelName.text = clip.channel?.username ?: clip.creator?.username ?: ""
                
                val durationSeconds = clip.duration ?: 0
                holder.durationBadge.text = formatClipDuration(durationSeconds)
                
                val views = clip.views ?: clip.viewCount ?: 0
                holder.viewCount.text = activity.formatViewerCount(views.toLong())
                
                holder.matureBadge.visibility = if (clip.isMature == true) View.VISIBLE else View.GONE
                
                val defaultThumb = Constants.Urls.DEFAULT_LIVESTREAM_THUMBNAIL
                Glide.with(activity)
                    .load(clip.thumbnailUrl ?: defaultThumb)
                    .placeholder(ShimmerDrawable(isCircle = false))
                    .thumbnail(Glide.with(activity).load(clip.thumbnailUrl).override(50))
                    .error(Glide.with(activity).load(defaultThumb).placeholder(ShimmerDrawable(isCircle = false)))
                    .into(holder.thumbnail)
                
                val avatarUrl = clip.channel?.profilePicture
                Glide.with(activity)
                    .load(avatarUrl)
                    .circleCrop()
                    .placeholder(R.drawable.default_avatar)
                    .into(holder.channelAvatar)
                
                holder.itemView.setOnClickListener {
                    openClip(clips, position)
                }
                // Held: the clip plays muted over its picture; long titles scroll.
                CardPreview.attachClip(holder.itemView, holder.thumbnail, listOf(holder.title, holder.channelName)) {
                    clip.videoUrl ?: clip.clipUrl
                }
                
                holder.channelAvatar.setOnClickListener {
                    val slug = clip.channel?.slug
                    if (!slug.isNullOrEmpty()) {
                        activity.channelProfileManager.openChannelProfile(slug)
                    }
                }
            }
        }
    }
    
    private fun openClip(clips: List<BrowseClip>, position: Int) {
        val clip = clips[position]
        val clipUrl = clip.clipUrl ?: clip.videoUrl
        if (clipUrl.isNullOrEmpty()) {
            return
        }
        
        val feedClips = clips.map { browseClip ->
            ClipPlayDetails(
                id = browseClip.id,
                livestreamId = browseClip.livestreamId,
                categoryId = browseClip.categoryId,
                channelId = browseClip.channelId,
                userId = browseClip.userId,
                title = browseClip.title,
                clipUrl = browseClip.clipUrl,
                thumbnailUrl = browseClip.thumbnailUrl,
                videoUrl = browseClip.videoUrl,
                views = browseClip.views,
                viewCount = browseClip.viewCount,
                duration = browseClip.duration,
                startedAt = browseClip.startedAt,
                createdAt = browseClip.createdAt,
                vodStartsAt = browseClip.vodStartsAt?.toLong(),
                isMature = browseClip.isMature,
                vod = null,
                category = browseClip.category?.let { 
                    ClipCategory(id = it.id.toLong(), name = it.name, slug = it.slug)
                },
                creator = browseClip.creator?.let {
                    ClipCreator(id = it.id, username = it.username, slug = it.slug, profilePicture = null)
                },
                channel = browseClip.channel?.let {
                    ClipChannel(id = it.id, username = it.username, slug = it.slug, profilePicture = it.profilePicture)
                }
            )
        }
        
        activity.clipFeedManager.openFeed(feedClips, position, initialCursor = null, sort = "view", time = "day")
    }
    
    private fun formatClipDuration(seconds: Int): String {
        val hours = seconds / 3600
        val minutes = (seconds % 3600) / 60
        val secs = seconds % 60
        
        return if (hours > 0) {
            String.format(java.util.Locale.US, "%d:%02d:%02d", hours, minutes, secs)
        } else {
            String.format(java.util.Locale.US, "%d:%02d", minutes, secs)
        }
    }
}
