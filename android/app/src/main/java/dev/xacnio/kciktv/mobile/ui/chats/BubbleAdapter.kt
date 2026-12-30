package dev.xacnio.kciktv.mobile.ui.chats

import android.content.Context
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.LayerDrawable
import android.os.Handler
import android.os.Looper
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.style.ForegroundColorSpan
import android.text.style.StyleSpan
import android.util.TypedValue
import android.view.Gravity
import android.view.LayoutInflater
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import androidx.recyclerview.widget.ItemTouchHelper
import androidx.recyclerview.widget.RecyclerView
import com.bumptech.glide.Glide
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.databinding.ItemChatBubbleBinding
import dev.xacnio.kciktv.shared.data.model.ChatMessage
import dev.xacnio.kciktv.shared.data.model.MessageStatus
import dev.xacnio.kciktv.shared.data.model.MessageType
import dev.xacnio.kciktv.shared.ui.utils.BadgeRenderUtils
import dev.xacnio.kciktv.shared.ui.utils.EmoteManager
import dev.xacnio.kciktv.shared.util.EmoteTags
import java.text.DateFormat
import java.text.SimpleDateFormat
import java.util.Calendar
import java.util.Date
import java.util.Locale
import dev.xacnio.kciktv.shared.data.chat.isVerifiedReplyTo

