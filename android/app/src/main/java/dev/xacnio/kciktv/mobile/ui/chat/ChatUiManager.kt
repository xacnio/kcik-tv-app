package dev.xacnio.kciktv.mobile.ui.chat

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.os.Handler
import android.os.Looper
import android.util.Log
import android.view.View
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.widget.Toast
import androidx.core.view.isVisible
import androidx.lifecycle.LifecycleCoroutineScope
import androidx.recyclerview.widget.LinearLayoutManager
import dev.xacnio.kciktv.mobile.LoginActivity
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.shared.data.api.RetrofitClient
import dev.xacnio.kciktv.shared.data.model.*
import dev.xacnio.kciktv.shared.data.prefs.AppPreferences
import dev.xacnio.kciktv.shared.data.repository.ChannelRepository
import dev.xacnio.kciktv.databinding.ActivityMobilePlayerBinding
import dev.xacnio.kciktv.shared.ui.adapter.ChatAdapter
import dev.xacnio.kciktv.shared.ui.adapter.CommandSuggestionsAdapter
import dev.xacnio.kciktv.shared.ui.adapter.UserSuggestionAdapter
import dev.xacnio.kciktv.mobile.ui.dialog.LoyaltyPointsBottomSheet
import dev.xacnio.kciktv.shared.util.getLocalizedChatError
import kotlinx.coroutines.launch
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.RequestBody.Companion.toRequestBody
import org.json.JSONObject
import dev.xacnio.kciktv.shared.data.model.ChatCommands
import dev.xacnio.kciktv.shared.data.model.ChatMessage
import dev.xacnio.kciktv.shared.data.model.PinnedMessage
import dev.xacnio.kciktv.shared.ui.dialog.GiftShopBottomSheet
import dev.xacnio.kciktv.mobile.ui.chat.ChatEventHandler
import dev.xacnio.kciktv.shared.data.chat.isVerifiedReplyTo

