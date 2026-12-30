package dev.xacnio.kciktv.shared.data.chat

import android.content.Context
import android.os.Handler
import android.os.Looper
import android.util.Log
import com.google.gson.Gson
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.shared.data.model.ChatBadge
import dev.xacnio.kciktv.shared.data.model.ChatMessage
import dev.xacnio.kciktv.shared.data.model.ChatSender
import dev.xacnio.kciktv.shared.data.model.PusherChatEvent
import dev.xacnio.kciktv.shared.data.model.PusherEvent
import dev.xacnio.kciktv.shared.data.prefs.AppPreferences
import dev.xacnio.kciktv.shared.util.TimeUtils
import uniffi.kciktv_mobile.ChatSocket
import uniffi.kciktv_mobile.ChatSocketListener
import java.lang.ref.WeakReference

/** Chat socket run by the Rust core; message/event/resubscribe callbacks come on the socket thread in order, connection callbacks on main. */
class KcikChatWebSocket(
    private val context: Context,
    private val onMessageReceived: (ChatMessage) -> Unit,
    private val onEventReceived: (String, String) -> Unit = { _, _ -> },
    private val onConnectionStateChanged: (Boolean) -> Unit,
    private val onReconnecting: ((current: Int, max: Int) -> Unit)? = null,
    private val onMaxRetriesReached: (() -> Unit)? = null
) {
    companion object {
        private const val TAG = "KcikChatWebSocket"

        /** A ChatMessageEvent's data as a chat message (also read by the Chats hub). */
        internal fun parseChatMessage(event: PusherChatEvent): ChatMessage? {
            val sender = event.sender ?: return null
            val content = event.content?.replace(Regex("[\\r\\n]+"), " ") ?: return null
            val id = event.id ?: return null

            val messageRef = event.metadata?.messageRef

            val metadata = event.metadata?.let { meta ->
                if (meta.originalSender != null || meta.originalMessage != null) {
                    dev.xacnio.kciktv.shared.data.model.ChatMetadata(
                        originalSender = meta.originalSender?.let { s ->
                            ChatSender(
                                id = s.id ?: 0,
                                username = s.username ?: "Unknown",
                                color = s.identity?.color,
                                badges = s.identity?.badges?.mapNotNull { badge ->
                                    badge.type?.let { type ->
                                        ChatBadge(type = type, text = badge.text, count = badge.count)
                                    }
                                },
                                badgesV2 = s.identity?.badgesV2,
                                profilePicture = s.profilePicture
                            )
                        },
                        originalMessageContent = meta.originalMessage?.content?.replace(Regex("[\\r\\n]+"), " "),
                        originalMessageId = meta.originalMessage?.id
                    )
                } else null
            }

            val typeValue = event.type ?: ""
            val messageType = when (typeValue) {
                "celebration" -> dev.xacnio.kciktv.shared.data.model.MessageType.CELEBRATION
                "gifted_sub", "sub_gift" -> dev.xacnio.kciktv.shared.data.model.MessageType.CELEBRATION
                else -> dev.xacnio.kciktv.shared.data.model.MessageType.CHAT
            }

            return ChatMessage(
                id = id,
                content = content,
                sender = ChatSender(
                    id = sender.id ?: 0,
                    username = sender.username ?: "Unknown",
                    color = sender.identity?.color,
                    badges = sender.identity?.badges?.mapNotNull { badge ->
                        badge.type?.let { type ->
                            ChatBadge(type = type, text = badge.text, count = badge.count)
                        }
                    },
                    badgesV2 = sender.identity?.badgesV2,
                    profilePicture = sender.profilePicture
                ),
                messageRef = messageRef,
                metadata = metadata,
                type = messageType,
                celebrationData = event.metadata?.celebration
            )
        }
    }

    private val gson = Gson()
    private val prefs = AppPreferences(context)
    private val handler = Handler(Looper.getMainLooper())

    // The listener holds this weakly; once unreachable the Rust object is freed, closing the socket.
    private val socket = ChatSocket(Listener(WeakReference(this)))

    // One-shot; used by low-battery resume.
    @Volatile var onChatResubscribed: (() -> Unit)? = null

    /** Hands the session to the socket (it reads it on connect and private subscriptions). */
    private fun syncSession() {
        socket.setSession(prefs.authToken?.takeIf { it.isNotBlank() }, prefs.userId)
    }

    private class Listener(private val owner: WeakReference<KcikChatWebSocket>) : ChatSocketListener {
        override fun onConnected() {
            val o = owner.get() ?: return
            o.handler.post { o.onConnectionStateChanged(true) }
        }

        override fun onDisconnected(reason: String) {
            val o = owner.get() ?: return
            Log.d(TAG, "Connection down: $reason")
            o.handler.post { o.onConnectionStateChanged(false) }
        }

        override fun onReconnecting(attempt: Int, maxAttempts: Int) {
            val o = owner.get() ?: return
            o.handler.post { o.onReconnecting?.invoke(attempt, maxAttempts) }
        }

        override fun onMaxRetriesReached() {
            val o = owner.get() ?: return
            o.handler.post { o.onMaxRetriesReached?.invoke() }
        }

        override fun onSubscribed(channel: String) {
            val o = owner.get() ?: return
            Log.d(TAG, "Subscription succeeded to channel: $channel")
            if (channel.endsWith(".v2")) {
                o.onChatResubscribed?.let { cb ->
                    o.onChatResubscribed = null
                    cb()
                }
            }
        }

        override fun onEvent(event: String, channel: String?, data: String?) {
            owner.get()?.dispatchEvent(PusherEvent(event, data, channel))
        }
    }

    fun connect() {
        syncSession()
        socket.connect()
    }

    /** Resets retry counters and connects immediately. */
    fun manualReconnect() {
        syncSession()
        socket.manualReconnect()
    }

    fun subscribeToChat(chatroomId: Long) {
        socket.subscribeToChat(chatroomId)
        Log.d(TAG, "Requested subscription to chatroom: $chatroomId (v2, meta, and reward)")
    }

    fun subscribeToChannelEvents(channelId: Long) {
        socket.subscribeToChannelEvents(channelId)
        Log.d(TAG, "Requested subscription to channel events: $channelId (dot and underscore)")
    }

    fun subscribeToPredictions(channelId: Long) {
        socket.subscribeToPredictions(channelId)
        Log.d(TAG, "Requested subscription to predictions: $channelId")
    }

    /** Requires login; the token is fetched internally. */
    fun subscribeToPrivateChatroom(chatroomId: Long) {
        syncSession()
        socket.subscribeToPrivateChatroom(chatroomId)
        Log.d(TAG, "Requested subscription to private-chatroom: $chatroomId")
    }

    /** Requires login. */
    fun subscribeToChannelPoints(userId: Long) {
        syncSession()
        socket.subscribeToChannelPoints(userId)
        Log.d(TAG, "Requested subscription to channel points: $userId")
    }

    /** For LivestreamUpdated events; requires login. */
    fun subscribeToLivestream(livestreamId: Long) {
        socket.subscribeToLivestream(livestreamId)
        Log.d(TAG, "Requested subscription to private-livestream: $livestreamId")
    }

    fun subscribeToTvSetup(uuid: String) {
        socket.subscribeToTvSetup(uuid)
        Log.d(TAG, "Requested subscription to tv-setup: $uuid")
    }

    fun unsubscribeFromTvSetup(uuid: String) = socket.unsubscribeFromTvSetup(uuid)

    fun unsubscribeFromOnlyChat() = socket.unsubscribeFromOnlyChat()

    fun subscribeToOnlyChat() = socket.subscribeToOnlyChat()

    fun unsubscribeFromChat() = socket.unsubscribeFromChat()

    fun unsubscribeFromChannelEvents() = socket.unsubscribeFromChannelEvents()

    /** Disables auto-reconnect. */
    fun disconnect() = socket.disconnect()

    /** [event] is named without `App\\Events\\`; the core already drops Kick's duplicate and undecodable events. */
    private fun dispatchEvent(event: PusherEvent) {
        val eventName = event.event
        if (eventName != "ChatMessageEvent") {
            Log.d(TAG, "WS Msg: $eventName Data: ${event.data}")
        }

        try {
            when (eventName) {
                "ChatMessageEvent" -> {
                    event.data?.let { dataString ->
                        val chatEvent = gson.fromJson(dataString, PusherChatEvent::class.java)
                        parseChatMessage(chatEvent)?.let { message ->
                            onMessageReceived(message)
                        }
                    }
                }
                "ChatroomUpdatedEvent" -> {
                    event.data?.let { dataString ->
                        onEventReceived("App\\Events\\ChatroomUpdatedEvent", dataString)
                    }
                }
                "SubscribersModeActivated", "SubscribersModeDeactivated",
                "EmotesModeActivated", "EmotesModeDeactivated",
                "FollowersModeActivated", "FollowersModeDeactivated",
                "SlowModeActivated", "SlowModeDeactivated",
                "PredictionCreated", "PredictionUpdated" -> {
                    event.data?.let { dataString ->
                        onEventReceived(eventName, dataString)
                    }
                }
                "PinnedMessageCreatedEvent", "PinnedMessageDeletedEvent",
                "PollUpdateEvent", "PollDeleteEvent", "StreamerIsLive" -> {
                    event.data?.let { dataString ->
                        onEventReceived("App\\Events\\$eventName", dataString)
                    }
                }
                "MessageDeletedEvent" -> {
                    event.data?.let { dataString ->
                        onEventReceived("App\\Events\\MessageDeletedEvent", dataString)
                    }
                }
                "ChatroomClearEvent" -> {
                    event.data?.let { dataString ->
                        onEventReceived("App\\Events\\ChatroomClearEvent", dataString)
                    }
                }
                "UserBannedEvent" -> {
                    event.data?.let { dataString ->
                        try {
                            val banData = gson.fromJson(dataString, dev.xacnio.kciktv.shared.data.model.UserBannedEventData::class.java)
                            val user = banData.user?.username ?: "Unknown"
                            val moderator = banData.bannedBy?.username ?: "Moderator"

                            val typeText = if (banData.permanent == true) {
                                context.getString(R.string.chat_status_slow_mode_on)
                                // Permanent bans use chat_user_banned_permanently, which takes no duration.
                                ""
                            } else {
                                TimeUtils.formatDuration(context, (banData.duration ?: 0))
                            }

                            val content = if (banData.permanent == true) {
                                context.getString(R.string.chat_user_banned_permanently, user, moderator)
                            } else {
                                context.getString(R.string.chat_user_banned, user, moderator, typeText)
                            }

                            val systemMessage = ChatMessage(
                                id = "ban_${banData.id ?: System.currentTimeMillis()}",
                                content = content,
                                sender = ChatSender(0, context.getString(R.string.chat_system_username), null, null),
                                type = dev.xacnio.kciktv.shared.data.model.MessageType.SYSTEM,
                                iconResId = if (banData.permanent == true) R.drawable.ic_block else R.drawable.ic_hourglass,
                                targetUsername = user,
                                moderatorUsername = moderator
                            )
                            onMessageReceived(systemMessage)
                            onEventReceived("App\\Events\\UserBannedEvent", dataString)
                        } catch (e: Exception) {
                            Log.e(TAG, "Error parsing UserBannedEvent", e)
                        }
                    }
                }
                "UserUnbannedEvent" -> {
                    event.data?.let { dataString ->
                        try {
                            val unbanData = gson.fromJson(dataString, dev.xacnio.kciktv.shared.data.model.UserUnbannedEventData::class.java)
                            val user = unbanData.user?.username ?: "Unknown"
                            val moderator = unbanData.unbannedBy?.username ?: "Moderator"
                            val content = context.getString(R.string.chat_user_unbanned, user, moderator)

                            val systemMessage = ChatMessage(
                                id = "unban_${unbanData.id ?: System.currentTimeMillis()}",
                                content = content,
                                sender = ChatSender(0, context.getString(R.string.chat_system_username), null, null),
                                type = dev.xacnio.kciktv.shared.data.model.MessageType.SYSTEM,
                                iconResId = R.drawable.ic_check,
                                targetUsername = user,
                                moderatorUsername = moderator
                            )
                            onMessageReceived(systemMessage)
                            onEventReceived("App\\Events\\UserUnbannedEvent", dataString)
                        } catch (e: Exception) {
                            Log.e(TAG, "Error parsing UserUnbannedEvent", e)
                        }
                    }
                }
                "RewardRedeemedEvent" -> {
                    Log.d(TAG, "Reward Redeemed: ${event.data}")
                    event.data?.let { dataString ->
                        try {
                            val rewardData = gson.fromJson(dataString, dev.xacnio.kciktv.shared.data.model.RewardRedeemedEventData::class.java)

                            val chatMessage = ChatMessage(
                                id = "reward_${System.currentTimeMillis()}",
                                content = rewardData.userInput ?: "",
                                sender = ChatSender(
                                    id = rewardData.userId ?: 0,
                                    username = rewardData.username ?: "Unknown",
                                    color = rewardData.rewardBackgroundColor,
                                    badges = emptyList()
                                ),
                                type = dev.xacnio.kciktv.shared.data.model.MessageType.REWARD,
                                rewardData = rewardData
                            )
                            onMessageReceived(chatMessage)
                            onEventReceived("RewardRedeemedEvent", dataString)
                        } catch (e: Exception) {
                            Log.e(TAG, "Error parsing RewardRedeemedEvent", e)
                        }
                    }
                }
                "KicksGifted" -> {
                    Log.d(TAG, "Kicks Gifted: ${event.data}")
                    event.data?.let { dataString ->
                         try {
                             gson.fromJson(dataString, dev.xacnio.kciktv.shared.data.model.KicksGiftedEventData::class.java)


                             onEventReceived("KicksGifted", dataString)
                         } catch (e: Exception) {
                             Log.e(TAG, "Error parsing KicksGifted", e)
                         }
                    }
                }
                "GiftedSubscriptionsEvent" -> {
                    Log.d(TAG, "Gifted Subscriptions: ${event.data}")
                    event.data?.let { dataString ->
                        try {
                            val giftData = gson.fromJson(dataString, dev.xacnio.kciktv.shared.data.model.GiftedSubscriptionsEventData::class.java)
                            val gifter = giftData.gifterUsername ?: "An Anonymous Gifter"
                            val total = giftData.giftedUsernames?.size ?: 0
                            val gifterTotal = giftData.gifterTotal ?: total

                            val mainContent = if (total > 1) {
                                context.getString(R.string.chat_gifted_subs_plural, gifter, total, gifterTotal)
                            } else {
                                context.getString(R.string.chat_gifted_sub_single, gifter, gifterTotal)
                            }

                            val mainMessage = ChatMessage(
                                id = "gift_main_${System.currentTimeMillis()}",
                                content = mainContent,
                                sender = ChatSender(0, context.getString(R.string.chat_system_username), null, null),
                                type = dev.xacnio.kciktv.shared.data.model.MessageType.SYSTEM,
                                iconResId = R.drawable.ic_gift
                            )
                            onMessageReceived(mainMessage)

                            giftData.giftedUsernames?.forEachIndexed { index, recipient ->
                                val individualContent = context.getString(R.string.chat_gifted_sub_individual, gifter, recipient)
                                val individualMessage = ChatMessage(
                                    id = "gift_indiv_${System.currentTimeMillis()}_$index",
                                    content = individualContent,
                                    sender = ChatSender(0, context.getString(R.string.chat_system_username), null, null),
                                    type = dev.xacnio.kciktv.shared.data.model.MessageType.SYSTEM,
                                    iconResId = R.drawable.ic_heart
                                )
                                onMessageReceived(individualMessage)
                            }

                            onEventReceived("GiftedSubscriptionsEvent", dataString)
                        } catch (e: Exception) {
                            Log.e(TAG, "Error parsing GiftedSubscriptionsEvent", e)
                        }
                    }
                }
                "PointsUpdated" -> {
                    Log.d(TAG, "Points Updated Event: ${event.data}")
                    event.data?.let { dataString ->
                        onEventReceived("PointsUpdated", dataString)
                    }
                }
                "StreamHostedEvent" -> {
                    // Sent on chatrooms.<id> when another channel hosts this stream.
                    Log.d(TAG, "Stream Hosted Event: ${event.data}")
                    event.data?.let { dataString ->
                        try {
                            val obj = com.google.gson.JsonParser.parseString(dataString).asJsonObject
                            val userObj = obj.getAsJsonObject("user")
                            val messageObj = obj.getAsJsonObject("message")
                            val hostUsername = userObj?.get("username")?.asString ?: return@let
                            val viewers = messageObj?.get("numberOfViewers")?.takeIf { !it.isJsonNull }?.asInt ?: 0
                            val msgId = messageObj?.get("id")?.takeIf { !it.isJsonNull }?.asString
                                ?: "host_${System.currentTimeMillis()}"

                            val content = if (viewers > 0) {
                                context.getString(R.string.chat_stream_hosted, hostUsername, viewers)
                            } else {
                                context.getString(R.string.chat_stream_hosted_no_count, hostUsername)
                            }

                            val systemMessage = ChatMessage(
                                id = "host_$msgId",
                                content = content,
                                sender = ChatSender(0, context.getString(R.string.chat_system_username), null, null),
                                type = dev.xacnio.kciktv.shared.data.model.MessageType.SYSTEM,
                                iconResId = R.drawable.ic_tv
                            )
                            onMessageReceived(systemMessage)
                            onEventReceived("App\\Events\\StreamHostedEvent", dataString)
                        } catch (e: Exception) {
                            Log.e(TAG, "Error parsing StreamHostedEvent", e)
                        }
                    }
                }
                "SubscriptionEvent" -> {
                    // Sent on chatrooms.<id>.v2 for new subs and renewals; the months count tells them apart.
                    Log.d(TAG, "Subscription Event: ${event.data}")
                    event.data?.let { dataString ->
                        try {
                            val obj = com.google.gson.JsonParser.parseString(dataString).asJsonObject
                            val username = obj.get("username")?.takeIf { !it.isJsonNull }?.asString ?: return@let
                            val months = obj.get("months")?.takeIf { !it.isJsonNull }?.asInt ?: 1

                            val content = if (months <= 1) {
                                context.getString(R.string.chat_subscribed_new, username)
                            } else {
                                context.getString(R.string.chat_subscribed_resub, username, months)
                            }

                            val systemMessage = ChatMessage(
                                id = "sub_${username}_${System.currentTimeMillis()}",
                                content = content,
                                sender = ChatSender(0, context.getString(R.string.chat_system_username), null, null),
                                type = dev.xacnio.kciktv.shared.data.model.MessageType.SYSTEM,
                                iconResId = R.drawable.ic_star
                            )
                            onMessageReceived(systemMessage)
                            onEventReceived("App\\Events\\SubscriptionEvent", dataString)
                        } catch (e: Exception) {
                            Log.e(TAG, "Error parsing SubscriptionEvent", e)
                        }
                    }
                }
                "LivestreamUpdated" -> {
                    event.data?.let { dataString ->
                        onEventReceived("App\\Events\\LivestreamUpdated", dataString)
                    }
                }
                "SetupTvEvent" -> {
                    event.data?.let { dataString ->
                        onEventReceived("App\\Events\\SetupTvEvent", dataString)
                    }
                }
                else -> Log.d(TAG, "Unhandled event: $eventName on channel ${event.channel}")
            }
        } catch (e: Exception) {
            Log.e(TAG, "Error handling event $eventName: ${e.message}")
        }
    }

    fun isConnected(): Boolean = socket.isConnected()
}
