package dev.xacnio.kciktv.mobile.ui.chat

import android.annotation.SuppressLint
import android.graphics.drawable.GradientDrawable
import android.os.SystemClock
import android.util.Log
import android.view.Gravity
import android.view.View
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.RadioButton
import android.widget.RadioGroup
import android.widget.TextView
import androidx.core.content.ContextCompat
import androidx.lifecycle.lifecycleScope
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.shared.data.api.RustApi
import dev.xacnio.kciktv.shared.data.model.ChatSender
import kotlinx.coroutines.launch
import org.json.JSONObject
import uniffi.kciktv_core.Endpoint
import java.text.NumberFormat

class LeaderboardSheetManager(private val activity: MobilePlayerActivity) {

    private data class Entry(val username: String, val quantity: Long)

    /** One leaderboard over its periods; null = the channel turned that period off. */
    private data class Board(val week: List<Entry>?, val month: List<Entry>?, val lifetime: List<Entry>?)

    private data class Cached(val board: Board, val at: Long)

    private val cache = HashMap<String, Cached>()
    private var showing = false

    private enum class Kind { SUBS, KICKS }
    private enum class Period { WEEK, MONTH, LIFETIME }

    private var kind = Kind.SUBS
    private var period: Period? = null

    @SuppressLint("InflateParams")
    fun show() {
        if (showing) return
        val slug = activity.currentChannel?.slug ?: return
        val channelId = activity.currentChannelId
        showing = true

        val view = activity.layoutInflater.inflate(R.layout.bottom_sheet_leaderboard, null)
        val dialog = dev.xacnio.kciktv.mobile.ui.glass.GlassSheet.dialog(activity).apply {
            setContentView(view)
            setOnDismissListener { showing = false }
        }
        view.findViewById<TextView>(R.id.leaderboardChannel).text =
            activity.currentChannel?.username ?: slug

        val kindGroup = view.findViewById<RadioGroup>(R.id.leaderboardKindGroup)
        val periodGroup = view.findViewById<RadioGroup>(R.id.leaderboardPeriodGroup)
        val list = view.findViewById<LinearLayout>(R.id.leaderboardList)
        val progress = view.findViewById<ProgressBar>(R.id.leaderboardProgress)
        val empty = view.findViewById<TextView>(R.id.leaderboardEmpty)
        val periodButtons = mapOf(
            Period.WEEK to view.findViewById<RadioButton>(R.id.radioLeaderboardWeek),
            Period.MONTH to view.findViewById<RadioButton>(R.id.radioLeaderboardMonth),
            Period.LIFETIME to view.findViewById<RadioButton>(R.id.radioLeaderboardLifetime),
        )
        if (channelId == null) {
            view.findViewById<View>(R.id.radioLeaderboardKicks).isEnabled = false
            kind = Kind.SUBS
        }
        kindGroup.check(if (kind == Kind.KICKS) R.id.radioLeaderboardKicks else R.id.radioLeaderboardSubs)

        var shownBoard: Board? = null

        fun entriesOf(board: Board, p: Period) = when (p) {
            Period.WEEK -> board.week
            Period.MONTH -> board.month
            Period.LIFETIME -> board.lifetime
        }

        fun render() {
            val board = shownBoard ?: return
            val available = Period.values().filter { entriesOf(board, it) != null }
            periodButtons.forEach { (p, b) -> b.visibility = if (p in available) View.VISIBLE else View.GONE }
            periodGroup.visibility = if (available.size > 1) View.VISIBLE else View.GONE
            list.removeAllViews()
            if (available.isEmpty()) {
                empty.setText(R.string.leaderboard_disabled)
                empty.visibility = View.VISIBLE
                return
            }
            val p = period?.takeIf { it in available } ?: available.first()
            period = p
            periodButtons[p]?.let { if (!it.isChecked) periodGroup.check(it.id) }
            val entries = entriesOf(board, p).orEmpty().take(10)
            if (entries.isEmpty()) {
                empty.setText(R.string.leaderboard_empty)
                empty.visibility = View.VISIBLE
                return
            }
            empty.visibility = View.GONE
            entries.forEachIndexed { i, e -> list.addView(row(i + 1, e, kind) { dialog.dismiss() }) }
        }

        fun load() {
            val wanted = kind
            cached(wanted, slug)?.let {
                shownBoard = it
                progress.visibility = View.GONE
                render()
                return
            }
            list.removeAllViews()
            empty.visibility = View.GONE
            progress.visibility = View.VISIBLE
            activity.lifecycleScope.launch {
                val board = fetch(wanted, slug, channelId)
                if (!showing || kind != wanted) return@launch
                progress.visibility = View.GONE
                if (board == null) {
                    list.removeAllViews()
                    periodGroup.visibility = View.GONE
                    empty.setText(R.string.leaderboard_error)
                    empty.visibility = View.VISIBLE
                    return@launch
                }
                shownBoard = board
                render()
            }
        }

        kindGroup.setOnCheckedChangeListener { _, id ->
            val k = if (id == R.id.radioLeaderboardKicks) Kind.KICKS else Kind.SUBS
            if (k != kind) {
                kind = k
                load()
            }
        }
        periodGroup.setOnCheckedChangeListener { _, id ->
            val p = periodButtons.entries.firstOrNull { it.value.id == id }?.key ?: return@setOnCheckedChangeListener
            if (p != period) {
                period = p
                render()
            }
        }

        load()
        dialog.show()
    }

