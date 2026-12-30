package dev.xacnio.kciktv.mobile.ui.chats

import android.annotation.SuppressLint
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.graphics.Color
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.widget.HorizontalScrollView
import android.widget.LinearLayout
import android.widget.TextView
import android.widget.Toast
import androidx.activity.OnBackPressedCallback
import androidx.constraintlayout.widget.ConstraintLayout
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.lifecycle.lifecycleScope
import androidx.recyclerview.widget.ItemTouchHelper
import androidx.recyclerview.widget.LinearLayoutManager
import androidx.recyclerview.widget.RecyclerView
import com.bumptech.glide.Glide
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.databinding.LayoutChatRoomBinding
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.mobile.ui.glass.GlassSheet
import dev.xacnio.kciktv.shared.chats.ChatsHub
import dev.xacnio.kciktv.shared.data.model.ChatMessage
import dev.xacnio.kciktv.shared.data.model.Emote
import dev.xacnio.kciktv.shared.data.model.EmoteCategory
import dev.xacnio.kciktv.shared.data.repository.ChannelRepository
import dev.xacnio.kciktv.shared.ui.adapter.EmoteAdapter
import dev.xacnio.kciktv.shared.util.FormatUtils
import dev.xacnio.kciktv.shared.util.getLocalizedChatError
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/** A Chats-tab chat on its own screen, independent of the player; it lies over the tabs, under the mini player. */
class ChatRoomScreen(private val activity: MobilePlayerActivity) {

    private val density = activity.resources.displayMetrics.density
    private val repository = ChannelRepository()
    private var b: LayoutChatRoomBinding? = null
    private lateinit var adapter: BubbleAdapter

    private var room: ChatsHub.Room? = null
    private var feed: ChatsHub.RoomFeed? = null
    private var loadJob: Job? = null
    private var live = false
    private var subscribed = false
    /** We moderate (or own) the channel: its user cards offer ban and timeout. */
    private var moderates = false
    private var emoteCategories: List<EmoteCategory> = emptyList()
    private var emoteIds: Map<String, Long> = emptyMap()
    private var replyTo: ChatMessage? = null
    private var atBottom = true
    /** Cursor for the page before the oldest shown; null at the start of what Kick keeps. */
    private var olderCursor: String? = null
    private var olderJob: Job? = null
    /** The full player is over it: it waits, hidden, until the player becomes the mini player again. */
    private var covered = false

    val isOpen: Boolean get() = room != null

    private val back = object : OnBackPressedCallback(false) {
        override fun handleOnBackPressed() {
            if (b?.roomEmotePanel?.root?.visibility == View.VISIBLE) hideEmotes() else close()
        }
    }

    init {
        activity.onBackPressedDispatcher.addCallback(activity, back)
    }

