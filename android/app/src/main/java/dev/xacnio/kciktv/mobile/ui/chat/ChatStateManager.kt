package dev.xacnio.kciktv.mobile.ui.chat

import android.content.Context
import android.os.Handler
import android.os.Looper
import android.util.Log
import android.widget.EditText
import androidx.lifecycle.LifecycleCoroutineScope
import dev.xacnio.kciktv.shared.data.model.ChatMessage
import dev.xacnio.kciktv.shared.data.model.ChatSender
import dev.xacnio.kciktv.shared.data.model.ChatroomInfo
import dev.xacnio.kciktv.shared.data.model.PollData
import dev.xacnio.kciktv.shared.data.model.PinnedGift
import dev.xacnio.kciktv.shared.data.prefs.AppPreferences
import dev.xacnio.kciktv.shared.ui.adapter.ChatAdapter
import kotlinx.coroutines.Job
import java.util.regex.Pattern
import dev.xacnio.kciktv.mobile.MobilePlayerActivity

class ChatStateManager(
    private val context: Context,
    val prefs: AppPreferences
) {
    private val TAG = "ChatStateManager"
    
    var currentChatroomId: Long? = null
        private set
    var currentChatroom: ChatroomInfo? = null
        private set
    var chatSettings: dev.xacnio.kciktv.shared.data.model.ChatSettingsData? = null
    var currentUserSender: ChatSender? = null
    var currentChatErrorMessage: String? = null
    
    var lastMessageSentMillis: Long = 0
    private val mainHandler = Handler(Looper.getMainLooper())
    
    var isModeratorOrOwner = false
    var isChannelOwner = false
    var isBannedFromCurrentChannel = false
    var isCheckingBanStatus = false
    var isPermanentBan = false
    var timeoutExpirationMillis: Long = 0
    
    var isSubscribedToCurrentChannel = false
    var subscriberBadges: Map<Int, String> = emptyMap()
    
    var isFollowingCurrentChannel = false
    var followingSince: String? = null  // ISO date string
    
    var currentReplyMessageId: String? = null
    var currentReplyMessage: ChatMessage? = null
    
    private val sentMessageRefs = java.util.Collections.synchronizedList(mutableListOf<String>())
    
    var isEmoteConverting = false

    var currentPoll: PollData? = null
    var currentPrediction: dev.xacnio.kciktv.shared.data.model.PredictionData? = null
    var pinnedGifts = mutableListOf<PinnedGift>()
    
    var isPinnedMessageActive = false
    var isPinnedMessageExpanded = true
    var isPinnedMessageHiddenByManual = false
    var isPollExpanded = true
    var isPollHiddenManually = false
    var isPollCompleting = false
    var isPredictionExpanded = true
    var isPredictionHiddenManually = false
    var isPredictionCompleting = false
    var primaryOverlayItem: String = "pinned"
    var shownBallCount = 0
    var currentPredictionEndTime: Long = 0L
    var selectedOutcomeId: String? = null
    
    var onSlowModeCountdownUpdate: ((Int) -> Unit)? = null
    var onSlowModeFinished: (() -> Unit)? = null
    var onBanStatusChanged: ((Boolean, Boolean, Long) -> Unit)? = null
    
    private var slowModeCountdownRunnable: Runnable? = null
    private var timeoutCountdownRunnable: Runnable? = null
    
    fun updateChatroom(chatroom: ChatroomInfo) {
        currentChatroom = chatroom
        currentChatroomId = chatroom.id
    }
    
    fun resetForNewChannel() {
        currentChatroomId = null
        currentChatroom = null
        chatSettings = null
        currentUserSender = null
        isModeratorOrOwner = false
        isChannelOwner = false
        isBannedFromCurrentChannel = false
        isCheckingBanStatus = prefs.isLoggedIn
        isPermanentBan = false
        timeoutExpirationMillis = 0
        isSubscribedToCurrentChannel = false
        currentReplyMessageId = null
        currentReplyMessage = null
        sentMessageRefs.clear()
        stopSlowModeCountdown()
        stopTimeoutCountdown()
        currentPoll = null
        currentPrediction = null
        pinnedGifts.clear()
        isPinnedMessageActive = false
        isPinnedMessageExpanded = true
        isPinnedMessageHiddenByManual = false
        isPollExpanded = true
        isPollHiddenManually = false
        isPollCompleting = false
        isPredictionExpanded = true
        isPredictionHiddenManually = false
        isPredictionCompleting = false
        primaryOverlayItem = "pinned"
        shownBallCount = 0
        currentPredictionEndTime = 0L
        selectedOutcomeId = null
    }
    
    fun onMessageSent(messageRef: String?) {
        lastMessageSentMillis = System.currentTimeMillis()
        messageRef?.let { sentMessageRefs.add(it) }
        startSlowModeCountdown()
    }

    fun updateLastMessageSent(timestamp: Long) {
        lastMessageSentMillis = timestamp
        startSlowModeCountdown()
    }
    
    /** True if [messageRef] was sent from this device. */
    fun shouldConfirmSentMessage(messageRef: String?): Boolean {
        if (messageRef == null) return false
        return sentMessageRefs.contains(messageRef)
    }
    
    fun confirmSentMessage(messageRef: String) {
        sentMessageRefs.remove(messageRef)
    }
    
    fun startSlowModeCountdown() {
        stopSlowModeCountdown()
        
        slowModeCountdownRunnable = object : Runnable {
            override fun run() {
                val slowModeEnabled = currentChatroom?.slowMode == true
                val rawInterval = currentChatroom?.slowModeInterval ?: 0
                val interval = if (slowModeEnabled && rawInterval <= 0) 5000L else rawInterval * 1000L
                
                if (slowModeEnabled && !isModeratorOrOwner) {
                    val elapsed = System.currentTimeMillis() - lastMessageSentMillis
                    if (elapsed < interval) {
                        val remainingSeconds = (((interval - elapsed) / 1000) + 1).toInt()
                        onSlowModeCountdownUpdate?.invoke(remainingSeconds)
                        mainHandler.postDelayed(this, 1000)
                        return
                    }
                }
                onSlowModeFinished?.invoke()
            }
        }
        
        mainHandler.post(slowModeCountdownRunnable!!)
    }
    
    fun stopSlowModeCountdown() {
        slowModeCountdownRunnable?.let { mainHandler.removeCallbacks(it) }
        slowModeCountdownRunnable = null
    }
    
    fun startTimeoutCountdown() {
        stopTimeoutCountdown()
        
        timeoutCountdownRunnable = object : Runnable {
            override fun run() {
                if (isBannedFromCurrentChannel && !isPermanentBan && timeoutExpirationMillis > System.currentTimeMillis()) {
                    mainHandler.postDelayed(this, 1000)
                } else if (isBannedFromCurrentChannel && !isPermanentBan && timeoutExpirationMillis <= System.currentTimeMillis() && timeoutExpirationMillis > 0) {
                    isBannedFromCurrentChannel = false
                    onBanStatusChanged?.invoke(false, false, 0)
                }
            }
        }
        
        mainHandler.post(timeoutCountdownRunnable!!)
    }
    
    fun stopTimeoutCountdown() {
        timeoutCountdownRunnable?.let { mainHandler.removeCallbacks(it) }
        timeoutCountdownRunnable = null
    }
    
    /** Remaining timeout as HH:MM:SS. */
    fun getFormattedTimeoutRemaining(): String? {
        if (!isBannedFromCurrentChannel || isPermanentBan) return null
        
        val remaining = timeoutExpirationMillis - System.currentTimeMillis()
        if (remaining <= 0) return null
        
        val seconds = (remaining / 1000) % 60
        val minutes = (remaining / (1000 * 60)) % 60
        val hours = (remaining / (1000 * 60 * 60))
        
        return String.format(java.util.Locale.US, "%02d:%02d:%02d", hours, minutes, seconds)
    }
    
    fun isUserLockedByChatMode(): Boolean {
        if (!prefs.isLoggedIn) return true
        if (isBannedFromCurrentChannel) return true
        if (isCheckingBanStatus) return true
        
        val chatroom = currentChatroom ?: return false
        
        if (chatroom.subscribersMode == true && !isSubscribedToCurrentChannel && !isModeratorOrOwner) {
            return true
        }
        
        if (chatroom.followersMode == true) {
            // TODO: check follow status and duration
        }
        
        return false
    }
    
    fun isSlowModeActive(): Boolean {
        val slowModeEnabled = currentChatroom?.slowMode == true
        if (!slowModeEnabled || isModeratorOrOwner) return false
        
        val rawInterval = currentChatroom?.slowModeInterval ?: 0
        val interval = if (rawInterval <= 0) 5000L else rawInterval * 1000L
        val elapsed = System.currentTimeMillis() - lastMessageSentMillis
        
        return elapsed < interval
    }
    
    fun setBanStatus(isBanned: Boolean, isPermanent: Boolean, expiresAtMillis: Long) {
        isBannedFromCurrentChannel = isBanned
        isPermanentBan = isPermanent
        timeoutExpirationMillis = expiresAtMillis
        
        if (isBanned && !isPermanent && expiresAtMillis > System.currentTimeMillis()) {
            startTimeoutCountdown()
        }
        
        onBanStatusChanged?.invoke(isBanned, isPermanent, expiresAtMillis)
    }

    fun setModeratorStatus(isMod: Boolean) {
        isModeratorOrOwner = isMod
    }
    
    fun cleanup() {
        stopSlowModeCountdown()
        stopTimeoutCountdown()
        mainHandler.removeCallbacksAndMessages(null)
    }
}
