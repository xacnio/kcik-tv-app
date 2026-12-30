package dev.xacnio.kciktv.mobile.ui.chats

import android.os.Handler
import android.os.Looper
import dev.xacnio.kciktv.shared.data.repository.ChannelRepository
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import java.util.concurrent.CopyOnWriteArrayList

/** Sender pictures for chat bubbles, looked up one at a time (Kick's rate limit), newest first; memory only. */
object ChatAvatars {
    private class Entry(val pic: String?, val at: Long)

    private const val FRESH_MS = 24 * 60 * 60_000L
    /** Retry delay for users with no picture or a failed look-up. */
    private const val MISS_MS = 2 * 60 * 60_000L
    private const val GAP_MS = 400L
    private const val BACKOFF_MS = 20_000L
    private const val MAX_QUEUE = 80
    private const val MAX_CACHE = 1500
    private const val NOTIFY_EVERY_MS = 800L

    private val main = Handler(Looper.getMainLooper())
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val repo by lazy { ChannelRepository() }

    private val cache = HashMap<String, Entry>()
    /** (channel slug, username), newest at the back. */
    private val queue = ArrayDeque<Pair<String, String>>()
    private val queued = HashSet<String>()
    private var running = false
    private val listeners = CopyOnWriteArrayList<() -> Unit>()
    private var notifyPosted = false

    var token: () -> String? = { null }

    fun addListener(l: () -> Unit) { listeners.addIfAbsent(l) }
    fun removeListener(l: () -> Unit) { listeners.remove(l) }

    /** [username]'s picture if known; else asked for (in [slug]'s channel), null meanwhile. Main thread. */
    fun get(slug: String?, username: String): String? {
        val key = username.lowercase()
        val e = cache[key]
        val now = System.currentTimeMillis()
        val fresh = e != null && now - e.at < (if (e.pic != null) FRESH_MS else MISS_MS)
        if (!fresh && slug != null && queued.add(key)) {
            queue.addLast(slug to username)
            while (queue.size > MAX_QUEUE) queued.remove(queue.removeFirst().second.lowercase())
            run()
        }
        return e?.pic
    }

    private fun run() {
        if (running) return
        running = true
        scope.launch {
            while (true) {
                val next = synchronizedMain { queue.removeLastOrNull() } ?: break
                val (slug, user) = next
                val result = runCatching { repo.getChannelUserInfo(slug, user, token()) }.getOrNull()
                val info = result?.getOrNull()
                val limited = result?.exceptionOrNull()?.message?.contains("429") == true
                main.post {
                    queued.remove(user.lowercase())
                    if (!limited) {
                        cache[user.lowercase()] = Entry(info?.profilePic?.takeIf { it.isNotBlank() }, System.currentTimeMillis())
                        if (cache.size > MAX_CACHE) {
                            cache.entries.sortedBy { it.value.at }.take(cache.size - MAX_CACHE).forEach { cache.remove(it.key) }
                        }
                        if (info?.profilePic != null) changed()
                    }
                }
                delay(if (limited) BACKOFF_MS else GAP_MS)
            }
            main.post { running = false; if (queue.isNotEmpty()) run() }
        }
    }

    /** Runs [block] on the main thread and waits for it (the queue is the main thread's). */
    private suspend fun <T> synchronizedMain(block: () -> T): T =
        kotlinx.coroutines.withContext(Dispatchers.Main) { block() }

    private fun changed() {
        if (notifyPosted) return
        notifyPosted = true
        main.postDelayed({
            notifyPosted = false
            listeners.forEach { it() }
        }, NOTIFY_EVERY_MS)
    }
}