class ChatUiManager(
    private val activity: MobilePlayerActivity,
    private val binding: ActivityMobilePlayerBinding,
    private val prefs: AppPreferences,
    private val repository: ChannelRepository,
    private val chatStateManager: ChatStateManager,
    private val lifecycleScope: LifecycleCoroutineScope
) {
    private val TAG = "ChatUiManager"
    private val MENTION_SUGGESTION_LIMIT = 5
    private val mainHandler = Handler(Looper.getMainLooper())
    
    val chatAdapter: ChatAdapter
    private lateinit var commandSuggestionsAdapter: CommandSuggestionsAdapter
    private lateinit var userSuggestionAdapter: UserSuggestionAdapter
    private val activeChattersStore get() = activity.activeChattersStore

    internal var isChatAutoScrollEnabled = true
    private var clearedMessages = listOf<ChatMessage>()
    private var emoteNameToId = mapOf<String, String>()
    private var newMessageCount = 0 // Count of new messages while scrolled up
    private var bufferCount = 0
    private var lastItemCount = 0
    
    private val incomingMessageBuffer = java.util.Collections.synchronizedList(mutableListOf<ChatMessage>())
    var isChatUiPaused = false

    init {
        chatAdapter = ChatAdapter(
            onReplyClick = { originalId -> scrollToRepliedMessage(originalId) },
            onSwipeToReply = { message -> prepareReply(message) },
            onEmoteClick = null,
            onMessageLongClick = { message -> copyMessageToClipboard(message) },
            onMessageClick = { message -> handleMessageClick(message) },
            onRestoreClick = { restoreClearedMessages() },
            onRestoreDismiss = { dismissRestoreButton() },
            onMessageAdded = { handleMessageAdded() },
            onEmptySpaceClick = { activity.handleScreenTap() },
            onClipUrlFound = { clipId -> fetchClipDetails(clipId) },
            onClipClick = { clipId -> handleClipClick(clipId) },
            onLoadMissedClick = { message -> handleLoadMissedClick(message) },
            onLoadMissedDismiss = { message -> handleLoadMissedDismiss(message) }
        ).apply {
            setChatTextSize(prefs.chatTextSize)
            setChatEmoteSize(prefs.chatEmoteSize)
            setShowTimestamps(prefs.chatShowTimestamps)
            setShowSeconds(prefs.chatShowSeconds)
            setCurrentUser(prefs.username)
            setHighlightSettings(
                prefs.highlightOwnMessages,
                prefs.highlightMentions,
                prefs.highlightMods,
                prefs.highlightVips,
                prefs.highlightOg,
                prefs.chatUseNameColorForHighlight,
                prefs.highlightFillBackground
            )
        }
    }

    fun setup() {
        setupRecyclerView()
        setupInputLogic()
        setupCommandSuggestions()
        setupUserSuggestions()
        setupClickListeners()
        setupCelebrationListeners()
    }

    private fun setupRecyclerView() {
        binding.chatRecyclerView.apply {
            layoutManager = LinearLayoutManager(activity)
            adapter = chatAdapter
            applyChatMessageAnimator()
            setHasFixedSize(false)
            setItemViewCacheSize(4)
            // Let item animations draw outside bounds (slide_left)
            clipChildren = false
            clipToPadding = false
        }
        
        val swipeCallback = ChatAdapter.SwipeToReplyCallback(chatAdapter, activity)
        val itemTouchHelper = androidx.recyclerview.widget.ItemTouchHelper(swipeCallback)
        itemTouchHelper.attachToRecyclerView(binding.chatRecyclerView)

        binding.chatRecyclerView.addOnScrollListener(object : androidx.recyclerview.widget.RecyclerView.OnScrollListener() {
            override fun onScrollStateChanged(recyclerView: androidx.recyclerview.widget.RecyclerView, newState: Int) {
                super.onScrollStateChanged(recyclerView, newState)
                if (newState == androidx.recyclerview.widget.RecyclerView.SCROLL_STATE_DRAGGING) {
                    if (recyclerView.canScrollVertically(1)) {
                        if (isChatAutoScrollEnabled) {
                            newMessageCount = 0
                        }
                        isChatAutoScrollEnabled = false
                        chatAdapter.isAutoScrollEnabled = false
                        updateJumpToBottomButton()
                    }
                    val layoutManager = recyclerView.layoutManager as? LinearLayoutManager
                    val firstVisible = layoutManager?.findFirstVisibleItemPosition() ?: -1
                    if (firstVisible >= 0 && firstVisible <= 5) {
                        loadOlderChatHistory()
                    }
                }
            }

            override fun onScrolled(recyclerView: androidx.recyclerview.widget.RecyclerView, dx: Int, dy: Int) {
                super.onScrolled(recyclerView, dx, dy)

                if (dy < 0) {
                    isChatAutoScrollEnabled = false
                    chatAdapter.isAutoScrollEnabled = false
                    val layoutManager = recyclerView.layoutManager as? LinearLayoutManager
                    val firstVisible = layoutManager?.findFirstVisibleItemPosition() ?: -1
                    if (firstVisible >= 0 && firstVisible <= 5) {
                        loadOlderChatHistory()
                    }
                }

                if (!recyclerView.canScrollVertically(1)) {
                    isChatAutoScrollEnabled = true
                    chatAdapter.isAutoScrollEnabled = true
                    newMessageCount = 0
                    binding.chatJumpToBottom.visibility = View.GONE
                } else if (!isChatAutoScrollEnabled) {
                    updateJumpToBottomButton()
                }
            }
        })
        
        binding.chatJumpToBottom.setOnClickListener {
            isChatAutoScrollEnabled = true
            chatAdapter.isAutoScrollEnabled = true
            newMessageCount = 0
            scrollToBottom()
            binding.chatJumpToBottom.visibility = View.GONE
            
            activity.fullscreenToggleManager.onChatJumpToBottomClicked()
        }
        
        binding.chatRecyclerView.addOnLayoutChangeListener { _, _, _, _, bottom, _, _, _, oldBottom ->
            if (bottom < oldBottom && isChatAutoScrollEnabled) {
                scrollToBottom()
            }
        }
    }

    private fun applyChatMessageAnimator() {
        // Animations are applied in the adapter so only truly new messages animate.
        val animKey = prefs.chatMessageAnimation
        chatAdapter.setAnimationType(animKey)
        
        // The adapter animates; the default animator would double up.
        binding.chatRecyclerView.itemAnimator = null
    }

    fun updateChatMessageAnimation() {
        applyChatMessageAnimator()
    }

    private fun setupInputLogic() {
        binding.chatInput.isEnabled = prefs.isLoggedIn
        binding.chatSendButton.isEnabled = prefs.isLoggedIn
        if (!prefs.isLoggedIn) {
            binding.chatInput.hint = activity.getString(R.string.login_to_chat)
        }

        binding.chatInput.addTextChangedListener(object : android.text.TextWatcher {
            override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
            override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {
                activity.chatInputStateManager.updateInputState()

                updateCommandSuggestions(s?.toString() ?: "")
                updateMentionSuggestions(s?.toString() ?: "", binding.chatInput.selectionStart)
                if (binding.chatErrorContainer.isVisible) {
                    binding.chatErrorContainer.visibility = View.GONE
                }
            }
            override fun afterTextChanged(s: android.text.Editable?) {
                updateSendButtonState()
                updateChatModeIndicators()
                updateComposeMode()
            }
        })

        binding.chatInput.setOnEditorActionListener { _, actionId, _ ->
            if (actionId == EditorInfo.IME_ACTION_SEND) {
                sendChatMessage()
                true
            } else false
        }
    }

    private fun updateSendButtonState() {
        activity.chatInputStateManager.updateInputState()
    }

    private fun setupCommandSuggestions() {
        commandSuggestionsAdapter = CommandSuggestionsAdapter(
            onCommandClick = { command ->
                // The text watcher then shows the argument card (and user suggestions).
                val text = if (command.params.isNotEmpty()) "/${command.name} " else "/${command.name}"
                binding.chatInput.setText(text)
                binding.chatInput.setSelection(text.length)
                if (command.params.isEmpty()) binding.commandSuggestionsRecycler.visibility = View.GONE
            },
            onUserClick = { username -> completeCommandUser(username) },
            accent = { prefs.themeColor }
        )
        binding.commandSuggestionsRecycler.layoutManager = LinearLayoutManager(activity)
        binding.commandSuggestionsRecycler.adapter = commandSuggestionsAdapter
    }

    private fun setupUserSuggestions() {
        userSuggestionAdapter = UserSuggestionAdapter { username ->
            completeMention(username)
        }
    }

    private fun showChatError(message: String) {
        binding.chatErrorText.text = message
        binding.chatErrorContainer.visibility = View.VISIBLE
        chatStateManager.currentChatErrorMessage = message
    }

    private var composing = false

    /** While composing (focused with keyboard, or a draft), the points capsule and store leave the tool
     *  strip so quick emotes get the whole row; they return once the keyboard closes on an empty field. */
    fun updateComposeMode() {
        val group = binding.chatPointsGroup
        val keyboard = androidx.core.view.ViewCompat.getRootWindowInsets(binding.root)
            ?.isVisible(androidx.core.view.WindowInsetsCompat.Type.ime()) == true
        val hasText = !binding.chatInput.text.isNullOrEmpty()
        val now = binding.chatInput.hasFocus() && (keyboard || hasText)
        if (now == composing) return
        composing = now
        val shift = 16f * activity.resources.displayMetrics.density
        group.animate().cancel()
        if (now) {
            group.animate()
                .alpha(0f)
                .translationX(shift)
                .setDuration(140)
                .withEndAction { if (composing) group.visibility = View.GONE }
                .start()
        } else {
            group.visibility = View.VISIBLE
            if (group.alpha == 1f) group.translationX = 0f else {
                group.translationX = shift
                group.animate()
                    .alpha(1f)
                    .translationX(0f)
                    .setDuration(200)
                    .setInterpolator(android.view.animation.DecelerateInterpolator())
                    .start()
            }
        }
    }

    private fun setupClickListeners() {
        binding.chatLoginButton.setOnClickListener {
            activity.startActivity(Intent(activity, LoginActivity::class.java))
        }

        binding.chatSendButton.setOnClickListener {
            sendChatMessage()
        }

        binding.chatSettingsButton.setOnClickListener {
            activity.showChatSettingsSheet()
        }
        
        binding.chatErrorClose.setOnClickListener {
            chatStateManager.currentChatErrorMessage = null
            binding.chatErrorContainer.visibility = View.GONE
        }

        binding.chatEmoteButton.setOnClickListener {
            toggleEmotePanel()
        }

        binding.chatInput.setOnClickListener {
            if (binding.emotePanelContainer.isVisible) activity.emotePanelManager.toggleEmotePanel(showKeyboardOnClose = false)
        }
        
        binding.chatInput.setOnFocusChangeListener { _, hasFocus ->
            if (hasFocus && binding.emotePanelContainer.isVisible) activity.emotePanelManager.toggleEmotePanel(showKeyboardOnClose = false)
            updateComposeMode()
        }

        binding.chatRecyclerView.setOnTouchListener { view, event ->
            if (event.action == android.view.MotionEvent.ACTION_DOWN) {
                if (binding.emotePanelContainer.isVisible) binding.emotePanelContainer.visibility = View.GONE
                val imm = activity.getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager
                if (imm.isActive) {
                    imm.hideSoftInputFromWindow(activity.currentFocus?.windowToken ?: binding.chatInput.windowToken, 0)
                    binding.chatInput.clearFocus()
                }
            } else if (event.action == android.view.MotionEvent.ACTION_UP) {
                view.performClick()
            }
            false
        }
        
        binding.loyaltyPointsText.text = "0"
        
        binding.loyaltyPointsButton.setOnClickListener {
              try {
                  val channel = activity.currentChannel
                  val slug = channel?.slug ?: return@setOnClickListener
                  val sheet = LoyaltyPointsBottomSheet.newInstance(slug)
                  sheet.show(activity.supportFragmentManager, "LoyaltyPointsBottomSheet")
              } catch (e: Exception) {
                  e.printStackTrace()
              }
        }
        
        binding.loyaltyStoreButton.setOnClickListener {
            try {
                val channelId = activity.currentChannel?.id?.toLongOrNull() ?: 0L
                if (channelId == 0L) return@setOnClickListener
                
                val sheet = dev.xacnio.kciktv.shared.ui.dialog.GiftShopBottomSheet.newInstance(channelId, activity.currentChannel?.slug)
                sheet.show(activity.supportFragmentManager, "GiftShopBottomSheet")
            } catch (e: Exception) {
                e.printStackTrace()
            }
        }
        
        binding.chatModeIndicator.setOnClickListener { view ->
            showChatModeTooltip(view)
        }
    }
    
    private fun showChatModeTooltip(anchorView: View) {
        val room = chatStateManager.currentChatroom
        val sb = StringBuilder()
        
        if (room?.slowMode == true) {
             val interval = room.slowModeInterval ?: 0
             if (chatStateManager.isModeratorOrOwner) {
                 sb.append(activity.getString(R.string.slow_mode_exempt, interval) + "\n")
             } else {
                 sb.append(activity.getString(R.string.slow_mode_active, interval) + "\n")
             }
        }
        
        if (room?.subscribersMode == true) {
             sb.append(activity.getString(R.string.subscribers_only_mode) + "\n")
        }
        
        if (room?.followersMode == true) {
             val minDur = room.followersMinDuration ?: 0
             if (minDur > 0) {
                 sb.append(activity.getString(R.string.followers_only_mode_min, minDur) + "\n")
             } else {
                 sb.append(activity.getString(R.string.followers_only_mode) + "\n")
             }
        }
        
        if (room?.emotesMode == true) {
             sb.append(activity.getString(R.string.emotes_only_mode) + "\n")
        }
        
        val message = sb.toString().trim()
        if (message.isEmpty()) return

        val context = activity
        val popupView = android.widget.TextView(context).apply {
            text = message
            setTextColor(android.graphics.Color.WHITE)
            setTextSize(android.util.TypedValue.COMPLEX_UNIT_SP, 13f)
            setBackgroundResource(R.drawable.bg_tooltip)
            setPadding(24, 16, 24, 16) // Padding in pixels
            elevation = 10f
        }
        
        val popupWindow = android.widget.PopupWindow(
            popupView, 
            android.view.ViewGroup.LayoutParams.WRAP_CONTENT,
            android.view.ViewGroup.LayoutParams.WRAP_CONTENT,
            true
        )
        popupWindow.isOutsideTouchable = true
        popupWindow.setBackgroundDrawable(android.graphics.drawable.ColorDrawable(android.graphics.Color.TRANSPARENT))
        
        popupView.measure(View.MeasureSpec.UNSPECIFIED, View.MeasureSpec.UNSPECIFIED)
        val popupWidth = popupView.measuredWidth
        val popupHeight = popupView.measuredHeight
        
        val location = IntArray(2)
        anchorView.getLocationOnScreen(location)
        
        val x = location[0] + (anchorView.width / 2) - (popupWidth / 2)
        val y = location[1] - popupHeight - 20 // 20px above icon
        
        popupWindow.showAtLocation(anchorView, android.view.Gravity.NO_GRAVITY, x, y)
    }
    
    fun updateChatModeIndicators() {
        val text = binding.chatInput.text?.toString() ?: ""
        
        if (text.isNotEmpty()) {
            binding.chatModeIndicator.visibility = View.GONE
            return
        }

        val room = chatStateManager.currentChatroom
        val isSlow = room?.slowMode == true
        val isSub = room?.subscribersMode == true
        val isFollow = room?.followersMode == true
        val isEmote = room?.emotesMode == true

        // Priority: Sub > Emote > Follow
        val iconRes: Int = when {
            isSlow && isSub -> R.drawable.ic_slow_mode_indicator_subsonly
            isSlow && isEmote -> R.drawable.ic_slow_mode_indicator_emotesonly
            isSlow && isFollow -> R.drawable.ic_slow_mode_indicator_followersonly
            isSlow -> R.drawable.ic_slow_mode_indicator
            isSub -> R.drawable.ic_subsonly
            isEmote -> R.drawable.ic_emotesonly
            isFollow -> R.drawable.ic_followersonly
            else -> 0
        }
        
        if (iconRes != 0) {
            binding.chatModeIndicator.setImageResource(iconRes)
            binding.chatModeIndicator.visibility = View.VISIBLE
        } else {
            binding.chatModeIndicator.visibility = View.GONE
        }
    }

    fun sendChatMessage(overrideMessage: String? = null) {
        val isOverride = overrideMessage != null
        var message = overrideMessage ?: binding.chatInput.text?.toString() ?: ""
        
        // Celebration: If empty, send default emote
        if (isCelebrationMode && message.trim().isEmpty()) {
            message = "🎉"
        }
        
        if (message.trim().isEmpty()) return

        if (isInputACommand(message)) {
            executeCommand(message)
            return
        }

        if (chatStateManager.isSlowModeActive()) return

        // Mods/owners are exempt from chat-mode restrictions
        val isModOrOwner = chatStateManager.isModeratorOrOwner
        
        val room = chatStateManager.currentChatroom
        if (!isModOrOwner && room?.followersMode == true) {
            val isFollowing = chatStateManager.isFollowingCurrentChannel
            val followingSince = chatStateManager.followingSince
            val followersMinDuration = room.followersMinDuration ?: 0
            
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
            
            val meetsFollowRequirement = isFollowing && (followersMinDuration == 0 || followDurationMinutes >= followersMinDuration)
            
            if (!meetsFollowRequirement) {
                Toast.makeText(activity, activity.getString(R.string.chat_error_followers_only), Toast.LENGTH_SHORT).show()
                return
            }
        }
        
        if (!isModOrOwner && room?.subscribersMode == true) {
            if (!chatStateManager.isSubscribedToCurrentChannel) {
                Toast.makeText(activity, activity.getString(R.string.chat_error_subscribers_only), Toast.LENGTH_SHORT).show()
                return
            }
        }

        val usedEmotes = mutableListOf<dev.xacnio.kciktv.shared.data.model.Emote>()

        val words = message.split(" ")
        val processedWords = words.map { word ->
            if (word.startsWith("[emote:") && word.endsWith("]")) {
                // Tagged emote, e.g. [emote:123:Name]
                try {
                    val parts = word.removePrefix("[emote:").removeSuffix("]").split(":")
                    if (parts.size >= 2) {
                        val id = parts[0].toLongOrNull()
                        val name = parts[1]
                        if (id != null) {
                             usedEmotes.add(dev.xacnio.kciktv.shared.data.model.Emote(id, null, name))
                        }
                    }
                } catch(e: Exception) {
                    // Ignore parse errors
                }
                word
            } else {
                // Typed emote name, e.g. KEKW
                val emoteId = emoteNameToId[word]
                if (emoteId != null) {
                     val idLong = emoteId.toLongOrNull()
                     if (idLong != null) {
                         usedEmotes.add(dev.xacnio.kciktv.shared.data.model.Emote(idLong, null, word))
                     }
                     "[emote:$emoteId:$word]"
                } else word
            }
        }
        
        usedEmotes.distinctBy { it.id }.forEach { 
             try {
                 activity.quickEmoteBarManager.addRecentEmote(it)
             } catch(e: Exception) {
                 e.printStackTrace()
             }
        }
        
        message = joinPreservingEmoteRuns(processedWords)
        message = message.trim()
        
        val chatroomId = chatStateManager.currentChatroomId ?: return
        val token = prefs.authToken ?: return
        val messageRef = System.currentTimeMillis().toString()
        
        if (isCelebrationMode && currentCelebration != null && currentCelebrationSlug != null) {
             val celebrationId = currentCelebration!!.id

             lifecycleScope.launch {
                 val originalText = message
                 
                 if (!isOverride) {
                    binding.chatInput.text?.clear()
                 }
                 exitCelebrationMode()
                 
                 val result = repository.performCelebrationAction(chatroomId, celebrationId, "consume", message, token)
                 
                 result.onFailure { _ ->
                     // If failed, restore the message to input so user doesn't lose it
                     if (!isOverride) {
                         binding.chatInput.setText(originalText)
                         try {
                             binding.chatInput.setSelection(originalText.length)
                         } catch (e: Exception) {}
                     }
                     activity.addSystemMessage(activity.getString(R.string.error_generic), R.drawable.ic_error)
                 }
             }
             return
        }

        if (!isOverride) {
            binding.chatInput.text?.clear()
            binding.chatInput.clearFocus()
            val imm = activity.getSystemService(android.content.Context.INPUT_METHOD_SERVICE) as android.view.inputmethod.InputMethodManager
            imm.hideSoftInputFromWindow(binding.chatInput.windowToken, 0)
        }

        // Your chat identity here, else your last message; if neither is known yet (first message after
        // opening the chat) it is fetched and the message picks it up when it arrives.
        val known = chatStateManager.currentUserSender
            ?: chatAdapter.currentList.lastOrNull {
                it.sender.username.equals(prefs.username, ignoreCase = true) &&
                    it.status != MessageStatus.SENDING && it.status != MessageStatus.FAILED
            }?.sender?.also { chatStateManager.currentUserSender = it }
        val sender = known ?: ChatSender(0, prefs.username ?: "Me", "#53fc18", emptyList())
        
        val replyId = chatStateManager.currentReplyMessageId
        val replyMessage = if (replyId != null) chatAdapter.currentList.find { it.id == replyId } else null

        val localMessage = ChatMessage(
            id = "local_$messageRef",
            content = message,
            sender = sender,
            messageRef = messageRef,
            status = MessageStatus.SENDING,
            createdAt = System.currentTimeMillis(),
            metadata = if (replyId != null) ChatMetadata(
                originalSender = replyMessage?.sender,
                originalMessageContent = replyMessage?.content,
                originalMessageId = replyId,
                originalVerified = replyMessage != null
            ) else null
        )
        // Add directly to chat adapter for instant display (bypass buffer/flush path)
        chatAdapter.addMessages(listOf(localMessage), onCommit = {
            handleMessageAdded()
            if (binding.chatRecyclerView.visibility != View.VISIBLE) {
                binding.chatRecyclerView.visibility = View.VISIBLE
            }
            binding.emptyChatText.visibility = View.GONE
        })
        
        binding.emptyChatText.visibility = View.GONE
        if (binding.chatRecyclerView.visibility != View.VISIBLE) {
            binding.chatRecyclerView.visibility = View.VISIBLE
        }
        
        chatStateManager.onMessageSent(messageRef)
        if (known == null) {
            activity.currentChannelId?.let { channelId ->
                activity.chatIdentityManager.fetchChatIdentity(channelId) { look ->
                    if (look != null) chatAdapter.restyleSending(messageRef, look)
                }
            }
        }

        if (!isOverride) {
            binding.chatSendButton.visibility = View.GONE
            binding.chatSettingsButton.visibility = View.VISIBLE
        }

        if (replyId != null) cancelReply()

        lifecycleScope.launch {
            val result = repository.sendChatMessage(token, chatroomId, message, messageRef, replyMessage)
            
            if (result.isSuccess) {
                // Anonymous: counts only, no content
                activity.analytics.logChatMessageSent()
                
                // Update timestamp from server response if available for accurate slow mode
                result.getOrNull()?.let { serverMessage ->
                    if (serverMessage.createdAt > 0) {
                        chatStateManager.updateLastMessageSent(serverMessage.createdAt)
                    }
                }

                chatAdapter.updateMessageStatus(messageRef, MessageStatus.SENT)
                activity.currentChannel?.id?.toLongOrNull()?.let { activity.chatIdentityManager.randomizeNameColorAfterMessage(it) }
            } else {
                chatAdapter.updateMessageStatus(messageRef, MessageStatus.FAILED)
                result.onFailure { e ->
                    val errorCode = e.message ?: "Unknown"
                    val errorMessage = activity.getLocalizedChatError(errorCode)
                    
                    if (errorCode == "BANNED_USER_ERROR") {
                        chatStateManager.setBanStatus(true, false, 0)
                        activity.updateChatLoginState()
                    }
                    
                    chatStateManager.currentChatErrorMessage = errorMessage
                    binding.chatErrorText.text = errorMessage
                    binding.chatErrorContainer.visibility = View.VISIBLE
                }
            }
        }
    }

    fun forceScrollToBottomIfEnabled() {
        if (isChatAutoScrollEnabled) {
            // Use post to allow layout to settle if called during layout change
            binding.chatRecyclerView.postDelayed({
                scrollToBottom()
            }, 100)
        }
    }

    private fun fetchClipDetails(clipId: String) {
        lifecycleScope.launch {
            try {
                val result = repository.getClipPlayDetails(clipId)
                result.getOrNull()?.clip?.let { clip ->
                    val channelName = clip.channel?.username ?: clip.creator?.username ?: "Unknown"
                    val channelAvatar = clip.channel?.profilePicture ?: clip.creator?.profilePicture
                    
                    mainHandler.post {
                        chatAdapter.updateClipInfo(
                            clipId = clipId, 
                            title = clip.title ?: "", 
                            thumbnail = clip.thumbnailUrl ?: "",
                            channelName = channelName,
                            channelAvatar = channelAvatar,
                            views = clip.viewCount ?: 0,
                            duration = clip.duration ?: 0
                        )
                    }
                }
            } catch (e: Exception) {
                // Ignore errors
            }
        }
    }

    private fun scrollToBottom() {
        if (chatAdapter.itemCount > 0) {
            val lm = binding.chatRecyclerView.layoutManager as? LinearLayoutManager
            lm?.scrollToPositionWithOffset(chatAdapter.itemCount - 1, 0)
        }
    }

    private fun handleClipClick(clipId: String) {
        activity.vodManager.playClipById(clipId)
    }

    /** Rejoins words, dropping the space only between adjacent emote tags so a run renders unbroken.
     *  Runs after words become [emote:id:name] tags. */
    private fun joinPreservingEmoteRuns(words: List<String>): String {
        fun isEmoteTag(word: String) = word.startsWith("[emote:") && word.endsWith("]")

        val builder = StringBuilder()
        words.forEachIndexed { index, word ->
            if (index > 0) {
                val previous = words[index - 1]
                // Empty entries come from runs of spaces the user actually typed; leave those be.
                val bothEmotes = isEmoteTag(previous) && isEmoteTag(word)
                if (!bothEmotes) builder.append(' ')
            }
            builder.append(word)
        }
        return builder.toString()
    }

    private fun scrollToRepliedMessage(originalId: String) {
        val position = chatAdapter.currentList.indexOfFirst { it.id == originalId }
        if (position != -1) {
            binding.chatRecyclerView.smoothScrollToPosition(position)
            chatAdapter.highlightMessage(originalId)
        }
    }

    private fun prepareReply(message: ChatMessage) {
        if (!prefs.isLoggedIn) return
        chatStateManager.currentReplyMessageId = message.id
        chatStateManager.currentReplyMessage = message
        
        binding.replyContainer.visibility = View.VISIBLE
        binding.replyUsername.text = activity.getString(R.string.replying_to, message.sender.username)
        activity.chatReplyManager.showPreview(message)
        binding.replyCloseButton.setOnClickListener { cancelReply() }
        
        binding.chatInput.requestFocus()
        val imm = activity.getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager
        imm.showSoftInput(binding.chatInput, InputMethodManager.SHOW_IMPLICIT)
    }

    private fun cancelReply() {
        chatStateManager.currentReplyMessageId = null
        chatStateManager.currentReplyMessage = null
        binding.replyContainer.visibility = View.GONE
        binding.replyMessage.visibility = View.GONE
    }
    
    private fun copyMessageToClipboard(message: ChatMessage) {
        try {
            val clipboard = activity.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
            val clip = ClipData.newPlainText("Kick Message", message.content)
            clipboard.setPrimaryClip(clip)
            Toast.makeText(activity, activity.getString(R.string.message_copied), Toast.LENGTH_SHORT).show()
        } catch (e: Exception) {
            Log.e(TAG, "Failed to copy message", e)
        }
    }
    
    private fun showCommandLoading(show: Boolean) {
        if (show) {
            binding.chatSendContainer.visibility = View.VISIBLE
            binding.chatSendButton.visibility = View.GONE
            binding.chatSendLoading.visibility = View.VISIBLE
            binding.chatInput.isEnabled = false
        } else {
            binding.chatSendLoading.visibility = View.GONE
            binding.chatInput.isEnabled = true
            
            if (binding.chatInput.text.isNullOrEmpty()) {
                binding.chatSendContainer.visibility = View.GONE
                binding.chatSendButton.visibility = View.GONE
                binding.chatSettingsButton.visibility = View.VISIBLE
            } else {
                binding.chatSendContainer.visibility = View.VISIBLE
                binding.chatSendButton.visibility = View.VISIBLE
                binding.chatSettingsButton.visibility = View.GONE
            }
        }
    }

    private fun handleMessageClick(message: ChatMessage) {
        val imm = activity.getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager
        val isEmotePanelOpen = binding.emotePanelContainer.visibility == View.VISIBLE
        val isKeyboardOpen = binding.chatInput.hasFocus()

        if (isEmotePanelOpen || isKeyboardOpen) {
            binding.emotePanelContainer.visibility = View.GONE
            imm.hideSoftInputFromWindow(binding.chatInput.windowToken, 0)
            binding.chatInput.clearFocus()
        } else {
            activity.showMessageActionsSheet(message)
        }
    }
    
    private fun restoreClearedMessages() {
        if (clearedMessages.isNotEmpty()) {
            chatAdapter.clearMessages()
            chatAdapter.addMessages(clearedMessages)
            clearedMessages = emptyList()
            if (isChatAutoScrollEnabled) {
                binding.chatRecyclerView.postDelayed({
                    scrollToBottom()
                }, 50)
            }
        }
    }
    
    private fun dismissRestoreButton() {
        clearedMessages = emptyList()
        val currentList = chatAdapter.currentList.toMutableList()
        val restoreButtonIndex = currentList.indexOfFirst { it.type == MessageType.RESTORE_BUTTON }
        if (restoreButtonIndex >= 0) {
            currentList.removeAt(restoreButtonIndex)
            chatAdapter.submitList(currentList)
        }
    }
    
    private fun handleMessageAdded() {
        val layoutManager = binding.chatRecyclerView.layoutManager as? LinearLayoutManager
        layoutManager?.findLastVisibleItemPosition() ?: -1
        val totalItems = chatAdapter.itemCount
        
        if (totalItems > 0) {
            binding.emptyChatText.visibility = View.GONE
            if (binding.chatRecyclerView.visibility != View.VISIBLE) {
                binding.chatRecyclerView.visibility = View.VISIBLE
            }
        }
        
        var added = 1
        if (lastItemCount > 0 && totalItems > lastItemCount) {
             added = totalItems - lastItemCount
        }
        lastItemCount = totalItems
        
        val lastMessage = chatAdapter.currentList.lastOrNull()

        val isOwnMessage = lastMessage?.sender?.username?.equals(prefs.username, ignoreCase = true) == true
        
        val shouldScroll = isOwnMessage || isChatAutoScrollEnabled
        
        if (shouldScroll) {
            scrollToBottom()
        } else {
            newMessageCount += added
            updateJumpToBottomButton()
        }
    }

    fun updateBufferCount(count: Int) {
        bufferCount = count
        if (!isChatAutoScrollEnabled) {
            updateJumpToBottomButton()
        }
    }
    
    private fun updateJumpToBottomButton() {
        val totalCount = newMessageCount + bufferCount
        if (totalCount > 0) {
            val countText = if (totalCount > 99) "99+" else totalCount.toString()
            binding.chatJumpToBottom.text = activity.getString(R.string.chat_new_messages_count, countText)
        } else {
            binding.chatJumpToBottom.text = activity.getString(R.string.chat_jump_to_bottom)
        }
        binding.chatJumpToBottom.visibility = View.VISIBLE
    }

    private fun updateCommandSuggestions(input: String) {
        if (input.startsWith("/")) {
            val commands = dev.xacnio.kciktv.shared.data.model.ChatCommands
            val isMod = chatStateManager.isModeratorOrOwner
            if (input.none { it.isWhitespace() }) {
                val matchingCommands = commands.findMatchingCommands(input, isMod)
                if (matchingCommands.isNotEmpty()) {
                    commandSuggestionsAdapter.updateCommands(matchingCommands)
                    binding.commandSuggestionsRecycler.adapter = commandSuggestionsAdapter
                    binding.commandSuggestionsRecycler.visibility = View.VISIBLE
                } else {
                    binding.commandSuggestionsRecycler.visibility = View.GONE
                }
                return
            }
            // A command with its arguments: what the current one wants, and names for a user.
            val typing = commands.typing(input, isMod)
            if (typing == null) {
                binding.commandSuggestionsRecycler.visibility = View.GONE
                return
            }
            val param = typing.current?.let { typing.command.params[it] }
            val users = if (param?.kind == dev.xacnio.kciktv.shared.data.model.CommandParam.Kind.USER) {
                val query = typing.partial.removePrefix("@").lowercase()
                activeChattersStore.mentionCandidates(query, MENTION_SUGGESTION_LIMIT)
                    .filter { !it.equals(query, ignoreCase = true) }
            } else emptyList()
            commandSuggestionsAdapter.updateTyping(typing, users)
            binding.commandSuggestionsRecycler.adapter = commandSuggestionsAdapter
            binding.commandSuggestionsRecycler.visibility = View.VISIBLE
        } else {
             // Hide only our own list; mention suggestions are handled by updateMentionSuggestions.
             if (binding.commandSuggestionsRecycler.adapter == commandSuggestionsAdapter) {
                 binding.commandSuggestionsRecycler.visibility = View.GONE
             }
        }
    }
    
    private fun updateMentionSuggestions(input: String, cursor: Int) {
        // A command's names come with its own card (updateCommandSuggestions).
        if (input.startsWith("/")) return
        val wordRange = getWordRangeAtCursor(input, cursor)
        val word = if (wordRange != null) input.substring(wordRange.first, wordRange.second) else ""
        
        if (word.startsWith("@")) {
            val query = word.substring(1).lowercase()

            // Recent chatters (newest first), channel owner last
            val recents = activeChattersStore.mentionCandidates(query, MENTION_SUGGESTION_LIMIT)
            val owner = activity.currentChannel?.username ?: activity.currentChannel?.slug

            val ownerMatches = !owner.isNullOrEmpty() &&
                owner.lowercase().startsWith(query) &&
                recents.none { it.equals(owner, ignoreCase = true) }
            val candidates = if (ownerMatches) recents + owner!! else recents

            val matches = candidates.take(MENTION_SUGGESTION_LIMIT)

            if (matches.isNotEmpty()) {
                userSuggestionAdapter.updateUsers(matches)
                binding.commandSuggestionsRecycler.adapter = userSuggestionAdapter
                binding.commandSuggestionsRecycler.visibility = View.VISIBLE
            } else {
                binding.commandSuggestionsRecycler.visibility = View.GONE
            }
        } else {
            // Only hide if showing mentions, not command suggestions
             if (binding.commandSuggestionsRecycler.adapter == userSuggestionAdapter) {
                 binding.commandSuggestionsRecycler.visibility = View.GONE
             }
        }
    }
    
    /** Replaces the typed part of the command's user argument with [username]. */
    private fun completeCommandUser(username: String) {
        val text = binding.chatInput.text?.toString() ?: return
        val typing = dev.xacnio.kciktv.shared.data.model.ChatCommands
            .typing(text, chatStateManager.isModeratorOrOwner) ?: return
        val newText = text.dropLast(typing.partial.length) + username + " "
        binding.chatInput.setText(newText)
        binding.chatInput.setSelection(newText.length)
    }

    private fun completeMention(username: String) {
        val fullText = binding.chatInput.text?.toString() ?: ""
        val cursor = binding.chatInput.selectionStart
        val range = getWordRangeAtCursor(fullText, cursor) ?: return
        
        val newText = fullText.replaceRange(range.first, range.second, "@$username ")
        binding.chatInput.setText(newText)
        binding.chatInput.setSelection(range.first + username.length + 2) // @ + name + space
        
        binding.commandSuggestionsRecycler.visibility = View.GONE
    }

    fun appendMention(username: String) {
        val currentText = binding.chatInput.text?.toString() ?: ""
        val newText = if (currentText.isEmpty() || currentText.endsWith(" ")) {
            "$currentText@$username "
        } else {
            "$currentText @$username "
        }
        binding.chatInput.setText(newText)
        binding.chatInput.setSelection(newText.length)
        
        binding.chatInput.requestFocus()
        binding.chatInput.postDelayed({
            val imm = binding.chatInput.context.getSystemService(Context.INPUT_METHOD_SERVICE) as? InputMethodManager
            imm?.showSoftInput(binding.chatInput, InputMethodManager.SHOW_IMPLICIT)
        }, 200)
    }
    
    private fun getWordRangeAtCursor(text: String, cursor: Int): Pair<Int, Int>? {
        if (cursor < 0 || cursor > text.length) return null
        
        var start = cursor
        while (start > 0 && !text[start - 1].isWhitespace()) {
            start--
        }
        
        var end = cursor
        while (end < text.length && !text[end].isWhitespace()) {
            end++
        }
        
        if (start < end) return Pair(start, end)
        return null
    }

    private fun isInputACommand(input: String): Boolean {
        if (!input.startsWith("/")) return false
        val commandName = input.trim().split(" ", limit = 2)[0].drop(1).lowercase()
        val allCommands = dev.xacnio.kciktv.shared.data.model.ChatCommands.getCommandsForUser(chatStateManager.isModeratorOrOwner)
        return allCommands.any { it.name == commandName }
    }

    private fun executeCommand(input: String) {
        val parts = input.trim().split(" ", limit = 2)
        val commandName = parts[0].drop(1).lowercase()
        val argument = if (parts.size > 1) parts[1] else null
        
        val channelSlug = activity.currentChannel?.slug ?: return
        val token = prefs.authToken ?: return
        
        if (commandName == "user" && !argument.isNullOrEmpty()) {
            val username = argument.trim().removePrefix("@")
            val dummySender = ChatSender(0, username, null, null)
            activity.showUserActionsSheet(dummySender)
            binding.chatInput.text?.clear()
            binding.commandSuggestionsRecycler.visibility = View.GONE
            return
        }

        if (commandName == "poll") {
            activity.overlayManager.openCreatePollSheet()
            binding.chatInput.text?.clear()
            binding.commandSuggestionsRecycler.visibility = View.GONE
            return
        }

        if (commandName == "prediction") {
            activity.overlayManager.openPredictionSheet()
            binding.chatInput.text?.clear()
            binding.commandSuggestionsRecycler.visibility = View.GONE
            return
        }

        if (commandName == "category") {
            activity.modActionsManager.openCategoryPicker()
            binding.chatInput.text?.clear()
            binding.commandSuggestionsRecycler.visibility = View.GONE
            return
        }

        if (commandName == "ban" || commandName == "unban" || commandName == "timeout") {
            if (argument.isNullOrBlank()) {
                showChatError("Input a username")
                return
            }

            lifecycleScope.launch {
                val argParts = argument.trim().split(" ", limit = 2)
                val targetUsername = argParts[0].removePrefix("@")
                val extraArg = if (argParts.size > 1) argParts[1] else null

                showCommandLoading(true)
                try {
                    val response = when (commandName) {
                        "ban" -> {
                            val json = JSONObject().put("banned_username", targetUsername).put("permanent", true)
                            extraArg?.let { json.put("reason", it) }
                            RetrofitClient.channelService.banUser(channelSlug, "Bearer $token", json.toString().toRequestBody("application/json".toMediaType()))
                        }
                        "unban" -> {
                            RetrofitClient.channelService.unbanUser(channelSlug, targetUsername, "Bearer $token")
                        }
                        "timeout" -> {
                            // Minutes; 10 if not given
                            val duration = extraArg?.toIntOrNull() ?: 10
                            val json = JSONObject().put("banned_username", targetUsername).put("duration", duration).put("permanent", false)
                            RetrofitClient.channelService.timeoutUser(channelSlug, "Bearer $token", json.toString().toRequestBody("application/json".toMediaType()))
                        }
                        else -> null
                    }

                    if (response != null && response.isSuccessful) {
                        binding.chatInput.text?.clear()
                        binding.commandSuggestionsRecycler.visibility = View.GONE
                    } else {
                        val errorBody = response?.errorBody()?.string()
                        if (response?.code() == 400 && !errorBody.isNullOrBlank()) {
                            try {
                                val json = JSONObject(errorBody)
                                val errorMessage = json.optString("message")
                                if (errorMessage == "User does not exists") {
                                    showChatError(activity.getString(R.string.error_user_not_exists))
                                    return@launch
                                } else if (errorMessage == "You can not ban a moderator") {
                                    showChatError(activity.getString(R.string.error_cannot_ban_moderator))
                                    return@launch
                                } else if (errorMessage == "You can not ban the channel owner") {
                                    showChatError(activity.getString(R.string.error_cannot_ban_owner))
                                    return@launch
                                }
                            } catch (e: Exception) {
                                Log.e(TAG, "Error parsing mod action error", e)
                            }
                        }
                        showChatError("Error: ${response?.code() ?: "Unknown"}")
                    }
                } catch (e: Exception) {
                    Log.e(TAG, "Command error", e)
                    showChatError("Error: ${e.message}")
                } finally {
                    showCommandLoading(false)
                }
            }
            return
        }

        lifecycleScope.launch {
            showCommandLoading(true)
            try {
                val body = buildCommandBody(commandName, argument)
                if (body == null) {
                    Toast.makeText(activity, activity.getString(R.string.unknown_command, commandName), Toast.LENGTH_SHORT).show()
                    return@launch
                }
                
                val response = if (commandName == "clear") {
                    RetrofitClient.channelService.executeChatCommand(channelSlug, "Bearer $token", body)
                } else {
                    RetrofitClient.channelService.updateChatroomSettings(channelSlug, "Bearer $token", body)
                }
                
                if (response.isSuccessful) {
                    binding.chatInput.text?.clear()
                    binding.commandSuggestionsRecycler.visibility = View.GONE
                } else {
                    Toast.makeText(activity, activity.getString(R.string.command_failed), Toast.LENGTH_SHORT).show()
                }
            } catch (e: Exception) {
                Log.e(TAG, "Command execution error", e)
            } finally {
                showCommandLoading(false)
            }
        }
    }
    
    private fun buildCommandBody(commandName: String, argument: String?): okhttp3.RequestBody? {
         val json = JSONObject()
         return when (commandName) {
            "clear" -> json.put("command", "clear")
            "slow" -> json.put("slow_mode", true).put("message_interval", argument?.toIntOrNull() ?: 5)
            "slowoff" -> json.put("slow_mode", false)
            "subscribers" -> json.put("subscribers_mode", true)
            "subscribersoff" -> json.put("subscribers_mode", false)
            "followers" -> json.put("followers_mode", true).put("min_duration", argument?.toIntOrNull() ?: 0)
            "followersoff" -> json.put("followers_mode", false)
            "emoteonly" -> json.put("emotes_mode", true)
            "emoteonlyoff" -> json.put("emotes_mode", false)
            else -> return null
        }.toString().toRequestBody("application/json".toMediaType())
    }

    private fun toggleEmotePanel() {
        activity.toggleEmotePanel()
    }
    
    fun clearChatMessages() {
        val current = chatAdapter.currentList
        if (current.isNotEmpty()) {
            clearedMessages = current.toList()
            chatAdapter.clearMessages()
        }
    }
    
    fun setEmoteMap(map: Map<String, String>) {
         emoteNameToId = map
    }
    
    fun clearIncomingBuffer() {
        incomingMessageBuffer.clear()
        updateBufferCount(0)
    }
    
    fun reset() {
        isHistoryLoading = false
        hasMoreHistory = true
        lastRequestedCursor = null
        chatAdapter.clearMessages()
        clearedMessages = emptyList()
        incomingMessageBuffer.clear()
        activeChattersStore.clear()

        activity.chatDock.show(animate = false)
        binding.chatInput.text?.clear()
        binding.chatSendContainer.visibility = View.GONE
        binding.chatSendButton.visibility = View.GONE
        binding.chatSettingsButton.visibility = View.VISIBLE
        
        exitCelebrationMode()
        currentCelebration = null
        currentCelebrationSlug = null
        hideCelebration(defer = false)
        
        binding.chatErrorContainer.visibility = View.GONE
        
        binding.replyContainer.visibility = View.GONE
        chatStateManager.currentReplyMessageId = null
    }
    
    fun setVodMode(enabled: Boolean) {
        chatAdapter.isVodMode = enabled
        
        if (enabled) {
             // Room for the VOD controls after the last message (the dock's height comes on top).
             activity.chatDock.extraBottom = (50 * activity.resources.displayMetrics.density).toInt()
             binding.chatRecyclerView.clipToPadding = false
             
             binding.chatInputContainer.visibility = View.GONE
        } else {
             activity.chatDock.extraBottom = (8 * activity.resources.displayMetrics.density).toInt()
        }
    }

    fun setCurrentUserSender(sender: ChatSender?) {
        chatStateManager.currentUserSender = sender
        sender?.let {
            chatAdapter.setCurrentUser(it.username)
        }
    }
    
    fun setModeratorStatus(isMod: Boolean) {
        chatStateManager.setModeratorStatus(isMod)
    }
    private var missedMessagesCount = 0
    private var isHistoryLoading = false
    private var hasMoreHistory = true
    private var lastRequestedCursor: String? = null
    fun pauseChatUi() {
        if (isChatUiPaused) return
        isChatUiPaused = true
    }

    fun resumeChatUi() {
        if (!isChatUiPaused) return
        isChatUiPaused = false
        
        // Nothing was buffered while paused for low battery
        if (activity.isChatPausedForLowBattery) {
            startFlushing()
            return
        }
        
        flushBufferedMessagesOnResume()
        startFlushing()
    }

    private fun flushBufferedMessagesOnResume() {
        val messages = synchronized(incomingMessageBuffer) {
            val list = ArrayList(incomingMessageBuffer)
            incomingMessageBuffer.clear()
            list
        }
        
        if (messages.isEmpty()) return
        
        val toAdd = mutableListOf<ChatMessage>()
        
        if (missedMessagesCount > 0) {
            val oldestMsg = messages.firstOrNull()
            val cursor = oldestMsg?.let { (it.createdAt * 1000).toString() }
            
            val buttonMsg = ChatMessage(
                id = "load_missed_${System.currentTimeMillis()}",
                content = activity.getString(R.string.chat_load_missed_messages),
                sender = ChatSender(0, "", null, null),
                type = dev.xacnio.kciktv.shared.data.model.MessageType.LOAD_MISSED,
                messageRef = cursor, // Store cursor in messageRef
                createdAt = (oldestMsg?.createdAt ?: System.currentTimeMillis()) - 1
            )
            toAdd.add(buttonMsg)
            missedMessagesCount = 0
        }
        
        toAdd.addAll(messages)

        toAdd.forEach { msg ->
            if (msg.type == dev.xacnio.kciktv.shared.data.model.MessageType.CHAT) {
                activity.emoteComboManager.processMessage(msg.content)
                activity.floatingEmoteManager.processMessage(msg.content)
            }
        }
        
        activity.runOnUiThread {
            chatAdapter.addMessages(toAdd, onCommit = {
                handleMessageAdded()
                if (binding.chatRecyclerView.visibility != View.VISIBLE) {
                    binding.chatRecyclerView.visibility = View.VISIBLE
                }
                binding.emptyChatText.visibility = View.GONE
            })
        }
    }
    fun handleLoadMissedClick(buttonMessage: ChatMessage) {
        val cursor = buttonMessage.messageRef ?: return
        val channelId = activity.currentChannelId ?: chatStateManager.currentChatroomId ?: activity.currentChannel?.id?.toLongOrNull() ?: return
        
        lifecycleScope.launch {
            try {
                val result = repository.getChatHistory(channelId, cursor)
                result.onSuccess { history ->
                    val nextCursor = history.cursor
                    if (nextCursor != null && nextCursor != cursor) {
                        activity.runOnUiThread {
                            val oldestLoadedMsg = history.messages.minByOrNull { it.createdAt }
                            
                            val updatedButton = buttonMessage.copy(
                                content = activity.getString(R.string.chat_load_missed_messages_more),
                                messageRef = nextCursor,
                                createdAt = if (oldestLoadedMsg != null) oldestLoadedMsg.createdAt - 1 else buttonMessage.createdAt
                            )
                            
                            chatAdapter.removeMessage(buttonMessage.id)
                            
                            val toAdd = history.messages.toMutableList()
                            toAdd.add(updatedButton)
                            
                            chatAdapter.addMessages(toAdd, deduplicate = true, animate = false)
                        }
                    } else {
                        activity.runOnUiThread {
                            if (history.messages.isNotEmpty()) {
                                chatAdapter.addMessages(history.messages, deduplicate = true, animate = false)
                            }
                            chatAdapter.removeMessage(buttonMessage.id)
                        }
                    }
                }.onFailure { e ->
                    Log.e(TAG, "Failed to load missed messages", e)
                    activity.runOnUiThread {
                        Toast.makeText(activity, activity.getString(R.string.history_load_failed), Toast.LENGTH_SHORT).show()
                    }
                }
            } catch (e: Exception) {
                Log.e(TAG, "Error in handleLoadMissedClick", e)
            }
        }
    }

    fun handleLoadMissedDismiss(buttonMessage: ChatMessage) {
        activity.runOnUiThread {
            chatAdapter.removeMessage(buttonMessage.id)
        }
    }
    
    fun loadOlderChatHistory() {
        if (isHistoryLoading || !hasMoreHistory) return
        val channelId = activity.currentChannelId ?: chatStateManager.currentChatroomId ?: activity.currentChannel?.id?.toLongOrNull() ?: return
        
        val oldestMsg = chatAdapter.currentList.firstOrNull { 
            it.type == MessageType.CHAT || 
            it.type == MessageType.REWARD || 
            it.type == MessageType.CELEBRATION || 
            it.type == MessageType.GIFT
        } ?: return

        val fallbackCursor = (oldestMsg.createdAt * 1000).toString()
        val currentCursor = lastRequestedCursor ?: fallbackCursor

        isHistoryLoading = true
        
        lifecycleScope.launch {
            try {
                val result = repository.getChatHistory(channelId, currentCursor)
                result.onSuccess { history ->
                    lastRequestedCursor = history.cursor
                    val messages = history.messages
                    if (messages.isNotEmpty()) {
                        activity.runOnUiThread {
                            val layoutManager = binding.chatRecyclerView.layoutManager as? LinearLayoutManager
                            val firstVisiblePos = layoutManager?.findFirstVisibleItemPosition() ?: 0
                            val offset = layoutManager?.findViewByPosition(firstVisiblePos)?.top ?: 0
                            
                            val originalItemCount = chatAdapter.itemCount
                            chatAdapter.addMessages(messages, deduplicate = true, animate = false, onCommit = {
                                activity.runOnUiThread {
                                    val newItemCount = chatAdapter.itemCount
                                    val addedCount = newItemCount - originalItemCount
                                    if (addedCount > 0) {
                                        val newFirstVisiblePos = firstVisiblePos + addedCount
                                        layoutManager?.scrollToPositionWithOffset(newFirstVisiblePos, offset)
                                    }
                                }
                            })
                        }
                    } else {
                        hasMoreHistory = false
                    }
                }.onFailure { e ->
                    Log.e(TAG, "Failed to load older chat history", e)
                }
            } catch (e: Exception) {
                Log.e(TAG, "Error in loadOlderChatHistory", e)
            } finally {
                isHistoryLoading = false
            }
        }
    }

    fun handleIncomingMessage(message: ChatMessage) {
        // Before the paused/dropped paths below, so counts stay right while chat is hidden
        activeChattersStore.record(message)

        val isPip = if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.N)
            activity.isInPictureInPictureMode else false
        val isPaused = activity.miniPlayerManager.isMiniPlayerMode || isPip || isChatUiPaused

        if (isPaused) {
            // Paused for low battery: drop entirely, no buffering
            if (activity.isChatPausedForLowBattery) {
                return
            }
            
            synchronized(incomingMessageBuffer) {
                incomingMessageBuffer.add(message)
                if (incomingMessageBuffer.size > 200) {
                    incomingMessageBuffer.removeAt(0)
                    missedMessagesCount++
                }
            }
            updateBufferCount(incomingMessageBuffer.size)

            // UI paused (mini/PiP/background) but mentions still surface live; the later flush
            // dedups, so nothing notifies twice.
            if (detectAndRegisterMentions(listOf(message))) {
                activity.updateMentionsBadge()
            }
            return
        }

        incomingMessageBuffer.add(message)
        updateBufferCount(incomingMessageBuffer.size)
    }

    fun startFlushing() {
        mainHandler.removeCallbacks(flushMessagesRunnable)
        mainHandler.post(flushMessagesRunnable)
    }

    fun stopFlushing() {
        mainHandler.removeCallbacks(flushMessagesRunnable)
    }

    private val flushMessagesRunnable = object : Runnable {
        override fun run() {
            val isPip = if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.N)
                activity.isInPictureInPictureMode else false

            // No chat surface is visible and incoming messages are dropped, so stop the timer;
            // startFlushing() is called again on resume (onStart).
            if (activity.miniPlayerManager.isMiniPlayerMode || isPip || isChatUiPaused) {
                return
            }

            flushPendingMessages()
            updateBufferCount(incomingMessageBuffer.size)

            val baseInterval = prefs.chatRefreshRate
            // Under severe thermal pressure (THERMAL_STATUS_SEVERE+) flush less often to batch more per rebind.
            val thermalFloor = if (dev.xacnio.kciktv.shared.util.ThermalMonitor.level >= 2) 700L else 0L
            val interval = if (prefs.lowBatteryModeEnabled && prefs.batterySaverSlowTimers) 1500L
                else maxOf(baseInterval, thermalFloor)
            mainHandler.postDelayed(this, interval)
        }
    }

    /** Registers messages that mention or reply to the user and aren't in the Mentions tab yet (by id).
     *  Returns true if any were new. Shared by the live flush, background buffer and reconnect history. */
    fun detectAndRegisterMentions(messages: List<ChatMessage>): Boolean {
        val currentUser = prefs.username ?: return false
        var hasNew = false

        val nickRegex: Regex? = if (prefs.nickDetectionEnabled && currentUser.isNotBlank()) {
            try {
                // Underscores in the name may be typed as nothing or a space
                val parts = currentUser.split("_").map { Regex.escape(it) }
                val inner = if (parts.size > 1) parts.joinToString("(_| )?") else parts[0]
                Regex("(?i)(?<![\\w])$inner(?![\\w])")
            } catch (_: Exception) { null }
        } else null

        for (msg in messages) {
            if (msg.type != dev.xacnio.kciktv.shared.data.model.MessageType.CHAT) continue
            if (msg.sender.username.equals(currentUser, ignoreCase = true)) continue
            val isMention = msg.content.contains("@$currentUser", ignoreCase = true)
            // Only a reply to a message of ours received here; the quoted sender is the replier's claim
            val isReplyToMe = msg.isVerifiedReplyTo(currentUser)
            // Nick detection: bare username present in message (no @ required)
            val isNickMention = nickRegex != null && !isMention &&
                nickRegex.containsMatchIn(msg.content)
            if (isMention || isReplyToMe || isNickMention) {
                if (activity.mentionMessages.none { it.id == msg.id }) {
                    activity.mentionMessages.add(msg)
                    hasNew = true
                    activity.mentionsManager.onMentionAdded(msg)
                }
            }
        }
        return hasNew
    }

    fun flushPendingMessages() {
        val messages = synchronized(incomingMessageBuffer) {
            val list = ArrayList(incomingMessageBuffer)
            incomingMessageBuffer.clear()
            list
        }

        if (messages.isEmpty()) return

        val toAdd = ArrayList<ChatMessage>()
        val currentUser = prefs.username
        var anyUpdated = false

        messages.forEach { msg ->
            activity.emoteComboManager.processMessage(msg.content)
            activity.floatingEmoteManager.processMessage(msg.content)

            var handled = false
            // Own message echoed back by the server
            if (currentUser != null && msg.sender.username.equals(currentUser, ignoreCase = true)) {
                if (msg.createdAt > 0) {
                    chatStateManager.updateLastMessageSent(msg.createdAt)
                }
                // Try to confirm an existing pending message by content if ID matching failed earlier
                if (chatAdapter.confirmSentMessageByContent(msg)) {
                    handled = true
                    anyUpdated = true
                }
            }

            if (!handled) {
                toAdd.add(msg)
            }
        }

        // Register mentions (deduped). Anything already surfaced while buffered in the
        // background returns false here, so the badge/sound never fires twice.
        if (detectAndRegisterMentions(messages)) {
            activity.updateMentionsBadge()
        }
        
        if (toAdd.isNotEmpty()) {
            chatAdapter.addMessages(toAdd, onCommit = {
                handleMessageAdded()
                if (binding.chatRecyclerView.visibility != View.VISIBLE) {
                    binding.chatRecyclerView.visibility = View.VISIBLE
                }
                binding.emptyChatText.visibility = View.GONE
            })
        } else if (anyUpdated) {
            handleMessageAdded()
        }
    }

    fun loadChatHistory(channelId: Long) {
        isHistoryLoading = false
        hasMoreHistory = true
        lifecycleScope.launch {
            try {
                activity.runOnUiThread {
                    // Stay INVISIBLE so we can layout in background without glitching
                    chatAdapter.clearMessages()
                    binding.chatShimmer.root.visibility = View.VISIBLE
                    binding.chatRecyclerView.visibility = View.INVISIBLE
                    binding.emptyChatText.visibility = View.GONE
                }

                val result = repository.getChatHistory(channelId, null)
                result.onSuccess { history ->
                    val messages = history.messages

                    if (messages.isNotEmpty()) {
                        // Filled in once the player's opening animation is over (it would stutter it).
                        activity.runOnUiThread { dev.xacnio.kciktv.mobile.ui.player.PlayerTransition.whenIdle {
                            if (chatStateManager.currentUserSender == null) {
                                messages.findLast { it.sender.username == prefs.username }?.let {
                                    chatStateManager.currentUserSender = it.sender
                                }
                            }

                            // Submit messages while RV is still INVISIBLE to avoid flickering
                            chatAdapter.addMessages(messages, deduplicate = true, animate = false, onCommit = {
                                activity.runOnUiThread {
                                    binding.chatRecyclerView.post {
                                        scrollToBottom()
                                        binding.chatRecyclerView.postDelayed({
                                            binding.chatShimmer.root.visibility = View.GONE
                                            binding.chatRecyclerView.visibility = View.VISIBLE
                                            scrollToBottom()
                                        }, 50)
                                    }
                                }
                            })

                            // History seeds the chatter list too, not just live messages
                            activeChattersStore.recordAll(messages)

                            binding.chatJumpToBottom.visibility = View.GONE
                            binding.emptyChatText.visibility = View.GONE
                        } }
                    } else {
                        activity.runOnUiThread {
                            binding.chatShimmer.root.visibility = View.GONE
                            binding.emptyChatText.text = activity.getString(R.string.no_messages)
                            binding.emptyChatText.visibility = View.VISIBLE
                            binding.chatRecyclerView.visibility = View.VISIBLE
                        }
                    }

                    val pinnedMsg = history.pinnedMessage
                    if (pinnedMsg != null) {
                         val pinnedMessage = PinnedMessage(
                             id = pinnedMsg.id,
                             content = pinnedMsg.content,
                             sender = pinnedMsg.sender,
                             createdAt = pinnedMsg.createdAt
                         )
                         activity.overlayManager.handlePinnedMessageFromHistory(pinnedMessage)
                    } else {
                         activity.overlayManager.handlePinnedMessageFromHistory(null)
                    }
                }.onFailure { e ->
                    Log.e(TAG, "Failed loading history", e)
                    activity.runOnUiThread {
                        binding.chatShimmer.root.visibility = View.GONE
                        binding.emptyChatText.text = activity.getString(R.string.history_load_failed)
                        binding.emptyChatText.visibility = View.VISIBLE
                    }
                }
            } catch (e: Exception) {
                Log.e(TAG, "Error in loadChatHistory", e)
                activity.runOnUiThread {
                     binding.chatShimmer.root.visibility = View.GONE
                     binding.emptyChatText.text = activity.getString(R.string.history_load_failed)
                     binding.emptyChatText.visibility = View.VISIBLE
                }
            }
        }
    }

    /** After a Battery Saver re-subscribe: unlike [loadChatHistory], keeps current messages and appends
     *  the latest history below a "Load Missed Messages" button for the gap. */
    fun loadHistoryAfterReconnect(channelId: Long) {
        isHistoryLoading = false
        hasMoreHistory = true
        lastRequestedCursor = null
        lifecycleScope.launch {
            try {
                val result = repository.getChatHistory(channelId, null)
                result.onSuccess { history ->
                    val messages = history.messages
                    activity.runOnUiThread {
                        if (messages.isNotEmpty()) {
                            if (chatStateManager.currentUserSender == null) {
                                messages.findLast { it.sender.username == prefs.username }?.let {
                                    chatStateManager.currentUserSender = it.sender
                                }
                            }

                            val oldestNew = messages.minByOrNull { it.createdAt }
                            val cursor = oldestNew?.let { (it.createdAt * 1000).toString() }

                            // Sits just above the freshly loaded batch so the user can pull
                            // the gap left while chat was disconnected.
                            val buttonMsg = ChatMessage(
                                id = "load_missed_${System.currentTimeMillis()}",
                                content = activity.getString(R.string.chat_load_missed_messages),
                                sender = ChatSender(0, "", null, null),
                                type = MessageType.LOAD_MISSED,
                                messageRef = cursor,
                                createdAt = (oldestNew?.createdAt ?: System.currentTimeMillis()) - 1
                            )

                            // End marker: brackets the disconnected section. createdAt = now
                            // so it sorts below the (older) loaded history but above live messages.
                            val resumedDivider = ChatMessage(
                                id = "chat_resumed_${System.currentTimeMillis()}",
                                content = activity.getString(R.string.chat_resumed),
                                sender = ChatSender(0, "", null, null),
                                type = MessageType.DIVIDER,
                                createdAt = System.currentTimeMillis()
                            )

                            val toAdd = mutableListOf<ChatMessage>()
                            toAdd.add(buttonMsg)
                            toAdd.addAll(messages)
                            toAdd.add(resumedDivider)

                            messages.forEach { msg ->
                                if (msg.type == MessageType.CHAT) {
                                    activity.emoteComboManager.processMessage(msg.content)
                                    activity.floatingEmoteManager.processMessage(msg.content)
                                }
                            }
                            activeChattersStore.recordAll(messages)

                            chatAdapter.addMessages(toAdd, deduplicate = true, animate = false, onCommit = {
                                handleMessageAdded()
                                if (binding.chatRecyclerView.visibility != View.VISIBLE) {
                                    binding.chatRecyclerView.visibility = View.VISIBLE
                                }
                                binding.emptyChatText.visibility = View.GONE
                                binding.chatShimmer.root.visibility = View.GONE
                            })

                            // Mentions in the disconnected gap were never seen; surface them now.
                            if (detectAndRegisterMentions(messages)) {
                                activity.updateMentionsBadge()
                            }
                        }

                        val pinnedMsg = history.pinnedMessage
                        if (pinnedMsg != null) {
                            val pinnedMessage = PinnedMessage(
                                id = pinnedMsg.id,
                                content = pinnedMsg.content,
                                sender = pinnedMsg.sender,
                                createdAt = pinnedMsg.createdAt
                            )
                            activity.overlayManager.handlePinnedMessageFromHistory(pinnedMessage)
                        } else {
                            activity.overlayManager.handlePinnedMessageFromHistory(null)
                        }
                    }
                }.onFailure { e ->
                    Log.e(TAG, "Failed loading history after reconnect", e)
                }
            } catch (e: Exception) {
                Log.e(TAG, "Error in loadHistoryAfterReconnect", e)
            }
        }
    }
    private var pendingCelebrations: MutableList<ChannelCelebration> = mutableListOf()
    private var currentCelebration: ChannelCelebration? = null
    private var currentCelebrationSlug: String? = null
    private var celebrationAnimatorSet: android.animation.AnimatorSet? = null

    fun handleCelebrations(celebrations: List<ChannelCelebration>, slug: String) {
        pendingCelebrations.clear()
        pendingCelebrations.addAll(celebrations)
        currentCelebrationSlug = slug
        
        if (pendingCelebrations.isNotEmpty()) {
            showCelebration(pendingCelebrations[0])
        }
    }

    private fun showCelebration(celebration: ChannelCelebration) {
        currentCelebration = celebration
        val container = binding.celebrationContainer
        
        container.root.visibility = View.VISIBLE
        binding.chatInputCelebrationButton.visibility = View.GONE

        container.celebrationBannerUser.text = prefs.username
        
        if (celebration.type == "subscription_renewed") {
             container.celebrationBannerTitle.text = activity.getString(R.string.celebration_banner_sub_renew_title)
             val months = celebration.metadata?.months ?: 1
             container.celebrationBannerSubtitle.text = activity.getString(R.string.celebration_banner_sub_renew_duration, months)
        } else {
             container.celebrationBannerTitle.text = activity.getString(R.string.chat_celebration_generic_title)
             container.celebrationBannerSubtitle.text = ""
        }
        
        container.celebrationBannerIcon.rotation = 0f
        container.celebrationBannerIcon.scaleX = 0.9f
        container.celebrationBannerIcon.scaleY = 0.9f
        
        container.celebrationBannerIcon.clearAnimation()

        val rotationAnim = android.animation.ObjectAnimator.ofFloat(container.celebrationBannerIcon, "rotation", -15f, 15f).apply {
            duration = 800
            repeatCount = android.animation.ObjectAnimator.INFINITE
            repeatMode = android.animation.ObjectAnimator.REVERSE
            interpolator = android.view.animation.AccelerateDecelerateInterpolator()
        }
        
        val scaleXAnim = android.animation.ObjectAnimator.ofFloat(container.celebrationBannerIcon, "scaleX", 0.9f, 1.1f).apply {
            duration = 600
            repeatCount = android.animation.ObjectAnimator.INFINITE
            repeatMode = android.animation.ObjectAnimator.REVERSE
            interpolator = android.view.animation.AccelerateDecelerateInterpolator()
        }

        val scaleYAnim = android.animation.ObjectAnimator.ofFloat(container.celebrationBannerIcon, "scaleY", 0.9f, 1.1f).apply {
            duration = 600
            repeatCount = android.animation.ObjectAnimator.INFINITE
            repeatMode = android.animation.ObjectAnimator.REVERSE
             interpolator = android.view.animation.AccelerateDecelerateInterpolator()
        }
        
        celebrationAnimatorSet?.cancel()
        val animatorSet = android.animation.AnimatorSet()
        animatorSet.playTogether(rotationAnim, scaleXAnim, scaleYAnim)
        celebrationAnimatorSet = animatorSet
        animatorSet.start()

        container.celebrationBannerShare.setOnClickListener {
             enterCelebrationMode(celebration)
        }
        
        container.celebrationBannerClose.setOnClickListener {
            // X defers (share later)
            hideCelebration(defer = true)
        }
    }
    
    fun hideCelebration(defer: Boolean = false) {
        celebrationAnimatorSet?.cancel()
        celebrationAnimatorSet = null
        binding.celebrationContainer.celebrationBannerIcon.clearAnimation()
        binding.celebrationContainer.root.visibility = View.GONE
        if (defer && currentCelebration != null) {
            binding.chatInputCelebrationButton.visibility = View.VISIBLE
        } else {
            binding.chatInputCelebrationButton.visibility = View.GONE
            currentCelebration = null
        }
    }

    private fun performCelebrationAction(id: String, action: String) {
        val chatroomId = chatStateManager.currentChatroomId ?: return
        val token = prefs.authToken ?: return
        
        lifecycleScope.launch {
            repository.performCelebrationAction(chatroomId, id, action, null, token)
            
            if (action == "consume" || action == "dismiss") {
                hideCelebration(defer = false)
            }
        }
    }

    private fun setupCelebrationListeners() {
        binding.chatInputCelebrationButton.setOnClickListener {
            currentCelebration?.let { showCelebration(it) }
        }
    }

    var isCelebrationMode = false

    private fun enterCelebrationMode(celebration: ChannelCelebration) {
        hideCelebration(defer = false)
        
        isCelebrationMode = true
        currentCelebration = celebration
        
        val ctxContainer = binding.celebrationContextContainer
        ctxContainer.root.visibility = View.VISIBLE
        
        updateSendButtonState()
        
        val channelName = currentCelebrationSlug ?: ""
        val months = celebration.metadata?.months ?: 1
        val formatted = activity.getString(R.string.celebration_context_info_sub, channelName, months)
        ctxContainer.celebrationContextInfo.text = formatted
        
        ctxContainer.celebrationContextClose.setOnClickListener {
            exitCelebrationMode()
        }
        
        binding.chatInput.requestFocus()
        try {
            val imm = activity.getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager
            imm.showSoftInput(binding.chatInput, InputMethodManager.SHOW_IMPLICIT)
        } catch(e:Exception){}
    }

    private fun exitCelebrationMode() {
        isCelebrationMode = false
        binding.celebrationContextContainer.root.visibility = View.GONE
        
        updateSendButtonState()
        
        if (currentCelebration != null) {
            hideCelebration(defer = true)
        }
    }
}
