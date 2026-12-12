/**
 * File: TvVodChatReplay.kt
 *
 * Description: Chat replay for TV VOD / clip playback. Fetches historical chat around the
 * playback position (one minute ahead) and adds messages to a [ChatAdapter] as the video
 * reaches their time. A jump in the position (seek) clears the chat and refetches.
 *
 * Author: Xacnio
 *
 */
package dev.xacnio.kciktv.tv

import android.os.Handler
import android.os.Looper
import android.util.Log
import androidx.recyclerview.widget.RecyclerView
import dev.xacnio.kciktv.shared.data.model.ChatMessage
import dev.xacnio.kciktv.shared.data.repository.ChannelRepository
import dev.xacnio.kciktv.shared.ui.adapter.ChatAdapter
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone

class TvVodChatReplay(
    private val scope: CoroutineScope,
    private val repository: ChannelRepository,
    private val adapter: ChatAdapter,
    private val list: RecyclerView,
    private val channelId: Long,
    /** Wall-clock time (ms) of playback position 0. */
    private val streamStartMs: Long,
    /** Current playback position in ms, or null when there is no player. */
    private val position: () -> Long?
) {
    private companion object {
        const val TAG = "TvVodChatReplay"
        const val BUFFER_AHEAD_MS = 60_000L
        const val SEEK_JUMP_MS = 3_000L
        /** Older messages are dropped from the list to keep it light. */
        const val MAX_SHOWN = 150
    }

    private val handler = Handler(Looper.getMainLooper())
    private val isoFormat = SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss.SSS'Z'", Locale.US).apply {
        timeZone = TimeZone.getTimeZone("UTC")
    }

    /** Fetched messages not shown yet, ordered by time. Touched on the main thread only. */
    private val pending = sortedMapOf<Long, MutableList<ChatMessage>>()
    private val knownIds = HashSet<String>()
    private var bufferedUntilMs = 0L
    private var lastPositionMs = -1L
    private var fetchJob: Job? = null
    private var running = false

    private val tick = object : Runnable {
        override fun run() {
            step()
            handler.postDelayed(this, 250L)
        }
    }

    fun start() {
        if (running) return
        running = true
        handler.post(tick)
    }

    fun stop() {
        running = false
        handler.removeCallbacks(tick)
        fetchJob?.cancel()
        fetchJob = null
    }

    private fun step() {
        val pos = position() ?: return
        if (pos < 0L) return
        val now = streamStartMs + pos

        if (lastPositionMs >= 0L && (pos < lastPositionMs - SEEK_JUMP_MS || pos > lastPositionMs + SEEK_JUMP_MS)) {
            reset(now)
        }
        lastPositionMs = pos
        if (bufferedUntilMs == 0L) bufferedUntilMs = now

        // Show everything whose time has come.
        val due = mutableListOf<ChatMessage>()
        val it = pending.entries.iterator()
        while (it.hasNext()) {
            val e = it.next()
            if (e.key > now) break
            due.addAll(e.value)
            it.remove()
        }
        if (due.isNotEmpty()) show(due)

        if (fetchJob?.isActive != true && bufferedUntilMs < now + BUFFER_AHEAD_MS) {
            fetchUntil(now + BUFFER_AHEAD_MS)
        }
    }

    private fun reset(now: Long) {
        fetchJob?.cancel()
        fetchJob = null
        pending.clear()
        knownIds.clear()
        bufferedUntilMs = now - 5_000L
        adapter.clearMessages()
    }

    private fun show(messages: List<ChatMessage>) {
        adapter.addMessages(messages, animate = false) {
            val count = adapter.itemCount
            if (count > 0) list.scrollToPosition(count - 1)
        }
        if (adapter.itemCount > MAX_SHOWN * 2) {
            val keep = adapter.currentList.takeLast(MAX_SHOWN)
            adapter.clearMessages()
            adapter.addMessages(keep, animate = false)
        }
    }

    private fun fetchUntil(targetMs: Long) {
        fetchJob = scope.launch {
            var from = bufferedUntilMs
            while (from < targetMs) {
                val result = repository.getChatHistoryForVod(channelId, isoFormat.format(Date(from)))
                val chat = result.getOrElse {
                    Log.w(TAG, "history failed: ${it.message}")
                    return@launch
                }
                val fresh = chat.messages.filter { knownIds.add(it.id) }
                fresh.forEach { msg -> pending.getOrPut(msg.createdAt) { mutableListOf() }.add(msg) }

                val latest = chat.messages.maxOfOrNull { it.createdAt }
                val next = when {
                    latest != null && latest >= from -> latest + 1
                    else -> chat.cursor?.toLongOrNull()?.div(1000)?.takeIf { it > from }
                } ?: (from + 30_000L) // Empty stretch with no cursor: skip ahead.
                from = next
                bufferedUntilMs = from
                delay(100L)
            }
        }
    }
}
