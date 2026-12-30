package dev.xacnio.kciktv.mobile.ui.blerp

import android.animation.ObjectAnimator
import android.animation.ValueAnimator
import android.content.Context
import android.graphics.Color
import android.graphics.ColorMatrix
import android.graphics.ColorMatrixColorFilter
import android.graphics.drawable.GradientDrawable
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import androidx.recyclerview.widget.GridLayoutManager
import androidx.recyclerview.widget.RecyclerView
import com.bumptech.glide.Glide
import com.bumptech.glide.load.resource.bitmap.CenterCrop
import com.bumptech.glide.load.resource.bitmap.RoundedCorners
import dev.xacnio.kciktv.R

internal interface BlerpBoardHost {
    val board: BlerpBoard?
    /** Prices show Beets (else the channel's points), the extension's global choice. */
    val beetsChosen: Boolean
    fun previewOf(item: BlerpItem): BlerpPreview
    fun openSound(item: BlerpItem)
    fun togglePreview(item: BlerpItem)
    fun chooseCurrency(beets: Boolean)
    fun retry(more: Boolean)
    fun retrySection(index: Int)
    fun toggleSection(index: Int)
    fun scrollTop()
    fun openSite(url: String)
    fun streamerName(): String
}

internal enum class BlerpPreview { NONE, LOADING, PLAYING, FAILED }

internal sealed class BoardItem(val stableId: Long) {
    object WalletCard : BoardItem(1)
    class Collections(val list: List<BlerpCollection>) : BoardItem(2)
    class Skeleton(index: Int, val row: Boolean) : BoardItem(1_000L + index)
    class Tile(val item: BlerpItem, section: Int) : BoardItem(key(item, section))
    class Row(val item: BlerpItem, section: Int) : BoardItem(key(item, section) + 7)
    class LoadingMore(section: Int) : BoardItem(3L + section * 100)
    class Retry(val more: Boolean, val section: Int) : BoardItem(4L + section * 100)
    object EmptyCard : BoardItem(5)
    class LibraryEmpty(val searching: Boolean) : BoardItem(6)
    class SectionHeader(val index: Int, val title: String, val open: Boolean) : BoardItem(8L + index * 100)
    object Spacer : BoardItem(9)

    val fullWidth: Boolean get() = !(this is Tile || (this is Skeleton && !row))

    companion object {
        fun key(item: BlerpItem, section: Int): Long = (item.key.hashCode().toLong() shl 8) + section * 16 + 100_000
    }
}

internal class BlerpBoardAdapter(private val host: BlerpBoardHost) : RecyclerView.Adapter<RecyclerView.ViewHolder>() {

    var items: List<BoardItem> = emptyList()
        private set

    init {
        setHasStableIds(true)
    }

    fun submit(list: List<BoardItem>) {
        items = list
        notifyDataSetChanged()
    }

    fun spanLookup(columns: Int) = object : GridLayoutManager.SpanSizeLookup() {
        override fun getSpanSize(position: Int) = if (items.getOrNull(position)?.fullWidth != false) columns else 1
    }

    override fun getItemCount() = items.size
    override fun getItemId(position: Int) = items[position].stableId

    override fun getItemViewType(position: Int) = when (items[position]) {
        is BoardItem.Tile -> TYPE_TILE
        is BoardItem.Skeleton -> TYPE_SKELETON
        else -> TYPE_FREE
    }

    override fun onCreateViewHolder(parent: ViewGroup, viewType: Int): RecyclerView.ViewHolder = when (viewType) {
        TYPE_TILE -> TileHolder(BlerpTileView(parent.context))
        TYPE_SKELETON -> FreeHolder(FrameLayout(parent.context))
        else -> FreeHolder(FrameLayout(parent.context))
    }

    override fun onBindViewHolder(holder: RecyclerView.ViewHolder, position: Int) {
        val item = items[position]
        when (holder) {
            is TileHolder -> holder.view.bind((item as BoardItem.Tile).item, host)
            is FreeHolder -> holder.bind(item)
        }
    }

