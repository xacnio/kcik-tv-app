package dev.xacnio.kciktv.shared.chats

import android.Manifest
import android.app.Activity
import android.app.Application
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import com.google.gson.Gson
import com.google.gson.reflect.TypeToken
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.shared.data.chat.KcikChatWebSocket
import dev.xacnio.kciktv.shared.data.model.ChatMessage
import dev.xacnio.kciktv.shared.data.model.MessageType
import dev.xacnio.kciktv.shared.data.model.PusherChatEvent
import dev.xacnio.kciktv.shared.data.prefs.AppPreferences
import dev.xacnio.kciktv.shared.data.repository.ChannelRepository
import dev.xacnio.kciktv.shared.util.MentionStore
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import uniffi.kciktv_mobile.ChatSocket
import uniffi.kciktv_mobile.ChatSocketListener
import java.util.concurrent.CopyOnWriteArrayList
import dev.xacnio.kciktv.shared.data.chat.isVerifiedReplyTo

/** The Chats tab: chats followed without their stream, over one socket that also carries the go-live feed.
 *  The desktop's chats.rs. Only the channel list is persisted; messages live in memory. */
object ChatsHub {
    private const val TAG = "ChatsHub"
    private const val STORE = "kciktv_chats"
    private const val KEY_ROOMS = "rooms"
    /** Out of sight this long without background mode: the socket is let go. */
    private const val LET_GO_AFTER_MS = 45_000L
    /** The list is drawn again at most this often while messages pour in. */
    private const val REDRAW_EVERY_MS = 700L
    /** A channel that drops and comes back within this time is not announced again. */
    private const val QUIET_FOR_MS = 30 * 60_000L
    /** How long a channel's bell is trusted before it is asked again. */
    private const val BELL_FOR_MS = 15 * 60_000L

    const val MENTION_CHANNEL_ID = "kciktv_mentions"
    const val GO_LIVE_CHANNEL_ID = "kciktv_golive"

    /** Intent extras MobilePlayerActivity reads: open a chat (chat only) / a channel's stream. */
    const val EXTRA_OPEN_CHAT_SLUG = "open_chat_slug"
    const val EXTRA_OPEN_CHANNEL_SLUG = "open_channel_slug"

    data class Room(
        val slug: String,
        val name: String,
        val avatar: String? = null,
        val channelId: Long = 0,
        val chatroomId: Long = 0,
        val verified: Boolean = false,
    )

    /** The newest message of a chat, as the list shows it ([text] keeps its `[emote:id:name]` tags). */
    data class Last(val name: String, val text: String, val time: Long, val mine: Boolean)

    /** A chat open on its own screen: its messages as they come, and Kick's deletions. */
    class RoomFeed(
        val onMessage: (ChatMessage) -> Unit,
        val onDeleted: (messageId: String) -> Unit = {},
        val onUserCleared: (username: String) -> Unit = {},
    )

    data class Glance(val last: Last?, val unread: Int, val mentions: Int)

    private class Live {
        var last: Last? = null
        var unread = 0
        var mentions = 0
    }

    private val gson = Gson()
    private val main = Handler(Looper.getMainLooper())
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val lock = Any()

    private lateinit var app: Context
    private lateinit var prefs: AppPreferences
    private var rooms: List<Room> = emptyList()
    private val live = HashMap<Long, Live>()
    /** The chat on screen in chat-only mode (read as it comes). */
    @Volatile private var openChatroom: Long? = null
    /** The chatroom the player has open: its own chat panel handles its mentions. */
    @Volatile private var playerChatroom: Long? = null

    private var started = 0
    val inSight: Boolean get() = started > 0

    private var socket: ChatSocket? = null
    private var socketListener: Listener? = null
    private val watched = HashSet<Long>()
    private var feedFor = 0L
    private var sessionKey: String? = null

    private val listeners = CopyOnWriteArrayList<() -> Unit>()
    private val feeds = java.util.concurrent.ConcurrentHashMap<Long, RoomFeed>()
    private var redrawPosted = false
    private var lastRedraw = 0L

    private val announced = HashMap<String, Long>()
    private val bells = HashMap<String, Pair<Boolean, Long>>()

