package dev.xacnio.kciktv.shared.messenger

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.util.Base64
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.Person
import androidx.core.graphics.drawable.IconCompat
import com.bumptech.glide.Glide
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.ExistingWorkPolicy
import androidx.work.ForegroundInfo
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.OutOfQuotaPolicy
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.mobile.ui.chats.ChatAvatars
import dev.xacnio.kciktv.shared.data.prefs.AppPreferences
import dev.xacnio.kciktv.shared.data.repository.ChannelRepository
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.kciktv_mobile.SecureContact
import uniffi.kciktv_mobile.SecureMessage
import uniffi.kciktv_mobile.SecureMessenger
import uniffi.kciktv_mobile.SecureMessengerListener
import uniffi.kciktv_mobile.SecureStatus
import java.io.File
import java.security.SecureRandom
import java.util.concurrent.CopyOnWriteArraySet
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody

/** E2E-encrypted DMs between KCIKTV users (Rust kciktv-messenger via [SecureMessenger]), one per Kick account.
 *  Opt-in, since enabling publishes "this Kick account uses KCIKTV" with its public keys on the relays. */
object SecureMessaging {

    private const val TAG = "SecureMessaging"
    private const val CHANNEL_ID = "kciktv_secure_messages"
    private const val WORK = "kciktv-secure-sync"
    private const val WAKE_WORK = "kciktv-secure-wake"
    private const val SYNC_CHANNEL_ID = "kciktv_secure_sync"
    const val EXTRA_OPEN_PEER = "kciktv_secure_peer"
    /** Tapped "message request": the encrypted messages sheet, with the requests. */
    const val EXTRA_OPEN_REQUESTS = "kciktv_secure_requests"
    /** The own Kick bio read again at most this often from the inbox (or a held message). */
    const val OWN_BIO_RECHECK = 10 * 60_000L
    /** ...and on coming back to the app, once it is this old. */
    private const val OWN_BIO_FOREGROUND = 6 * 3600_000L

    interface Listener {
        fun onMessage(peer: String, message: SecureMessage) {}
        fun onStatus(peer: String, id: String, status: SecureStatus) {}
        fun onRelays(connected: Int, total: Int) {}
        fun onContact(contact: SecureContact) {}
        fun onPresence(peer: String, online: Boolean, lastSeen: Long) {}
        /** Someone not proven yet wrote: held in the requests (no notification). */
        fun onRequest(contact: SecureContact) {}
        /** Instant push turned on, off, or failed. */
        fun onPushChanged() {}
        /** This user's own Kick bio was read (or is being read): [SecureMessenger.ownProven] may have changed. */
        fun onOwnProof() {}
    }

    private val main = Handler(Looper.getMainLooper())
    private val pushHttp by lazy {
        OkHttpClient.Builder()
            .connectTimeout(10, TimeUnit.SECONDS)
            .callTimeout(20, TimeUnit.SECONDS)
            .followRedirects(false)
            .build()
    }
    /** Sync workers running now (the relays stay up until the last one ends). */
    private val syncing = AtomicInteger(0)
    @Volatile private var pushRegistered = false
    /** Why the last push registration failed (the push app's reason; none: it didn't). */
    @Volatile var pushError: String? = null
        private set
    private val io = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val listeners = CopyOnWriteArraySet<Listener>()
    private lateinit var app: Context
    private var messenger: SecureMessenger? = null
    private var openFor: Long = 0
    @Volatile private var foreground = false
    /** Kick bios being read: shown as "checking". */
    private val checking = HashSet<String>()
    /** When each contact's bio was read last (peer → elapsed ms). */
    private val bioReadAt = HashMap<String, Long>()
    /** When this user's own bio was read last (elapsed ms; 0: not yet for this messenger). Main thread. */
    private var ownBioReadAt = 0L
    /** Waiting on the own bio read under way (none: no read under way). Main thread. */
    private var ownChecking: MutableList<(Boolean?) -> Unit>? = null

