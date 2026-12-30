package dev.xacnio.kciktv.mobile.ui.home.featured

import android.content.Context
import android.os.Handler
import android.os.Looper
import android.util.Log
import android.view.View
import android.widget.FrameLayout
import androidx.recyclerview.widget.LinearLayoutManager
import androidx.recyclerview.widget.RecyclerView
import dev.xacnio.kciktv.shared.data.chat.KcikChatWebSocket
import dev.xacnio.kciktv.shared.data.model.ChatMessage
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch

class HeroChatPreview(
    private val context: Context,
    private val container: FrameLayout,
    private val isCompact: Boolean,

    private val fetchHistory: (suspend (Long) -> List<ChatMessage>)? = null,
) {
    private val TAG = "HeroChatPreview"
    private val mainHandler = Handler(Looper.getMainLooper())
    private val maxMessages = if (isCompact) 20 else 50

    private val adapter = MiniChatAdapter(isCompact)

    private val recyclerView: RecyclerView = RecyclerView(context).apply {
        layoutParams = FrameLayout.LayoutParams(
            FrameLayout.LayoutParams.MATCH_PARENT,
            FrameLayout.LayoutParams.MATCH_PARENT
        )
        layoutManager = LinearLayoutManager(context).apply {
            stackFromEnd = true
        }
        adapter = this@HeroChatPreview.adapter
        isNestedScrollingEnabled = false
        overScrollMode = View.OVER_SCROLL_NEVER
        // Older lines fade out at the top instead of being cut.
        isVerticalFadingEdgeEnabled = true
        setFadingEdgeLength((22 * context.resources.displayMetrics.density).toInt())
        // No top padding: the fade starts at the strip's very top edge.
        setPadding(0, 0, 0, (4 * context.resources.displayMetrics.density).toInt())
    }

    private var webSocket: KcikChatWebSocket? = null
    private var currentChatroomId: Long? = null
    private var currentChannelId: Long? = null
    private var isPaused = false

    private val scope = CoroutineScope(Dispatchers.IO + SupervisorJob())
    private var historyJob: Job? = null

    /** Shimmering skeleton lines shown while the chat loads (history or first live line). */
    private val loading: dev.xacnio.kciktv.shared.ui.widget.ShimmerLayout =
        dev.xacnio.kciktv.shared.ui.widget.ShimmerLayout(context).apply {
            val d = context.resources.displayMetrics.density
            val rows = android.widget.LinearLayout(context).apply {
                orientation = android.widget.LinearLayout.VERTICAL
                gravity = android.view.Gravity.BOTTOM
                setPadding((12 * d).toInt(), 0, (12 * d).toInt(), (12 * d).toInt())
                // name, message widths (dp): varied like real lines
                listOf(56 to 170, 72 to 120, 48 to 190, 64 to 140).forEachIndexed { i, (n, m) ->
                    addView(android.widget.LinearLayout(context).apply {
                        orientation = android.widget.LinearLayout.HORIZONTAL
                        addView(bar(n, d), android.widget.LinearLayout.LayoutParams((n * d).toInt(), (9 * d).toInt()))
                        addView(bar(m, d), android.widget.LinearLayout.LayoutParams((m * d).toInt(), (9 * d).toInt())
                            .apply { marginStart = (8 * d).toInt() })
                    }, android.widget.LinearLayout.LayoutParams(
                        android.widget.LinearLayout.LayoutParams.MATCH_PARENT,
                        android.widget.LinearLayout.LayoutParams.WRAP_CONTENT,
                    ).apply { if (i > 0) topMargin = (10 * d).toInt() })
                }
            }
            addView(rows, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT))
            visibility = View.GONE
        }

    private fun bar(@Suppress("UNUSED_PARAMETER") w: Int, d: Float) = View(context).apply {
        background = android.graphics.drawable.GradientDrawable().apply {
            setColor(0xFF24272D.toInt())
            cornerRadius = 5 * d
        }
    }

    private val loadingTimeout = Runnable { hideLoading() }

    private fun showLoading() {
        mainHandler.removeCallbacks(loadingTimeout)
        loading.animate().cancel()
        loading.alpha = 1f
        loading.visibility = View.VISIBLE
        // A quiet chat with no history: stop pretending after a while
        mainHandler.postDelayed(loadingTimeout, 8000L)
    }

    private fun hideLoading() {
        mainHandler.removeCallbacks(loadingTimeout)
        if (loading.visibility != View.VISIBLE) return
        loading.animate().cancel()
        loading.animate().alpha(0f).setDuration(220L).withEndAction { loading.visibility = View.GONE }.start()
    }

    init {
        container.addView(recyclerView)
        container.addView(loading, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT))
    }

    fun switchTo(chatroomId: Long?, channelId: Long?, force: Boolean = false) {
        if (chatroomId == null) return
        if (!force && chatroomId == currentChatroomId) return
        currentChatroomId = chatroomId
        currentChannelId = channelId
        disconnect()
        adapter.clear()
        recyclerView.alpha = 0f
        showLoading()
        if (!isPaused) {
            connect(chatroomId, channelId)
        }
    }

    fun pause() {
        isPaused = true
        disconnect()
    }

    fun resume() {
        isPaused = false
        val id = currentChatroomId ?: return
        if (webSocket == null) {
            connect(id, currentChannelId)
        }
    }

    fun reconnect() {
        isPaused = false
        val chatroomId = currentChatroomId ?: return
        val channelId = currentChannelId
        disconnect()
        adapter.clear()
        recyclerView.alpha = 0f
        showLoading()
        connect(chatroomId, channelId)
    }

    private var cover: View? = null

    /** Another stream is playing: the chat stays paused under a frosted cover with a note. */
    fun setCovered(on: Boolean) {
        val d = context.resources.displayMetrics.density
        if (on) {
            if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.S) {
                recyclerView.setRenderEffect(
                    android.graphics.RenderEffect.createBlurEffect(10f * d, 10f * d, android.graphics.Shader.TileMode.CLAMP)
                )
            }
            val c = cover ?: android.widget.LinearLayout(context).apply {
                orientation = android.widget.LinearLayout.HORIZONTAL
                gravity = android.view.Gravity.CENTER
                // Older systems can't blur a view: a heavier veil there.
                setBackgroundColor(
                    if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.S) 0x66000000 else 0xC70C0D10.toInt()
                )
                isClickable = true
                addView(android.widget.ImageView(context).apply {
                    setImageResource(dev.xacnio.kciktv.R.drawable.ic_pause)
                    imageTintList = android.content.res.ColorStateList.valueOf(0xB3FFFFFF.toInt())
                }, android.widget.LinearLayout.LayoutParams((16 * d).toInt(), (16 * d).toInt()))
                addView(android.widget.TextView(context).apply {
                    setText(dev.xacnio.kciktv.R.string.hero_chat_paused)
                    setTextColor(0xD9FFFFFF.toInt())
                    textSize = 12.5f
                }, android.widget.LinearLayout.LayoutParams(
                    FrameLayout.LayoutParams.WRAP_CONTENT, FrameLayout.LayoutParams.WRAP_CONTENT,
                ).apply { marginStart = (8 * d).toInt() })
            }.also {
                container.addView(it, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT))
                cover = it
            }
            c.animate().cancel()
            if (c.visibility != View.VISIBLE) {
                c.alpha = 0f
                c.visibility = View.VISIBLE
            }
            c.animate().alpha(1f).setDuration(220L).start()
        } else {
            if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.S) recyclerView.setRenderEffect(null)
            cover?.let { c ->
                c.animate().cancel()
                c.animate().alpha(0f).setDuration(180L).withEndAction { c.visibility = View.GONE }.start()
            }
        }
    }

    fun release() {
        mainHandler.removeCallbacks(loadingTimeout)
        container.removeView(loading)
        disconnect()
        scope.cancel()
        container.removeView(recyclerView)
    }

    private fun connect(chatroomId: Long, channelId: Long?) {

        historyJob?.cancel()
        if (channelId != null && fetchHistory != null) {
            historyJob = scope.launch {
                val msgs = try { fetchHistory.invoke(channelId) } catch (_: Exception) { emptyList() }
                if (msgs.isNotEmpty()) {
                    mainHandler.post {
                        hideLoading()
                        msgs.forEach { adapter.append(it, maxMessages) }
                        recyclerView.scrollToPosition(adapter.itemCount - 1)
                        recyclerView.animate().alpha(1f).setDuration(400).start()
                    }
                } else {
                    mainHandler.post {
                        recyclerView.animate().alpha(1f).setDuration(400).start()
                    }
                }
            }
        } else {
            mainHandler.post {
                recyclerView.animate().alpha(1f).setDuration(400).start()
            }
        }

        webSocket = KcikChatWebSocket(
            context = context,
            onMessageReceived = { msg ->
                mainHandler.post { appendMessage(msg) }
            },
            onConnectionStateChanged = { connected ->
                if (connected) {
                    webSocket?.subscribeToChat(chatroomId)
                }
            }
        )
        webSocket?.connect()
        Log.d(TAG, "Connecting to chatroom $chatroomId (channelId=$channelId)")
    }

    private fun disconnect() {
        historyJob?.cancel()
        historyJob = null
        try { webSocket?.disconnect() } catch (_: Exception) {}
        webSocket = null
    }

    private fun appendMessage(msg: ChatMessage) {
        hideLoading()
        adapter.append(msg, maxMessages)
        recyclerView.scrollToPosition(adapter.itemCount - 1)
    }
}
