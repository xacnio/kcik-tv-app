package dev.xacnio.kciktv.mobile.ui.chats

import android.content.ClipData
import androidx.lifecycle.lifecycleScope
import kotlinx.coroutines.launch
import android.content.ClipboardManager
import android.content.Context
import android.graphics.Color
import android.graphics.drawable.GradientDrawable
import android.text.format.DateUtils
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.TextView
import android.widget.Toast
import androidx.activity.OnBackPressedCallback
import androidx.constraintlayout.widget.ConstraintLayout
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.recyclerview.widget.LinearLayoutManager
import androidx.recyclerview.widget.RecyclerView
import com.bumptech.glide.Glide
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.databinding.LayoutChatRoomBinding
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.shared.messenger.SecureMessaging
import uniffi.kciktv_mobile.SecureContact
import uniffi.kciktv_mobile.SecureException
import uniffi.kciktv_mobile.SecureMessage
import uniffi.kciktv_mobile.SecureStatus
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/** An end-to-end encrypted conversation with another KCIKTV user ([SecureMessaging]), laid out like [ChatRoomScreen]. */
class SecureChatScreen(private val activity: MobilePlayerActivity) {

    private val density = activity.resources.displayMetrics.density
    private var b: LayoutChatRoomBinding? = null
    private val adapter = Adapter()
    private var contact: SecureContact? = null
    private var banner: TextView? = null
    private var covered = false
    private var replyTo: SecureMessage? = null
    private var blockedBar: LinearLayout? = null
    /** Either Kick account not proven by its bio: why nothing can be written, and what to do. */
    private var proofBar: LinearLayout? = null
    /** The composer is away (blocked or unproven). */
    private var locked = false

    val isOpen: Boolean get() = contact != null

    private val back = object : OnBackPressedCallback(false) {
        override fun handleOnBackPressed() = if (emoji?.view?.visibility == View.VISIBLE) hideEmoji() else close()
    }

    private var emoji: EmojiPanel? = null

    private val listener = object : SecureMessaging.Listener {
        override fun onMessage(peer: String, message: SecureMessage) {
            if (peer != contact?.identity) return
            adapter.add(message)
            // Read only when it is really on screen (else when the app comes back).
            if (SecureMessaging.isOnScreen(peer)) SecureMessaging.get(activity)?.markRead(peer)
            b?.roomEmpty?.visibility = View.GONE
            scrollToBottom(smooth = true)
        }

        override fun onStatus(peer: String, id: String, status: SecureStatus) {
            if (peer == contact?.identity) adapter.setStatus(id, status)
        }

        override fun onContact(contact: SecureContact) {
            if (contact.identity == this@SecureChatScreen.contact?.identity) {
                this@SecureChatScreen.contact = contact
                applyContact()
            }
        }

        override fun onRelays(connected: Int, total: Int) = applyContact()

        override fun onOwnProof() = applyBlocked()

        override fun onPresence(peer: String, online: Boolean, lastSeen: Long) {
            if (peer == contact?.identity) applyContact()
        }
    }

    /** "Online" fades on its own when no word comes: the header is read again now and then. */
    private val presenceTick = object : Runnable {
        override fun run() {
            applyContact()
            b?.root?.postDelayed(this, 60_000)
        }
    }

    private val avatarsChanged: () -> Unit = { contact?.let { loadAvatar(it) } }

    init {
        activity.onBackPressedDispatcher.addCallback(activity, back)
    }

    fun open(c: SecureContact) {
        val m = SecureMessaging.get(activity) ?: return
        val v = ensureView()
        if (contact != null) detach()
        contact = c
        covered = false
        locked = false
        v.roomName.text = c.kickName
        v.roomInput.setText("")
        v.roomLoading.visibility = View.GONE
        setReply(null)
        loadAvatar(c)
        applyContact()
        applyBlocked()

        adapter.set(m.messages(c.identity, null, 200u))
        m.markRead(c.identity)
        v.roomEmpty.visibility = if (adapter.itemCount == 0) View.VISIBLE else View.GONE
        SecureMessaging.addListener(listener)
        SecureMessaging.openPeer = c.identity
        SecureMessaging.clearNotification(c.identity)
        // Their Kick bio read again (at most every ten minutes): proven only while it carries their code.
        SecureMessaging.checkBio(c.identity, false)
        v.root.removeCallbacks(presenceTick)
        v.root.postDelayed(presenceTick, 60_000)
        ChatAvatars.addListener(avatarsChanged)
        back.isEnabled = true

        v.root.visibility = View.VISIBLE
        ViewCompat.getRootWindowInsets(activity.window.decorView)?.let { applyInsets(v.root, it) }
        ViewCompat.requestApplyInsets(v.root)
        v.root.translationX = v.root.width.takeIf { it > 0 }?.toFloat() ?: activity.resources.displayMetrics.widthPixels.toFloat()
        v.root.animate().translationX(0f).setDuration(240)
            .setInterpolator(androidx.interpolator.view.animation.FastOutSlowInInterpolator()).start()
        v.roomRecycler.post { scrollToBottom(smooth = false) }
    }

