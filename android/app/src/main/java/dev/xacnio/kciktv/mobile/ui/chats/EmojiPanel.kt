package dev.xacnio.kciktv.mobile.ui.chats

import android.content.Context
import android.graphics.drawable.GradientDrawable
import android.text.Editable
import android.text.TextWatcher
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.inputmethod.EditorInfo
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.HorizontalScrollView
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import androidx.recyclerview.widget.GridLayoutManager
import androidx.recyclerview.widget.RecyclerView
import com.bumptech.glide.Glide
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.shared.data.model.Emote

/** Unicode emoji from `emoji.txt` (shared with desktop and the extension): `@key` starts a group, else "<emoji> <english name>". */
object EmojiData {
    class Item(val emoji: String, val name: String)
    class Group(val key: String, val items: List<Item>)

    @Volatile private var groups: List<Group>? = null

    fun groups(context: Context): List<Group> {
        groups?.let { return it }
        val out = ArrayList<Group>()
        var key: String? = null
        var items = ArrayList<Item>()
        runCatching {
            context.assets.open("emoji.txt").bufferedReader(Charsets.UTF_8).useLines { lines ->
                for (line in lines) {
                    if (line.isEmpty() || line.startsWith("#")) continue
                    if (line.startsWith("@")) {
                        key?.let { out += Group(it, items) }
                        key = line.substring(1).trim()
                        items = ArrayList()
                        continue
                    }
                    val sp = line.indexOf(' ')
                    if (sp > 0) items += Item(line.substring(0, sp), line.substring(sp + 1))
                }
            }
            key?.let { out += Group(it, items) }
        }
        return out.also { groups = it }
    }
}