/** Chats tab conversation drawn as messenger bubbles: senders grouped a few minutes apart, emote-only messages as stickers. */
class BubbleAdapter(
    private val context: Context,
    private val slug: () -> String?,
    internal val onReply: (ChatMessage) -> Unit,
    private val onLongPress: (View, ChatMessage) -> Unit,
    private val onReplyClick: (String) -> Unit,
    private val onUserClick: (dev.xacnio.kciktv.shared.data.model.ChatSender) -> Unit = {},
) : RecyclerView.Adapter<BubbleAdapter.VH>() {

    class VH(val v: ItemChatBubbleBinding) : RecyclerView.ViewHolder(v.root)

    private val items = ArrayList<ChatMessage>()
    private val deleted = HashSet<String>()
    private val main = Handler(Looper.getMainLooper())
    private val density = context.resources.displayMetrics.density
    private fun dp(v: Float) = (v * density).toInt()

    var me: String? = null
        set(value) { if (field != value) { field = value; notifyDataSetChanged() } }
    var isLoggedIn = false
    /** sp. */
    var textSizeSp = 14f
        set(value) { if (field != value) { field = value; notifyDataSetChanged() } }
    var showSeconds = false
    /** True while the list follows the newest message. */
    var isAutoScrollEnabled = true
    private var subscriberBadges: Map<Int, String> = emptyMap()
    private var recycler: RecyclerView? = null

    val currentList: List<ChatMessage> get() = items

    private val avatarsChanged: () -> Unit = {
        if (items.isNotEmpty()) notifyItemRangeChanged(0, items.size, PAYLOAD_AVATAR)
    }

    override fun onAttachedToRecyclerView(rv: RecyclerView) {
        recycler = rv
        ChatAvatars.addListener(avatarsChanged)
    }

    override fun onDetachedFromRecyclerView(rv: RecyclerView) {
        recycler = null
        ChatAvatars.removeListener(avatarsChanged)
    }

    private fun shown(m: ChatMessage) = m.type != MessageType.RESTORE_BUTTON &&
        m.type != MessageType.DIVIDER && m.type != MessageType.LOAD_MISSED

    private val ids = HashSet<String>()

    /** Most kept: [LIMIT] while following the newest, [LIMIT_READING] while reading back. */
    private fun cap() = if (isAutoScrollEnabled) LIMIT else LIMIT_READING

    /** Drops the oldest past the cap (only while following the newest: never what is being read). */
    private fun trim(): Int {
        val over = items.size - cap()
        if (over <= 0) return 0
        items.subList(0, over).forEach { ids.remove(it.id) }
        items.subList(0, over).clear()
        return over
    }

    /** Merges [list] in by id, in time order. [onCommit] runs once the list has them. */
    fun addMessages(list: List<ChatMessage>, deduplicate: Boolean = true, animate: Boolean = true, onCommit: (() -> Unit)? = null) {
        val add = list.filter { shown(it) && it.id !in ids }.distinctBy { it.id }
        if (add.isEmpty()) { onCommit?.let { main.post(it) }; return }
        val atEnd = items.isEmpty() || add.minOf { it.createdAt } >= items.last().createdAt
        if (atEnd) {
            val start = items.size
            add.sortedBy { it.createdAt }.forEach { items.add(it); ids.add(it.id) }
            notifyItemRangeInserted(start, add.size)
            // The one above may now continue into them (its bottom gap changes).
            if (start > 0) notifyItemChanged(start - 1)
            val dropped = trim()
            if (dropped > 0) {
                notifyItemRangeRemoved(0, dropped)
                if (items.isNotEmpty()) notifyItemChanged(0)
            }
        } else {
            add.forEach { items.add(it); ids.add(it.id) }
            items.sortBy { it.createdAt }
            trim()
            notifyDataSetChanged()
        }
        onCommit?.let { main.post(it) }
    }

    /** Puts older messages above the first, keeping the rows on screen under the finger. */
    fun prependOlder(list: List<ChatMessage>): Int {
        val add = list.filter { shown(it) && it.id !in ids }.distinctBy { it.id }.sortedBy { it.createdAt }
        if (add.isEmpty()) return 0
        val first = items.firstOrNull()
        if (first != null && add.last().createdAt > first.createdAt) {
            addMessages(add, deduplicate = true, animate = false)
            return add.size
        }
        items.addAll(0, add)
        add.forEach { ids.add(it.id) }
        notifyItemRangeInserted(0, add.size)
        // The old first: its day label and its group may change with the ones above it.
        notifyItemChanged(add.size)
        return add.size
    }

    fun clearMessages() {
        items.clear()
        ids.clear()
        deleted.clear()
        notifyDataSetChanged()
    }

    fun setSubscriberBadges(map: Map<Int, String>) {
        if (subscriberBadges == map) return
        subscriberBadges = map
        notifyDataSetChanged()
    }

    fun markMessageAsDeleted(id: String) {
        val i = items.indexOfFirst { it.id == id }
        if (i >= 0 && deleted.add(id)) notifyItemChanged(i)
    }

    fun markUserMessagesAsDeleted(username: String) {
        items.forEachIndexed { i, m ->
            if (m.sender.username.equals(username, true) && deleted.add(m.id)) notifyItemChanged(i)
        }
    }

    fun messageAt(position: Int): ChatMessage? = items.getOrNull(position)

    override fun getItemCount() = items.size

    override fun onCreateViewHolder(parent: ViewGroup, viewType: Int) =
        VH(ItemChatBubbleBinding.inflate(LayoutInflater.from(parent.context), parent, false))

    override fun onBindViewHolder(holder: VH, position: Int, payloads: MutableList<Any>) {
        if (payloads.isNotEmpty() && payloads.all { it == PAYLOAD_AVATAR }) {
            val m = items.getOrNull(position) ?: return
            if (holder.v.bubbleAvatarFrame.visibility == View.VISIBLE) bindAvatar(holder, m)
            return
        }
        super.onBindViewHolder(holder, position, payloads)
    }

    override fun onBindViewHolder(holder: VH, position: Int) {
        val v = holder.v
        val m = items[position]
        val prev = items.getOrNull(position - 1)
        val size = textSizeSp

        if (prev == null || !sameDay(prev.createdAt, m.createdAt)) {
            v.bubbleDay.visibility = View.VISIBLE
            v.bubbleDay.text = dayLabel(m.createdAt)
        } else v.bubbleDay.visibility = View.GONE

        if (m.type != MessageType.CHAT) {
            v.bubbleRow.visibility = View.GONE
            val text = EmoteTags.replace(m.content) { it.name }.trim()
            v.bubbleNotice.visibility = if (text.isEmpty()) View.GONE else View.VISIBLE
            v.bubbleNotice.text = text
            v.bubbleNotice.setTextSize(TypedValue.COMPLEX_UNIT_SP, size * 0.85f)
            v.root.setPadding(v.root.paddingLeft, 0, v.root.paddingRight, 0)
            return
        }
        v.bubbleNotice.visibility = View.GONE
        v.bubbleRow.visibility = View.VISIBLE

        val mine = me?.isNotBlank() == true && m.sender.username.equals(me, true)
        val follows = follows(position)
        val nextFollows = position + 1 < items.size && follows(position + 1)
        v.root.setPadding(v.root.paddingLeft, dp(if (follows) 2f else 6f), v.root.paddingRight, dp(if (nextFollows) 0f else 2f))

        val isDeleted = m.id in deleted || m.status == MessageStatus.DELETED
        val tags = EmoteTags.find(m.content).toList()
        val sticker = !isDeleted && tags.size in 1..3 &&
            EmoteTags.replace(m.content) { "" }.isBlank()
        val nameColor = nameColor(m.sender.color)
        val mention = !mine && isMention(m)

        v.bubbleRow.gravity = if (mine) Gravity.END else Gravity.START
        v.bubbleColumn.gravity = if (mine) Gravity.END else Gravity.START
        v.bubbleAvatarFrame.visibility = when {
            mine -> View.GONE
            follows -> View.INVISIBLE
            else -> View.VISIBLE
        }
        if (!mine && !follows) bindAvatar(holder, m)
        v.bubbleAvatarFrame.setOnClickListener { onUserClick(m.sender) }
        v.bubbleName.setOnClickListener { onUserClick(m.sender) }

        val rowW = (recycler?.width ?: 0) - v.root.paddingLeft - v.root.paddingRight
        if (rowW > 0) v.bubble.maxW = ((rowW - if (mine) 0 else dp(36f)) * 0.8f).toInt()

        val r = dp(12f).toFloat()
        val sharp = dp(3f).toFloat()
        val tl = if (!follows && !mine) sharp else r
        val tr = if (!follows && mine) sharp else r
        v.bubble.background = if (sticker) null else GradientDrawable().apply {
            cornerRadii = floatArrayOf(tl, tl, tr, tr, r, r, r, r)
            setColor(if (mine) MINE_FILL else OTHERS_FILL)
            if (mention) setStroke(dp(1f), MENTION_STROKE)
        }
        // Yours sit at the right edge of their bubble too: a sticker under a wider name lines up
        // with the ones below it that have no name.
        v.bubble.gravity = if (mine) Gravity.END else Gravity.START
        if (sticker) v.bubble.setPadding(0, 0, 0, 0)
        else v.bubble.setPadding(dp(10f), dp(5f), dp(10f), dp(4f))

        if (!follows) {
            v.bubbleHead.visibility = View.VISIBLE
            val px = TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_SP, size, context.resources.displayMetrics)
            BadgeRenderUtils.renderChatSenderBadges(
                context, v.bubbleBadges, m.sender.badges, m.sender.badgesV2,
                (px * 1.1f).toInt(), dp(4f), subscriberBadges,
            )
            v.bubbleName.text = m.sender.username
            v.bubbleName.setTextColor(nameColor)
            v.bubbleName.setTextSize(TypedValue.COMPLEX_UNIT_SP, size * 0.9f)
            (v.bubbleHead.layoutParams as LinearLayout.LayoutParams).bottomMargin = dp(if (sticker) 4f else 1f)
        } else {
            v.bubbleHead.visibility = View.GONE
        }

        val original = m.metadata?.originalSender
        if (original != null) {
            v.bubbleReply.visibility = View.VISIBLE
            v.bubbleReply.background = replyBackground(if (mine) ACCENT else nameColor)
            v.bubbleReplyName.text = "@${original.username}"
            v.bubbleReplyName.setTextColor(nameColor(original.color))
            v.bubbleReplyName.setTextSize(TypedValue.COMPLEX_UNIT_SP, size * 0.8f)
            v.bubbleReplyText.setTextSize(TypedValue.COMPLEX_UNIT_SP, size * 0.82f)
            EmoteManager.renderEmoteText(v.bubbleReplyText, m.metadata.originalMessageContent.orEmpty(), (v.bubbleReplyText.textSize * 1.3f).toInt())
            val id = m.metadata.originalMessageId
            v.bubbleReply.setOnClickListener { if (id != null) onReplyClick(id) }
        } else {
            v.bubbleReply.visibility = View.GONE
            v.bubbleReply.setOnClickListener(null)
        }

        v.bubbleText.setTextSize(TypedValue.COMPLEX_UNIT_SP, size)
        v.bubbleText.setLineSpacing(0f, 1.12f)
        if (isDeleted) {
            v.bubbleText.setTag(R.id.emote_render_token, Any())
            val plain = EmoteTags.replace(m.content) { it.name }
            val label = context.getString(R.string.chats_deleted)
            val sb = SpannableStringBuilder(plain).append(' ').append(label)
            sb.setSpan(StyleSpan(Typeface.ITALIC), plain.length + 1, sb.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
            sb.setSpan(ForegroundColorSpan(0xFF8A8A8A.toInt()), plain.length + 1, sb.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
            v.bubbleText.text = sb
            v.bubbleText.setTextColor(0x66FFFFFF)
        } else {
            v.bubbleText.setTextColor(if (m.status == MessageStatus.FAILED) 0xFFFF6B6B.toInt() else 0xF2FFFFFF.toInt())
            val emote = (v.bubbleText.textSize * 1.6f).let { if (sticker) (it * 1.5f).coerceAtMost(dp(64f).toFloat()) else it }
            EmoteManager.renderEmoteText(v.bubbleText, m.content, emote.toInt())
        }

        val time = timeText(m.createdAt)
        if (sticker) {
            v.bubbleTime.visibility = View.GONE
            v.bubbleStickerTime.visibility = View.VISIBLE
            v.bubbleStickerTime.text = time
            v.bubbleStickerTime.setTextSize(TypedValue.COMPLEX_UNIT_SP, size * 0.7f)
        } else {
            v.bubbleStickerTime.visibility = View.GONE
            v.bubbleTime.visibility = View.VISIBLE
            v.bubbleTime.text = time
            v.bubbleTime.setTextSize(TypedValue.COMPLEX_UNIT_SP, size * 0.7f)
        }

        v.bubble.setOnLongClickListener { onLongPress(v.bubble, m); true }
    }

    private fun bindAvatar(holder: VH, m: ChatMessage) {
        val v = holder.v
        val name = m.sender.username
        val color = nameColor(m.sender.color)
        val url = m.sender.profilePicture?.takeIf { it.isNotBlank() } ?: ChatAvatars.get(slug(), name)
        if (url != null) {
            if (v.bubbleAvatar.getTag(R.id.emote_render_token) != url) {
                v.bubbleAvatar.setTag(R.id.emote_render_token, url)
                Glide.with(v.bubbleAvatar).load(url).circleCrop().into(v.bubbleAvatar)
            }
            v.bubbleInitial.text = ""
            v.bubbleInitial.background = null
        } else {
            v.bubbleAvatar.setTag(R.id.emote_render_token, null)
            Glide.with(v.bubbleAvatar).clear(v.bubbleAvatar)
            v.bubbleAvatar.setImageDrawable(null)
            v.bubbleInitial.text = name.take(1).uppercase()
            v.bubbleInitial.setTextColor(color)
            v.bubbleInitial.background = GradientDrawable().apply {
                shape = GradientDrawable.OVAL
                setColor((color and 0x00FFFFFF) or 0x33000000)
            }
        }
    }

    private fun replyBackground(bar: Int): LayerDrawable {
        val r = dp(6f).toFloat()
        val fill = GradientDrawable().apply {
            cornerRadii = floatArrayOf(0f, 0f, r, r, r, r, 0f, 0f)
            setColor(0x38000000)
        }
        val line = GradientDrawable().apply { setColor(bar) }
        return LayerDrawable(arrayOf(fill, line)).apply {
            setLayerGravity(1, Gravity.START or Gravity.FILL_VERTICAL)
            setLayerWidth(1, dp(2f))
        }
    }

    /** Whether message [i] continues the group above it: the same sender, a few minutes apart, the same day. */
    private fun follows(i: Int): Boolean {
        val m = items.getOrNull(i) ?: return false
        val prev = items.getOrNull(i - 1) ?: return false
        return prev.type == MessageType.CHAT && m.type == MessageType.CHAT &&
            prev.sender.username.equals(m.sender.username, true) &&
            kotlin.math.abs(m.createdAt - prev.createdAt) < 5 * 60_000L &&
            sameDay(prev.createdAt, m.createdAt)
    }

    private var mentionRe: Pair<String, Regex>? = null

    private fun isMention(m: ChatMessage): Boolean {
        val name = me?.takeIf { it.isNotBlank() } ?: return false
        if (m.isVerifiedReplyTo(name)) return true
        val re = mentionRe?.takeIf { it.first == name }?.second
            ?: Regex("@${Regex.escape(name)}\\b", RegexOption.IGNORE_CASE).also { mentionRe = name to it }
        return re.containsMatchIn(m.content)
    }

    private fun nameColor(hex: String?): Int =
        hex?.let { runCatching { Color.parseColor(it) }.getOrNull() } ?: 0xFFB8BCC6.toInt()

    private fun sameDay(a: Long, b: Long): Boolean {
        val ca = Calendar.getInstance().apply { timeInMillis = a }
        val cb = Calendar.getInstance().apply { timeInMillis = b }
        return ca.get(Calendar.YEAR) == cb.get(Calendar.YEAR) && ca.get(Calendar.DAY_OF_YEAR) == cb.get(Calendar.DAY_OF_YEAR)
    }

    private fun dayLabel(ms: Long): String {
        val now = System.currentTimeMillis()
        return when {
            sameDay(ms, now) -> context.getString(R.string.chats_today)
            sameDay(ms, now - 24 * 60 * 60_000L) -> context.getString(R.string.chats_yesterday)
            else -> DateFormat.getDateInstance(DateFormat.MEDIUM).format(Date(ms))
        }
    }

    private val timeFormat = SimpleDateFormat("HH:mm", Locale.getDefault())
    private val timeFormatS = SimpleDateFormat("HH:mm:ss", Locale.getDefault())
    private fun timeText(ms: Long): String = (if (showSeconds) timeFormatS else timeFormat).format(Date(ms))

    /** Drag a bubble right to answer it (it always springs back: see [SwipeToReplyBase]). */
    class SwipeToReply(
        private val adapter: BubbleAdapter,
        context: Context,
    ) : dev.xacnio.kciktv.shared.ui.adapter.SwipeToReplyBase(context) {
        override fun canReply(vh: RecyclerView.ViewHolder): Boolean {
            val m = adapter.messageAt(vh.adapterPosition)
            return adapter.isLoggedIn && m != null && m.type == MessageType.CHAT
        }

        override fun reply(position: Int) {
            adapter.messageAt(position)?.let { adapter.onReply(it) }
        }
    }

    private companion object {
        const val LIMIT = 300
        const val LIMIT_READING = 3000
        const val PAYLOAD_AVATAR = "avatar"
        /** Kick green at 17%: your bubbles. */
        const val MINE_FILL = 0x2B53FC18
        const val OTHERS_FILL = 0x13FFFFFF
        const val ACCENT = 0xFF53FC18.toInt()
        /** Desktop's mention cyan at 55%. */
        const val MENTION_STROKE = 0x8C00F2FF.toInt()
    }
}
