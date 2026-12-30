package dev.xacnio.kciktv.mobile.ui.sheet

import dev.xacnio.kciktv.mobile.ui.channel.ChannelLoadManager

import android.util.Log
import android.view.View
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.TextView
import android.widget.Toast
import androidx.lifecycle.lifecycleScope
import androidx.recyclerview.widget.LinearLayoutManager
import androidx.recyclerview.widget.RecyclerView
import com.bumptech.glide.Glide
import com.bumptech.glide.load.DataSource
import com.bumptech.glide.load.engine.GlideException
import com.bumptech.glide.request.RequestListener
import com.bumptech.glide.request.target.Target
import com.google.android.material.bottomsheet.BottomSheetBehavior
import com.google.android.material.bottomsheet.BottomSheetDialog
import com.google.android.material.button.MaterialButton
import com.google.android.material.switchmaterial.SwitchMaterial
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.shared.data.model.ChatMessage
import dev.xacnio.kciktv.shared.data.model.ChatSender
import dev.xacnio.kciktv.shared.data.model.MessageType
import dev.xacnio.kciktv.shared.ui.adapter.UserHistoryAdapter
import dev.xacnio.kciktv.shared.ui.utils.BadgeRenderUtils
import dev.xacnio.kciktv.shared.ui.utils.kickDate
import dev.xacnio.kciktv.shared.util.ShimmerDrawable
import dev.xacnio.kciktv.shared.util.TimeUtils
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

class UserActionsSheetManager(private val activity: MobilePlayerActivity) {
    
    private val TAG = "UserActionsSheetManager"
    
    private val prefs get() = activity.prefs
    private val repository get() = activity.repository
    private val chatStateManager get() = activity.chatStateManager
    
    /** A chat other than the player's (Chats tab); [shown] is the history for non-moderators. */
    data class Room(val slug: String, val channelId: Long, val canModerate: Boolean, val shown: List<dev.xacnio.kciktv.shared.data.model.ChatMessage>)