    override fun onViewRecycled(holder: RecyclerView.ViewHolder) {
        if (holder is FreeHolder) holder.clear()
    }

    private class TileHolder(val view: BlerpTileView) : RecyclerView.ViewHolder(view)

    private inner class FreeHolder(val frame: FrameLayout) : RecyclerView.ViewHolder(frame) {
        private val animators = mutableListOf<ValueAnimator>()

        init {
            frame.layoutParams = RecyclerView.LayoutParams(MATCH, WRAP)
        }

        fun clear() {
            animators.forEach { it.cancel() }
            animators.clear()
            frame.removeAllViews()
        }

        fun bind(item: BoardItem) {
            clear()
            val ctx = frame.context
            val content: View = when (item) {
                is BoardItem.WalletCard -> walletCard(ctx)
                is BoardItem.Collections -> collections(ctx, item.list)
                is BoardItem.Skeleton -> skeleton(ctx, item.row).also { pulse(it) }
                is BoardItem.Row -> BlerpRows.row(ctx, item.item, host, open = true)
                is BoardItem.LoadingMore -> LinearLayout(ctx).apply {
                    gravity = Gravity.CENTER
                    setPadding(0, dp(10f), 0, dp(10f))
                    addView(spinner(ctx, 20f))
                }
                is BoardItem.Retry -> retry(ctx, item)
                is BoardItem.EmptyCard -> emptyCard(ctx)
                is BoardItem.LibraryEmpty -> libraryEmpty(ctx, item.searching)
                is BoardItem.SectionHeader -> sectionHeader(ctx, item)
                is BoardItem.Spacer -> View(ctx).apply { minimumHeight = dp(24f) }
                is BoardItem.Tile -> View(ctx)
            }
            if (content.layoutParams == null) frame.addView(content, flp(MATCH, WRAP)) else frame.addView(content)
        }

        private fun pulse(view: View) {
            animators += ObjectAnimator.ofFloat(view, View.ALPHA, 1f, 0.45f).apply {
                duration = 1000
                repeatMode = ValueAnimator.REVERSE
                repeatCount = ValueAnimator.INFINITE
                start()
            }
        }
    }