    /** The conversation on screen (no notification for it; its presence is asked for). */
    @Volatile var openPeer: String? = null
        set(value) {
            field = value
            runCatching { messenger?.watchPresence(value) }
        }

    var relaysUp = 0
        private set
    var relaysTotal = 0
        private set

    fun addListener(l: Listener) { listeners.add(l) }
    fun removeListener(l: Listener) { listeners.remove(l) }

    fun isChecking(peer: String) = synchronized(checking) { checking.contains(peer) }

    private val bridge = object : SecureMessengerListener {
        override fun onMessage(peer: String, message: SecureMessage) {
            main.post {
                listeners.forEach { it.onMessage(peer, message) }
                if (!message.mine) {
                    if (!foreground || openPeer != peer) notify(peer, message)
                    // Someone new (or not proven): their Kick bio may carry their code.
                    val c = messenger?.contact(peer)
                    if (c != null && !c.kickVerified) checkBio(peer, false)
                }
            }
        }
        override fun onStatus(peer: String, id: String, status: SecureStatus) {
            main.post {
                listeners.forEach { it.onStatus(peer, id, status) }
                // Read on another of my devices: its notification goes too.
                if (status == SecureStatus.READ &&
                    messenger?.conversations()?.firstOrNull { it.contact.identity == peer }?.unread?.toInt() == 0
                ) clearNotification(peer)
            }
        }
        override fun onRelays(connected: UInt, total: UInt) {
            main.post {
                relaysUp = connected.toInt()
                relaysTotal = total.toInt()
                listeners.forEach { it.onRelays(relaysUp, relaysTotal) }
            }
        }
        override fun onContact(contact: SecureContact) {
            main.post { listeners.forEach { it.onContact(contact) } }
        }
        override fun onPresence(peer: String, online: Boolean, lastSeen: ULong) {
            main.post { listeners.forEach { it.onPresence(peer, online, lastSeen.toLong()) } }
        }
        override fun onWake(urls: List<String>) {
            // An empty POST each: the push server learns nothing but "wake up". URLs never logged.
            for (url in urls) {
                val req = runCatching {
                    Request.Builder().url(url).post("1".toRequestBody("text/plain".toMediaType())).build()
                }.getOrNull() ?: continue
                pushHttp.newCall(req).enqueue(object : okhttp3.Callback {
                    override fun onFailure(call: okhttp3.Call, e: java.io.IOException) {
                        Log.d(TAG, "wake failed: ${e.javaClass.simpleName}")
                    }
                    override fun onResponse(call: okhttp3.Call, response: okhttp3.Response) {
                        if (!response.isSuccessful) Log.d(TAG, "wake answered ${response.code}")
                        response.close()
                    }
                })
            }
        }
        override fun onRequest(contact: SecureContact) {
            main.post {
                listeners.forEach { it.onRequest(contact) }
                // Held until their Kick bio is read (again): unproven, or proven too long ago.
                checkBio(contact.identity, false)
                // Or held because this user's own bio isn't proven: it may carry the code by now.
                if (messenger?.ownProven() == false) checkOwnBio(OWN_BIO_RECHECK)
                // A new request (their first held message): told once, with no word of what it says.
                val held = runCatching { messenger?.requests()?.firstOrNull { it.contact.identity == contact.identity }?.messages?.size }.getOrNull()
                if (held == 1) notifyRequest(contact)
            }
        }
    }

    private fun init(context: Context) {
        if (!::app.isInitialized) app = context.applicationContext
    }

    fun isEnabled(context: Context): Boolean {
        val p = AppPreferences(context)
        return p.secureMessagingEnabled && p.isLoggedIn && p.userId > 0
    }

    /** Whether the signed-in user could turn it on (a Kick account with a known id). */
    fun canEnable(context: Context): Boolean {
        val p = AppPreferences(context)
        return p.isLoggedIn && p.userId > 0
    }