    /** Drops what was kept for a channel, e.g. when its leaderboard changed live. */
    fun invalidate(slug: String) {
        cache.remove("${Kind.SUBS.name}:$slug")
        cache.remove("${Kind.KICKS.name}:$slug")
    }

    private fun cached(kind: Kind, slug: String): Board? =
        cache["${kind.name}:$slug"]?.takeIf { SystemClock.elapsedRealtime() - it.at < CACHE_MS }?.board

    /** One leaderboard, from the minute-old copy when there is one; null on failure. */
    private suspend fun fetch(kind: Kind, slug: String, channelId: Long?): Board? {
        cached(kind, slug)?.let { return it }
        if (kind == Kind.KICKS && channelId == null) return null
        return try {
            val endpoint = if (kind == Kind.KICKS) Endpoint.GetKicksLeaderboard(channelId = channelId ?: 0L)
                else Endpoint.GetGiftLeaderboard(slug = slug)
            val reply = RustApi.reply(endpoint)
            if (reply.status.toInt() !in 200..299) return null
            parse(reply.body, kind).also { cache["${kind.name}:$slug"] = Cached(it, SystemClock.elapsedRealtime()) }
        } catch (e: Exception) {
            Log.w(TAG, "leaderboard failed: ${e.javaClass.simpleName}")
            null
        }
    }

    private val handler = android.os.Handler(android.os.Looper.getMainLooper())
    private var stripJob: kotlinx.coroutines.Job? = null
    private var stripChannelId: Long? = null
    private val refreshStrip = Runnable { loadStrip(stripChannelId) }

    /** Top three gifters of subs and of KICKs, beside the pinned gifts (none when off or empty). */
    fun loadStrip(channelId: Long?) {
        val slug = activity.currentChannel?.slug ?: return
        stripChannelId = channelId
        stripJob?.cancel()
        if (!activity.prefs.showChatLeaderboard) {
            showStrip(emptyList())
            return
        }
        stripJob = activity.lifecycleScope.launch {
            val subs = fetch(Kind.SUBS, slug, channelId)
            val kicks = fetch(Kind.KICKS, slug, channelId)
            if (activity.currentChannel?.slug != slug) return@launch
            val chips = mutableListOf<Pair<Kind, List<Entry>>>()
            subs?.let { b -> topOf(b)?.let { chips += Kind.SUBS to it } }
            kicks?.let { b -> topOf(b)?.let { chips += Kind.KICKS to it } }
            showStrip(chips)
        }
    }

    /** The first period with names in it, week first (as the sheet opens). */
    private fun topOf(board: Board): List<Entry>? =
        listOf(board.week, board.month, board.lifetime).firstOrNull { !it.isNullOrEmpty() }?.take(3)

    fun resetStrip() {
        stripJob?.cancel()
        handler.removeCallbacks(refreshStrip)
        stripChannelId = null
    }

    fun onStripSettingChanged() {
        loadStrip(stripChannelId ?: activity.currentChannelId)
    }