    /** The channel's community wallet, when it takes gifts; gifting itself isn't offered (it spends money). */
    private fun walletCard(ctx: Context): View = LinearLayout(ctx).apply {
        orientation = LinearLayout.HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        setPadding(dp(10f), dp(6f), dp(10f), dp(6f))
        minimumHeight = dp(50f)
        background = rounded(ctx, BlerpLook.C7, 8f, BlerpLook.withAlpha(BlerpLook.C6, 0.45f))
        layoutParams = flp(MATCH, WRAP).apply { setMargins(dp(12f), dp(8f), dp(12f), dp(4f)) }
        addView(icon(ctx, R.drawable.ic_loyalty, 26f))
        addView(LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(10f), 0, 0, 0)
            addView(text(ctx, ctx.getString(R.string.blerp_community_wallet), 14f, semibold = true))
            addView(text(ctx, ctx.getString(R.string.blerp_balance, BlerpNumbers.grouped(host.board?.wallet ?: 0)), 12f, BlerpLook.TEXT2).apply {
                setPadding(0, dp(2f), 0, 0)
            })
        })
    }

    /** My Library's collections, three a row. */
    private fun collections(ctx: Context, list: List<BlerpCollection>): View {
        val grid = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(8f), dp(4f), dp(8f), 0)
        }
        list.chunked(3).forEach { chunk ->
            val row = LinearLayout(ctx).apply { orientation = LinearLayout.HORIZONTAL }
            for (i in 0 until 3) {
                val c = chunk.getOrNull(i)
                val cell = LinearLayout(ctx).apply {
                    orientation = LinearLayout.VERTICAL
                    setPadding(dp(4f), dp(4f), dp(4f), dp(4f))
                    layoutParams = lp(0, WRAP, 1f)
                }
                if (c != null) {
                    val cover = ImageView(ctx).apply {
                        scaleType = ImageView.ScaleType.CENTER_CROP
                        background = rounded(ctx, BlerpLook.C7, 8f)
                        clipToOutline = true
                        layoutParams = lp(MATCH, dp(84f))
                    }
                    c.imageUrl?.let { Glide.with(cover).load(it).transform(CenterCrop(), RoundedCorners(dp(8f))).into(cover) }
                    cell.addView(cover)
                    cell.addView(text(ctx, c.title, 11f, lines = 2).apply { setPadding(0, dp(4f), 0, 0) })
                }
                row.addView(cell)
            }
            grid.addView(row)
        }
        return grid
    }

    private fun skeleton(ctx: Context, row: Boolean): View {
        if (row) {
            return LinearLayout(ctx).apply {
                orientation = LinearLayout.HORIZONTAL
                setPadding(dp(6f), dp(6f), dp(6f), dp(6f))
                background = rounded(ctx, BlerpLook.C7, 8f)
                layoutParams = flp(MATCH, WRAP).apply { setMargins(dp(8f), dp(4f), dp(8f), dp(4f)) }
                addView(View(ctx).apply {
                    background = rounded(ctx, BlerpLook.C10, 8f)
                    layoutParams = lp(dp(78f), dp(78f))
                })
                addView(LinearLayout(ctx).apply {
                    orientation = LinearLayout.VERTICAL
                    setPadding(dp(10f), dp(6f), 0, 0)
                    layoutParams = lp(0, WRAP, 1f)
                    addView(View(ctx).apply { background = rounded(ctx, BlerpLook.C8, 4f); layoutParams = lp(MATCH, dp(12f)) })
                    addView(View(ctx).apply {
                        background = rounded(ctx, BlerpLook.C8, 4f)
                        layoutParams = lp(dp(90f), dp(10f)).apply { topMargin = dp(8f) }
                    })
                })
            }
        }
        return BlerpTileView.skeleton(ctx)
    }

    private fun retry(ctx: Context, item: BoardItem.Retry): View = LinearLayout(ctx).apply {
        orientation = LinearLayout.VERTICAL
        gravity = Gravity.CENTER_HORIZONTAL
        setPadding(dp(12f), dp(14f), dp(12f), dp(14f))
        addView(text(ctx, ctx.getString(if (item.more) R.string.blerp_load_more_failed else R.string.blerp_load_failed), 13f, BlerpLook.C3).apply {
            gravity = Gravity.CENTER
        })
        addView(text(ctx, ctx.getString(R.string.blerp_try_again), 13f, BlerpLook.SEAFOAM, semibold = true).apply {
            setPadding(dp(16f), dp(7f), dp(16f), dp(7f))
            background = pressable(ctx, rounded(ctx, Color.TRANSPARENT, 6f, BlerpLook.SEAFOAM), 6f)
            layoutParams = lp(WRAP, WRAP).apply { topMargin = dp(10f) }
            setOnClickListener { if (item.section >= 0) host.retrySection(item.section) else host.retry(item.more) }
        })
    }

    /** Nothing found here: the extension's card with "Create a Blerp" and its ghost. */
    private fun emptyCard(ctx: Context): View = LinearLayout(ctx).apply {
        orientation = LinearLayout.VERTICAL
        gravity = Gravity.CENTER_HORIZONTAL
        setPadding(dp(14f), dp(14f), dp(14f), dp(12f))
        background = rounded(ctx, BlerpLook.C9, 12f)
        layoutParams = flp(MATCH, WRAP).apply { setMargins(dp(14f), dp(8f), dp(14f), dp(4f)) }
        addView(text(ctx, ctx.getString(R.string.blerp_cant_find), 13f, BlerpLook.TEXT2).apply { gravity = Gravity.CENTER })
        addView(LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER
            setPadding(0, dp(4f), 0, 0)
            addView(text(ctx, ctx.getString(R.string.blerp_create), 13f, BlerpLook.TEXT2).apply {
                paintFlags = paintFlags or android.graphics.Paint.UNDERLINE_TEXT_FLAG
                setOnClickListener { host.openSite("${BlerpLook.SITE}/create") }
            })
            addView(text(ctx, " " + ctx.getString(R.string.blerp_get_rated), 13f, BlerpLook.TEXT2))
        })
        addView(ImageView(ctx).apply {
            layoutParams = lp(dp(44f), dp(44f)).apply { topMargin = dp(6f) }
            Glide.with(this).load(BlerpLook.GHOST_GIF).into(this)
        })
    }

    private fun libraryEmpty(ctx: Context, searching: Boolean): View = LinearLayout(ctx).apply {
        orientation = LinearLayout.VERTICAL
        gravity = Gravity.CENTER_HORIZONTAL
        setPadding(dp(24f), dp(28f), dp(24f), dp(12f))
        addView(text(ctx, ctx.getString(if (searching) R.string.blerp_no_favorites_found else R.string.blerp_no_favorites), 16f, BlerpLook.TEXT2).apply {
            gravity = Gravity.CENTER
        })
        if (!searching) addView(text(ctx, ctx.getString(R.string.blerp_favorite_hint), 12f, BlerpLook.TEXT2).apply {
            gravity = Gravity.CENTER
            setPadding(0, dp(10f), 0, 0)
        })
        addView(LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER
            setPadding(0, dp(12f), 0, 0)
            addView(text(ctx, ctx.getString(R.string.blerp_or) + " ", 12f, BlerpLook.TEXT2))
            addView(text(ctx, ctx.getString(R.string.blerp_create), 12f, BlerpLook.LINK).apply {
                setOnClickListener { host.openSite("${BlerpLook.SITE}/create") }
            })
            addView(text(ctx, " " + ctx.getString(R.string.blerp_suggest_to, host.streamerName()), 12f, BlerpLook.TEXT2))
        })
    }

    /** A curated section's header: its title folds it, "Top" goes back up. */
    private fun sectionHeader(ctx: Context, item: BoardItem.SectionHeader): View = LinearLayout(ctx).apply {
        orientation = LinearLayout.HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        minimumHeight = dp(38f)
        setPadding(dp(10f), 0, dp(6f), 0)
        background = rounded(ctx, BlerpLook.C9, 8f)
        layoutParams = flp(MATCH, WRAP).apply { setMargins(dp(8f), dp(14f), dp(8f), dp(6f)) }
        val fold = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            layoutParams = lp(0, MATCH, 1f)
            addView(text(ctx, item.title, 14f, semibold = true, lines = 1))
            addView(icon(ctx, R.drawable.ic_chevron_right, 16f, BlerpLook.TEXT2).apply {
                rotation = if (item.open) 90f else 0f
                (layoutParams as LinearLayout.LayoutParams).marginStart = dp(4f)
            })
            setOnClickListener { host.toggleSection(item.index) }
        }
        addView(fold)
        addView(LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(8f), dp(8f), dp(8f), dp(8f))
            background = pressable(ctx, null, 6f)
            addView(icon(ctx, R.drawable.ic_arrow_upward, 12f, BlerpLook.TEXT2))
            addView(text(ctx, ctx.getString(R.string.blerp_top_short), 12f, BlerpLook.TEXT2).apply { setPadding(dp(3f), 0, 0, 0) })
            setOnClickListener { host.scrollTop() }
        })
    }

    private fun dp(v: Float) = (v * android.content.res.Resources.getSystem().displayMetrics.density).toInt()

    private companion object {
        const val TYPE_TILE = 1
        const val TYPE_SKELETON = 2
        const val TYPE_FREE = 3
    }
}