    /** The signed-in user's messenger (opened on first use), or none when it is off. */
    @Synchronized
    fun get(context: Context): SecureMessenger? {
        init(context)
        val p = AppPreferences(app)
        if (!(p.secureMessagingEnabled && p.isLoggedIn && p.userId > 0)) return null
        val uid = p.userId
        messenger?.let { if (openFor == uid) return it }
        close()
        return try {
            val dir = File(app.filesDir, "messenger/$uid").apply { mkdirs() }
            val m = SecureMessenger.open(dir.absolutePath, storeKey(p), deviceName(), bridge)
            p.username?.let { m.setKickAccount(uid, it) }
            messenger = m
            openFor = uid
            if (foreground || keepAlive()) m.start()
            if (foreground) m.setPresent(true)
            openPeer?.let { m.watchPresence(it) }
            schedule()
            // Instant push chosen before: registered again on each start (the endpoint may have moved).
            if (!pushRegistered && SecurePush.distributor(app) != null) {
                pushRegistered = true
                SecurePush.reRegister(app)
            }
            // The own Kick bio has to carry the code (and keep it): read on each start.
            main.post { checkOwnBio(OWN_BIO_FOREGROUND) }
            m
        } catch (e: Exception) {
            Log.w(TAG, "open failed: ${e.javaClass.simpleName}")
            null
        }
    }

    /** Turns it on: keys made (the first time) and published. */
    fun enable(context: Context): SecureMessenger? {
        AppPreferences(context).secureMessagingEnabled = true
        val m = get(context)
        dev.xacnio.kciktv.shared.chats.ChatsHub.onSettingsChanged()
        return m
    }

    /** Turns it off (the keys and history stay for next time). */
    fun disable(context: Context) {
        init(context)
        AppPreferences(context).secureMessagingEnabled = false
        disablePush(context)
        close()
        WorkManager.getInstance(app).cancelUniqueWork(WORK)
        dev.xacnio.kciktv.shared.chats.ChatsHub.onSettingsChanged()
    }

    /** "Stay connected in background" is on: the relays stay up while the app is away. */
    private fun keepAlive(): Boolean = ::app.isInitialized && AppPreferences(app).backgroundChats

    fun onForeground(context: Context) {
        init(context)
        foreground = true
        get(context)?.let {
            it.start()
            it.setPresent(true)
            // The chat left open while away: what came meanwhile is read now.
            openPeer?.let { p -> it.markRead(p) }
            checkOwnBio(OWN_BIO_FOREGROUND)
        }
    }

    /** Whether the conversation is on screen right now (the app in front, the chat not covered). */
    fun isOnScreen(peer: String) = foreground && openPeer == peer

    fun onBackground() {
        foreground = false
        val m = messenger ?: return
        m.setPresent(false)
        m.flush()
        if (!keepAlive()) m.stop()
    }

    /** The chats' foreground service is up (perhaps the process was brought back for it). */
    fun onServiceStarted(context: Context) {
        init(context)
        if (keepAlive()) get(context)?.start()
    }

    /** Signed in, out or as someone else: the next use opens the right account's messenger. */
    fun onSessionChanged(context: Context) {
        init(context)
        main.post {
            val p = AppPreferences(app)
            if (messenger != null && openFor != p.userId) close()
            if (foreground || keepAlive()) get(app)?.start()
        }
    }

    @Synchronized
    private fun close() {
        messenger?.let {
            runCatching { it.flush(); it.stop() }
            it.destroy()
        }
        messenger = null
        openFor = 0
        ownBioReadAt = 0L
        relaysUp = 0
        relaysTotal = 0
    }

    /** A check every 15 minutes while the app is away (unless it stays connected anyway). */
    private fun schedule() {
        val req = PeriodicWorkRequestBuilder<SyncWorker>(15, TimeUnit.MINUTES)
            .setConstraints(Constraints.Builder().setRequiredNetworkType(NetworkType.CONNECTED).build())
            .build()
        WorkManager.getInstance(app).enqueueUniquePeriodicWork(WORK, ExistingPeriodicWorkPolicy.KEEP, req)
    }

