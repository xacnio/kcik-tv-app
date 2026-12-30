package dev.xacnio.kciktv.mobile.ui.chats

import android.annotation.SuppressLint
import android.content.res.ColorStateList
import android.graphics.Color
import android.graphics.Typeface
import android.view.KeyEvent
import android.view.LayoutInflater
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.widget.EditText
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import android.widget.Toast
import androidx.core.content.ContextCompat
import androidx.lifecycle.lifecycleScope
import androidx.recyclerview.widget.LinearLayoutManager
import androidx.recyclerview.widget.RecyclerView
import com.bumptech.glide.Glide
import com.google.android.material.bottomsheet.BottomSheetBehavior
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.mobile.ui.glass.GlassPopup
import dev.xacnio.kciktv.mobile.ui.glass.GlassSheet
import dev.xacnio.kciktv.shared.chats.ChatsHub
import dev.xacnio.kciktv.shared.messenger.SecureMessaging
import dev.xacnio.kciktv.shared.data.model.ChatMessage
import dev.xacnio.kciktv.shared.ui.utils.EmoteManager
import dev.xacnio.kciktv.shared.util.MentionStore
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.text.SimpleDateFormat
import java.util.Calendar
import java.util.Date
import java.util.Locale

/** The Chats tab: encrypted conversations and followed chats in one list; each opens on its own screen. */
class ChatsScreenManager(private val activity: MobilePlayerActivity) {

    private val binding get() = activity.binding
    private val screen get() = binding.chatsScreenContainer
    private val density = activity.resources.displayMetrics.density
    private val adapter = RoomsAdapter()
    private var ready = false

    val isVisible: Boolean get() = screen.root.visibility == View.VISIBLE

    private val onHubChanged: () -> Unit = {
        updateNavDot()
        if (isVisible) refresh()
    }

    fun setup() {
        if (ready) return
        ready = true
        screen.chatsRecycler.layoutManager = LinearLayoutManager(activity)
        screen.chatsRecycler.adapter = adapter
        screen.chatsRecycler.itemAnimator = null
        screen.chatsAddButton.setOnClickListener { showAddSheet() }
        screen.chatsEmptyAddButton.setOnClickListener { showAddSheet() }
        screen.chatsMentionsRow.setOnClickListener { showMentionsSheet() }
        screen.chatsSecureRow.setOnClickListener { SecureInbox.show(activity) }
        screen.chatsSecureButton.setOnClickListener { SecureInbox.show(activity) }
        ChatsHub.addListener(onHubChanged)
        SecureMessaging.addListener(secureChanged)
        updateNavDot()
    }

    fun release() {
        ChatsHub.removeListener(onHubChanged)
        SecureMessaging.removeListener(secureChanged)
    }

    fun show() {
        setup()
        if (!activity.miniPlayerManager.isMiniPlayerMode) {
            activity.ivsPlayer?.pause()
        }
        binding.mobileHeader.visibility = View.VISIBLE
        screen.root.visibility = View.VISIBLE
        binding.homeScreenContainer.root.visibility = View.GONE
        binding.browseScreenContainer.root.visibility = View.GONE
        binding.followingScreenContainer.root.visibility = View.GONE
        binding.searchContainer.visibility = View.GONE
        binding.channelProfileContainer.root.visibility = View.GONE
        if (!activity.miniPlayerManager.isMiniPlayerMode) {
            binding.playerScreenContainer.visibility = View.GONE
        } else {
            binding.playerScreenContainer.bringToFront()
        }
        activity.updateNavigationBarColor(false)
        activity.isHomeScreenVisible = false
        activity.setCurrentScreen(MobilePlayerActivity.AppScreen.CHATS)
        refresh()
        ChatsHub.fillLasts()
    }

    fun hide() {
        activity.chatRoomScreen.close(animate = false)
        activity.secureChatScreen.close(animate = false)
        if (screen.root.visibility != View.GONE) screen.root.visibility = View.GONE
    }