/** Emoji panel under a field (encrypted chats); a tap inserts at the cursor and the panel stays open. */
class EmojiPanel(
    private val context: Context,
    private val onEmoji: (String) -> Unit,
    private val onEmote: (Emote) -> Unit,
) {

    private class Tab(val label: String, val icon: Any, val items: () -> List<Any>)

    private val density = context.resources.displayMetrics.density
    private fun dp(v: Int) = (v * density).toInt()
    private val prefs = context.getSharedPreferences("kciktv_emoji", Context.MODE_PRIVATE)

    private val groups = EmojiData.groups(context)
    private var kick: List<Pair<String, List<Emote>>> = emptyList()
    private var tabList: List<Tab> = emptyList()
    private var tab = 0
    private var query = ""
    private val tabs = LinearLayout(context).apply { orientation = LinearLayout.HORIZONTAL }
    private val grid = RecyclerView(context)
    private val empty = TextView(context)
    private val adapter = Cells()

    val view: LinearLayout = LinearLayout(context).apply {
        orientation = LinearLayout.VERTICAL
        setBackgroundColor(0xFF0E0F12.toInt())
    }

    init {
        val search = EditText(context).apply {
            hint = context.getString(R.string.emoji_search)
            setHintTextColor(0x66FFFFFF)
            setTextColor(0xFFFFFFFF.toInt())
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f)
            background = GradientDrawable().apply { cornerRadius = dp(18).toFloat(); setColor(0x14FFFFFF) }
            setPadding(dp(14), 0, dp(14), 0)
            isSingleLine = true
            imeOptions = EditorInfo.IME_ACTION_DONE or EditorInfo.IME_FLAG_NO_EXTRACT_UI
            addTextChangedListener(object : TextWatcher {
                override fun beforeTextChanged(s: CharSequence?, a: Int, b: Int, c: Int) {}
                override fun onTextChanged(s: CharSequence?, a: Int, b: Int, c: Int) {}
                override fun afterTextChanged(s: Editable?) {
                    query = s?.toString()?.trim()?.lowercase().orEmpty()
                    show()
                }
            })
        }
        view.addView(search, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(36)).apply {
            setMargins(dp(10), dp(8), dp(10), dp(4))
        })

        tabs.setPadding(dp(6), 0, dp(6), 0)
        view.addView(HorizontalScrollView(context).apply {
            isHorizontalScrollBarEnabled = false
            addView(tabs)
        }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(40)))
        view.addView(View(context).apply { setBackgroundColor(0x12FFFFFF) }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 1))

        val frame = FrameLayout(context)
        val lm = GridLayoutManager(context, 8)
        grid.layoutManager = lm
        grid.adapter = adapter
        grid.setPadding(dp(6), dp(4), dp(6), dp(4))
        grid.clipToPadding = false
        grid.addOnLayoutChangeListener { _, l, _, r, _, ol, _, or, _ ->
            if (r - l != or - ol) lm.spanCount = ((r - l - dp(12)) / dp(44)).coerceAtLeast(4)
        }
        frame.addView(grid, ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        empty.setTextColor(0xFF8C9099.toInt())
        empty.setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
        empty.gravity = Gravity.CENTER
        empty.visibility = View.GONE
        frame.addView(empty, ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        view.addView(frame, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))

        buildTabs()
        tab = if (recent().isEmpty()) 1 else 0
        show()
    }

    /** Kick's default emotes (its Global set, its emoji), as tabs after the recent ones. */
    fun setKick(sets: List<Pair<String, List<Emote>>>) {
        val wasUnicode = tab >= 1 + kick.size
        val unicodeTab = tab - 1 - kick.size
        kick = sets.filter { it.second.isNotEmpty() }
        buildTabs()
        if (wasUnicode) tab = 1 + kick.size + unicodeTab
        show()
    }

    private fun buildTabs() {
        val list = ArrayList<Tab>()
        list += Tab(context.getString(R.string.emoji_recent), "🕘") { recent().map { decode(it) } }
        for ((label, emotes) in kick) list += Tab(label, emotes.first()) { emotes }
        for (g in groups) list += Tab(context.getString(labelOf(g.key)), g.items.firstOrNull()?.emoji ?: "?") { g.items.map { it.emoji } }
        tabList = list
        tabs.removeAllViews()
        list.forEachIndexed { i, t ->
            val v: View = when (val icon = t.icon) {
                is Emote -> ImageView(context).apply {
                    setPadding(dp(8), dp(6), dp(8), dp(6))
                    scaleType = ImageView.ScaleType.FIT_CENTER
                    Glide.with(context).load(icon.imageUrl).into(this)
                }
                else -> TextView(context).apply {
                    gravity = Gravity.CENTER
                    setTextSize(TypedValue.COMPLEX_UNIT_SP, 19f)
                    text = icon.toString()
                }
            }
            v.contentDescription = t.label
            v.setOnClickListener {
                tab = i
                show()
            }
            tabs.addView(v, LinearLayout.LayoutParams(dp(42), dp(36)).apply { topMargin = dp(2) })
        }
    }

    private fun labelOf(key: String): Int = when (key) {
        "smileys" -> R.string.emoji_group_smileys
        "people" -> R.string.emoji_group_people
        "nature" -> R.string.emoji_group_nature
        "food" -> R.string.emoji_group_food
        "travel" -> R.string.emoji_group_travel
        "activities" -> R.string.emoji_group_activities
        "objects" -> R.string.emoji_group_objects
        "symbols" -> R.string.emoji_group_symbols
        else -> R.string.emoji_group_flags
    }

    private fun show() {
        if (tab !in tabList.indices) tab = 0
        for (i in 0 until tabs.childCount) {
            tabs.getChildAt(i).background = if (i == tab && query.isEmpty()) {
                GradientDrawable().apply { cornerRadius = dp(10).toFloat(); setColor(0x1F53FC18) }
            } else null
        }
        val list: List<Any> = if (query.isNotEmpty()) {
            // Kick's by name, then Unicode by its English name.
            kick.flatMap { it.second }.filter { it.name.lowercase().contains(query) } +
                groups.flatMap { it.items }.filter { it.name.contains(query) }.map { it.emoji }.take(240)
        } else tabList[tab].items()
        adapter.set(list)
        grid.scrollToPosition(0)
        empty.visibility = if (list.isEmpty()) View.VISIBLE else View.GONE
        empty.setText(if (query.isNotEmpty()) R.string.emoji_none else R.string.emoji_recent_empty)
    }

    // The recent ones: Unicode as is, Kick's as its tag.
    private fun recent(): List<String> =
        prefs.getString("recent", "").orEmpty().split('\n').filter { it.isNotEmpty() }

    private fun remember(key: String) {
        val list = (listOf(key) + recent().filter { it != key }).take(32)
        prefs.edit().putString("recent", list.joinToString("\n")).apply()
    }

    private fun decode(key: String): Any {
        val m = TAG.matchEntire(key) ?: return key
        return Emote(id = m.groupValues[1].toLong(), name = m.groupValues[2])
    }

    private inner class Cells : RecyclerView.Adapter<RecyclerView.ViewHolder>() {
        private var items: List<Any> = emptyList()

        fun set(list: List<Any>) {
            items = list
            notifyDataSetChanged()
        }

        override fun getItemCount() = items.size
        override fun getItemViewType(position: Int) = if (items[position] is Emote) 1 else 0

        override fun onCreateViewHolder(parent: ViewGroup, viewType: Int): RecyclerView.ViewHolder {
            val ripple = TypedValue()
            context.theme.resolveAttribute(android.R.attr.selectableItemBackgroundBorderless, ripple, true)
            val v: View = if (viewType == 1) ImageView(context).apply {
                setPadding(dp(7), dp(7), dp(7), dp(7))
                scaleType = ImageView.ScaleType.FIT_CENTER
            } else TextView(context).apply {
                gravity = Gravity.CENTER
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 25f)
            }
            v.layoutParams = RecyclerView.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(44))
            v.setBackgroundResource(ripple.resourceId)
            return object : RecyclerView.ViewHolder(v) {}
        }

        override fun onBindViewHolder(holder: RecyclerView.ViewHolder, position: Int) {
            when (val it = items[position]) {
                is Emote -> {
                    val iv = holder.itemView as ImageView
                    iv.contentDescription = it.name
                    Glide.with(iv).load(it.imageUrl).into(iv)
                    iv.setOnClickListener { _ ->
                        onEmote(it)
                        remember("[emote:${it.id}:${it.name}]")
                    }
                }
                else -> {
                    val e = it.toString()
                    (holder.itemView as TextView).text = e
                    holder.itemView.setOnClickListener {
                        onEmoji(e)
                        remember(e)
                    }
                }
            }
        }
    }

    companion object {
        private val TAG = Regex("""\[emote:(\d{1,18}):([A-Za-z0-9_]{1,64})]""")

        /** Inserts at the cursor, replacing any selection. */
        fun insert(field: EditText, text: String) {
            val t = field.text ?: return
            val start = field.selectionStart.coerceAtLeast(0)
            val end = field.selectionEnd.coerceAtLeast(0)
            t.replace(minOf(start, end), maxOf(start, end), text)
        }
    }
}