    /** Connects for a moment, takes what came, answers what needs answering, and lets go. */
    class SyncWorker(context: Context, params: WorkerParameters) : CoroutineWorker(context, params) {
        override suspend fun doWork(): Result {
            val ctx = applicationContext
            init(ctx)
            if (!isEnabled(ctx)) return Result.success()
            val m = withContext(Dispatchers.Main) { get(ctx) } ?: return Result.success()
            if (foreground || keepAlive()) return Result.success()
            syncing.incrementAndGet()
            try {
                m.start()
                delay(25_000)
            } finally {
                withContext(Dispatchers.Main) {
                    m.flush()
                    if (syncing.decrementAndGet() == 0 && !foreground && !keepAlive()) m.stop()
                }
            }
            return Result.success()
        }

        /** Before Android 12 an expedited run (a push wake) is a short foreground job: a quiet notice. */
        override suspend fun getForegroundInfo(): ForegroundInfo {
            val ctx = applicationContext
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                val nm = ctx.getSystemService(NotificationManager::class.java)
                if (nm.getNotificationChannel(SYNC_CHANNEL_ID) == null) {
                    nm.createNotificationChannel(
                        NotificationChannel(SYNC_CHANNEL_ID, ctx.getString(R.string.secure_push_sync_channel), NotificationManager.IMPORTANCE_MIN)
                    )
                }
            }
            val n = NotificationCompat.Builder(ctx, SYNC_CHANNEL_ID)
                .setSmallIcon(R.drawable.ic_notification)
                .setContentTitle(ctx.getString(R.string.secure_title))
                .setPriority(NotificationCompat.PRIORITY_MIN)
                .setSilent(true)
                .build()
            return ForegroundInfo(0x5EC5, n)
        }
    }

    /** Push apps (distributors) installed, e.g. ntfy. */
    fun pushDistributors(context: Context): List<String> = SecurePush.distributors(context)

    /** The push app in use, if instant push is on. */
    fun pushDistributor(context: Context): String? = SecurePush.distributor(context)

    /** Whether this device's endpoint is set (others can wake it). */
    fun pushReady(): Boolean = messenger?.pushEndpoint() != null

    /** Turns instant push on with [pkg] (a push app from [pushDistributors]). */
    fun enablePush(context: Context, pkg: String) {
        init(context)
        pushError = null
        pushRegistered = true
        SecurePush.register(app, pkg)
        main.post { listeners.forEach { it.onPushChanged() } }
    }

    fun disablePush(context: Context) {
        init(context)
        pushError = null
        pushRegistered = false
        SecurePush.unregister(app)
        messenger?.setPushEndpoint(null)
        main.post { listeners.forEach { it.onPushChanged() } }
    }

    /** The push app gave an endpoint (or took it back: none). */
    internal fun onPushEndpoint(context: Context, url: String?) {
        init(context)
        main.post {
            pushError = null
            get(app)?.setPushEndpoint(url)
            listeners.forEach { it.onPushChanged() }
        }
    }

    internal fun onPushFailed(context: Context, reason: String) {
        init(context)
        main.post {
            // An endpoint came already: a late failure doesn't count.
            if (pushReady()) return@post
            // The next try uses a new token (as the spec asks).
            AppPreferences(app).securePushToken = null
            pushError = reason
            listeners.forEach { it.onPushChanged() }
        }
    }

    /** Someone woke this device: connect for a moment (unless connected already). */
    internal fun onPushWake(context: Context) {
        init(context)
        if (!isEnabled(app) || foreground || keepAlive()) return
        val req = OneTimeWorkRequestBuilder<SyncWorker>()
            .setExpedited(OutOfQuotaPolicy.RUN_AS_NON_EXPEDITED_WORK_REQUEST)
            .build()
        WorkManager.getInstance(app).enqueueUniqueWork(WAKE_WORK, ExistingWorkPolicy.KEEP, req)
    }

    /** Their Kick picture, round, for the notifications (null: none or not yet). Main thread. */
    private val notifIcons = HashMap<String, Bitmap>()
    /** Those whose picture is Kick's default for now (their own is tried again later). */
    private val iconDefault = HashSet<String>()
    /** Their own picture's address that would not load (not tried again for it). */
    private val iconFailed = HashMap<String, String>()
    private val iconLoading = HashSet<String>()
    /** Pictures' addresses as last found (public Kick image URLs), so a woken app has them at once. */
    private val avatarUrls by lazy { app.getSharedPreferences("secure_avatars", Context.MODE_PRIVATE) }

    /** WhatsApp-style: messages since my last answer stack in one notification (newest ten). [quiet]: no sound again. */
    private fun notify(peer: String, message: SecureMessage, quiet: Boolean = false) {
        if (!::app.isInitialized) return
        val nm = NotificationManagerCompat.from(app)
        if (!nm.areNotificationsEnabled()) return
        // Muted or blocked here: nothing shows (the unread count still goes up).
        if (messenger?.alerts(peer) == false) return
        val prefs = runCatching { messenger?.chatPrefs(peer) }.getOrNull()
        val channel = channelFor(prefs?.noSound == true, prefs?.noVibrate == true)
        val name = messenger?.contact(peer)?.kickName ?: app.getString(R.string.secure_title)
        val icon = notifIcons[peer]
        if (messenger?.contact(peer) != null) loadIcon(peer, name) {
            if (isShowing(notificationId(peer))) notify(peer, message, quiet = true)
        }
        val open = PendingIntent.getActivity(
            app, peer.hashCode(),
            Intent(app, MobilePlayerActivity::class.java)
                .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP)
                .putExtra(EXTRA_OPEN_PEER, peer),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )
        // On the lock screen: only that a message came.
        val public = NotificationCompat.Builder(app, channel)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(app.getString(R.string.secure_title))
            .setContentText(app.getString(R.string.secure_notif_hidden))
            .build()
        val unread = messenger?.conversations()?.firstOrNull { it.contact.identity == peer }?.unread?.toInt() ?: 1
        val recent = runCatching { messenger?.messages(peer, null, 40u) }.getOrNull().orEmpty()
        val incoming = recent.takeLastWhile { !it.mine }.takeLast(unread.coerceIn(1, 10)).ifEmpty { listOf(message) }
        val them = Person.Builder().setName(name).setKey(peer).apply { icon?.let { setIcon(IconCompat.createWithBitmap(it)) } }.build()
        val style = NotificationCompat.MessagingStyle(Person.Builder().setName(app.getString(R.string.chats_you)).setKey("me").build())
        // Kick's emote tags read as their names.
        val plain = { t: String -> dev.xacnio.kciktv.shared.util.EmoteTags.replace(t) { it.name } }
        for (x in incoming) style.addMessage(plain(x.text), x.at.toLong() * 1000, them)
        val last = incoming.last()
        val n = NotificationCompat.Builder(app, channel)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(name)
            .setContentText(plain(last.text))
            .setLargeIcon(icon)
            .setStyle(style)
            .setWhen(last.at.toLong() * 1000)
            .setShowWhen(true)
            .setSubText(app.getString(R.string.secure_e2e))
            .setNumber(unread)
            .setOnlyAlertOnce(quiet)
            .setContentIntent(open)
            .setAutoCancel(true)
            .setCategory(NotificationCompat.CATEGORY_MESSAGE)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
            .setPublicVersion(public)
            .setColor(0xFF53FC18.toInt())
            .apply {
                // Before Android 8 (no channels): the sound and vibration set here.
                if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) {
                    var defaults = NotificationCompat.DEFAULT_LIGHTS
                    if (prefs?.noSound != true) defaults = defaults or NotificationCompat.DEFAULT_SOUND
                    if (prefs?.noVibrate != true) defaults = defaults or NotificationCompat.DEFAULT_VIBRATE
                    else setVibrate(longArrayOf(0L))
                    setDefaults(defaults)
                    if (prefs?.noSound == true) setSilent(prefs.noVibrate)
                }
            }
            .build()
        try {
            nm.notify(notificationId(peer), n)
        } catch (_: SecurityException) {
        }
    }

    /** Someone new wrote: "X sent you a message request" (once per request; nothing of the message). */
    private fun notifyRequest(contact: SecureContact, quiet: Boolean = false) {
        if (!::app.isInitialized) return
        val nm = NotificationManagerCompat.from(app)
        if (!nm.areNotificationsEnabled()) return
        ensureChannel()
        val open = PendingIntent.getActivity(
            app, 7300,
            Intent(app, MobilePlayerActivity::class.java)
                .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP)
                .putExtra(EXTRA_OPEN_REQUESTS, true),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )
        val id = requestNotificationId(contact.identity)
        // An unproven Kick name is only the sender's claim: say so, and don't show that account's picture
        val proven = contact.kickVerified
        if (proven) {
            loadIcon(contact.identity, contact.kickName) {
                if (isShowing(id)) notifyRequest(contact, quiet = true)
            }
        }
        val text = if (proven) {
            app.getString(R.string.secure_request_notif_text, contact.kickName)
        } else {
            app.getString(R.string.secure_kick_unproven, contact.kickName)
        }
        val n = NotificationCompat.Builder(app, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_notification)
            .setLargeIcon(if (proven) notifIcons[contact.identity] else null)
            .setOnlyAlertOnce(quiet)
            .setContentTitle(app.getString(R.string.secure_request_notif_title))
            .setContentText(text)
            .setStyle(NotificationCompat.BigTextStyle().bigText(text))
            .setSubText(app.getString(R.string.secure_e2e))
            .setContentIntent(open)
            .setAutoCancel(true)
            .setCategory(NotificationCompat.CATEGORY_MESSAGE)
            .setPriority(NotificationCompat.PRIORITY_DEFAULT)
            .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
            .setColor(0xFF53FC18.toInt())
            .build()
        try {
            nm.notify(id, n)
        } catch (_: SecurityException) {
        }
    }

    /** Kick's default picture until theirs is known, then [ready] reposts quietly. Main thread. */
    private fun loadIcon(peer: String, name: String, ready: () -> Unit) {
        val slug = name.lowercase()
        val known = ChatAvatars.get(slug, name)
        if (known != null) avatarUrls.edit().putString(slug, known).apply()
        val have = notifIcons[peer]
        if (have != null && (peer !in iconDefault || known == null || iconFailed[peer] == known)) return
        if (!iconLoading.add(peer)) return
        val fallback = uniffi.kciktv_mobile.defaultAvatarUrl(slug)
        val fetch = { url: String ->
            Thread {
                val load = { u: String -> runCatching { Glide.with(app).asBitmap().load(u).circleCrop().submit(160, 160).get(15, TimeUnit.SECONDS) }.getOrNull() }
                var bmp = load(url)
                var isDefault = url == fallback
                val failed = bmp == null && !isDefault
                if (failed) {
                    bmp = load(fallback)
                    isDefault = true
                }
                main.post {
                    iconLoading.remove(peer)
                    if (failed) iconFailed[peer] = url
                    if (bmp == null) return@post
                    notifIcons[peer] = bmp
                    if (isDefault) iconDefault.add(peer) else iconDefault.remove(peer)
                    ready()
                }
            }.start()
        }
        (known ?: avatarUrls.getString(slug, null))?.let { return fetch(it) }
        // Asked of Kick just now: theirs when it comes, else Kick's default after a moment.
        var listener: (() -> Unit)? = null
        val giveUp = Runnable {
            listener?.let { ChatAvatars.removeListener(it) }
            fetch(fallback)
        }
        listener = {
            ChatAvatars.get(null, name)?.let { url ->
                listener?.let { ChatAvatars.removeListener(it) }
                main.removeCallbacks(giveUp)
                avatarUrls.edit().putString(slug, url).apply()
                fetch(url)
            }
        }
        ChatAvatars.addListener(listener)
        main.postDelayed(giveUp, 3000)
    }

    private fun isShowing(id: Int) = runCatching {
        app.getSystemService(NotificationManager::class.java).activeNotifications.any { it.id == id }
    }.getOrDefault(false)

    private fun requestNotificationId(identity: String) = 7300 + (identity.hashCode() and 0xFF)

    fun clearNotification(peer: String) {
        if (::app.isInitialized) NotificationManagerCompat.from(app).cancel(notificationId(peer))
    }

    private fun notificationId(peer: String) = 7400 + (peer.hashCode() and 0xFFFF)

    private fun ensureChannel() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
        val nm = app.getSystemService(NotificationManager::class.java)
        if (nm.getNotificationChannel(CHANNEL_ID) != null) return
        nm.createNotificationChannel(
            NotificationChannel(CHANNEL_ID, app.getString(R.string.secure_title), NotificationManager.IMPORTANCE_HIGH).apply {
                description = app.getString(R.string.secure_sub_off)
                lockscreenVisibility = android.app.Notification.VISIBILITY_PRIVATE
            }
        )
    }

    /** Android fixes sound/vibration per channel, so one channel per combination. Made on first use. */
    private fun channelFor(noSound: Boolean, noVibrate: Boolean): String {
        ensureChannel()
        if (!noSound && !noVibrate) return CHANNEL_ID
        val id = when {
            noSound && noVibrate -> "${CHANNEL_ID}_quiet"
            noSound -> "${CHANNEL_ID}_nosound"
            else -> "${CHANNEL_ID}_novibrate"
        }
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return id
        val nm = app.getSystemService(NotificationManager::class.java)
        if (nm.getNotificationChannel(id) == null) {
            val label = when {
                noSound && noVibrate -> R.string.secure_channel_quiet
                noSound -> R.string.secure_channel_nosound
                else -> R.string.secure_channel_novibrate
            }
            nm.createNotificationChannel(
                NotificationChannel(id, app.getString(label), NotificationManager.IMPORTANCE_HIGH).apply {
                    description = app.getString(R.string.secure_sub_off)
                    lockscreenVisibility = android.app.Notification.VISIBILITY_PRIVATE
                    if (noSound) setSound(null, null)
                    enableVibration(!noVibrate)
                    if (noVibrate) vibrationPattern = longArrayOf(0L)
                }
            )
        }
        return id
    }

    /** Takes over an identity exported on another device (same Kick account); drops this device's old conversations. */
    suspend fun importIdentity(context: Context, text: String, password: String): String {
        val m = withContext(Dispatchers.Main) { get(context)?.also { it.start() } } ?: throw IllegalStateException("off")
        val id = m.importIdentity(text, password)
        withContext(Dispatchers.Main) {
            close()
            get(app)
            dev.xacnio.kciktv.shared.chats.ChatsHub.onSettingsChanged()
        }
        return id
    }

    /** Kick's account path for a name. */
    private fun slugOf(name: String) = name.trim().lowercase().replace('_', '-')

    /** The Kick account [kickId]'s bio as Kick shows it now ("" when it has none), or null when it
     *  couldn't be read (a failed read proves nothing and unproves nothing). Never logged. */
    private suspend fun readBio(slug: String, kickId: Long): String? {
        val details = ChannelRepository().getChannelDetails(slug).getOrNull() ?: return null
        val user = details.user ?: return null
        val owner = details.userId ?: user.id
        if (owner != kickId) return null
        return user.bio.orEmpty()
    }

    /** A contact's Kick bio containing their code proves the account; without it they are unproven
     *  again (the code has to stay). Once per ten minutes unless [force]. */
    fun checkBio(peer: String, force: Boolean, done: ((Boolean) -> Unit)? = null) {
        val m = messenger ?: return
        val c = m.contact(peer) ?: return
        val now = android.os.SystemClock.elapsedRealtime()
        synchronized(checking) {
            if (checking.contains(peer)) return
            val last = bioReadAt[peer]
            if (!force && last != null && now - last < 600_000) return
            checking.add(peer)
            bioReadAt[peer] = now
        }
        listeners.forEach { it.onContact(c) }
        io.launch {
            val bio = readBio(slugOf(c.kickName), c.kickId)
            withContext(Dispatchers.Main) {
                val ok = if (bio != null) runCatching { messenger?.checkKickBio(peer, bio) == true }.getOrDefault(false) else c.kickVerified
                synchronized(checking) { checking.remove(peer) }
                val x = messenger?.contact(peer)
                x?.let { listeners.forEach { l -> l.onContact(it) } }
                // A stranger proven just now: what they sent shows as a request, told once (a single
                // held message is told by the request it raises).
                if (ok && !c.kickVerified && x != null) {
                    val held = runCatching { messenger?.requests()?.firstOrNull { it.contact.identity == peer }?.messages?.size }.getOrNull()
                    if (held != null && held > 1) notifyRequest(x)
                }
                done?.invoke(ok)
            }
        }
    }

    /** Whether this user's own Kick bio is being read now. */
    fun isCheckingOwn() = ownChecking != null

    /** Reads this user's own Kick bio and tells the messenger whether it carries their code: without
     *  it nothing is sent or let in, and nobody finds them. Skipped when read within [maxAgeMs] unless
     *  [force]. Only a bio actually read counts: a failed read leaves the proof as it was. [done]: the
     *  proof as read, or null when it couldn't be read (or was skipped). Main thread. */
    fun checkOwnBio(maxAgeMs: Long, force: Boolean = false, done: ((Boolean?) -> Unit)? = null) {
        val m = messenger ?: run { done?.invoke(null); return }
        val p = AppPreferences(app)
        val uid = openFor
        val slug = p.userSlug ?: p.username?.let { slugOf(it) }
        if (uid <= 0 || slug == null || m.myKickCode() == null) { done?.invoke(null); return }
        ownChecking?.let { waiting ->
            done?.let { waiting.add(it) }
            return
        }
        val now = android.os.SystemClock.elapsedRealtime()
        if (!force && ownBioReadAt != 0L && now - ownBioReadAt < maxAgeMs) { done?.invoke(null); return }
        val waiting = ArrayList<(Boolean?) -> Unit>()
        done?.let { waiting.add(it) }
        ownChecking = waiting
        listeners.forEach { it.onOwnProof() }
        io.launch {
            val bio = readBio(slug, uid)
            withContext(Dispatchers.Main) {
                ownChecking = null
                // Signed in as someone else meanwhile: this bio isn't theirs.
                val ok = if (bio != null && openFor == uid) {
                    ownBioReadAt = android.os.SystemClock.elapsedRealtime()
                    runCatching { messenger?.checkOwnBio(bio) }.getOrNull()
                } else null
                listeners.forEach { it.onOwnProof() }
                waiting.forEach { it(ok) }
            }
        }
    }

    /** Whether a bio carries a code (letters and digits only, any case, any dashes or spaces). */
    fun bioHasCode(bio: String?, code: String): Boolean {
        val flat = bio.orEmpty().lowercase().filter { it in 'a'..'z' || it in '0'..'9' }
        return code.isNotEmpty() && flat.contains(code.lowercase())
    }

    /** Whether the user's own Kick bio carries their code now (null: couldn't tell). */
    suspend fun ownBioHasCode(context: Context): Boolean? {
        val p = AppPreferences(context)
        val code = messenger?.myKickCode() ?: return null
        val slug = p.userSlug ?: p.username?.let { slugOf(it) } ?: return null
        val details = ChannelRepository().getChannelDetails(slug).getOrNull() ?: return null
        return bioHasCode(details.user?.bio, code)
    }

    private fun storeKey(p: AppPreferences): ByteArray {
        p.secureMessagingKey?.let { stored ->
            runCatching { Base64.decode(stored, Base64.NO_WRAP) }.getOrNull()?.takeIf { it.size == 32 }?.let { return it }
        }
        val key = ByteArray(32).also { SecureRandom().nextBytes(it) }
        p.secureMessagingKey = Base64.encodeToString(key, Base64.NO_WRAP)
        return key
    }

    private fun deviceName(): String {
        val model = Build.MODEL.orEmpty().trim()
        val maker = Build.MANUFACTURER.orEmpty().trim()
        val name = if (model.startsWith(maker, ignoreCase = true) || maker.isEmpty()) model else "$maker $model"
        return name.ifBlank { "Android" }
    }
}