    private val letGo = Runnable { reconcile() }

    /** The socket used up its own retries (1–2 minutes without a connection): it is started again from here. */
    @Volatile private var gaveUp = false
    /** After giving up with a network up (Kick itself unreachable): another try this much later. */
    private const val RETRY_AFTER_GIVING_UP_MS = 60_000L
    private val retry = Runnable { retryNow() }

    /** Once, from the app's first activity. */
    fun init(context: Context) {
        if (::app.isInitialized) return
        app = context.applicationContext
        prefs = AppPreferences(app)
        rooms = loadRooms()
        (app as? Application)?.registerActivityLifecycleCallbacks(object : Application.ActivityLifecycleCallbacks {
            override fun onActivityStarted(activity: Activity) {
                started++
                main.removeCallbacks(letGo)
                if (started == 1) reconcile()
            }
            override fun onActivityStopped(activity: Activity) {
                started = (started - 1).coerceAtLeast(0)
                if (started == 0) {
                    main.removeCallbacks(letGo)
                    main.postDelayed(letGo, LET_GO_AFTER_MS)
                }
            }
            override fun onActivityCreated(activity: Activity, savedInstanceState: Bundle?) {}
            override fun onActivityResumed(activity: Activity) {}
            override fun onActivityPaused(activity: Activity) {}
            override fun onActivitySaveInstanceState(activity: Activity, outState: Bundle) {}
            override fun onActivityDestroyed(activity: Activity) {}
        })
        watchNetwork()
        reconcile()
    }

    /** The internet came back (or moved to another network): a socket that isn't connected connects now. */
    private fun watchNetwork() {
        val cm = app.getSystemService(Context.CONNECTIVITY_SERVICE) as? android.net.ConnectivityManager ?: return
        val request = android.net.NetworkRequest.Builder()
            .addCapability(android.net.NetworkCapabilities.NET_CAPABILITY_INTERNET)
            .build()
        runCatching {
            cm.registerNetworkCallback(request, object : android.net.ConnectivityManager.NetworkCallback() {
                override fun onAvailable(network: android.net.Network) {
                    // A moment for the new network's DNS and routes to settle.
                    main.removeCallbacks(retry)
                    main.postDelayed(retry, 1_500)
                }
            })
        }
    }

    private fun networkUp(): Boolean {
        val cm = app.getSystemService(Context.CONNECTIVITY_SERVICE) as? android.net.ConnectivityManager ?: return true
        val caps = cm.getNetworkCapabilities(cm.activeNetwork ?: return false) ?: return false
        return caps.hasCapability(android.net.NetworkCapabilities.NET_CAPABILITY_INTERNET)
    }

    /** Connects a socket that is down now, its retry count reset (on the main thread). */
    private fun retryNow() {
        val s = socket ?: return
        if (s.isConnected()) return
        Log.d(TAG, "reconnecting")
        gaveUp = false
        s.setSession(prefs.authToken?.takeIf { it.isNotBlank() }, prefs.userId)
        s.manualReconnect()
    }

    private val ready get() = ::app.isInitialized

    fun rooms(): List<Room> = synchronized(lock) { rooms }

    fun contains(slug: String): Boolean = synchronized(lock) { rooms.any { it.slug.equals(slug, true) } }

    fun glance(chatroomId: Long): Glance = synchronized(lock) {
        live[chatroomId]?.let { Glance(it.last, it.unread, it.mentions) } ?: Glance(null, 0, 0)
    }

    /** Unread mentions in every chat (the tab's dot). */
    fun unreadMentions(): Int = synchronized(lock) { live.values.sumOf { it.mentions } }

    /** Adds a chat at the top of the list (again: moved there). */
    fun add(room: Room) {
        if (!ready) return
        synchronized(lock) {
            rooms = listOf(room) + rooms.filter { it.chatroomId != room.chatroomId }
            saveRooms()
        }
        reconcile()
        changed(now = true)
        // Its newest message from its history (else it says "no messages yet" until one comes).
        fillLasts()
    }