    fun close(animate: Boolean = true) {
        val v = b ?: return
        if (contact == null) return
        hideKeyboard()
        hideEmoji()
        detach()
        if (animate && v.root.isShown) {
            v.root.animate().translationX(v.root.width.toFloat()).setDuration(200)
                .setInterpolator(androidx.interpolator.view.animation.FastOutLinearInInterpolator())
                .withEndAction { if (contact == null) v.root.visibility = View.GONE }
                .start()
        } else {
            v.root.animate().cancel()
            v.root.visibility = View.GONE
        }
    }

    private fun detach() {
        b?.root?.removeCallbacks(presenceTick)
        SecureMessaging.removeListener(listener)
        SecureMessaging.openPeer = null
        ChatAvatars.removeListener(avatarsChanged)
        contact = null
        back.isEnabled = false
        activity.chatsScreenManager.refreshSecure()
    }

    /** The full player came up over it / went back to the mini player. */
    fun setCovered(on: Boolean) {
        val v = b ?: return
        if (contact == null || covered == on) return
        covered = on
        SecureMessaging.openPeer = if (on) null else contact?.identity
        if (!on) contact?.let { c -> if (SecureMessaging.isOnScreen(c.identity)) SecureMessaging.get(activity)?.markRead(c.identity) }
        if (on) hideKeyboard()
        v.root.visibility = if (on) View.GONE else View.VISIBLE
        back.isEnabled = !on
    }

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
        val ab = activity.binding
        v.root.elevation = (maxOf(ab.mobileHeader.elevation, ab.bottomNavContainer.elevation) + 3f).coerceAtMost(MINI_PLAYER_ELEVATION - 1f)
        v.root.visibility = View.GONE
        root.addView(v.root)
        ViewCompat.setOnApplyWindowInsetsListener(v.root) { view, insets ->
            applyInsets(view, insets)
            insets
        }

        // The emote button opens Unicode emoji here.
        v.roomEmote.setOnClickListener { toggleEmoji() }
        v.roomInput.setOnClickListener { hideEmoji() }
        v.roomInput.setOnFocusChangeListener { _, has -> if (has) hideEmoji() }
        v.roomWatch.visibility = View.GONE
        v.roomLive.visibility = View.GONE
        v.roomVerified.setImageResource(R.drawable.ic_lock)
        v.roomEmpty.text = activity.getString(R.string.secure_no_messages)
        v.roomEmpty.gravity = Gravity.CENTER
        v.roomEmpty.setPadding(dp(32), 0, dp(32), 0)
        v.roomInput.hint = activity.getString(R.string.secure_input_hint)
        v.roomInput.filters = arrayOf(android.text.InputFilter.LengthFilter(4000))
        v.roomInput.maxLines = 5