    fun setTopInset(px: Int) {
        val v = screen.chatsScrollView
        v.setPadding(v.paddingLeft, px, v.paddingRight, v.paddingBottom)
    }

    fun scrollToTop() = screen.chatsScrollView.smoothScrollTo(0, 0)

    private fun updateNavDot() {
        val m = SecureMessaging.get(activity)
        val secure = m?.unreadTotal()?.toInt() ?: 0
        // Message requests waiting count too (else nobody would notice them).
        val requests = runCatching { m?.requests()?.size }.getOrNull() ?: 0
        binding.navChatsDot.visibility = if (ChatsHub.unreadMentions() > 0 || secure > 0 || requests > 0) View.VISIBLE else View.GONE
    }

    private val secureChanged = object : SecureMessaging.Listener {
        override fun onMessage(peer: String, message: uniffi.kciktv_mobile.SecureMessage) = refreshSecure()
        override fun onStatus(peer: String, id: String, status: uniffi.kciktv_mobile.SecureStatus) {
            if (status == uniffi.kciktv_mobile.SecureStatus.READ) refreshSecure()
        }
        override fun onContact(contact: uniffi.kciktv_mobile.SecureContact) = refreshSecure()
        override fun onRelays(connected: Int, total: Int) = refreshSecure()
        override fun onRequest(contact: uniffi.kciktv_mobile.SecureContact) = refreshSecure()
    }

    fun refreshSecure() {
        if (!ready) return
        updateNavDot()
        if (!isVisible) return
        refresh()
    }

    /** Row above the list: turn encrypted messages on while off, else message requests while any wait. */
    private fun renderSecureRow(m: uniffi.kciktv_mobile.SecureMessenger?) {
        val row = screen.chatsSecureRow
        val can = SecureMessaging.canEnable(activity)
        screen.chatsSecureButton.visibility = if (can && m != null) View.VISIBLE else View.GONE
        val requests = m?.requests().orEmpty()
        if (!can || (m != null && requests.isEmpty())) { row.visibility = View.GONE; return }
        row.visibility = View.VISIBLE
        if (m == null) {
            screen.chatsSecureTitle.text = activity.getString(R.string.secure_title)
            screen.chatsSecureSub.text = activity.getString(R.string.secure_sub_off)
            screen.chatsSecureCount.visibility = View.GONE
            return
        }
        val first = requests.first()
        screen.chatsSecureTitle.text = activity.getString(R.string.secure_requests)
        screen.chatsSecureSub.text = first.messages.lastOrNull()?.let { "${first.contact.kickName}: ${it.text}" } ?: first.contact.kickName
        screen.chatsSecureCount.visibility = View.VISIBLE
        screen.chatsSecureCount.text = if (requests.size > 99) "99+" else requests.size.toString()
    }

    private fun refresh() {
        val rooms = ChatsHub.rooms()
        val m = SecureMessaging.get(activity)
        // Pinned first (as the messenger orders them), then the latest.
        val secure = m?.conversations().orEmpty().filter { it.last != null || it.prefs.pinnedAt > 0uL }
        adapter.submit(secure, rooms)
        renderSecureRow(m)
        screen.chatsEmptyState.visibility = if (rooms.isEmpty() && secure.isEmpty()) View.VISIBLE else View.GONE
        screen.chatsMentionsRow.visibility =
            if (rooms.isNotEmpty() && activity.prefs.isLoggedIn) View.VISIBLE else View.GONE
        val mentions = ChatsHub.unreadMentions()
        screen.chatsMentionsCount.visibility = if (mentions > 0) View.VISIBLE else View.GONE
        screen.chatsMentionsCount.text = if (mentions > 99) "99+" else mentions.toString()
        updateNavDot()
    }

    private fun openRoom(room: ChatsHub.Room) {
        ChatsHub.markRead(room.chatroomId)
        if (!isVisible) show()
        activity.chatRoomScreen.open(room)
    }