    fun open(r: ChatsHub.Room) {
        if (room?.chatroomId == r.chatroomId && b?.root?.visibility == View.VISIBLE) return
        if (room != null) detach()
        val v = ensureView()
        room = r
        covered = false
        replyTo = null
        live = false
        subscribed = false
        moderates = false
        emoteCategories = emptyList()
        emoteIds = emptyMap()
        atBottom = true
        adapter.isAutoScrollEnabled = true
        adapter.clearMessages()
        adapter.setSubscriberBadges(emptyMap())

        v.roomName.text = r.name
        v.roomVerified.visibility = if (r.verified) View.VISIBLE else View.GONE
        Glide.with(activity)
            .load(r.avatar?.takeIf { it.isNotBlank() } ?: uniffi.kciktv_mobile.defaultAvatarUrl(r.slug))
            .circleCrop().into(v.roomAvatar)
        v.roomLive.visibility = View.GONE
        v.roomStatus.text = ""
        v.roomWatch.visibility = View.GONE
        v.roomLoading.visibility = View.VISIBLE
        v.roomEmpty.visibility = View.GONE
        v.roomJump.visibility = View.GONE
        v.roomReply.visibility = View.GONE
        v.roomInput.setText("")
        v.roomEmotePanel.root.visibility = View.GONE
        olderJob?.cancel()
        olderJob = null
        olderCursor = null
        emoteTab = -1
        shownCats = emptyList()
        applyLoginState()

        val f = ChatsHub.RoomFeed(
            onMessage = { m -> if (room?.chatroomId == r.chatroomId) add(m) },
            onDeleted = { id -> adapter.markMessageAsDeleted(id) },
            onUserCleared = { user -> adapter.markUserMessagesAsDeleted(user) },
        )
        feed = f
        ChatsHub.openFeed(r.chatroomId, f)
        ChatsHub.setOpen(r.chatroomId)
        back.isEnabled = true

        v.root.visibility = View.VISIBLE
        // Added at run time, the view had no insets yet: take the window's now, and ask for fresh ones.
        ViewCompat.getRootWindowInsets(activity.window.decorView)?.let { applyInsets(v.root, it) }
        ViewCompat.requestApplyInsets(v.root)
        v.root.translationX = v.root.width.takeIf { it > 0 }?.toFloat() ?: (activity.resources.displayMetrics.widthPixels.toFloat())
        v.root.alpha = 1f
        v.root.animate().translationX(0f).setDuration(240)
            .setInterpolator(androidx.interpolator.view.animation.FastOutSlowInInterpolator()).start()

        load(r)
    }

    fun close(animate: Boolean = true) {
        val v = b ?: return
        if (room == null) return
        hideKeyboard()
        detach()
        if (animate && v.root.isShown) {
            v.root.animate().translationX(v.root.width.toFloat()).setDuration(200)
                .setInterpolator(androidx.interpolator.view.animation.FastOutLinearInInterpolator())
                .withEndAction { if (room == null) v.root.visibility = View.GONE }
                .start()
        } else {
            v.root.animate().cancel()
            v.root.visibility = View.GONE
        }
    }

    private fun detach() {
        loadJob?.cancel()
        loadJob = null
        room?.let { r -> feed?.let { ChatsHub.closeFeed(r.chatroomId, it) } }
        feed = null
        room = null
        ChatsHub.setOpen(null)
        back.isEnabled = false
    }

    /** The full player came up over it / went back to the mini player. */
    fun setCovered(on: Boolean) {
        val v = b ?: return
        if (room == null || covered == on) return
        covered = on
        if (on) hideKeyboard()
        v.root.visibility = if (on) View.GONE else View.VISIBLE
        back.isEnabled = !on
        ChatsHub.setOpen(if (on) null else room?.chatroomId)
    }