    /** Refetches after gift activity, debounced (at most every 15s). */
    fun onLeaderboardActivity() {
        activity.currentChannel?.slug?.let { invalidate(it) }
        if (!activity.prefs.showChatLeaderboard) return
        handler.removeCallbacks(refreshStrip)
        handler.postDelayed(refreshStrip, 15_000L)
    }

    private fun showStrip(groups: List<Pair<Kind, List<Entry>>>) {
        val strip = activity.binding.leaderboardStrip
        strip.removeAllViews()
        val d = activity.resources.displayMetrics.density
        fun dp(v: Int) = (v * d).toInt()
        groups.forEachIndexed { g, (kind, entries) ->
            if (g > 0) {
                strip.addView(View(activity).apply {
                    setBackgroundColor(0x1FFFFFFF)
                    layoutParams = LinearLayout.LayoutParams(dp(1), dp(18)).apply { marginEnd = dp(8) }
                })
            }
            entries.forEachIndexed { i, e -> strip.addView(chip(i + 1, e, kind)) }
        }
        activity.overlayManager.updatePinnedGiftsUI()
    }

    /** A 32dp pill like a pinned gift's: rank disc, name, amount and its icon. */
    private fun chip(rank: Int, entry: Entry, kind: Kind): View {
        val d = activity.resources.displayMetrics.density
        fun dp(v: Int) = (v * d).toInt()
        val (discBg, discFg) = rankColors(rank)
        return LinearLayout(activity).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(4), 0, dp(10), 0)
            background = GradientDrawable().apply {
                cornerRadius = 16f * d
                setColor(0x14FFFFFF)
                setStroke(dp(1).coerceAtLeast(1), 0x14FFFFFF)
            }
            layoutParams = LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, dp(32)).apply { marginEnd = dp(8) }
            addView(TextView(activity).apply {
                text = rank.toString()
                gravity = Gravity.CENTER
                textSize = 10.5f
                typeface = android.graphics.Typeface.create("sans-serif-medium", android.graphics.Typeface.BOLD)
                setTextColor(discFg)
                background = GradientDrawable().apply {
                    shape = GradientDrawable.OVAL
                    setColor(discBg)
                }
                layoutParams = LinearLayout.LayoutParams(dp(22), dp(22))
            })
            addView(TextView(activity).apply {
                text = entry.username
                textSize = 12.5f
                maxLines = 1
                ellipsize = android.text.TextUtils.TruncateAt.END
                maxWidth = dp(110)
                typeface = android.graphics.Typeface.create("sans-serif-medium", android.graphics.Typeface.NORMAL)
                setTextColor(0xFFFFFFFF.toInt())
                layoutParams = LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT).apply {
                    marginStart = dp(6)
                    marginEnd = dp(6)
                }
            })
            addView(TextView(activity).apply {
                text = compact(entry.quantity)
                textSize = 12f
                typeface = android.graphics.Typeface.create("sans-serif-medium", android.graphics.Typeface.NORMAL)
                setTextColor(0xB3FFFFFF.toInt())
                val icon = ContextCompat.getDrawable(activity, markOf(kind, entry.quantity))?.mutate()
                icon?.setBounds(0, 0, dp(14), dp(14))
                setCompoundDrawablesRelative(null, null, icon, null)
                compoundDrawablePadding = dp(4)
            })
            contentDescription = "$rank. ${entry.username}, ${NumberFormat.getIntegerInstance().format(entry.quantity)}"
            isClickable = true
            foreground = ContextCompat.getDrawable(activity, R.drawable.bg_menu_row)
            setOnClickListener {
                this@LeaderboardSheetManager.kind = kind
                show()
            }
        }
    }

    /** 310550 → 310.6K, 2710 → 2.7K, small numbers as they are. */
    private fun compact(n: Long): String = when {
        n >= 1_000_000 -> String.format(java.util.Locale.US, "%.1fM", n / 1_000_000.0).replace(".0M", "M")
        n >= 10_000 -> "${n / 1000}K"
        n >= 1_000 -> String.format(java.util.Locale.US, "%.1fK", n / 1000.0).replace(".0K", "K")
        else -> n.toString()
    }

    private fun markOf(kind: Kind, quantity: Long): Int =
        if (kind == Kind.KICKS) R.drawable.ic_kicks
        else dev.xacnio.kciktv.shared.ui.utils.BadgeRenderUtils.subGifterBadge(quantity.coerceAtMost(Int.MAX_VALUE.toLong()).toInt())

    private fun rankColors(rank: Int): Pair<Int, Int> = when (rank) {
        1 -> 0xFFFFC83D.toInt() to 0xFF1A1300.toInt()
        2 -> 0xFFCFD6DE.toInt() to 0xFF14181C.toInt()
        3 -> 0xFFE39A5F.toInt() to 0xFF1F1006.toInt()
        else -> 0x14FFFFFF to 0xA6FFFFFF.toInt()
    }

    private fun parse(body: String, kind: Kind): Board {
        val root = JSONObject(body)
        val v = if (kind == Kind.KICKS) root.optJSONObject("data") ?: root else root
        val (lifetime, prefix) = if (kind == Kind.KICKS) "kicks_gifts_lifetime" to "kicks_gifts" else "gifts" to "gifts"
        fun period(key: String): List<Entry>? {
            if (!v.optBoolean("${key}_enabled", true)) return null
            val arr = v.optJSONArray(key) ?: return emptyList()
            return (0 until arr.length()).mapNotNull { i ->
                val o = arr.optJSONObject(i) ?: return@mapNotNull null
                val name = o.optString("username").takeIf { it.isNotBlank() } ?: return@mapNotNull null
                Entry(name, o.optString("quantity").toLongOrNull() ?: o.optLong("quantity"))
            }
        }
        return Board(period("${prefix}_week"), period("${prefix}_month"), period(lifetime))
    }

    private fun row(rank: Int, entry: Entry, kind: Kind, beforeOpen: () -> Unit): View {
        val d = activity.resources.displayMetrics.density
        fun dp(v: Int) = (v * d).toInt()
        val row = LinearLayout(activity).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            minimumHeight = dp(48)
            setPadding(dp(8), dp(4), dp(10), dp(4))
            setBackgroundResource(R.drawable.bg_menu_row)
            layoutParams = LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT)
        }
        val (badgeBg, badgeFg) = rankColors(rank)
        row.addView(TextView(activity).apply {
            text = rank.toString()
            gravity = Gravity.CENTER
            textSize = 12f
            typeface = android.graphics.Typeface.create("sans-serif-medium", android.graphics.Typeface.BOLD)
            setTextColor(badgeFg)
            background = GradientDrawable().apply {
                shape = GradientDrawable.OVAL
                setColor(badgeBg)
            }
            layoutParams = LinearLayout.LayoutParams(dp(26), dp(26))
        })
        row.addView(TextView(activity).apply {
            text = entry.username
            textSize = 15f
            maxLines = 1
            ellipsize = android.text.TextUtils.TruncateAt.END
            typeface = android.graphics.Typeface.create("sans-serif-medium", android.graphics.Typeface.NORMAL)
            setTextColor(if (rank <= 3) 0xFFFFFFFF.toInt() else 0xD9FFFFFF.toInt())
            layoutParams = LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply {
                marginStart = dp(12)
                marginEnd = dp(8)
            }
        })
        row.addView(TextView(activity).apply {
            text = NumberFormat.getIntegerInstance().format(entry.quantity)
            textSize = 14f
            typeface = android.graphics.Typeface.create("sans-serif-medium", android.graphics.Typeface.NORMAL)
            setTextColor(0xFFFFFFFF.toInt())
            // Subs: Kick's own sub-gifter badge for that many gifts; KICKs: the coin.
            val icon = ContextCompat.getDrawable(activity, markOf(kind, entry.quantity))?.mutate()
            icon?.setBounds(0, 0, dp(16), dp(16))
            setCompoundDrawablesRelative(null, null, icon, null)
            compoundDrawablePadding = dp(6)
        })
        row.contentDescription = "$rank. ${entry.username}, ${NumberFormat.getIntegerInstance().format(entry.quantity)}"
        row.setOnClickListener {
            beforeOpen()
            activity.showUserActionsSheet(ChatSender(0, entry.username, null, null))
        }
        return row
    }

    companion object {
        private const val TAG = "Leaderboard"
        private const val CACHE_MS = 60_000L
    }
}