/** One sound tile, 94 × 130 like the extension's, the picture over a darker band. */
internal class BlerpTileView(context: Context) : FrameLayout(context) {
    private val band = View(context)
    private val picture = ImageView(context)
    private val title = text(context, null, 11f, lines = 2)
    private val center = FrameLayout(context)
    private val previewShadow = ImageView(context)
    private val previewIcon = ImageView(context)
    private val previewWait = spinner(context, 20f)
    private val previewRetry = text(context, context.getString(dev.xacnio.kciktv.R.string.blerp_retry), 9f, bold = true)
    private val cover = text(context, null, 11f, bold = true)
    private val tags = LinearLayout(context)
    private val heart = icon(context, R.drawable.ic_heart_filled, 18f, BlerpLook.IBIS_RED)
    private val badgeSlot = FrameLayout(context)
    private val grey = ColorMatrixColorFilter(ColorMatrix().apply { setSaturation(0f) })
    private var boundUrl: String? = null
    private val previewButton: LinearLayout = LinearLayout(context)

    init {
        layoutParams = RecyclerView.LayoutParams(MATCH, WRAP).apply {
            setMargins(dp(5f), dp(6f), dp(5f), dp(6f))
        }
        background = rounded(context, BlerpLook.C7, 8f)
        clipToOutline = true
        band.background = GradientDrawable().apply {
            setColor(BlerpLook.C10)
            val r = dp(8f).toFloat()
            cornerRadii = floatArrayOf(r, r, r, r, 0f, 0f, 0f, 0f)
        }
        addView(band, flp(MATCH, 0))
        picture.scaleType = ImageView.ScaleType.CENTER_CROP
        addView(picture, flp(MATCH, MATCH))

        title.gravity = Gravity.CENTER
        title.setPadding(dp(6f), dp(14f), dp(6f), dp(5f))
        title.background = GradientDrawable(
            GradientDrawable.Orientation.TOP_BOTTOM,
            intArrayOf(Color.TRANSPARENT, BlerpLook.black(0.85f))
        ).apply {
            val r = dp(8f).toFloat()
            cornerRadii = floatArrayOf(0f, 0f, 0f, 0f, r, r, r, r)
        }
        addView(title, flp(MATCH, WRAP, Gravity.BOTTOM))

        cover.gravity = Gravity.CENTER
        cover.setPadding(dp(6f), 0, dp(6f), 0)
        cover.setBackgroundColor(BlerpLook.black(0.6f))
        addView(cover, flp(MATCH, 0))

        // Play mark over a darker copy of itself, as the extension's drop shadow
        previewShadow.setImageResource(R.drawable.ic_play_arrow)
        previewShadow.imageTintList = android.content.res.ColorStateList.valueOf(BlerpLook.black(0.35f))
        previewIcon.imageTintList = android.content.res.ColorStateList.valueOf(BlerpLook.white(0.9f))
        val mark = FrameLayout(context).apply {
            addView(previewShadow, flp(dp(40f), dp(40f)).apply { setMargins(dp(1.5f), dp(1.5f), 0, 0) })
            addView(previewIcon, flp(dp(40f), dp(40f)))
            addView(previewWait, flp(dp(22f), dp(22f), Gravity.CENTER))
        }
        previewButton.apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER
            setPadding(dp(6f), dp(6f), dp(6f), dp(6f))
            background = pressable(context, null, 30f)
            addView(mark, lp(dp(42f), dp(42f)))
            previewRetry.setPadding(dp(6f), dp(1f), dp(6f), dp(1f))
            previewRetry.background = rounded(context, Color.BLACK, 4f)
            addView(previewRetry)
        }
        center.addView(previewButton, flp(WRAP, WRAP, Gravity.CENTER))
        addView(center, flp(MATCH, 0))