    fun remove(chatroomId: Long) {
        if (!ready) return
        synchronized(lock) {
            rooms = rooms.filter { it.chatroomId != chatroomId }
            live.remove(chatroomId)
            buffers.remove(chatroomId)
            if (openChatroom == chatroomId) openChatroom = null
            saveRooms()
        }
        reconcile()
        changed(now = true)
    }

    /** The chat shown in chat-only mode (none when closed): it is read. */
    fun setOpen(chatroomId: Long?) {
        openChatroom = chatroomId
        if (chatroomId != null) markRead(chatroomId)
    }

    /** The chatroom the player has open (none when closed). */
    fun setPlayerChatroom(chatroomId: Long?) {
        playerChatroom = chatroomId
        if (chatroomId != null) markRead(chatroomId)
    }

    fun markRead(chatroomId: Long) {
        val had = synchronized(lock) {
            val l = live[chatroomId] ?: return
            val had = l.unread + l.mentions > 0
            l.unread = 0
            l.mentions = 0
            had
        }
        if (had) changed(now = true)
    }

    /** A chat's newest message from its history, for the list; never overrides one that came in live. */
    fun seedLast(chatroomId: Long, messages: List<ChatMessage>) {
        val msg = messages.lastOrNull { it.type == MessageType.CHAT } ?: return
        val me = if (ready) prefs.username.orEmpty() else ""
        val mine = me.isNotBlank() && msg.sender.username.equals(me, true)
        val set = synchronized(lock) {
            val l = live.getOrPut(chatroomId) { Live() }
            if (l.last != null && l.last!!.time >= msg.createdAt) false
            else { l.last = Last(msg.sender.username, msg.content, msg.createdAt, mine); true }
        }
        if (set) changed()
    }

    /** Recent messages per chat, so opening one shows them at once while fresh history loads. */
    private val buffers = HashMap<Long, ArrayList<ChatMessage>>()
    private const val BUFFER_MAX = 150

    /** A chat's kept messages, oldest first (empty if none yet). */
    fun recentMessages(chatroomId: Long): List<ChatMessage> = synchronized(lock) {
        buffers[chatroomId]?.toList() ?: emptyList()
    }

    /** Merges [messages] (history) into a chat's kept ones: by id, in time order. */
    fun keepMessages(chatroomId: Long, messages: List<ChatMessage>) {
        if (messages.isEmpty()) return
        synchronized(lock) {
            val buf = buffers.getOrPut(chatroomId) { ArrayList() }
            val ids = buf.mapTo(HashSet()) { it.id }
            messages.forEach { if (ids.add(it.id)) buf.add(it) }
            buf.sortBy { it.createdAt }
            if (buf.size > BUFFER_MAX) buf.subList(0, buf.size - BUFFER_MAX).clear()
        }
    }

    private fun keepOne(chatroomId: Long, msg: ChatMessage) = synchronized(lock) {
        val buf = buffers.getOrPut(chatroomId) { ArrayList() }
        if (buf.none { it.id == msg.id }) {
            buf.add(msg)
            if (buf.size > BUFFER_MAX) buf.removeAt(0)
        }
    }

    private fun dropKept(chatroomId: Long, msgId: String) = synchronized(lock) {
        buffers[chatroomId]?.removeAll { it.id == msgId }
    }

    /** Chats already asked for their history this run (one ask each, one after another). */
    private val seeded = HashSet<Long>()
    private var seeding: kotlinx.coroutines.Job? = null

    /** Fills in the last message of every chat in the list that has none yet, from its history. */
    fun fillLasts() {
        if (!ready || seeding?.isActive == true) return
        seeding = scope.launch {
            val repo = dev.xacnio.kciktv.shared.data.repository.ChannelRepository()
            for (r in rooms()) {
                val need = synchronized(lock) { live[r.chatroomId]?.last == null && seeded.add(r.chatroomId) }
                if (!need || r.channelId <= 0) continue
                val history = runCatching { repo.getChatHistory(r.channelId).getOrNull() }.getOrNull()
                if (history == null) {
                    // Not reached (offline, rate limited): asked again the next time.
                    synchronized(lock) { seeded.remove(r.chatroomId) }
                } else {
                    keepMessages(r.chatroomId, history.messages)
                    seedLast(r.chatroomId, history.messages)
                }
                // Kick's rate limits: one chat at a time, a breath between.
                kotlinx.coroutines.delay(350L)
            }
        }
    }