    fun showUserActionsSheet(sender: ChatSender, room: Room? = null) {
        val sheetView = activity.layoutInflater.inflate(R.layout.bottom_sheet_user_actions, null)
        val userActionsSheet = dev.xacnio.kciktv.mobile.ui.glass.GlassSheet.dialog(activity).apply {
            setContentView(sheetView)
            
            setOnShowListener { dialog ->
                val d = dialog as BottomSheetDialog
                val bottomSheet = d.findViewById<View>(com.google.android.material.R.id.design_bottom_sheet)
                if (bottomSheet != null) {
                    val behavior = BottomSheetBehavior.from(bottomSheet)
                    
                    val displayMetrics = activity.resources.displayMetrics
                    val screenHeight = displayMetrics.heightPixels
                    val sheetHeight = (screenHeight * 0.70).toInt()
                    
                    val layoutParams = bottomSheet.layoutParams
                    layoutParams.height = sheetHeight
                    bottomSheet.layoutParams = layoutParams
                    
                    behavior.peekHeight = sheetHeight
                    behavior.maxHeight = sheetHeight
                    behavior.state = BottomSheetBehavior.STATE_EXPANDED
                    behavior.skipCollapsed = true
                    behavior.isDraggable = true
                    behavior.isFitToContents = true
                    
                    bottomSheet.setBackgroundColor(android.graphics.Color.TRANSPARENT)
                }
            }
        }

        val usernameText = sheetView.findViewById<TextView>(R.id.usernameSheet)
        val avatarView = sheetView.findViewById<ImageView>(R.id.userAvatarSheet)
        val avatarShimmer = sheetView.findViewById<View>(R.id.avatarShimmerSheet)
        val badgesContainer = sheetView.findViewById<LinearLayout>(R.id.badgesContainerSheet)
        // Ban asks for confirmation; a switch would ban on a stray tap
        val banSwitch = sheetView.findViewById<TextView>(R.id.banButtonSheet)
        val timeoutSection = sheetView.findViewById<View>(R.id.timeoutSectionSheet)
        val historyRecycler = sheetView.findViewById<RecyclerView>(R.id.userHistoryRecyclerSheet)
        val emptyHistoryText = sheetView.findViewById<TextView>(R.id.emptyHistoryTextSheet)
        val loadingProgress = sheetView.findViewById<ProgressBar>(R.id.userLoadingSheet)
        val loadAllHistoryBtn = sheetView.findViewById<TextView>(R.id.loadAllHistoryBtn)
        val historyLoadingSpinner = sheetView.findViewById<ProgressBar>(R.id.historyLoadingSpinner)
        val historyHeaderText = sheetView.findViewById<TextView>(R.id.historyHeaderText)
        
        val banStatusContainer = sheetView.findViewById<View>(R.id.banStatusContainerSheet)
        val banStatusTitle = sheetView.findViewById<TextView>(R.id.banStatusTitleSheet)
        val banStatusDetail = sheetView.findViewById<TextView>(R.id.banStatusDetailSheet)
        val unbanButton = sheetView.findViewById<MaterialButton>(R.id.unbanButtonSheet)
        
        val isModeratorOrOwner = room?.canModerate ?: activity.isModeratorOrOwner
        
        if (isModeratorOrOwner) {
            historyHeaderText.text = activity.getString(R.string.message_history_all)
        } else {
            historyHeaderText.text = activity.getString(R.string.message_history_session)
            loadAllHistoryBtn.visibility = View.GONE
        }
        
        val shimmerDrawable = ShimmerDrawable()
        avatarShimmer.background = shimmerDrawable
        
        loadingProgress.visibility = View.VISIBLE
        
        usernameText.text = sender.username
        try {
            val color = sender.color?.let { android.graphics.Color.parseColor(it) } ?: 0xFF53FC18.toInt()
            usernameText.setTextColor(color)
        } catch (_: Exception) {
            usernameText.setTextColor(0xFF53FC18.toInt())
        }

        // Reverse layout: older messages go at the end (visually top) without scroll jumps
        lateinit var historyAdapter: UserHistoryAdapter
        lateinit var fetchAllHistory: () -> Unit
        val layoutManager = LinearLayoutManager(activity).apply {
            stackFromEnd = true
            reverseLayout = true
        }
        historyRecycler.layoutManager = layoutManager
        historyRecycler.itemAnimator = null
        historyRecycler.isNestedScrollingEnabled = false
        
        // Keep RecyclerView scrolls from dragging the BottomSheet
        historyRecycler.addOnItemTouchListener(object : RecyclerView.OnItemTouchListener {
            override fun onInterceptTouchEvent(rv: RecyclerView, e: android.view.MotionEvent): Boolean {
                when (e.action) {
                    android.view.MotionEvent.ACTION_DOWN, android.view.MotionEvent.ACTION_MOVE -> {
                        rv.parent?.requestDisallowInterceptTouchEvent(true)
                    }
                }
                return false
            }
            override fun onTouchEvent(rv: RecyclerView, e: android.view.MotionEvent) {}
            override fun onRequestDisallowInterceptTouchEvent(disallowIntercept: Boolean) {}
        })

        var resolvedChannelId = 0L
        val currentSlug = if (room != null) {
            resolvedChannelId = room.channelId
            room.slug
        } else activity.currentChannel?.let { item ->
            resolvedChannelId = item.id.toLongOrNull() ?: 0L
            item.slug
        } ?: ""

        var historyCursor: String? = null
        var isHistoryLoading = false
        var userId = sender.id

        // (hasMore, loadedMessageCount)
        suspend fun loadHistoryChunk(): Pair<Boolean, Int> {
            if (resolvedChannelId == 0L || userId == 0L) {
                Log.e(TAG, "Aborting history load: ChannelId=$resolvedChannelId, UserId=$userId")
                return Pair(false, 0)
            }
            isHistoryLoading = true
            
            Log.d(TAG, "Fetching history via WebView for user $userId in channel $resolvedChannelId with cursor $historyCursor")

            val resultText = activity.fetchHistoryViaWebView(resolvedChannelId, userId, historyCursor)
            
            var success = false
            var loadedCount = 0
            resultText.onSuccess { result ->
                withContext(Dispatchers.Default) {
                    fun parseIsoDate(isoString: String?): Long {
                        if (isoString == null) return System.currentTimeMillis()
                        return try {
                            val cleaned = if (isoString.contains(".")) {
                                isoString.substringBefore(".") + "Z"
                            } else isoString
                            val format = java.text.SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss'Z'", java.util.Locale.US)
                            format.timeZone = java.util.TimeZone.getTimeZone("UTC")
                            format.parse(cleaned)?.time ?: System.currentTimeMillis()
                        } catch (_: Exception) {
                            try {
                                val format = java.text.SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss", java.util.Locale.US)
                                format.timeZone = java.util.TimeZone.getTimeZone("UTC")
                                format.parse(isoString)?.time ?: System.currentTimeMillis()
                            } catch (_: Exception) {
                                System.currentTimeMillis()
                            }
                        }
                    }

                    val historyData = result.data
                    val messageList = historyData?.messages ?: result.messages
                    val nextCursor = historyData?.cursor
                    
                    val mappedMessages = messageList?.mapNotNull { historyMsg ->
                        if (historyMsg.sender != null && historyMsg.content != null) {
                            ChatMessage(
                                id = historyMsg.id ?: "h_${historyMsg.createdAt}_${historyMsg.sender.id}",
                                content = historyMsg.content,
                                sender = ChatSender(
                                    id = historyMsg.sender.id ?: 0L,
                                    username = historyMsg.sender.username ?: activity.getString(R.string.anonymous_user),
                                    color = historyMsg.sender.identity?.color,
                                    badges = historyMsg.sender.identity?.badges?.map { badge ->
                                        dev.xacnio.kciktv.shared.data.model.ChatBadge(
                                            type = badge.type ?: "",
                                            text = badge.text,
                                            count = badge.count
                                        )
                                    }
                                ),
                                createdAt = parseIsoDate(historyMsg.createdAt),
                                messageRef = try {
                                    historyMsg.metadata?.let { metaStr ->
                                        org.json.JSONObject(metaStr).optString("message_ref", "")
                                    } ?: ""
                                } catch (_: Exception) { "" }
                            )
                        } else null
                    } ?: emptyList()

                    withContext(Dispatchers.Main) {
                        historyCursor = nextCursor
                        loadedCount = mappedMessages.size
                        
                        if (mappedMessages.isNotEmpty()) {
                            historyAdapter.addMessages(mappedMessages.reversed())
                            emptyHistoryText.visibility = View.GONE
                            historyRecycler.visibility = View.VISIBLE
                        } else if (historyAdapter.itemCount == 0) {
                            emptyHistoryText.visibility = View.VISIBLE
                            historyRecycler.visibility = View.GONE
                        }
                        success = true
                    }
                }
            }.onFailure { e ->
                 Log.e(TAG, "WebView History fetch failed: ${e.message}")
                 withContext(Dispatchers.Main) {
                     if (historyAdapter.itemCount == 0) {
                        emptyHistoryText.text = activity.getString(R.string.history_load_failed_web)
                        emptyHistoryText.visibility = View.VISIBLE
                     }
                 }
            }
            isHistoryLoading = false
            return Pair(success && historyCursor != null, loadedCount)
        }

        // Loads history until at least 100 messages are fetched
        fun fetchHistoryBatch() {
            if (isHistoryLoading) return
            
            historyAdapter.setLoading(true)
            loadAllHistoryBtn.isEnabled = false
            historyLoadingSpinner.visibility = View.VISIBLE
            
            activity.lifecycleScope.launch {
                var totalLoaded = 0
                val minMessages = 100
                
                while (totalLoaded < minMessages) {
                    val (hasMore, count) = loadHistoryChunk()
                    totalLoaded += count
                    if (!hasMore) break
                }
                
                withContext(Dispatchers.Main) {
                    historyAdapter.setLoading(false)
                    historyAdapter.setHasMore(historyCursor != null)
                    loadAllHistoryBtn.isEnabled = historyCursor != null
                    loadAllHistoryBtn.alpha = if (historyCursor != null) 1f else 0.5f
                    historyLoadingSpinner.visibility = View.GONE
                }
            }
        }
        
        fetchAllHistory = {
            if (!isHistoryLoading) {
                historyAdapter.setLoading(true)
                loadAllHistoryBtn.isEnabled = false
                loadAllHistoryBtn.text = activity.getString(R.string.history_loading)
                historyLoadingSpinner.visibility = View.VISIBLE
                
                activity.lifecycleScope.launch {
                    while (true) {
                        val (hasMore, _) = loadHistoryChunk()
                        if (!hasMore) break
                    }
                    withContext(Dispatchers.Main) {
                        historyAdapter.setLoading(false)
                        historyAdapter.setHasMore(false)
                        loadAllHistoryBtn.text = activity.getString(R.string.history_all_loaded)
                        loadAllHistoryBtn.alpha = 0.5f
                        historyLoadingSpinner.visibility = View.GONE
                    }
                }
            }
        }
        
        historyAdapter = UserHistoryAdapter(activity, emptyList())
        historyRecycler.adapter = historyAdapter
        
        loadAllHistoryBtn.setOnClickListener { fetchAllHistory() }

        if (!isModeratorOrOwner) {
            if (userId == 0L) {
                emptyHistoryText.text = activity.getString(R.string.user_id_not_found)
                emptyHistoryText.visibility = View.VISIBLE
            } else {
                // Non-moderators only see the current chat session's messages
                val sessionMessages = (room?.shown ?: activity.chatAdapter.currentList)
                    .filter { it.sender.id == userId && it.type == MessageType.CHAT }
                    .sortedByDescending { it.createdAt }
                
                if (sessionMessages.isNotEmpty()) {
                    historyAdapter.addMessages(sessionMessages)
                    emptyHistoryText.visibility = View.GONE
                    historyRecycler.visibility = View.VISIBLE
                } else {
                    emptyHistoryText.text = activity.getString(R.string.no_messages_in_session)
                    emptyHistoryText.visibility = View.VISIBLE
                }
            }
        } else {
            // Moderators get the full history from the API
            activity.lifecycleScope.launch {
                if (resolvedChannelId == 0L || userId == 0L) {
                    activity.runOnUiThread { loadingProgress.visibility = View.VISIBLE }
                    
                    if (resolvedChannelId == 0L && currentSlug.isNotEmpty()) {
                        repository.getChannelDetails(currentSlug).onSuccess { detail ->
                             resolvedChannelId = detail.id ?: 0L
                             Log.d(TAG, "Resolved Channel ID from slug $currentSlug -> $resolvedChannelId")
                        }
                    }

                    // Needed for the /user command
                    if (userId == 0L && currentSlug.isNotEmpty()) {
                        repository.getChannelUserInfo(currentSlug, sender.username, prefs.authToken).onSuccess { u ->
                            userId = u.id ?: 0L
                            Log.d(TAG, "Resolved User ID for ${sender.username} -> $userId")
                        }
                    }
                }

                withContext(Dispatchers.Main) {
                    loadingProgress.visibility = View.GONE
                    if (resolvedChannelId != 0L && userId != 0L) {
                        fetchHistoryBatch()
                    } else {
                        emptyHistoryText.text = if (resolvedChannelId == 0L) activity.getString(R.string.channel_id_error) else activity.getString(R.string.user_id_not_found)
                        emptyHistoryText.visibility = View.VISIBLE
                    }
                }
            }
        }

        // Load more near the visual top (list end in reverse layout); only moderators paginate
        if (isModeratorOrOwner) {
            historyRecycler.addOnScrollListener(object : RecyclerView.OnScrollListener() {
                override fun onScrolled(recyclerView: RecyclerView, dx: Int, dy: Int) {
                    // dy < 0 scrolls toward older messages
                    if (dy < 0) {
                        val lastVisible = layoutManager.findLastVisibleItemPosition()
                        val totalItems = historyAdapter.itemCount
                        if (lastVisible >= totalItems - 3 && !isHistoryLoading && historyCursor != null) {
                            fetchHistoryBatch()
                        }
                    }
                    
                    if (!recyclerView.canScrollVertically(-1) && !isHistoryLoading && historyCursor != null) {
                        fetchHistoryBatch()
                    }
                }
            })
        }

        val canModerate = isModeratorOrOwner && prefs.isLoggedIn && !sender.username.equals(prefs.username, ignoreCase = true)
        banSwitch.visibility = if (canModerate) View.VISIBLE else View.GONE
        timeoutSection.visibility = if (canModerate) View.VISIBLE else View.GONE

        if (currentSlug.isNotEmpty()) {
            activity.lifecycleScope.launch {
                repository.getChannelUserInfo(currentSlug, sender.username, prefs.authToken).onSuccess { u ->
                    activity.runOnUiThread {
                        val profileUrl = if (!u.profilePic.isNullOrEmpty()) u.profilePic else {
                            uniffi.kciktv_mobile.defaultAvatarUrl(sender.username)
                        }
                        Glide.with(activity)
                            .load(profileUrl)
                            .circleCrop()
                            .listener(object : RequestListener<android.graphics.drawable.Drawable> {
                                override fun onLoadFailed(
                                    e: GlideException?,
                                    model: Any?,
                                    target: Target<android.graphics.drawable.Drawable>,
                                    isFirstResource: Boolean
                                ): Boolean {
                                    shimmerDrawable.stop()
                                    avatarShimmer.visibility = View.GONE
                                    avatarView.visibility = View.VISIBLE
                                    loadingProgress.visibility = View.GONE
                                    return false
                                }
                                
                                override fun onResourceReady(
                                    resource: android.graphics.drawable.Drawable,
                                    model: Any,
                                    target: Target<android.graphics.drawable.Drawable>?,
                                    dataSource: DataSource,
                                    isFirstResource: Boolean
                                ): Boolean {
                                    shimmerDrawable.stop()
                                    avatarShimmer.visibility = View.GONE
                                    avatarView.visibility = View.VISIBLE
                                    loadingProgress.visibility = View.GONE
                                    return false
                                }
                            })
                            .into(avatarView)

                        badgesContainer.removeAllViews()
                        val bSize = (16 * activity.resources.displayMetrics.density).toInt()
                        val m = (4 * activity.resources.displayMetrics.density).toInt()
                        BadgeRenderUtils.renderAllBadgesIntoSheet(
                            activity, badgesContainer, u.badges, sender.badgesV2,
                            bSize, m, chatStateManager.subscriberBadges
                        )

                        val followText = sheetView.findViewById<TextView>(R.id.followDateSheet)
                        val subText = sheetView.findViewById<TextView>(R.id.subDurationSheet)
                        
                        u.followingSince?.let { fs ->
                            try {
                                val clean = fs.substringBefore(".")
                                val date = java.text.SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss", java.util.Locale.US).parse(clean)
                                if (date != null) {
                                    val formattedDate = java.text.SimpleDateFormat("dd.MM.yyyy", java.util.Locale.getDefault()).format(date)
                                    followText.text = activity.getString(R.string.follow_date_format, formattedDate)
                                    followText.visibility = View.VISIBLE
                                }
                            } catch (_: Exception) {
                                followText.text = activity.getString(R.string.follow_date_format, fs)
                                followText.visibility = View.VISIBLE
                            }
                        }

                        if ((u.subscribedFor ?: 0) > 0) {
                            val durationStr = activity.getString(R.string.duration_months, u.subscribedFor)
                            subText.text = activity.getString(R.string.sub_duration_format, durationStr)
                            subText.visibility = View.VISIBLE
                        }

                        kickDate(u.createdAt)?.let { created ->
                            sheetView.findViewById<TextView>(R.id.accountCreatedSheet)?.apply {
                                text = activity.getString(R.string.account_created_format, created)
                                visibility = View.VISIBLE
                            }
                        }

                        if (u.isBanned && canModerate) {
                            banStatusContainer?.visibility = View.VISIBLE
                            timeoutSection.visibility = View.GONE
                            banSwitch.visibility = View.GONE
                            
                            if (u.isPermanentBan) {
                                banStatusTitle?.text = activity.getString(R.string.ban_permanent)
                            } else {
                                banStatusTitle?.text = activity.getString(R.string.ban_timeout)
                            }
                            
                            unbanButton?.text = activity.getString(R.string.action_unban)
                            
                            // Ban details from the user's record; the channel's ban list fills in banner, reason and date
                            fun renderBanDetail(banFallback: dev.xacnio.kciktv.shared.data.model.BanItem?) {
                                val detailParts = mutableListOf<String>()
                            
                                if (!u.isPermanentBan) {
                                    u.banExpiresAt?.let { expiresAt ->
                                        try {
                                            val format = java.text.SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss", java.util.Locale.US)
                                            format.timeZone = java.util.TimeZone.getTimeZone("UTC")
                                            val cleanedDate = expiresAt.substringBefore(".")
                                            val expirationDate = format.parse(cleanedDate)
                                            if (expirationDate != null) {
                                                val remainingMs = expirationDate.time - System.currentTimeMillis()
                                                if (remainingMs > 0) {
                                                    val remainingStr = TimeUtils.formatRemainingTime(activity, remainingMs)
                                                    detailParts.add(activity.getString(R.string.ban_remaining_format, remainingStr))
                                                }
                                            }
                                        } catch (_: Exception) {}
                                    }
                                }
                            
                                // banner, then bannedBy, then the ban list, then bannerId
                                val bannerName = u.banned?.banner?.username 
                                    ?: u.banned?.bannedBy?.username 
                                    ?: banFallback?.bannedBy?.username
                                    ?: u.banned?.bannerId?.toString()
                            
                                if (bannerName != null) {
                                    detailParts.add(activity.getString(R.string.ban_banned_by_format, bannerName))
                                }

                                val reason = ChannelLoadManager.realBanReason(u.banned?.reason)
                                    ?: ChannelLoadManager.realBanReason(banFallback?.banInfo?.reason)
                                if (reason != null) {
                                    detailParts.add(activity.getString(R.string.ban_reason_format, reason))
                                } else if (banFallback != null) {
                                    detailParts.add(activity.getString(R.string.ban_reason_format, activity.getString(R.string.ban_no_reason)))
                                }
                            
                                val rawDate = u.banned?.createdAt ?: banFallback?.banInfo?.bannedAt
                                rawDate?.let { rd ->
                                    try {
                                        val format = java.text.SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss", java.util.Locale.US)
                                        format.timeZone = java.util.TimeZone.getTimeZone("UTC")
                                        val cleanedDate = rd.substringBefore(".")
                                        val banDate = format.parse(cleanedDate)
                                        if (banDate != null) {
                                            val displayFormat = java.text.SimpleDateFormat("dd.MM.yyyy HH:mm", java.util.Locale.getDefault())
                                            detailParts.add(activity.getString(R.string.ban_date_format, displayFormat.format(banDate)))
                                        }
                                    } catch (_: Exception) {}
                                }
                            
                                if (detailParts.isNotEmpty()) {
                                    banStatusDetail?.text = detailParts.joinToString(" • ")
                                    banStatusDetail?.visibility = View.VISIBLE
                                } else {
                                    banStatusDetail?.visibility = View.GONE
                                }
                            
                            }
                            renderBanDetail(activity.channelLoadManager.cachedBanFor(currentSlug, sender.username))
                            val needsList = (u.banned?.banner?.username ?: u.banned?.bannedBy?.username) == null ||
                                ChannelLoadManager.realBanReason(u.banned?.reason) == null || u.banned?.createdAt == null
                            // Only on request: the list is thousands of entries and takes seconds.
                            val detailsButton = sheetView.findViewById<TextView>(R.id.banDetailsButton)
                            if (needsList && !activity.channelLoadManager.hasBans(currentSlug)) {
                                activity.channelLoadManager.bindBanDetailsButton(detailsButton, currentSlug, sender.username, sheetView) { found ->
                                    renderBanDetail(found)
                                }
                            } else {
                                detailsButton?.visibility = View.GONE
                            }

                            unbanButton?.setOnClickListener {
                                unbanButton.isEnabled = false
                                activity.lifecycleScope.launch {
                                    val result = repository.unbanUser(currentSlug, sender.username, prefs.authToken ?: "")
                                    activity.runOnUiThread {
                                        unbanButton.isEnabled = true
                                        result.onSuccess {
                                            banStatusContainer?.visibility = View.GONE
                                            timeoutSection.visibility = View.VISIBLE
                                            banSwitch.visibility = View.VISIBLE
                                            Toast.makeText(activity, R.string.mod_unban_success, Toast.LENGTH_SHORT).show()
                                        }.onFailure {
                                            Toast.makeText(activity, R.string.mod_unban_failed, Toast.LENGTH_SHORT).show()
                                        }
                                    }
                                }
                            }
                        } else {
                            banStatusContainer?.visibility = View.GONE
                        }

                        if (canModerate && !u.isBanned) {
                            banSwitch.visibility = View.VISIBLE
                            banSwitch.setOnClickListener {
                                userActionsSheet.dismiss()
                                activity.chatModerationManager.showBanConfirmationDialog(sender.username, currentSlug)
                            }
                            // Long press: the same, but asks for a reason
                            banSwitch.setOnLongClickListener {
                                userActionsSheet.dismiss()
                                activity.chatModerationManager.showBanConfirmationDialog(sender.username, currentSlug, withReason = true)
                                true
                            }
                        }

                    }
                }.onFailure {
                    activity.runOnUiThread {
                        shimmerDrawable.stop()
                        avatarShimmer.visibility = View.GONE
                        avatarView.visibility = View.VISIBLE
                        loadingProgress.visibility = View.GONE
                    }
                }
            }
        } else {
            shimmerDrawable.stop()
            avatarShimmer.visibility = View.GONE
            avatarView.visibility = View.VISIBLE
            loadingProgress.visibility = View.GONE
        }

        if (canModerate) {
            val timeoutMap = mapOf(
                R.id.btnTimeout1m to 1,
                R.id.btnTimeout5m to 5,
                R.id.btnTimeout1h to 60,
                R.id.btnTimeout1d to 1440,
                R.id.btnTimeout1w to 10080
            )
            timeoutMap.forEach { (id, dur) ->
                sheetView.findViewById<View>(id)?.setOnClickListener {
                    activity.lifecycleScope.launch {
                        repository.timeoutUser(currentSlug, sender.username, dur, prefs.authToken ?: "").onSuccess {
                            activity.runOnUiThread {
                                val durationText = TimeUtils.formatDuration(activity, dur)
                                Toast.makeText(activity, activity.getString(R.string.mod_timeout_success, durationText), Toast.LENGTH_SHORT).show()
                                userActionsSheet.dismiss()
                            }
                        }.onFailure { err ->
                            activity.runOnUiThread { Toast.makeText(activity, activity.getString(R.string.error_moderation_failed) + ": ${err.message}", Toast.LENGTH_SHORT).show() }
                        }
                    }
                }
            }
        }
        
        activity.trackBottomSheet(userActionsSheet)
        userActionsSheet.show()
    }
}