    @SuppressLint("ClickableViewAccessibility")
    private fun ensureView(): LayoutChatRoomBinding {
        b?.let { return it }
        val root = activity.binding.root as ConstraintLayout
        val v = LayoutChatRoomBinding.inflate(activity.layoutInflater, root, false)
        v.root.layoutParams = ConstraintLayout.LayoutParams(0, 0).apply {
            topToTop = ConstraintLayout.LayoutParams.PARENT_ID
            bottomToBottom = ConstraintLayout.LayoutParams.PARENT_ID
            startToStart = ConstraintLayout.LayoutParams.PARENT_ID
            endToEnd = ConstraintLayout.LayoutParams.PARENT_ID
        }
        // Under the mini player, whose elevation is 150 *pixels* (MiniPlayerManager), so this is in pixels too.
        val ab = activity.binding
        v.root.elevation = (maxOf(ab.mobileHeader.elevation, ab.bottomNavContainer.elevation) + 2f).coerceAtMost(MINI_PLAYER_ELEVATION - 1f)
        v.root.visibility = View.GONE
        root.addView(v.root)

        ViewCompat.setOnApplyWindowInsetsListener(v.root) { view, insets ->
            applyInsets(view, insets)
            insets
        }

        ChatAvatars.token = { activity.prefs.authToken }
        adapter = BubbleAdapter(
            context = activity,
            slug = { room?.slug },
            onReply = { m -> setReply(m) },
            onLongPress = { anchor, m -> showMessageMenu(anchor, m) },
            onReplyClick = { id -> scrollToMessage(id) },
            onUserClick = { sender ->
                val r = room
                if (r != null) {
                    hideKeyboard()
                    activity.showUserActionsSheet(
                        sender,
                        dev.xacnio.kciktv.mobile.ui.sheet.UserActionsSheetManager.Room(r.slug, r.channelId, moderates, adapter.currentList.toList()),
                    )
                }
            },
        ).apply {
            val prefs = activity.prefs
            textSizeSp = prefs.chatTextSize
            showSeconds = prefs.chatShowSeconds
            me = prefs.username
            isLoggedIn = prefs.isLoggedIn
        }
        v.roomRecycler.layoutManager = LinearLayoutManager(activity).apply { stackFromEnd = true }
        v.roomRecycler.adapter = adapter
        v.roomRecycler.itemAnimator = null
        v.roomRecycler.setItemViewCacheSize(10)
        v.roomRecycler.recycledViewPool.setMaxRecycledViews(0, 24)
        ItemTouchHelper(BubbleAdapter.SwipeToReply(adapter, activity)).attachToRecyclerView(v.roomRecycler)
        v.roomRecycler.addOnScrollListener(object : RecyclerView.OnScrollListener() {
            override fun onScrolled(rv: RecyclerView, dx: Int, dy: Int) {
                val bottom = !rv.canScrollVertically(1)
                if (bottom != atBottom) {
                    atBottom = bottom
                    adapter.isAutoScrollEnabled = bottom
                }
                if (bottom) v.roomJump.visibility = View.GONE
                if (dy < 0) {
                    val first = (rv.layoutManager as LinearLayoutManager).findFirstVisibleItemPosition()
                    if (first in 0..OLDER_AHEAD) loadOlder()
                }
            }
        })

        v.roomBack.setOnClickListener { close() }
        v.roomChannel.setOnClickListener {
            val slug = room?.slug ?: return@setOnClickListener
            close(animate = false)
            activity.chatsScreenManager.hide()
            activity.channelProfileManager.openChannelProfile(slug)
        }
        v.roomWatch.setOnClickListener {
            val slug = room?.slug ?: return@setOnClickListener
            close(animate = false)
            activity.loadChannelBySlug(slug)
        }
        v.roomJump.setOnClickListener { scrollToBottom(smooth = true) }
        v.roomReplyClose.setOnClickListener { setReply(null) }
        v.roomSend.setOnClickListener { send() }
        v.roomEmote.setOnClickListener { toggleEmotes() }
        v.roomInput.setOnEditorActionListener { _, actionId, _ ->
            if (actionId == EditorInfo.IME_ACTION_SEND) { send(); true } else false
        }
        b = v
        return v
    }

    private fun applyInsets(view: View, insets: WindowInsetsCompat) {
        val bars = insets.getInsets(WindowInsetsCompat.Type.systemBars())
        val ime = insets.getInsets(WindowInsetsCompat.Type.ime())
        view.setPadding(bars.left, bars.top, bars.right, maxOf(bars.bottom, ime.bottom))
    }

    private companion object {
        const val MINI_PLAYER_ELEVATION = 150f
        /** Older messages are asked for this many rows before the top is reached. */
        const val OLDER_AHEAD = 6
    }

    private fun applyLoginState() {
        val v = b ?: return
        val loggedIn = activity.prefs.isLoggedIn
        adapter.isLoggedIn = loggedIn
        adapter.me = activity.prefs.username
        v.roomInput.isEnabled = loggedIn
        v.roomInput.hint = activity.getString(if (loggedIn) R.string.send_message else R.string.login_to_chat)
        v.roomSend.isEnabled = loggedIn
        v.roomSend.alpha = if (loggedIn) 1f else 0.4f
        v.roomEmote.isEnabled = loggedIn
        v.roomEmote.alpha = if (loggedIn) 1f else 0.4f
    }