    /** Every chat's mentions read (the Mentions view was opened). */
    fun readMentions() {
        synchronized(lock) { live.values.forEach { it.mentions = 0 } }
        changed(now = true)
    }

    /** Looks a channel up by its slug (or a kick.com link) for [add]; null when there is none. */
    suspend fun lookup(input: String): Room? {
        val slug = input.trim()
            .substringAfter("kick.com/", input.trim())
            .trim('/', ' ', '@')
            .substringBefore('/').substringBefore('?')
            .lowercase()
        if (slug.isEmpty()) return null
        val d = ChannelRepository().getChannelDetails(slug).getOrNull() ?: return null
        val chatroomId = d.chatroom?.id ?: return null
        return Room(
            slug = d.slug ?: slug,
            name = d.user?.username ?: d.slug ?: slug,
            avatar = d.user?.profilePic,
            channelId = d.id ?: 0,
            chatroomId = chatroomId,
            verified = d.verified == true,
        )
    }

    /** Messages of [chatroomId] go to [feed] (on the main thread) until [closeFeed]. */
    fun openFeed(chatroomId: Long, feed: RoomFeed) {
        feeds[chatroomId] = feed
        if (ready) main.post { reconcile() }
    }

    fun closeFeed(chatroomId: Long, feed: RoomFeed) {
        feeds.remove(chatroomId, feed)
    }

    fun addListener(l: () -> Unit) { listeners.addIfAbsent(l) }
    fun removeListener(l: () -> Unit) { listeners.remove(l) }

    /** Whoever shows the list draws it again (not on every message of a busy chat). */
    private fun changed(now: Boolean = false) {
        main.post {
            if (redrawPosted && !now) return@post
            val wait = if (now) 0L else (REDRAW_EVERY_MS - (System.currentTimeMillis() - lastRedraw)).coerceAtLeast(0L)
            redrawPosted = true
            main.postDelayed({
                redrawPosted = false
                lastRedraw = System.currentTimeMillis()
                listeners.forEach { runCatching { it() } }
            }, wait)
        }
    }

    private fun loadRooms(): List<Room> = runCatching {
        val raw = app.getSharedPreferences(STORE, Context.MODE_PRIVATE).getString(KEY_ROOMS, null) ?: return emptyList()
        gson.fromJson<List<Room>>(raw, object : TypeToken<List<Room>>() {}.type)?.filter { it.chatroomId > 0 }
    }.getOrNull() ?: emptyList()

    private fun saveRooms() {
        app.getSharedPreferences(STORE, Context.MODE_PRIVATE).edit().putString(KEY_ROOMS, gson.toJson(rooms)).apply()
    }

    /** The signed-in account changed: the feed and private parts follow on the next connection. */
    fun onSessionChanged() {
        if (!ready) return
        main.post {
            dropSocket()
            reconcile()
        }
    }

    /** A setting changed (background mode, go-live): the socket and the service follow. */
    fun onSettingsChanged() {
        if (!ready) return
        main.post { reconcile() }
    }

    private fun goLiveWanted() = prefs.notifyGoLive && prefs.isLoggedIn && prefs.userId > 0

    /** There is something to follow: chats, or the go-live feed. */
    fun hasWork(): Boolean = ready && (rooms().isNotEmpty() || goLiveWanted())