    /** Opens a mention notification's chat, looked up if it's no longer in the list. */
    fun openRoomBySlug(slug: String) {
        // Watching full screen: the stream goes on in the mini player above the chat.
        if (binding.playerScreenContainer.visibility == View.VISIBLE &&
            !activity.miniPlayerManager.isMiniPlayerMode && activity.isStreamPlaying
        ) activity.enterMiniPlayerMode()
        val known = ChatsHub.rooms().firstOrNull { it.slug.equals(slug, true) }
        if (known != null) { openRoom(known); return }
        activity.lifecycleScope.launch {
            val room = runCatching { ChatsHub.lookup(slug) }.getOrNull() ?: return@launch
            openRoom(room)
        }
    }

    @SuppressLint("InflateParams")
    fun showAddSheet() {
        val dialog = GlassSheet.dialog(activity)
        val view = activity.layoutInflater.inflate(R.layout.bottom_sheet_chats_add, null)
        dialog.setContentView(view)
        dialog.window?.setSoftInputMode(
            WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE or WindowManager.LayoutParams.SOFT_INPUT_STATE_VISIBLE
        )
        dialog.behavior.state = BottomSheetBehavior.STATE_EXPANDED
        dialog.behavior.skipCollapsed = true

        val input = view.findViewById<EditText>(R.id.chatsAddInput)
        val progress = view.findViewById<View>(R.id.chatsAddProgress)
        val error = view.findViewById<TextView>(R.id.chatsAddError)
        val desc = view.findViewById<TextView>(R.id.chatsAddDesc)
        val confirm = view.findViewById<com.google.android.material.button.MaterialButton>(R.id.chatsAddConfirm)
        val kind = view.findViewById<android.widget.RadioGroup>(R.id.chatsNewKind)
        var busy = false
        // A private (encrypted) message needs a Kick account; signed out only channels are added.
        val canPrivate = SecureMessaging.canEnable(activity)
        var private = canPrivate

        fun showKind() {
            input.setHint(if (private) R.string.chats_new_private_hint else R.string.chats_add_hint)
            desc.setText(if (private) R.string.chats_new_private_desc else R.string.chats_add_desc)
            confirm.setText(if (private) R.string.chats_new_write else R.string.chats_add_button)
            error.visibility = View.GONE
        }
        kind.visibility = if (canPrivate) View.VISIBLE else View.GONE
        kind.check(if (private) R.id.chatsNewPrivate else R.id.chatsNewChannel)
        kind.setOnCheckedChangeListener { _, id ->
            private = id == R.id.chatsNewPrivate
            showKind()
        }
        showKind()

        fun fail(text: String) {
            error.text = text
            error.visibility = View.VISIBLE
        }

        fun submit() {
            val text = input.text?.toString()?.trim().orEmpty()
            if (text.isEmpty() || busy) return
            if (private && !SecureMessaging.isEnabled(activity)) {
                // Not turned on yet: the encrypted messages sheet says how.
                dialog.dismiss()
                SecureInbox.show(activity)
                return
            }
            busy = true
            error.visibility = View.GONE
            progress.visibility = View.VISIBLE
            confirm.isEnabled = false
            activity.lifecycleScope.launch {
                if (private) {
                    // A name or a link to their channel.
                    val name = text.trimEnd('/').substringAfterLast('/').removePrefix("@")
                    val r = runCatching { SecureInbox.findUser(activity, name) }.getOrNull()
                    busy = false
                    progress.visibility = View.GONE
                    confirm.isEnabled = true
                    when (r) {
                        is SecureInbox.Lookup.Found -> {
                            dialog.dismiss()
                            activity.secureChatScreen.open(r.contact)
                        }
                        is SecureInbox.Lookup.NoKcik -> fail(activity.getString(R.string.secure_not_found, r.name))
                        is SecureInbox.Lookup.Unproven -> fail(activity.getString(R.string.secure_kick_unproven_found, r.name))
                        SecureInbox.Lookup.NoUser -> fail(activity.getString(R.string.secure_user_not_found))
                        SecureInbox.Lookup.Off, null -> {
                            dialog.dismiss()
                            SecureInbox.show(activity)
                        }
                    }
                    return@launch
                }
                val room = runCatching { ChatsHub.lookup(text) }.getOrNull()
                busy = false
                progress.visibility = View.GONE
                confirm.isEnabled = true
                if (room == null) {
                    fail(activity.getString(R.string.chats_add_not_found))
                    return@launch
                }
                ChatsHub.add(room)
                Toast.makeText(activity, R.string.chats_added, Toast.LENGTH_SHORT).show()
                dialog.dismiss()
                if (isVisible) refresh()
            }
        }

        confirm.setOnClickListener { submit() }
        input.setOnEditorActionListener { _, actionId, event ->
            if (actionId == EditorInfo.IME_ACTION_DONE ||
                (event?.keyCode == KeyEvent.KEYCODE_ENTER && event.action == KeyEvent.ACTION_DOWN)
            ) {
                submit(); true
            } else false
        }
        dialog.setOnShowListener {
            input.requestFocus()
            input.postDelayed({
                (activity.getSystemService(android.content.Context.INPUT_METHOD_SERVICE) as InputMethodManager)
                    .showSoftInput(input, InputMethodManager.SHOW_IMPLICIT)
            }, 150)
        }
        dialog.show()
    }