    /** A channel's last-seen header, shown at once on the next open while it is refreshed. */
    private class Header(val live: Boolean, val viewers: Int, val badges: Map<Int, String>)
    private val headers = HashMap<String, Header>()
    /** Each channel's emotes this run (the disk cache before that). */
    private val emoteSets = HashMap<String, List<EmoteCategory>>()

    private fun applyHeader(h: Header) {
        val v = b ?: return
        adapter.setSubscriberBadges(h.badges)
        live = h.live
        v.roomLive.visibility = if (live) View.VISIBLE else View.GONE
        v.roomWatch.visibility = if (live) View.VISIBLE else View.GONE
        v.roomStatus.text = if (live) {
            activity.getString(R.string.viewer_count_label, FormatUtils.formatViewerCount(h.viewers))
        } else activity.getString(R.string.offline)
    }

    private fun applyEmotes(cats: List<EmoteCategory>) {
        emoteCategories = cats.sortedBy { c ->
            when { c.isCollectibles -> 0; c.isGlobal -> 1; c.isEmoji -> 3; else -> 2 }
        }
        emoteIds = cats.filter { !it.isEmoji }.flatMap { it.emotes }.associate { it.name to it.id }
        if (b?.roomEmotePanel?.root?.visibility == View.VISIBLE) populateEmotes()
    }