    /** Connects, follows the list and the feed, or lets go — whatever the moment calls for. */
    fun reconcile() {
        if (!ready) return
        if (Looper.myLooper() != Looper.getMainLooper()) { main.post { reconcile() }; return }
        val key = "${prefs.userId}:${prefs.authToken?.hashCode()}"
        if (sessionKey != null && sessionKey != key) dropSocket()
        sessionKey = key

        val background = prefs.backgroundChats
        val wanted = hasWork() && (inSight || background)
        if (!wanted) {
            dropSocket()
        } else {
            // Back in sight with a socket that gave up while away: it tries again now.
            if (gaveUp) retryNow()
            val s = socket ?: ChatSocket(Listener().also { socketListener = it }).also {
                socket = it
                it.setSession(prefs.authToken?.takeIf { t -> t.isNotBlank() }, prefs.userId)
                it.connect()
                watched.clear()
                feedFor = 0
            }
            val want = rooms().map { it.chatroomId }.toSet()
            (want - watched).forEach { s.watchChatroom(it) }
            (watched - want).forEach { s.unwatchChatroom(it) }
            watched.clear(); watched.addAll(want)
            if (goLiveWanted() && feedFor != prefs.userId) {
                feedFor = prefs.userId
                s.subscribeToUserfeed(prefs.userId)
            }
        }
        // The service can only be started while the app is in sight (Android 12+).
        // Encrypted messages keep the service (and the relays) too.
        val secure = dev.xacnio.kciktv.shared.messenger.SecureMessaging.isEnabled(app)
        if (background && (hasWork() || secure)) {
            if (inSight) ChatsBackgroundService.start(app)
            else ChatsBackgroundService.refresh(app)
        } else {
            ChatsBackgroundService.stop(app)
        }
    }

    private fun dropSocket() {
        socket?.let {
            runCatching { it.disconnect() }
            it.destroy()
        }
        socket = null
        socketListener = null
        gaveUp = false
        main.removeCallbacks(retry)
        watched.clear()
        feedFor = 0
    }

    private class Listener : ChatSocketListener {
        override fun onConnected() {
            if (this !== socketListener) return
            Log.d(TAG, "connected")
            gaveUp = false
            main.removeCallbacks(retry)
        }
        override fun onDisconnected(reason: String) { Log.d(TAG, "disconnected") }
        override fun onReconnecting(attempt: Int, maxAttempts: Int) {}
        override fun onMaxRetriesReached() {
            if (this !== socketListener) return
            Log.w(TAG, "the connection gave up")
            gaveUp = true
            // Offline: the network callback brings it back. Online but Kick unreachable: try again later.
            main.post {
                main.removeCallbacks(retry)
                if (networkUp()) main.postDelayed(retry, RETRY_AFTER_GIVING_UP_MS)
            }
        }
        override fun onSubscribed(channel: String) {}
        override fun onEvent(event: String, channel: String?, data: String?) {
            if (this !== socketListener || data == null) return
            try {
                when {
                    event == "ChatMessageEvent" -> takeIn(channel, data)
                    event == "MessageDeletedEvent" -> {
                        val id = chatroomOf(channel) ?: return
                        val msgId = com.google.gson.JsonParser.parseString(data).asJsonObject
                            .getAsJsonObject("message")?.get("id")?.asString ?: return
                        dropKept(id, msgId)
                        val feed = feeds[id] ?: return
                        main.post { feed.onDeleted(msgId) }
                    }
                    event == "UserBannedEvent" -> {
                        val id = chatroomOf(channel) ?: return
                        val feed = feeds[id] ?: return
                        val user = com.google.gson.JsonParser.parseString(data).asJsonObject
                            .getAsJsonObject("user")?.get("username")?.asString ?: return
                        main.post { feed.onUserCleared(user) }
                    }
                    event.endsWith(uniffi.kciktv_mobile.streamStartedEvent()) -> {
                        val started = uniffi.kciktv_mobile.parseStreamStarted(data) ?: return
                        scope.launch { announce(started) }
                    }
                }
            } catch (e: Exception) {
                Log.w(TAG, "event $event: ${e.message}")
            }
        }
    }

    /** `chatrooms.{id}.v2` → the chatroom's id. */
    private fun chatroomOf(channel: String?): Long? =
        channel?.removePrefix("chatrooms.")?.substringBefore('.')?.toLongOrNull()