        tags.orientation = LinearLayout.HORIZONTAL
        addView(tags, flp(MATCH, WRAP, Gravity.BOTTOM).apply { setMargins(dp(4f), 0, dp(4f), dp(38f)) })
        addView(heart, flp(dp(18f), dp(18f), Gravity.END).apply { setMargins(0, dp(30f), dp(3f), 0) })
        addView(badgeSlot, flp(MATCH, WRAP).apply { topMargin = dp(4f) })
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val width = MeasureSpec.getSize(widthMeasureSpec)
        val height = width * 130 / 94
        val bandHeight = width * 96 / 94
        listOf(band, cover, center).forEach { it.layoutParams.height = bandHeight }
        super.onMeasure(
            MeasureSpec.makeMeasureSpec(width, MeasureSpec.EXACTLY),
            MeasureSpec.makeMeasureSpec(height, MeasureSpec.EXACTLY)
        )
    }

    fun bind(item: BlerpItem, host: BlerpBoardHost) {
        title.text = item.title.orEmpty()
        val url = item.imageUrl
        if (url != boundUrl) {
            boundUrl = url
            if (url.isNullOrBlank()) {
                Glide.with(picture).clear(picture)
                picture.setImageDrawable(null)
            } else {
                Glide.with(picture).load(url).transform(CenterCrop(), RoundedCorners(dp(8f))).into(picture)
            }
        }
        picture.colorFilter = if (item.playable) null else grey

        val state = host.previewOf(item)
        val canPreview = !item.audioUrl.isNullOrBlank()
        previewButton.visibility = if (canPreview) VISIBLE else GONE
        previewIcon.setImageResource(if (state == BlerpPreview.PLAYING) R.drawable.ic_pause else R.drawable.ic_play_arrow)
        previewShadow.setImageResource(if (state == BlerpPreview.PLAYING) R.drawable.ic_pause else R.drawable.ic_play_arrow)
        val waiting = state == BlerpPreview.LOADING
        previewWait.visibility = if (waiting) VISIBLE else GONE
        previewIcon.visibility = if (waiting) INVISIBLE else VISIBLE
        previewShadow.visibility = if (waiting) INVISIBLE else VISIBLE
        previewRetry.visibility = if (state == BlerpPreview.FAILED) VISIBLE else GONE
        previewButton.setOnClickListener { host.togglePreview(item) }

        // Used up or cooling down gets a dark cover with the words
        val rule = item.rule
        val left = rule?.readyInSecs(System.currentTimeMillis()) ?: 0
        val coverText = when {
            rule?.usedUp == true -> context.getString(R.string.blerp_used_up)
            left > 0 -> context.getString(R.string.blerp_ready_in, BlerpNumbers.cooldown(left))
            else -> null
        }
        cover.visibility = if (coverText != null) VISIBLE else GONE
        cover.text = coverText
        tags.removeAllViews()
        rule?.usage?.takeIf { rule.usedUp != true }?.let { tags.addView(tag(it)) }
        rule?.accessLabel?.let { tags.addView(tag(it)) }

        heart.visibility = if (item.saved == true) VISIBLE else GONE

        badgeSlot.removeAllViews()
        BlerpRows.badge(context, item, host)?.let { badgeSlot.addView(it, flp(WRAP, WRAP, Gravity.CENTER_HORIZONTAL)) }

        setOnClickListener { host.openSound(item) }
        background = pressable(context, rounded(context, BlerpLook.C7, 8f), 8f)
    }

    private fun tag(value: String): TextView = text(context, value, 9f, bold = true, lines = 1).apply {
        setPadding(dp(5f), dp(1f), dp(5f), dp(1f))
        background = rounded(context, BlerpLook.black(0.7f), 6f)
        layoutParams = lp(WRAP, WRAP).apply { marginEnd = dp(2f) }
    }

    companion object {
        /** A tile while the grid loads (the extension's skeleton: a raised top, the price pill, two lines). */
        fun skeleton(context: Context): View = object : FrameLayout(context) {
            override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
                val width = MeasureSpec.getSize(widthMeasureSpec)
                super.onMeasure(
                    MeasureSpec.makeMeasureSpec(width, MeasureSpec.EXACTLY),
                    MeasureSpec.makeMeasureSpec(width * 130 / 94, MeasureSpec.EXACTLY)
                )
            }
        }.apply {
            layoutParams = FrameLayout.LayoutParams(MATCH, WRAP).apply { setMargins(dp(5f), dp(6f), dp(5f), dp(6f)) }
            background = rounded(context, BlerpLook.C7, 8f)
            addView(View(context).apply { background = rounded(context, BlerpLook.C9, 14f) },
                flp(dp(48f), dp(18f), Gravity.CENTER_HORIZONTAL).apply { topMargin = dp(5f) })
            addView(View(context).apply { background = rounded(context, BlerpLook.C8, 4f) },
                flp(MATCH, dp(9f), Gravity.BOTTOM).apply { setMargins(dp(10f), 0, dp(10f), dp(20f)) })
            addView(View(context).apply { background = rounded(context, BlerpLook.C8, 4f) },
                flp(MATCH, dp(9f), Gravity.BOTTOM).apply { setMargins(dp(22f), 0, dp(22f), dp(7f)) })
        }
    }
}