    /** Adds a channel whose details are already known (the channel profile's menu). */
    fun addKnown(room: ChatsHub.Room) {
        ChatsHub.add(room)
        Toast.makeText(activity, R.string.chats_added, Toast.LENGTH_SHORT).show()
    }

    private fun showRoomMenu(anchor: View, room: ChatsHub.Room) {
        val list = LinearLayout(activity).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(0, (6 * density).toInt(), 0, (6 * density).toInt())
        }
        lateinit var popup: GlassPopup
        val row = LinearLayout(activity).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = android.view.Gravity.CENTER_VERTICAL
            setPadding((16 * density).toInt(), (12 * density).toInt(), (16 * density).toInt(), (12 * density).toInt())
            background = ContextCompat.getDrawable(activity, R.drawable.bg_item_ripple)
            setOnClickListener {
                popup.dismiss()
                ChatsHub.remove(room.chatroomId)
                refresh()
            }
        }
        row.addView(ImageView(activity).apply {
            setImageResource(R.drawable.ic_delete)
            imageTintList = ColorStateList.valueOf(Color.parseColor("#FF6B6B"))
        }, LinearLayout.LayoutParams((20 * density).toInt(), (20 * density).toInt()))
        row.addView(TextView(activity).apply {
            text = activity.getString(R.string.chats_remove)
            textSize = 14.5f
            setTextColor(Color.parseColor("#FF6B6B"))
        }, LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT).apply {
            marginStart = (14 * density).toInt()
        })
        list.addView(row, LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT))
        popup = GlassPopup(activity, list, (230 * density).toInt(), { listOf<View>(screen.root) })
        popup.showAsDropDown(anchor, -(anchor.height / 3))
    }

    @SuppressLint("InflateParams")
    private fun showMentionsSheet() {
        val me = activity.prefs.username
        if (me.isNullOrBlank()) return
        val dialog = GlassSheet.dialog(activity)
        val view = activity.layoutInflater.inflate(R.layout.bottom_sheet_chats_mentions, null)
        dialog.setContentView(view)
        val recycler = view.findViewById<RecyclerView>(R.id.chatsMentionsRecycler)
        val empty = view.findViewById<View>(R.id.chatsMentionsEmpty)
        recycler.layoutManager = LinearLayoutManager(activity)
        recycler.layoutParams = recycler.layoutParams.apply {
            height = ViewGroup.LayoutParams.WRAP_CONTENT
        }
        ChatsHub.readMentions()
        val rooms = ChatsHub.rooms()
        activity.lifecycleScope.launch {
            val items = withContext(Dispatchers.IO) {
                rooms.flatMap { room ->
                    runCatching { MentionStore.load(activity, me, room.slug) }.getOrDefault(mutableListOf())
                        .map { room to it }
                }.sortedByDescending { it.second.createdAt }.take(200)
            }
            empty.visibility = if (items.isEmpty()) View.VISIBLE else View.GONE
            recycler.adapter = MentionsListAdapter(items) { room ->
                dialog.dismiss()
                openRoom(room)
            }
            val max = (activity.resources.displayMetrics.heightPixels * 0.66f).toInt()
            recycler.post {
                if (recycler.height > max) recycler.layoutParams = recycler.layoutParams.apply { height = max }
            }
        }
        dialog.show()
    }

    private fun avatarOf(room: ChatsHub.Room): String =
        room.avatar?.takeIf { it.isNotBlank() } ?: uniffi.kciktv_mobile.defaultAvatarUrl(room.slug)

    private fun shortTime(millis: Long): String {
        val now = Calendar.getInstance()
        val then = Calendar.getInstance().apply { timeInMillis = millis }
        val sameDay = now.get(Calendar.YEAR) == then.get(Calendar.YEAR) &&
            now.get(Calendar.DAY_OF_YEAR) == then.get(Calendar.DAY_OF_YEAR)
        val pattern = when {
            sameDay -> "HH:mm"
            now.timeInMillis - millis < 6L * 24 * 3600 * 1000 -> "EEE"
            else -> "dd.MM"
        }
        return SimpleDateFormat(pattern, Locale.getDefault()).format(Date(millis))
    }

    private sealed class Item {
        /** A group's name: private (encrypted) apart from public (a channel's chat). */
        class Header(val text: Int) : Item()
        class Secure(val c: uniffi.kciktv_mobile.SecureConversation) : Item()
        class Room(val room: ChatsHub.Room) : Item()
    }

    private fun showSecureMenu(@Suppress("UNUSED_PARAMETER") anchor: View, c: uniffi.kciktv_mobile.SecureConversation) {
        SecureChatActions.show(activity, c.contact, inChat = false, changed = { refresh() })
    }

    private inner class RoomsAdapter : RecyclerView.Adapter<RecyclerView.ViewHolder>() {
        private var items: List<Item> = emptyList()

        @SuppressLint("NotifyDataSetChanged")
        fun submit(secure: List<uniffi.kciktv_mobile.SecureConversation>, rooms: List<ChatsHub.Room>) {
            items = buildList {
                if (secure.isNotEmpty()) add(Item.Header(R.string.secure_title))
                secure.forEach { add(Item.Secure(it)) }
                if (rooms.isNotEmpty()) add(Item.Header(R.string.chats_section_channels))
                rooms.forEach { add(Item.Room(it)) }
            }
            notifyDataSetChanged()
        }

        private inner class HeaderHolder(val text: TextView) : RecyclerView.ViewHolder(text)

        inner class Holder(v: View) : RecyclerView.ViewHolder(v) {
            val avatar: ImageView = v.findViewById(R.id.chatRoomAvatar)
            val name: TextView = v.findViewById(R.id.chatRoomName)
            val verified: View = v.findViewById(R.id.chatRoomVerified)
            val time: TextView = v.findViewById(R.id.chatRoomTime)
            val last: TextView = v.findViewById(R.id.chatRoomLast)
            val badge: TextView = v.findViewById(R.id.chatRoomBadge)
        }

        override fun getItemViewType(position: Int) = if (items[position] is Item.Header) 1 else 0

        override fun onCreateViewHolder(parent: ViewGroup, viewType: Int): RecyclerView.ViewHolder =
            if (viewType == 1) {
                HeaderHolder(TextView(parent.context).apply {
                    layoutParams = RecyclerView.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
                    setPadding((16 * density).toInt(), (14 * density).toInt(), (16 * density).toInt(), (4 * density).toInt())
                    textSize = 13f
                    typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
                    setTextColor(0xFF8C9099.toInt())
                })
            } else {
                Holder(LayoutInflater.from(parent.context).inflate(R.layout.item_chat_room, parent, false))
            }

        override fun getItemCount() = items.size

        /** An encrypted conversation: a lock by the name (green: proven, yellow: its key changed). */
        private fun bindSecure(h: Holder, c: uniffi.kciktv_mobile.SecureConversation) {
            val name = c.contact.kickName
            h.name.text = name
            (h.verified as ImageView).apply {
                visibility = View.VISIBLE
                setImageResource(R.drawable.ic_lock)
                imageTintList = ColorStateList.valueOf(
                    when {
                        c.contact.keyChanged -> 0xFFFFC857.toInt()
                        c.contact.verified || c.contact.kickVerified -> 0xFF53FC18.toInt()
                        else -> 0x99FFFFFF.toInt()
                    }
                )
            }
            Glide.with(activity)
                .load(ChatAvatars.get(name.lowercase(), name) ?: uniffi.kciktv_mobile.defaultAvatarUrl(name.lowercase()))
                .circleCrop().into(h.avatar)
            val last = c.last
            h.last.setTag(R.id.emote_render_token, null)
            val preview = last?.let { if (it.mine) activity.getString(R.string.secure_you, it.text) else it.text }
            if (preview != null && dev.xacnio.kciktv.shared.util.EmoteTags.find(preview).isNotEmpty()) {
                EmoteManager.renderEmoteText(h.last, preview, (h.last.textSize * 1.25f).toInt())
            } else h.last.text = preview
                ?: activity.getString(R.string.secure_e2e)
            val p = c.prefs
            val muted = SecureChatActions.isMuted(p)
            val unread = c.unread > 0u || p.markedUnread
            h.last.setTextColor(if (unread) 0xD9FFFFFF.toInt() else 0xFF9AA0A8.toInt())
            val small = (14 * density).toInt()
            h.time.setCompoundDrawablesRelative(
                if (p.pinnedAt > 0uL) ContextCompat.getDrawable(activity, R.drawable.ic_pin)?.mutate()?.apply {
                    setBounds(0, 0, small, small); setTint(0xFF8C9099.toInt())
                } else null, null, null, null,
            )
            h.time.compoundDrawablePadding = (4 * density).toInt()
            h.last.setCompoundDrawablesRelative(
                null, null,
                if (muted || p.blocked) ContextCompat.getDrawable(activity, if (p.blocked) R.drawable.ic_block else R.drawable.ic_volume_off)?.mutate()?.apply {
                    setBounds(0, 0, small, small); setTint(0xFF8C9099.toInt())
                } else null, null,
            )
            h.last.compoundDrawablePadding = (6 * density).toInt()
            if (last != null) {
                h.time.visibility = View.VISIBLE
                h.time.text = shortTime(last.at.toLong() * 1000)
            } else {
                h.time.visibility = View.GONE
            }
            h.name.typeface = Typeface.create("sans-serif-medium", if (unread) Typeface.BOLD else Typeface.NORMAL)
            h.time.setTextColor(if (unread && !muted) 0xFF53FC18.toInt() else 0xFF8C9099.toInt())
            if (unread) {
                h.badge.visibility = View.VISIBLE
                // Marked unread with nothing new: a dot. Muted: grey.
                h.badge.text = when {
                    c.unread == 0u -> ""
                    c.unread > 99u -> "99+"
                    else -> c.unread.toString()
                }
                h.badge.backgroundTintList = if (muted) ColorStateList.valueOf(0x40FFFFFF) else null
                h.badge.setTextColor(Color.WHITE)
            } else {
                h.badge.visibility = View.GONE
            }
            h.itemView.setOnClickListener { activity.secureChatScreen.open(c.contact) }
            h.itemView.setOnLongClickListener {
                showSecureMenu(it, c)
                true
            }
        }

        override fun onBindViewHolder(holder: RecyclerView.ViewHolder, position: Int) {
            val item = items[position]
            if (item is Item.Header) { (holder as HeaderHolder).text.setText(item.text); return }
            val h = holder as Holder
            if (item is Item.Secure) { bindSecure(h, item.c); return }
            val room = (item as Item.Room).room
            val g = ChatsHub.glance(room.chatroomId)
            h.time.setCompoundDrawablesRelative(null, null, null, null)
            h.last.setCompoundDrawablesRelative(null, null, null, null)
            h.name.text = room.name
            (h.verified as ImageView).apply {
                setImageResource(R.drawable.ic_verified)
                imageTintList = null
            }
            h.verified.visibility = if (room.verified) View.VISIBLE else View.GONE
            Glide.with(activity).load(avatarOf(room)).circleCrop().into(h.avatar)

            val last = g.last
            if (last == null) {
                h.last.setTag(R.id.emote_render_token, null)
                h.last.text = activity.getString(R.string.chats_no_messages)
                h.last.setTextColor(0x66FFFFFF)
                h.time.visibility = View.GONE
            } else {
                val who = if (last.mine) activity.getString(R.string.chats_you) else last.name
                EmoteManager.renderEmoteText(h.last, "$who: ${last.text}", (h.last.textSize * 1.25f).toInt())
                h.last.setTextColor(if (g.unread > 0) 0xD9FFFFFF.toInt() else 0xFF9AA0A8.toInt())
                h.time.visibility = View.VISIBLE
                h.time.text = shortTime(last.time)
            }
            val unread = g.unread > 0
            h.name.typeface = Typeface.create("sans-serif-medium", if (unread) Typeface.BOLD else Typeface.NORMAL)
            h.time.setTextColor(if (unread) 0xFF53FC18.toInt() else 0xFF8C9099.toInt())

            if (unread || g.mentions > 0) {
                val n = if (g.unread > 99) "99+" else g.unread.toString()
                h.badge.visibility = View.VISIBLE
                if (g.mentions > 0) {
                    h.badge.text = if (g.unread > 0) "@ $n" else "@"
                    h.badge.backgroundTintList = ColorStateList.valueOf(0x3353FC18)
                    h.badge.setTextColor(0xFF53FC18.toInt())
                } else {
                    h.badge.text = n
                    h.badge.backgroundTintList = null
                    h.badge.setTextColor(Color.WHITE)
                }
            } else {
                h.badge.visibility = View.GONE
            }

            h.itemView.setOnClickListener { openRoom(room) }
            h.itemView.setOnLongClickListener {
                showRoomMenu(it, room)
                true
            }
        }
    }

    private inner class MentionsListAdapter(
        private val items: List<Pair<ChatsHub.Room, ChatMessage>>,
        private val onOpen: (ChatsHub.Room) -> Unit,
    ) : RecyclerView.Adapter<MentionsListAdapter.Holder>() {

        inner class Holder(v: View) : RecyclerView.ViewHolder(v) {
            val avatar: ImageView = v.findViewById(R.id.mentionRoomAvatar)
            val sender: TextView = v.findViewById(R.id.mentionSender)
            val where: TextView = v.findViewById(R.id.mentionWhere)
            val text: TextView = v.findViewById(R.id.mentionText)
        }

        override fun onCreateViewHolder(parent: ViewGroup, viewType: Int) =
            Holder(LayoutInflater.from(parent.context).inflate(R.layout.item_chats_mention, parent, false))

        override fun getItemCount() = items.size

        override fun onBindViewHolder(h: Holder, position: Int) {
            val (room, msg) = items[position]
            Glide.with(activity).load(avatarOf(room)).circleCrop().into(h.avatar)
            h.sender.text = msg.sender.username
            h.sender.setTextColor(runCatching { Color.parseColor(msg.sender.color ?: "#53FC18") }.getOrDefault(0xFF53FC18.toInt()))
            h.where.text = "· ${room.name} · ${shortTime(msg.createdAt)}"
            EmoteManager.renderEmoteText(h.text, msg.content, (h.text.textSize * 1.4f).toInt())
            h.itemView.setOnClickListener { onOpen(room) }
        }
    }
}