        val warn = TextView(activity).apply {
            setTextColor(0xFFFFC857.toInt())
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12.5f)
            setPadding(dp(16), dp(10), dp(16), dp(10))
            setBackgroundColor(0x1FFFC857)
            visibility = View.GONE
            setOnClickListener {
                val c = contact ?: return@setOnClickListener
                val again = c.keyRejected?.toInt()?.let { it > 0 } == true
                if (again || (c.keyRequired && !c.hasKey && !adapter.hasTheirs())) {
                    SecureChatActions.askKey(activity, c) {
                        SecureMessaging.get(activity)?.contact(c.identity)?.let { u -> contact = u }
                        applyContact()
                    }
                } else showSafety()
            }
        }
        (v.root as LinearLayout).addView(warn, 2, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        banner = warn

        v.roomRecycler.layoutManager = LinearLayoutManager(activity).apply { stackFromEnd = true }
        v.roomRecycler.adapter = adapter
        v.roomRecycler.itemAnimator = null
        v.roomRecycler.addOnScrollListener(object : RecyclerView.OnScrollListener() {
            override fun onScrolled(rv: RecyclerView, dx: Int, dy: Int) {
                v.roomJump.visibility = if (rv.canScrollVertically(1) && dy < 0) View.VISIBLE
                else if (!rv.canScrollVertically(1)) View.GONE else v.roomJump.visibility
            }
        })
        v.roomJump.setOnClickListener { scrollToBottom(smooth = true) }

        v.roomHeader.addView(android.widget.ImageView(activity).apply {
            setImageResource(R.drawable.ic_more_vert)
            imageTintList = android.content.res.ColorStateList.valueOf(0xD9FFFFFF.toInt())
            setPadding(dp(10), dp(10), dp(10), dp(10))
            background = android.util.TypedValue().let { tv ->
                activity.theme.resolveAttribute(android.R.attr.selectableItemBackgroundBorderless, tv, true)
                androidx.core.content.ContextCompat.getDrawable(activity, tv.resourceId)
            }
            contentDescription = activity.getString(R.string.secure_options)
            setOnClickListener { showMenu() }
        }, LinearLayout.LayoutParams(dp(44), dp(44)))
        v.roomReplyClose.setOnClickListener { setReply(null) }
        val inputRow = v.roomSend.parent as View
        blockedBar = LinearLayout(activity).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER
            setPadding(dp(16), dp(12), dp(16), dp(14))
            visibility = View.GONE
            addView(TextView(activity).apply {
                setTextColor(0xFF8C9099.toInt())
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
                gravity = Gravity.CENTER
            })
            addView(TextView(activity).apply {
                text = activity.getString(R.string.secure_unblock)
                setTextColor(0xFF53FC18.toInt())
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 14.5f)
                typeface = android.graphics.Typeface.create("sans-serif-medium", android.graphics.Typeface.NORMAL)
                gravity = Gravity.CENTER
                setPadding(dp(18), dp(8), dp(18), dp(8))
                setOnClickListener {
                    val c = contact ?: return@setOnClickListener
                    val m = SecureMessaging.get(activity) ?: return@setOnClickListener
                    m.setChatPrefs(c.identity, m.chatPrefs(c.identity).copy(blocked = false))
                    applyBlocked()
                    applyContact()
                }
            }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = dp(4) })
        }
        val column = v.root as LinearLayout
        column.addView(blockedBar, column.indexOfChild(inputRow) + 1, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        proofBar = LinearLayout(activity).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER
            setPadding(dp(16), dp(12), dp(16), dp(14))
            setBackgroundColor(0x14FFC857)
            visibility = View.GONE
            addView(TextView(activity).apply {
                setTextColor(0xFFFFC857.toInt())
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
                setLineSpacing(0f, 1.12f)
                gravity = Gravity.CENTER
            })
            addView(TextView(activity).apply {
                setTextColor(0xFF53FC18.toInt())
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 14.5f)
                typeface = android.graphics.Typeface.create("sans-serif-medium", android.graphics.Typeface.NORMAL)
                gravity = Gravity.CENTER
                setPadding(dp(18), dp(8), dp(18), dp(8))
                setOnClickListener {
                    val c = contact ?: return@setOnClickListener
                    val m = SecureMessaging.get(activity) ?: return@setOnClickListener
                    if (!m.ownProven()) {
                        // The encrypted messages sheet shows the code and checks the bio.
                        hideKeyboard()
                        SecureInbox.show(activity)
                        return@setOnClickListener
                    }
                    SecureMessaging.checkBio(c.identity, true) { ok ->
                        if (contact?.identity != c.identity) return@checkBio
                        Toast.makeText(
                            activity,
                            if (ok) activity.getString(R.string.secure_kick_verified) else activity.getString(R.string.secure_bio_not_found, c.kickName),
                            Toast.LENGTH_LONG
                        ).show()
                    }
                }
            }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = dp(4) })
        }
        column.addView(proofBar, column.indexOfChild(blockedBar) + 1, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))

        v.roomBack.setOnClickListener { close() }
        v.roomChannel.setOnClickListener { showSafety() }
        v.roomSend.setOnClickListener { send() }
        v.roomInput.setOnEditorActionListener { _, id, _ ->
            if (id == EditorInfo.IME_ACTION_SEND) { send(); true } else false
        }
        b = v
        return v
    }

    private fun applyContact() {
        val v = b ?: return
        val c = contact ?: return
        // The lock: green once the Kick account is proven (or the safety code compared).
        v.roomVerified.visibility = if (c.kickVerified || c.verified) View.VISIBLE else View.GONE
        v.roomVerified.setColorFilter(0xFF53FC18.toInt())
        val parts = ArrayList<String>()
        SecureMessaging.get(activity)?.let { m ->
            val p = runCatching { m.presence(c.identity) }.getOrNull()
            when {
                p == null -> {}
                p.online -> parts += activity.getString(R.string.secure_online)
                p.lastSeen > 0uL -> parts += activity.getString(R.string.secure_last_seen, lastSeenText(p.lastSeen.toLong() * 1000))
            }
        }
        parts += activity.getString(
            when {
                c.kickVerified -> R.string.secure_kick_verified
                SecureMessaging.isChecking(c.identity) -> R.string.secure_kick_checking
                else -> R.string.secure_e2e
            }
        )
        if (c.verified) parts += activity.getString(R.string.secure_code_matched)
        if (SecureChatActions.isMuted(SecureChatActions.prefs(activity, c.identity))) parts += activity.getString(R.string.secure_muted)
        if (SecureMessaging.relaysTotal > 0 && SecureMessaging.relaysUp == 0) parts += activity.getString(R.string.secure_connecting)
        v.roomStatus.text = parts.joinToString(" · ")
        // They require a key from strangers and haven't written to us.
        val needKey = c.keyRequired && !c.hasKey && !adapter.hasTheirs()
        val rejected = c.keyRejected
        banner?.let {
            when {
                // They rejected our message: wrong key.
                rejected != null -> {
                    it.visibility = View.VISIBLE
                    it.setTextColor(0xFFFF6B6B.toInt())
                    it.setBackgroundColor(0x1FFF6B6B)
                    it.text = if (rejected.toInt() == 0) activity.getString(R.string.secure_key_locked, c.kickName)
                    else activity.getString(R.string.secure_key_wrong, rejected.toInt())
                }
                needKey -> {
                    it.visibility = View.VISIBLE
                    it.setTextColor(0xFFFFC857.toInt())
                    it.setBackgroundColor(0x1FFFC857)
                    it.text = activity.getString(R.string.secure_key_needed, c.kickName)
                }
                c.keyChanged -> {
                    it.visibility = View.VISIBLE
                    it.setTextColor(0xFFFFC857.toInt())
                    it.setBackgroundColor(0x1FFFC857)
                    it.text = activity.getString(R.string.secure_key_changed, c.kickName)
                }
                // Not proven (their bio lacks their code): said where the composer was.
                else -> it.visibility = View.GONE
            }
        }
        applyBlocked()
    }

    private fun lastSeenText(at: Long): String {
        val now = System.currentTimeMillis()
        if (now - at < 60_000) return activity.getString(R.string.secure_just_now)
        return android.text.format.DateUtils.getRelativeTimeSpanString(
            at, now, android.text.format.DateUtils.MINUTE_IN_MILLIS, android.text.format.DateUtils.FORMAT_ABBREV_RELATIVE
        ).toString()
    }

    private fun loadAvatar(c: SecureContact) {
        val v = b ?: return
        val url = ChatAvatars.get(c.kickName.lowercase(), c.kickName)
        Glide.with(activity)
            .load(url ?: uniffi.kciktv_mobile.defaultAvatarUrl(c.kickName.lowercase()))
            .circleCrop().into(v.roomAvatar)
    }

    private fun send() {
        val v = b ?: return
        val c = contact ?: return
        val text = toTags(v.roomInput.text?.toString()?.trim().orEmpty())
        if (text.isEmpty()) return
        val m = SecureMessaging.get(activity) ?: return
        try {
            val msg = m.send(c.identity, text, replyTo?.id)
            v.roomInput.setText("")
            setReply(null)
            adapter.add(msg)
            v.roomEmpty.visibility = View.GONE
            scrollToBottom(smooth = true)
        } catch (e: SecureException.NotProven) {
            Toast.makeText(activity, R.string.secure_own_unproven_bar, Toast.LENGTH_LONG).show()
            applyBlocked()
        } catch (e: SecureException.PeerNotProven) {
            Toast.makeText(activity, activity.getString(R.string.secure_peer_unproven_bar, c.kickName), Toast.LENGTH_LONG).show()
            applyBlocked()
        } catch (e: Exception) {
            Toast.makeText(activity, R.string.secure_send_failed, Toast.LENGTH_SHORT).show()
        }
    }

    /** Kick's default emote names typed (or picked) as words go as Kick's `[emote:id:name]` tags. */
    private fun toTags(text: String): String {
        val names = kickNames
        if (names.isEmpty()) return text
        return Regex("(?<=^|\\s)([A-Za-z0-9_]{2,64})(?=\\s|$)").replace(text) { m ->
            val id = names[m.value]
            if (id != null) "[emote:$id:${m.value}]" else m.value
        }
    }

    private fun showMenu() {
        val c = contact ?: return
        hideKeyboard()
        SecureChatActions.show(
            activity, c, inChat = true,
            changed = {
                SecureMessaging.get(activity)?.contact(c.identity)?.let { u -> contact = u }
                applyContact(); applyBlocked()
            },
            cleared = { reload() },
            deleted = { close() },
        )
    }

    private fun reload() {
        val v = b ?: return
        val c = contact ?: return
        val m = SecureMessaging.get(activity) ?: return
        adapter.set(m.messages(c.identity, null, 200u))
        v.roomEmpty.visibility = if (adapter.itemCount == 0) View.VISIBLE else View.GONE
    }

    /** Blocked, or either Kick account not proven by its bio (mine or theirs): read-only, the
     *  composer gives way to why. */
    private fun applyBlocked() {
        val v = b ?: return
        val c = contact ?: return
        val blocked = SecureChatActions.prefs(activity, c.identity).blocked
        val ownProven = SecureMessaging.get(activity)?.ownProven() == true
        val selfUnproven = !blocked && !ownProven
        val peerUnproven = !blocked && ownProven && !c.kickVerified
        val lock = blocked || selfUnproven || peerUnproven
        val inputRow = v.roomSend.parent as View
        inputRow.visibility = if (lock) View.GONE else View.VISIBLE
        blockedBar?.let { bar ->
            bar.visibility = if (blocked) View.VISIBLE else View.GONE
            (bar.getChildAt(0) as TextView).text = activity.getString(R.string.secure_blocked_bar, c.kickName)
        }
        proofBar?.let { bar ->
            bar.visibility = if (selfUnproven || peerUnproven) View.VISIBLE else View.GONE
            val text = bar.getChildAt(0) as TextView
            val button = bar.getChildAt(1) as TextView
            if (selfUnproven) {
                text.text = activity.getString(R.string.secure_own_unproven_bar)
                button.text = activity.getString(R.string.secure_own_prove)
                button.isEnabled = true
                button.alpha = 1f
            } else if (peerUnproven) {
                val checking = SecureMessaging.isChecking(c.identity)
                text.text = activity.getString(R.string.secure_peer_unproven_bar, c.kickName)
                button.text = activity.getString(if (checking) R.string.secure_kick_checking else R.string.secure_bio_check)
                button.isEnabled = !checking
                button.alpha = if (checking) 0.6f else 1f
            }
        }
        if (lock && !locked) {
            hideEmoji(); hideKeyboard(); setReply(null)
        }
        locked = lock
    }

    private fun setReply(m: SecureMessage?) {
        val v = b ?: return
        replyTo = m
        if (m == null) {
            v.roomReply.visibility = View.GONE
            return
        }
        val who = if (m.mine) activity.getString(R.string.chats_you) else contact?.kickName.orEmpty()
        v.roomReplyName.text = activity.getString(R.string.replying_to, who)
        v.roomReplyText.text = plain(m.text)
        v.roomReply.visibility = View.VISIBLE
        v.roomInput.requestFocus()
        (activity.getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager).showSoftInput(v.roomInput, 0)
    }

    private fun plain(t: String) = dev.xacnio.kciktv.shared.util.EmoteTags.replace(t) { it.name }

    private fun messageMenu(anchor: View, m: SecureMessage) {
        val list = LinearLayout(activity).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(0, dp(6), 0, dp(6))
        }
        lateinit var popup: dev.xacnio.kciktv.mobile.ui.glass.GlassPopup
        fun item(icon: Int, label: Int, color: Int, act: () -> Unit) {
            list.addView(LinearLayout(activity).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                setPadding(dp(16), dp(12), dp(16), dp(12))
                setBackgroundResource(R.drawable.bg_item_ripple)
                setOnClickListener { popup.dismiss(); act() }
                addView(android.widget.ImageView(activity).apply {
                    setImageResource(icon)
                    imageTintList = android.content.res.ColorStateList.valueOf(color)
                }, LinearLayout.LayoutParams(dp(20), dp(20)))
                addView(TextView(activity).apply {
                    text = activity.getString(label)
                    setTextColor(color)
                    setTextSize(TypedValue.COMPLEX_UNIT_SP, 14.5f)
                }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { marginStart = dp(14) })
            }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        }
        val c = contact ?: return
        // Read-only (blocked or unproven): nothing to answer with.
        if (!locked) item(R.drawable.ic_reply, R.string.reply, 0xF2FFFFFF.toInt()) { setReply(m) }
        item(R.drawable.ic_copy, R.string.copy_message, 0xF2FFFFFF.toInt()) { copy(m) }
        item(R.drawable.ic_delete, R.string.secure_delete_for_me, 0xFFFF6B6B.toInt()) {
            if (SecureMessaging.get(activity)?.deleteMessage(c.identity, m.id) == true) {
                adapter.remove(m.id)
                if (replyTo?.id == m.id) setReply(null)
                b?.roomEmpty?.visibility = if (adapter.itemCount == 0) View.VISIBLE else View.GONE
            }
        }
        popup = dev.xacnio.kciktv.mobile.ui.glass.GlassPopup(activity, list, dp(220)) { listOf<View>(b?.root ?: activity.binding.root) }
        popup.showAsDropDown(anchor, -(anchor.height / 2))
    }

    private fun showSafety() {
        val c = contact ?: return
        SecureInbox.showSafety(activity, c) { updated -> contact = updated; applyContact() }
    }

    private fun scrollToBottom(smooth: Boolean) {
        val v = b ?: return
        val last = adapter.itemCount - 1
        if (last < 0) return
        if (smooth) v.roomRecycler.smoothScrollToPosition(last) else v.roomRecycler.scrollToPosition(last)
        v.roomJump.visibility = View.GONE
    }

    private fun toggleEmoji() {
        val v = b ?: return
        val panel = emoji ?: EmojiPanel(
            activity,
            onEmoji = { e -> EmojiPanel.insert(v.roomInput, e) },
            onEmote = { e -> activity.appendEmoteToInput(v.roomInput, e) },
        ).also { p ->
            p.view.visibility = View.GONE
            (v.root as LinearLayout).addView(p.view, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(290)))
            emoji = p
            kickSets?.let { p.setKick(it) } ?: loadKick()
        }
        if (panel.view.visibility == View.VISIBLE) {
            hideEmoji()
            v.roomInput.requestFocus()
            (activity.getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager).showSoftInput(v.roomInput, 0)
            return
        }
        hideKeyboard()
        // After the keyboard has gone, so the screen doesn't jump twice.
        panel.view.postDelayed({ if (contact != null) panel.view.visibility = View.VISIBLE }, 80L)
    }

    /** Kick's default emotes (Global set and emoji), taken from the signed-in user's own channel's emote list. */
    private fun loadKick() {
        val slug = activity.prefs.username?.lowercase()?.takeIf { it.isNotBlank() } ?: return
        activity.lifecycleScope.launch {
            val cats = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) {
                dev.xacnio.kciktv.shared.util.EmoteCache.load(activity, slug)
            } ?: activity.repository.getEmotes(slug, activity.prefs.authToken).getOrNull() ?: return@launch
            val global = cats.filter { it.isGlobal }.flatMap { it.emotes }.filter { !it.subscribersOnly }
            val emojis = cats.filter { it.isEmoji }.flatMap { it.emotes }
            val sets = listOf(
                activity.getString(R.string.emoji_kick_global) to global,
                activity.getString(R.string.emoji_kick_emojis) to emojis,
            ).filter { it.second.isNotEmpty() }
            kickSets = sets
            kickNames = sets.flatMap { it.second }.associate { it.name to it.id }
            emoji?.setKick(sets)
        }
    }

    private fun hideEmoji() {
        emoji?.view?.visibility = View.GONE
    }

    private fun hideKeyboard() {
        val v = b ?: return
        (activity.getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager)
            .hideSoftInputFromWindow(v.roomInput.windowToken, 0)
        v.roomInput.clearFocus()
    }

    private fun applyInsets(view: View, insets: WindowInsetsCompat) {
        val bars = insets.getInsets(WindowInsetsCompat.Type.systemBars())
        val ime = insets.getInsets(WindowInsetsCompat.Type.ime())
        view.setPadding(bars.left, bars.top, bars.right, maxOf(bars.bottom, ime.bottom))
    }

    private fun dp(v: Int) = (v * density).toInt()

    private fun copy(m: SecureMessage) {
        val cm = activity.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        cm.setPrimaryClip(ClipData.newPlainText("message", m.text))
        Toast.makeText(activity, R.string.message_copied, Toast.LENGTH_SHORT).show()
    }

    private inner class Adapter : RecyclerView.Adapter<Adapter.Holder>() {
        private val items = ArrayList<SecureMessage>()
        private val time = SimpleDateFormat("HH:mm", Locale.getDefault())

        fun set(list: List<SecureMessage>) {
            items.clear()
            items.addAll(list)
            notifyDataSetChanged()
        }

        fun add(m: SecureMessage) {
            if (items.any { it.id == m.id }) return
            items.add(m)
            notifyItemInserted(items.size - 1)
            if (items.size > 1) notifyItemChanged(items.size - 2)
        }

        fun setStatus(id: String, s: SecureStatus) {
            val i = items.indexOfFirst { it.id == id }
            if (i < 0) return
            items[i] = items[i].copy(status = s)
            notifyItemChanged(i)
        }

        override fun getItemCount() = items.size

        inner class Holder(
            val row: LinearLayout,
            val day: TextView,
            val bubble: SecureBubbleLayout,
            val quote: LinearLayout,
            val quoteName: TextView,
            val quoteText: TextView,
            val text: TextView,
            val meta: TextView,
            val tick: TickDrawable,
        ) : RecyclerView.ViewHolder(row)

        /** They wrote here, so they know us. */
        fun hasTheirs() = items.any { !it.mine }

        fun remove(id: String) {
            val i = items.indexOfFirst { it.id == id }
            if (i < 0) return
            items.removeAt(i)
            notifyItemRemoved(i)
            // Its neighbours' corners (grouping) may change.
            notifyItemRangeChanged((i - 1).coerceAtLeast(0), 2)
        }

        override fun onCreateViewHolder(parent: ViewGroup, viewType: Int): Holder {
            val ctx = parent.context
            val row = LinearLayout(ctx).apply {
                orientation = LinearLayout.VERTICAL
                layoutParams = RecyclerView.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
                setPadding(dp(12), 0, dp(12), 0)
            }
            val day = TextView(ctx).apply {
                setBackgroundResource(R.drawable.bg_bubble_pill)
                setPadding(dp(10), dp(2), dp(10), dp(2))
                setTextColor(0xFF8C9099.toInt())
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 11.5f)
            }
            row.addView(day, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                gravity = Gravity.CENTER_HORIZONTAL
                topMargin = dp(10)
                bottomMargin = dp(4)
            })
            val bubble = SecureBubbleLayout(ctx).apply {
                setPadding(dp(10), dp(6), dp(9), dp(6))
                minimumWidth = dp(48)
            }
            val quoteName = TextView(ctx).apply {
                setTextColor(0xFF53FC18.toInt())
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 12.5f)
                typeface = android.graphics.Typeface.create("sans-serif-medium", android.graphics.Typeface.NORMAL)
                maxLines = 1
                ellipsize = android.text.TextUtils.TruncateAt.END
            }
            val quoteText = TextView(ctx).apply {
                setTextColor(0xB3FFFFFF.toInt())
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
                maxLines = 2
                ellipsize = android.text.TextUtils.TruncateAt.END
            }
            val quote = LinearLayout(ctx).apply {
                orientation = LinearLayout.VERTICAL
                setPadding(dp(9), dp(5), dp(9), dp(6))
                background = GradientDrawable().apply {
                    cornerRadius = dp(8).toFloat()
                    setColor(0x1A000000)
                }
                addView(quoteName)
                addView(quoteText)
            }
            val text = TextView(ctx).apply {
                setTextColor(Color.WHITE)
                setTextSize(TypedValue.COMPLEX_UNIT_SP, activity.prefs.chatTextSize.coerceIn(12f, 22f) + 1f)
                setLineSpacing(0f, 1.1f)
                setTextIsSelectable(false)
                // No autoLink: links go through the app's link sheet (see linkify) instead of opening at once
                setLinkTextColor(0xFF7CFC4E.toInt())
            }
            val tick = TickDrawable(ctx)
            val meta = TextView(ctx).apply {
                setTextColor(0x8CFFFFFF.toInt())
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 10.5f)
                fontFeatureSettings = "tnum"
                gravity = Gravity.CENTER_VERTICAL
                includeFontPadding = false
                compoundDrawablePadding = dp(3)
                setPadding(0, dp(3), 0, 0)
            }
            bubble.addView(quote, ViewGroup.MarginLayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { bottomMargin = dp(4) })
            bubble.addView(text)
            bubble.addView(meta)
            val frame = FrameLayout(ctx)
            frame.addView(bubble, FrameLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            row.addView(frame, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            return Holder(row, day, bubble, quote, quoteName, quoteText, text, meta, tick)
        }

        override fun onBindViewHolder(h: Holder, position: Int) {
            val m = items[position]
            val prev = items.getOrNull(position - 1)
            val next = items.getOrNull(position + 1)
            val at = m.at.toLong() * 1000
            val newDay = prev == null || !sameDay(prev.at.toLong() * 1000, at)
            h.day.visibility = if (newDay) View.VISIBLE else View.GONE
            if (newDay) h.day.text = dayLabel(at)

            val groupedAbove = !newDay && prev != null && prev.mine == m.mine && m.at.toLong() - prev.at.toLong() < 300
            val groupedBelow = next != null && next.mine == m.mine && next.at.toLong() - m.at.toLong() < 300 && sameDay(at, next.at.toLong() * 1000)
            (h.bubble.parent as View).setPadding(0, if (groupedAbove) dp(2) else dp(7), 0, 0)

            // Kick's emote tags as their pictures (a message of a few emotes only: big, with no bubble).
            val tags = dev.xacnio.kciktv.shared.util.EmoteTags.find(m.text)
            val only = tags.isNotEmpty() && tags.size <= 3 && m.replyTo == null &&
                dev.xacnio.kciktv.shared.util.EmoteTags.replace(m.text) { "" }.isBlank()

            val r = dp(17).toFloat()
            val sharp = dp(5).toFloat()
            val top = if (groupedAbove) sharp else r
            val bottom = if (groupedBelow) sharp else r
            h.bubble.background = if (only) null else GradientDrawable().apply {
                cornerRadii = if (m.mine) floatArrayOf(r, r, top, top, bottom, bottom, r, r)
                else floatArrayOf(top, top, r, r, r, r, bottom, bottom)
                setColor(if (m.mine) MINE_FILL else OTHERS_FILL)
            }
            if (only) h.bubble.setPadding(0, dp(2), 0, dp(2)) else h.bubble.setPadding(dp(10), dp(6), dp(9), dp(6))
            val lp = h.bubble.layoutParams as FrameLayout.LayoutParams
            lp.gravity = if (m.mine) Gravity.END else Gravity.START
            h.bubble.layoutParams = lp
            val rowW = (b?.roomRecycler?.width ?: 0) - dp(24)
            val maxW = if (rowW > 0) (rowW * 0.8f).toInt() else activity.resources.displayMetrics.widthPixels * 3 / 4
            h.bubble.layoutParams = lp.apply { width = ViewGroup.LayoutParams.WRAP_CONTENT }
            h.text.maxWidth = maxW - dp(19)
            h.quote.minimumWidth = 0

            val q = m.replyTo?.let { id -> items.firstOrNull { it.id == id } }
            if (m.replyTo != null) {
                h.quote.visibility = View.VISIBLE
                h.quoteName.text = when {
                    q == null -> ""
                    q.mine -> activity.getString(R.string.chats_you)
                    else -> contact?.kickName.orEmpty()
                }
                h.quoteName.visibility = if (q == null) View.GONE else View.VISIBLE
                h.quoteText.text = q?.let { plain(it.text) } ?: activity.getString(R.string.secure_reply_missing)
                h.quoteText.maxWidth = maxW - dp(37)
                h.quote.setOnClickListener {
                    val i = items.indexOfFirst { it.id == m.replyTo }
                    if (i >= 0) b?.roomRecycler?.smoothScrollToPosition(i)
                }
            } else h.quote.visibility = View.GONE

            if (tags.isEmpty()) h.text.text = m.text
            else {
                val size = h.text.textSize * if (only) 2.6f else 1.6f
                dev.xacnio.kciktv.shared.ui.utils.EmoteManager.renderEmoteText(h.text, m.text, size.toInt().coerceAtMost(dp(64)))
            }
            linkify(h.text)

            // Same box for every status mark, so nothing moves.
            h.meta.text = time.format(Date(at))
            if (m.mine) {
                h.tick.kind = when (m.status) {
                    SecureStatus.PENDING -> TickDrawable.Kind.PENDING
                    SecureStatus.FAILED -> TickDrawable.Kind.FAILED
                    SecureStatus.DELIVERED, SecureStatus.READ -> TickDrawable.Kind.DOUBLE
                    else -> TickDrawable.Kind.SINGLE
                }
                h.tick.color = when (m.status) {
                    SecureStatus.READ -> 0xFF53FC18.toInt()
                    SecureStatus.FAILED -> 0xFFFF6B6B.toInt()
                    else -> 0xA6FFFFFF.toInt()
                }
                h.tick.invalidateSelf()
                h.meta.setCompoundDrawablesRelativeWithIntrinsicBounds(null, null, h.tick, null)
                h.meta.contentDescription = if (m.status == SecureStatus.FAILED) activity.getString(R.string.secure_send_failed) else null
            } else {
                h.meta.setCompoundDrawablesRelativeWithIntrinsicBounds(null, null, null, null)
                h.meta.contentDescription = null
            }
            h.meta.setTextColor(if (m.mine && m.status == SecureStatus.FAILED) 0xFFFF6B6B.toInt() else 0x8CFFFFFF.toInt())
            // Under big emotes (no bubble): the time on a small pill of its own.
            h.meta.background = if (only) GradientDrawable().apply {
                cornerRadius = dp(9).toFloat()
                setColor(0x66000000)
            } else null
            if (only) h.meta.setPadding(dp(6), dp(2), dp(5), dp(2)) else h.meta.setPadding(0, dp(3), 0, 0)

            val menu = View.OnLongClickListener { messageMenu(h.bubble, m); true }
            h.bubble.setOnLongClickListener(menu)
            h.text.setOnLongClickListener(menu)
            h.quote.setOnLongClickListener(menu)
        }

        /** Web links in [tv] open the link options sheet, like chat links, rather than the browser directly. */
        private fun linkify(tv: TextView) {
            val current = tv.text ?: return
            val spannable = current as? android.text.Spannable ?: android.text.SpannableString(current)
            if (!android.text.util.Linkify.addLinks(spannable, android.text.util.Linkify.WEB_URLS)) return
            for (span in spannable.getSpans(0, spannable.length, android.text.style.URLSpan::class.java)) {
                val start = spannable.getSpanStart(span)
                val end = spannable.getSpanEnd(span)
                spannable.removeSpan(span)
                spannable.setSpan(
                    dev.xacnio.kciktv.mobile.util.DialogUtils.UrlClickableSpan(tv.context, span.url),
                    start, end, android.text.Spanned.SPAN_EXCLUSIVE_EXCLUSIVE
                )
            }
            if (spannable !== current) tv.setText(spannable, TextView.BufferType.SPANNABLE)
            tv.movementMethod = android.text.method.LinkMovementMethod.getInstance()
        }

        private fun sameDay(a: Long, b: Long): Boolean {
            val ca = java.util.Calendar.getInstance().apply { timeInMillis = a }
            val cb = java.util.Calendar.getInstance().apply { timeInMillis = b }
            return ca.get(java.util.Calendar.YEAR) == cb.get(java.util.Calendar.YEAR) &&
                ca.get(java.util.Calendar.DAY_OF_YEAR) == cb.get(java.util.Calendar.DAY_OF_YEAR)
        }

        private fun dayLabel(at: Long): String =
            if (System.currentTimeMillis() - at < 2 * DateUtils.DAY_IN_MILLIS) {
                DateUtils.getRelativeTimeSpanString(at, System.currentTimeMillis(), DateUtils.DAY_IN_MILLIS).toString()
            } else {
                DateUtils.formatDateTime(activity, at, DateUtils.FORMAT_SHOW_DATE or DateUtils.FORMAT_ABBREV_MONTH)
            }
    }

    private companion object {
        /** Kick's default emotes this run (shared by every conversation): the panel's tabs, names → ids. */
        var kickSets: List<Pair<String, List<dev.xacnio.kciktv.shared.data.model.Emote>>>? = null
        var kickNames: Map<String, Long> = emptyMap()

        const val MINI_PLAYER_ELEVATION = 150f
        /** As the Chats tab's bubbles: Kick green at 17% (yours), white at 7.5%. */
        const val MINE_FILL = 0x2B53FC18
        const val OTHERS_FILL = 0x13FFFFFF
    }
}