/** List rows and the price badge, shared by the board and the sound screen. */
internal object BlerpRows {

    /** Beets left, points right, only the chosen currency with its number; tapping a part chooses it and opens the sound. */
    fun badge(context: Context, item: BlerpItem, host: BlerpBoardHost): View? {
        if (!item.playable) {
            return text(context, context.getString(R.string.blerp_not_playable), 8f, semibold = true).apply {
                gravity = Gravity.CENTER
                minHeight = context.dp(20f)
                setPadding(context.dp(8f), 0, context.dp(8f), 0)
                background = rounded(context, BlerpLook.C7, 14f)
            }
        }
        val pointsOff = host.board?.pointsOff == true
        val points = item.pointsCost.takeIf { !pointsOff }
        val beets = item.beetsCost
        if (points == null && beets == null) return null
        val single = points == null || beets == null
        val pointsActive = (!host.beetsChosen || beets == null) && points != null
        val pill = LinearLayout(context).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            minimumWidth = context.dp(if (single) 44f else 62f)
            background = rounded(context, BlerpLook.withAlpha(BlerpLook.C9, 0.94f), 14f)
            clipToOutline = true
        }
        fun segment(isBeets: Boolean, value: String, active: Boolean): View = LinearLayout(context).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER
            minimumHeight = context.dp(20f)
            if (active) {
                layoutParams = lp(WRAP, context.dp(20f), 1f)
                setPadding(context.dp(if (isBeets) 4f else 3f), 0, context.dp(if (isBeets) 5f else 6f), 0)
                addView(mark(context, isBeets, 14f))
                addView(text(context, value, if (value.trim().length >= 7) 10f else 11f, semibold = true).apply {
                    setPadding(context.dp(2f), 0, 0, 0)
                })
            } else {
                layoutParams = lp(context.dp(20f), context.dp(20f))
                setBackgroundColor(BlerpLook.white(0.12f))
                addView(mark(context, isBeets, 14f))
            }
            setOnClickListener {
                host.chooseCurrency(isBeets)
                host.openSound(item)
            }
        }
        if (beets != null) pill.addView(segment(true, BlerpNumbers.grouped(beets), !pointsActive || single))
        if (points != null) pill.addView(segment(false, points.toString(), pointsActive || single))
        return pill
    }

    /** [open]: a tap opens the sound's screen; otherwise (the sound screen's card) the favorite toggle shows under it. */
    fun row(
        context: Context,
        item: BlerpItem,
        host: BlerpBoardHost,
        open: Boolean,
        saveToggle: View? = null
    ): View {
        val ctx = context
        val outer = FrameLayout(ctx).apply {
            layoutParams = flp(MATCH, WRAP).apply { setMargins(ctx.dp(8f), ctx.dp(4f), ctx.dp(8f), ctx.dp(4f)) }
        }
        val card = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            setPadding(ctx.dp(6f), ctx.dp(6f), ctx.dp(6f), ctx.dp(6f))
            background = if (open) pressable(ctx, rounded(ctx, BlerpLook.C7, 8f), 8f) else rounded(ctx, BlerpLook.C7, 8f)
        }
        val size = if (open) 78f else 96f
        val pictureFrame = FrameLayout(ctx).apply {
            background = rounded(ctx, BlerpLook.C10, 8f)
            layoutParams = lp(ctx.dp(size), ctx.dp(size))
        }
        val picture = ImageView(ctx).apply { scaleType = ImageView.ScaleType.CENTER_CROP }
        item.imageUrl?.takeIf { it.isNotBlank() }?.let {
            Glide.with(picture).load(it).transform(CenterCrop(), RoundedCorners(ctx.dp(8f))).into(picture)
        }
        if (!item.playable) picture.colorFilter = ColorMatrixColorFilter(ColorMatrix().apply { setSaturation(0f) })
        pictureFrame.addView(picture, flp(MATCH, MATCH))
        if (!item.audioUrl.isNullOrBlank()) {
            val state = host.previewOf(item)
            val preview = FrameLayout(ctx).apply {
                background = pressable(ctx, null, 30f)
                setOnClickListener { host.togglePreview(item) }
            }
            if (state == BlerpPreview.LOADING) {
                preview.addView(spinner(ctx, 18f), flp(ctx.dp(18f), ctx.dp(18f), Gravity.CENTER))
            } else {
                val res = if (state == BlerpPreview.PLAYING) R.drawable.ic_pause else R.drawable.ic_play_arrow
                preview.addView(icon(ctx, res, 32f, BlerpLook.black(0.35f)), flp(ctx.dp(32f), ctx.dp(32f), Gravity.CENTER).apply {
                    setMargins(ctx.dp(1.5f), ctx.dp(1.5f), 0, 0)
                })
                preview.addView(icon(ctx, res, 32f, BlerpLook.white(0.9f)), flp(ctx.dp(32f), ctx.dp(32f), Gravity.CENTER))
            }
            if (state == BlerpPreview.FAILED) {
                preview.addView(text(ctx, ctx.getString(R.string.blerp_retry), 9f, bold = true).apply {
                    setPadding(ctx.dp(6f), ctx.dp(1f), ctx.dp(6f), ctx.dp(1f))
                    background = rounded(ctx, Color.BLACK, 4f)
                }, flp(WRAP, WRAP, Gravity.CENTER_HORIZONTAL or Gravity.BOTTOM).apply { bottomMargin = ctx.dp(6f) })
            }
            pictureFrame.addView(preview, flp(ctx.dp(56f), ctx.dp(56f), Gravity.CENTER))
        }
        card.addView(pictureFrame)

        val (kindIcon, kindLabel) = when (item.kind) {
            "tts" -> R.drawable.ic_audio to "TTS"
            "video" -> R.drawable.ic_tv to ctx.getString(R.string.blerp_purpose_video)
            "other" -> R.drawable.ic_sparkle to ctx.getString(R.string.blerp_tab_other)
            else -> R.drawable.ic_volume_on to ctx.getString(R.string.blerp_purpose_sound)
        }
        val column = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(ctx.dp(10f), ctx.dp(if (open) 16f else 4f), 0, 0)
            layoutParams = lp(0, WRAP, 1f)
        }
        column.addView(text(ctx, item.title, if (open) 14f else 16f, semibold = true, lines = 2).apply {
            setLineSpacing(ctx.dp(2f).toFloat(), 1f)
        })
        val meta = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(0, ctx.dp(6f), 0, 0)
            addView(icon(ctx, kindIcon, 13f, BlerpLook.TEXT2))
            addView(text(ctx, kindLabel, 12f, BlerpLook.TEXT2).apply { setPadding(ctx.dp(3f), 0, ctx.dp(10f), 0) })
            item.durationMs?.takeIf { it > 0 }?.let { ms ->
                addView(icon(ctx, R.drawable.ic_timer, 13f, BlerpLook.TEXT2))
                addView(text(ctx, "${Math.round(ms / 1000.0)}s", 12f, BlerpLook.TEXT2).apply { setPadding(ctx.dp(3f), 0, 0, 0) })
            }
        }
        column.addView(meta)
        item.rule?.accessLine?.takeIf { !open }?.let {
            column.addView(text(ctx, it, 12f, BlerpLook.TEXT2).apply { setPadding(0, ctx.dp(6f), 0, 0) })
        }
        if (saveToggle != null) column.addView(saveToggle)
        card.addView(column)
        outer.addView(card, flp(MATCH, WRAP))
        badge(ctx, item, host)?.let {
            outer.addView(it, flp(WRAP, WRAP).apply { setMargins(ctx.dp(10f), ctx.dp(2f), 0, 0) })
        }
        if (open) card.setOnClickListener { host.openSound(item) }
        return outer
    }
}