    private fun takeIn(channel: String?, data: String) {
        val ev = gson.fromJson(data, PusherChatEvent::class.java) ?: return
        val id = ev.chatroomId ?: chatroomOf(channel) ?: return
        val msg = KcikChatWebSocket.parseChatMessage(ev) ?: return
        val room = rooms().firstOrNull { it.chatroomId == id } ?: return
        val me = prefs.username.orEmpty()
        val mine = me.isNotBlank() && msg.sender.username.equals(me, true)
        val mention = !mine && msg.type == MessageType.CHAT && mentionsMe(msg, me)
        val seen = inSight && (openChatroom == id || playerChatroom == id)
        synchronized(lock) {
            val l = live.getOrPut(id) { Live() }
            l.last = Last(msg.sender.username, msg.content, System.currentTimeMillis(), mine)
            if (!seen && !mine) {
                l.unread++
                if (mention) l.mentions++
            }
        }
        keepOne(id, msg)
        feeds[id]?.let { feed -> main.post { feed.onMessage(msg) } }
        changed()
        // The player's own chat panel saves and announces the mentions of the chat it has open.
        if (mention && playerChatroom != id) {
            scope.launch {
                runCatching {
                    val list = MentionStore.load(app, me, room.slug)
                    if (list.none { it.id == msg.id }) {
                        list.add(msg)
                        MentionStore.save(app, me, room.slug, list)
                    }
                }
            }
            if (!inSight) notifyMention(room, msg, me)
        }
    }

    private fun mentionsMe(msg: ChatMessage, me: String): Boolean {
        if (me.isBlank()) return false
        if (msg.content.contains("@$me", ignoreCase = true)) return true
        // The quoted sender is the replier's claim: only replies to our messages received here count
        if (msg.isVerifiedReplyTo(me)) return true
        if (!prefs.nickDetectionEnabled) return false
        return runCatching {
            val parts = me.split("_").map { Regex.escape(it) }
            val inner = if (parts.size > 1) parts.joinToString("(_| )?") else parts[0]
            Regex("(?i)(?<![\\w])$inner(?![\\w])").containsMatchIn(msg.content)
        }.getOrDefault(false)
    }

    private fun plain(s: String) = dev.xacnio.kciktv.shared.util.EmoteTags.replace(s) { it.name }.trim()

    private fun canNotify(): Boolean =
        Build.VERSION.SDK_INT < 33 ||
            app.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED

    private fun ensureChannels() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
        val nm = app.getSystemService(NotificationManager::class.java)
        if (nm.getNotificationChannel(MENTION_CHANNEL_ID) == null) {
            nm.createNotificationChannel(NotificationChannel(
                MENTION_CHANNEL_ID, app.getString(R.string.notif_mentions_channel), NotificationManager.IMPORTANCE_HIGH
            ).apply {
                description = app.getString(R.string.notif_mentions_channel_desc)
                setSound(null, null)
                enableVibration(false)
                setShowBadge(true)
            })
        }
        if (nm.getNotificationChannel(GO_LIVE_CHANNEL_ID) == null) {
            nm.createNotificationChannel(NotificationChannel(
                GO_LIVE_CHANNEL_ID, app.getString(R.string.notif_golive_channel), NotificationManager.IMPORTANCE_HIGH
            ).apply { setShowBadge(true) })
        }
    }

    private fun openIntent(extra: String, slug: String, request: Int): PendingIntent {
        val intent = Intent(app, MobilePlayerActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP
            putExtra(extra, slug)
        }
        return PendingIntent.getActivity(app, request, intent, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
    }

    private fun notifyMention(room: Room, msg: ChatMessage, me: String) {
        if (!prefs.notifyOnMentions || !canNotify()) return
        try {
            ensureChannels()
            val who = msg.sender.username
            val isReply = msg.isVerifiedReplyTo(me) &&
                !msg.metadata?.originalMessageContent.isNullOrBlank()
            val text = plain(msg.content)
            val title = app.getString(if (isReply) R.string.notif_reply_title else R.string.notif_mention_title, who)
            val big = if (isReply) text + "\n" + app.getString(R.string.notif_reply_original, plain(msg.metadata?.originalMessageContent.orEmpty())) else text
            val n = NotificationCompat.Builder(app, MENTION_CHANNEL_ID)
                .setSmallIcon(R.drawable.ic_notification)
                .setContentTitle(title)
                .setContentText(text)
                .setSubText(room.name)
                .setStyle(NotificationCompat.BigTextStyle().bigText(big))
                .setContentIntent(openIntent(EXTRA_OPEN_CHAT_SLUG, room.slug, room.chatroomId.toInt()))
                .setAutoCancel(true)
                .setCategory(NotificationCompat.CATEGORY_MESSAGE)
                .setPriority(NotificationCompat.PRIORITY_HIGH)
                .setGroup("kciktv.mentions")
                .build()
            NotificationManagerCompat.from(app).notify(msg.id.hashCode(), n)
        } catch (e: SecurityException) {
            Log.w(TAG, "mention notification not allowed")
        }
    }

    /** Whether the channel's bell is on, as on kick.com; asked at most every [BELL_FOR_MS]. */
    private suspend fun bellOn(slug: String): Boolean {
        val key = slug.lowercase()
        val cached = synchronized(bells) { bells[key] }
        if (cached != null && System.currentTimeMillis() - cached.second < BELL_FOR_MS) return cached.first
        val token = prefs.authToken ?: return cached?.first ?: true
        val me = ChannelRepository().getChannelUserMe(key, token).getOrNull()
            ?: return cached?.first ?: true
        val on = me.hasNotifications ?: (me.isFollowing == true)
        synchronized(bells) { bells[key] = on to System.currentTimeMillis() }
        return on
    }

    private suspend fun announce(started: uniffi.kciktv_mobile.StreamStarted) {
        if (!prefs.notifyGoLive || !canNotify()) return
        val slug = started.slug.lowercase()
        val now = System.currentTimeMillis()
        synchronized(announced) {
            announced.entries.removeAll { now - it.value > QUIET_FOR_MS }
            if (announced.containsKey(slug)) return
            announced[slug] = now
        }
        if (!bellOn(slug)) {
            Log.d(TAG, "go-live: $slug is live, its bell is off")
            return
        }
        val detail = ChannelRepository().getChannelDetails(slug).getOrNull()
        val name = detail?.user?.username?.takeIf { it.isNotBlank() } ?: started.username
        val title = started.title.takeIf { it.isNotBlank() } ?: detail?.livestream?.sessionTitle.orEmpty()
        // The streamer's picture: the event's, else the channel's, else Kick's default for them.
        val urls = listOfNotNull(
            started.profilePicture?.takeIf { it.isNotBlank() },
            detail?.user?.profilePic?.takeIf { it.isNotBlank() },
            uniffi.kciktv_mobile.defaultAvatarUrl(slug),
        ).distinct()
        var avatar: Bitmap? = null
        for (url in urls) {
            avatar = runCatching {
                val model = com.bumptech.glide.load.model.GlideUrl(
                    url,
                    com.bumptech.glide.load.model.LazyHeaders.Builder()
                        .addHeader("User-Agent", dev.xacnio.kciktv.shared.util.Constants.USER_AGENT)
                        .build(),
                )
                com.bumptech.glide.Glide.with(app).asBitmap().load(model).circleCrop()
                    .submit(192, 192).get(10, java.util.concurrent.TimeUnit.SECONDS)
            }.getOrNull()
            if (avatar != null) break
        }
        Log.d(TAG, "go-live: notifying, picture ${if (avatar != null) "loaded" else "missing"}")
        try {
            ensureChannels()
            val n = NotificationCompat.Builder(app, GO_LIVE_CHANNEL_ID)
                .setSmallIcon(R.drawable.ic_notification)
                .setContentTitle(app.getString(R.string.notif_golive_title, name))
                .setContentText(title)
                .setStyle(NotificationCompat.BigTextStyle().bigText(title))
                .setLargeIcon(avatar)
                .setContentIntent(openIntent(EXTRA_OPEN_CHANNEL_SLUG, slug, slug.hashCode()))
                .setAutoCancel(true)
                .setCategory(NotificationCompat.CATEGORY_RECOMMENDATION)
                .setPriority(NotificationCompat.PRIORITY_HIGH)
                .setGroup("kciktv.golive")
                .build()
            NotificationManagerCompat.from(app).notify("golive:$slug".hashCode(), n)
        } catch (e: SecurityException) {
            Log.w(TAG, "go-live notification not allowed")
        }
    }
}