    /** Shows what's cached at once (socket backlog, last header and emotes), then merges fresh data. */
    private fun load(r: ChatsHub.Room) {
        loadJob?.cancel()
        val v0 = b ?: return
        val kept = ChatsHub.recentMessages(r.chatroomId)
        if (kept.isNotEmpty()) {
            v0.roomLoading.visibility = View.GONE
            adapter.addMessages(kept, deduplicate = true, animate = false) {
                scrollToBottom(smooth = false)
                updateEmpty()
            }
        }
        headers[r.slug]?.let { applyHeader(it) }
        emoteSets[r.slug]?.let { applyEmotes(it) }

        loadJob = activity.lifecycleScope.launch {
            launch {
                val d = repository.getChannelDetails(r.slug).getOrNull() ?: return@launch
                val h = Header(
                    live = d.livestream != null,
                    viewers = d.livestream?.viewerCount ?: 0,
                    badges = d.subscriberBadges?.associate { (it.months ?: 0) to (it.badgeImage?.src ?: "") }.orEmpty(),
                )
                headers[r.slug] = h
                if (room?.chatroomId != r.chatroomId) return@launch
                applyHeader(h)
            }
            launch {
                if (emoteSets[r.slug] == null) {
                    val cached = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) {
                        dev.xacnio.kciktv.shared.util.EmoteCache.load(activity, r.slug)
                    }
                    if (cached != null && room?.chatroomId == r.chatroomId && emoteSets[r.slug] == null) applyEmotes(cached)
                }
                val token = activity.prefs.authToken
                if (token != null) {
                    repository.getChannelUserMe(r.slug, token).getOrNull()?.let {
                        subscribed = it.subscription != null
                        if (room?.chatroomId == r.chatroomId) {
                            moderates = it.isModerator == true || it.isBroadcaster == true || it.isSuperAdmin == true
                        }
                    }
                }
                val cats = repository.getEmotes(r.slug, token).getOrNull() ?: return@launch
                emoteSets[r.slug] = cats
                if (room?.chatroomId != r.chatroomId) return@launch
                applyEmotes(cats)
            }
            val history = repository.getChatHistory(r.channelId).getOrNull()
            if (room?.chatroomId != r.chatroomId) return@launch
            olderCursor = history?.cursor
            val v = b ?: return@launch
            v.roomLoading.visibility = View.GONE
            val messages = history?.messages.orEmpty()
            if (messages.isNotEmpty()) {
                ChatsHub.keepMessages(r.chatroomId, messages)
                ChatsHub.seedLast(r.chatroomId, messages)
                val follow = atBottom
                // The list takes them in a moment later: the empty note is judged after.
                adapter.addMessages(messages, deduplicate = true, animate = false) {
                    if (follow) scrollToBottom(smooth = false)
                    updateEmpty()
                }
            } else updateEmpty()
        }
    }

    private fun add(m: ChatMessage) {
        val v = b ?: return
        v.roomLoading.visibility = View.GONE
        val follow = atBottom
        // Anything coming in: the empty note goes at once (the list counts it only a moment later).
        v.roomEmpty.visibility = View.GONE
        adapter.addMessages(listOf(m)) {
            if (follow) scrollToBottom(smooth = false) else v.roomJump.visibility = View.VISIBLE
        }
    }

    private fun loadOlder() {
        val r = room ?: return
        val cursor = olderCursor ?: return
        if (olderJob?.isActive == true) return
        olderJob = activity.lifecycleScope.launch {
            val page = repository.getChatHistory(r.channelId, cursor).getOrNull()
            if (room?.chatroomId != r.chatroomId) return@launch
            val next = page?.cursor
            // The same cursor again: nothing older.
            olderCursor = if (next != null && next != cursor) next else null
            val messages = page?.messages.orEmpty()
            if (messages.isNotEmpty()) adapter.prependOlder(messages)
            updateEmpty()
        }
    }

    private fun updateEmpty() {
        val v = b ?: return
        v.roomEmpty.visibility =
            if (adapter.itemCount == 0 && v.roomLoading.visibility != View.VISIBLE) View.VISIBLE else View.GONE
    }

    private fun scrollToBottom(smooth: Boolean) {
        val v = b ?: return
        val last = adapter.itemCount - 1
        if (last < 0) return
        if (smooth) v.roomRecycler.smoothScrollToPosition(last) else v.roomRecycler.scrollToPosition(last)
        atBottom = true
        adapter.isAutoScrollEnabled = true
        v.roomJump.visibility = View.GONE
    }

    private fun scrollToMessage(id: String) {
        val v = b ?: return
        val i = adapter.currentList.indexOfFirst { it.id == id }
        if (i >= 0) v.roomRecycler.smoothScrollToPosition(i)
    }

    private fun showMessageMenu(anchor: View, m: ChatMessage) {
        val v = b ?: return
        val list = LinearLayout(activity).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(0, (6 * density).toInt(), 0, (6 * density).toInt())
        }
        var popup: dev.xacnio.kciktv.mobile.ui.glass.GlassPopup? = null
        fun row(icon: Int, label: Int, action: () -> Unit) {
            list.addView(LinearLayout(activity).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                setPadding((14 * density).toInt(), 0, (14 * density).toInt(), 0)
                isClickable = true
                isFocusable = true
                val tv = android.util.TypedValue()
                activity.theme.resolveAttribute(android.R.attr.selectableItemBackground, tv, true)
                setBackgroundResource(tv.resourceId)
                addView(android.widget.ImageView(activity).apply {
                    setImageResource(icon)
                    imageTintList = android.content.res.ColorStateList.valueOf(0xE6FFFFFF.toInt())
                }, LinearLayout.LayoutParams((18 * density).toInt(), (18 * density).toInt()))
                addView(TextView(activity).apply {
                    setText(label)
                    setTextColor(0xF2FFFFFF.toInt())
                    textSize = 14f
                }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    marginStart = (12 * density).toInt()
                })
                setOnClickListener {
                    popup?.dismiss()
                    action()
                }
            }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, (44 * density).toInt()))
        }
        if (activity.prefs.isLoggedIn) row(R.drawable.ic_reply, R.string.reply) { setReply(m) }
        row(R.drawable.ic_copy, R.string.copy_message) { copy(m) }
        popup = dev.xacnio.kciktv.mobile.ui.glass.GlassPopup(activity, list, (200 * density).toInt()) {
            listOf<View>(v.roomRecycler)
        }.also { it.showAsDropDown(anchor, (4 * density).toInt()) }
    }

    private fun copy(m: ChatMessage) {
        val text = dev.xacnio.kciktv.shared.util.EmoteTags.replace(m.content) { it.name }
        val cm = activity.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        cm.setPrimaryClip(ClipData.newPlainText("message", text))
        Toast.makeText(activity, R.string.message_copied, Toast.LENGTH_SHORT).show()
    }

    private fun setReply(m: ChatMessage?) {
        val v = b ?: return
        if (m != null && !activity.prefs.isLoggedIn) return
        replyTo = m
        if (m == null) {
            v.roomReply.visibility = View.GONE
            return
        }
        v.roomReplyName.text = activity.getString(R.string.replying_to, m.sender.username)
        dev.xacnio.kciktv.shared.ui.utils.EmoteManager.renderEmoteText(
            v.roomReplyText, m.content, (v.roomReplyText.textSize * 1.3f).toInt()
        )
        v.roomReply.visibility = View.VISIBLE
        v.roomInput.requestFocus()
        showKeyboard()
    }

    private fun send() {
        val v = b ?: return
        val r = room ?: return
        val text = v.roomInput.text?.toString()?.trim().orEmpty()
        if (text.isEmpty()) return
        val token = activity.prefs.authToken ?: return
        // Emote names typed (or picked) become Kick's tags.
        val message = text.split(" ").joinToString(" ") { w ->
            emoteIds[w]?.let { "[emote:$it:$w]" } ?: w
        }
        val reply = replyTo
        v.roomInput.setText("")
        setReply(null)
        v.roomSend.isEnabled = false
        activity.lifecycleScope.launch {
            val result = repository.sendChatMessage(token, r.chatroomId, message, java.util.UUID.randomUUID().toString(), reply)
            b?.roomSend?.isEnabled = true
            result.onFailure { e ->
                if (room?.chatroomId == r.chatroomId && b?.roomInput?.text.isNullOrEmpty()) b?.roomInput?.setText(text)
                Toast.makeText(activity, activity.getLocalizedChatError(e.message ?: "Unknown"), Toast.LENGTH_SHORT).show()
            }
            // Sent: it comes back through the socket like any message.
            if (result.isSuccess) scrollToBottom(smooth = true)
        }
    }

    private fun showKeyboard() {
        val v = b ?: return
        v.roomInput.post {
            (activity.getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager)
                .showSoftInput(v.roomInput, InputMethodManager.SHOW_IMPLICIT)
        }
    }

    private fun hideKeyboard() {
        val v = b ?: return
        (activity.getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager)
            .hideSoftInputFromWindow(v.roomInput.windowToken, 0)
    }

    private fun categoryTitle(c: EmoteCategory): String = when {
        c.isRecents -> activity.getString(R.string.emote_tab_recents)
        c.isGlobal -> activity.getString(R.string.emote_tab_global)
        c.isEmoji -> activity.getString(R.string.emote_tab_emoji)
        c.isCollectibles -> activity.getString(R.string.collectibles_title)
        else -> c.displayName
    }

    private var emoteTab = -1
    private var emotePanelReady = false
    private var shownCats: List<EmoteCategory> = emptyList()

    private fun toggleEmotes() {
        val v = b ?: return
        val panel = v.roomEmotePanel.root
        if (panel.visibility == View.VISIBLE) {
            panel.visibility = View.GONE
            v.roomInput.requestFocus()
            showKeyboard()
            return
        }
        if (emoteCategories.none { it.emotes.isNotEmpty() }) return
        hideKeyboard()
        setupEmotePanel()
        populateEmotes()
        // After the keyboard has gone, so the screen doesn't jump twice.
        panel.postDelayed({ if (room != null) panel.visibility = View.VISIBLE }, 80L)
    }

    private fun hideEmotes() {
        b?.roomEmotePanel?.root?.visibility = View.GONE
    }

    private fun emoteAdapter(): EmoteAdapter? = b?.roomEmotePanel?.emoteRecyclerView?.adapter as? EmoteAdapter

    private fun setupEmotePanel() {
        if (emotePanelReady) return
        val v = b ?: return
        val p = v.roomEmotePanel
        val grid = p.emoteRecyclerView
        val emoteAdapter = EmoteAdapter { emote: Emote ->
            activity.appendEmoteToInput(v.roomInput, emote)
            rememberRecent(emote)
        }
        grid.adapter = emoteAdapter
        grid.layoutManager = com.google.android.flexbox.FlexboxLayoutManager(activity).apply {
            flexDirection = com.google.android.flexbox.FlexDirection.ROW
            flexWrap = com.google.android.flexbox.FlexWrap.WRAP
            justifyContent = com.google.android.flexbox.JustifyContent.FLEX_START
            alignItems = com.google.android.flexbox.AlignItems.CENTER
        }
        grid.addOnLayoutChangeListener { _, l, _, r, _, ol, _, or, _ ->
            if (r - l != or - ol) grid.post {
                val avail = grid.width - grid.paddingLeft - grid.paddingRight
                if (avail > 0) emoteAdapter.setCellWidth(avail / (avail / (46 * density)).toInt().coerceAtLeast(1))
            }
        }
        p.btnDeleteEmote.setOnClickListener {
            if (!deleteEmoteBeforeCursor()) {
                v.roomInput.dispatchKeyEvent(android.view.KeyEvent(android.view.KeyEvent.ACTION_DOWN, android.view.KeyEvent.KEYCODE_DEL))
            }
        }
        p.modEmoteSettingsButton.visibility = View.GONE
        v.roomInput.setOnClickListener { hideEmotes() }
        v.roomInput.setOnFocusChangeListener { _, focus -> if (focus) hideEmotes() }
        emotePanelReady = true
    }

    /** One press takes out a whole emote name before the cursor (names are typed bare). */
    private fun deleteEmoteBeforeCursor(): Boolean {
        val input = b?.roomInput ?: return false
        val text = input.text ?: return false
        val cursor = input.selectionStart
        if (cursor <= 0 || cursor != input.selectionEnd) return false
        var end = cursor
        if (text[end - 1] == ' ') end--
        if (end <= 0) return false
        val start = text.lastIndexOf(' ', end - 1) + 1
        if (start >= end) return false
        if (!emoteIds.containsKey(text.subSequence(start, end).toString())) return false
        text.delete(start, cursor)
        return true
    }

    /** The recently used ones, as the player's picker keeps them (this channel's, else everyone's). */
    private fun recentsCategory(): EmoteCategory? {
        val channelId = room?.channelId?.takeIf { it > 0 }
        val prefs = activity.prefs
        val stored = channelId?.let { prefs.getChannelRecentEmoteIds(it) } ?: prefs.recentEmoteIds
        val ids = stored?.split(",")?.mapNotNull { it.toLongOrNull() } ?: return null
        val byId = emoteCategories.flatMap { it.emotes }.associateBy { it.id }
        val list = ids.mapNotNull { byId[it] }
            .filter { !it.subscribersOnly || it.channelId != channelId || subscribed }
            .map { if (it.subscribersOnly) it.copy(subscribersOnly = false) else it }
            .take(dev.xacnio.kciktv.mobile.ui.chat.QuickEmoteBarManager.MAX_STORED_RECENTS)
        if (list.isEmpty()) return null
        return EmoteCategory(id = "Recents", name = "Recents", emotes = list, isRecents = true)
    }

    private fun rememberRecent(e: Emote) {
        val prefs = activity.prefs
        val channelId = room?.channelId?.takeIf { it > 0 }
        val base = (channelId?.let { prefs.getChannelRecentEmoteIds(it) } ?: prefs.recentEmoteIds)
            ?.split(",")?.filter { it.isNotBlank() }?.toMutableList() ?: mutableListOf()
        base.remove(e.id.toString())
        base.add(0, e.id.toString())
        val joined = base.take(dev.xacnio.kciktv.mobile.ui.chat.QuickEmoteBarManager.MAX_STORED_RECENTS).joinToString(",")
        prefs.recentEmoteIds = joined
        if (channelId != null) prefs.setChannelRecentEmoteIds(channelId, joined)
    }

    private fun populateEmotes() {
        val v = b ?: return
        val p = v.roomEmotePanel
        val adapter = emoteAdapter() ?: return
        adapter.setSubscriptionStatus(subscribed)
        adapter.setCurrentChannelId(room?.channelId)
        val cats = listOfNotNull(recentsCategory()) + emoteCategories.filter { it.emotes.isNotEmpty() }
        val keep = shownCats.getOrNull(emoteTab)?.id
        shownCats = cats
        if (cats.isEmpty()) return
        p.emoteLoadingContainer.visibility = View.GONE
        p.emoteRecyclerView.visibility = View.VISIBLE
        emoteTab = cats.indexOfFirst { it.id == keep }.takeIf { it >= 0 }
            ?: cats.indexOfFirst { !it.isRecents && !it.isCollectibles && !it.isGlobal && !it.isEmoji }.takeIf { it >= 0 }
            ?: 0
        adapter.setEmotes(cats[emoteTab].emotes)

        val tabs = p.emoteTabContainer
        tabs.removeAllViews()
        val size = (38 * density).toInt()
        val pad = (7 * density).toInt()
        val gap = (2 * density).toInt()
        fun select(i: Int, animate: Boolean) {
            for (j in 0 until tabs.childCount) {
                val c = tabs.getChildAt(j)
                val on = j == i
                c.setBackgroundResource(if (on) R.drawable.bg_emote_tab_selected else R.drawable.bg_emote_tab)
                val a = if (on) 1f else 0.5f
                if (animate) c.animate().alpha(a).setDuration(150).start() else c.alpha = a
            }
            p.emoteCategoryTitle.text = categoryTitle(cats[i])
            tabs.getChildAt(i)?.let { tab ->
                p.emoteTabScroll.post {
                    val l = tab.left - size
                    val r = tab.right + size - p.emoteTabScroll.width
                    when {
                        l < p.emoteTabScroll.scrollX -> p.emoteTabScroll.smoothScrollTo(l.coerceAtLeast(0), 0)
                        r > p.emoteTabScroll.scrollX -> p.emoteTabScroll.smoothScrollTo(r, 0)
                    }
                }
            }
        }
        cats.forEachIndexed { i, c ->
            val tab = android.widget.ImageView(activity).apply {
                layoutParams = LinearLayout.LayoutParams(size, size).apply { marginStart = gap; marginEnd = gap }
                setPadding(pad, pad, pad, pad)
                scaleType = android.widget.ImageView.ScaleType.FIT_CENTER
                contentDescription = categoryTitle(c)
            }
            val icon = when {
                c.isRecents -> R.drawable.ic_history
                c.isGlobal -> R.drawable.ic_globe
                c.isEmoji -> R.drawable.ic_emoji
                c.isCollectibles -> R.drawable.ic_collectibles
                else -> 0
            }
            if (icon != 0) {
                tab.setImageResource(icon)
                tab.setColorFilter(Color.WHITE)
            } else {
                val pic = c.profilePic
                val first = c.emotes.firstOrNull()?.id
                if (pic != null) {
                    Glide.with(activity).load(pic).circleCrop().into(tab)
                } else if (first != null) {
                    dev.xacnio.kciktv.shared.ui.utils.EmoteManager.loadSynchronizedEmote(activity, first.toString(), size, tab) { d ->
                        tab.setImageDrawable(d)
                    }
                }
            }
            tab.setOnClickListener {
                if (emoteTab == i) return@setOnClickListener
                emoteTab = i
                adapter.setEmotes(cats[i].emotes)
                p.emoteRecyclerView.scrollToPosition(0)
                p.emoteRecyclerView.alpha = 0.4f
                p.emoteRecyclerView.animate().alpha(1f).setDuration(160).start()
                select(i, animate = true)
            }
            tabs.addView(tab)
        }
        select(emoteTab, animate = false)
    }
}
