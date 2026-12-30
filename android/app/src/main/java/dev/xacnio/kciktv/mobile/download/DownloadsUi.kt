package dev.xacnio.kciktv.mobile.download

import android.annotation.SuppressLint
import android.content.Intent
import android.graphics.Color
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.ImageButton
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.TextView
import android.widget.Toast
import androidx.lifecycle.lifecycleScope
import com.bumptech.glide.Glide
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.mobile.ui.player.VodManager
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** Downloads header button, list sheet, and starting a download from the player. */
object DownloadsUi {

    private const val GREEN = 0xFF53FC18.toInt()

    fun install(activity: MobilePlayerActivity) {
        val header = activity.binding.mobileDailyRewardBtn.parent as? ViewGroup ?: return
        val d = activity.resources.displayMetrics.density
        val holder = FrameLayout(activity).apply {
            layoutParams = LinearLayout.LayoutParams((40 * d).toInt(), (40 * d).toInt()).apply { marginEnd = (2 * d).toInt() }
            visibility = View.GONE
        }
        val icon = ImageButton(activity).apply {
            setImageResource(R.drawable.ic_download)
            val ripple = android.util.TypedValue()
            activity.theme.resolveAttribute(android.R.attr.selectableItemBackgroundBorderless, ripple, true)
            setBackgroundResource(ripple.resourceId)
            val p = (10 * d).toInt()
            setPadding(p, p, p, p)
            scaleType = ImageView.ScaleType.FIT_CENTER
            contentDescription = activity.getString(R.string.downloads_title)
            setOnClickListener { showSheet(activity) }
            imageTintList = android.content.res.ColorStateList.valueOf(Color.WHITE)
        }
        holder.addView(icon, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        val badge = TextView(activity).apply {
            setBackgroundResource(R.drawable.bg_notification_badge)
            setTextColor(Color.BLACK)
            textSize = 9f
            typeface = android.graphics.Typeface.DEFAULT_BOLD
            gravity = Gravity.CENTER
            minWidth = (15 * d).toInt()
            minimumWidth = (15 * d).toInt()
            includeFontPadding = false
            setPadding((3 * d).toInt(), 0, (3 * d).toInt(), 0)
            visibility = View.GONE
        }
        holder.addView(badge, FrameLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, (15 * d).toInt(), Gravity.TOP or Gravity.END).apply {
            topMargin = (3 * d).toInt()
            marginEnd = (2 * d).toInt()
        })
        val at = header.indexOfChild(activity.binding.mobileDailyRewardBtn)
        header.addView(holder, if (at >= 0) at else 0)

        var lastActive = 0
        activity.lifecycleScope.launch {
            DownloadCenter.items.collect { list ->
                val active = list.count { it.active }
                holder.visibility = if (list.isEmpty()) View.GONE else View.VISIBLE
                badge.visibility = if (active > 0) View.VISIBLE else View.GONE
                badge.text = active.toString()
                icon.imageTintList = android.content.res.ColorStateList.valueOf(if (active > 0) GREEN else Color.WHITE)
                if (active > lastActive) {
                    holder.animate().cancel()
                    holder.scaleX = 0.8f
                    holder.scaleY = 0.8f
                    holder.animate().scaleX(1f).scaleY(1f).setDuration(260)
                        .setInterpolator(android.view.animation.OvershootInterpolator(2.5f)).start()
                }
                lastActive = active
            }
        }
        handleIntent(activity, activity.intent)
    }

    /** Opens the list when launched from the downloads notification. */
    fun handleIntent(activity: MobilePlayerActivity, intent: Intent?) {
        if (intent?.getBooleanExtra(DownloadService.EXTRA_OPEN_DOWNLOADS, false) != true) return
        intent.removeExtra(DownloadService.EXTRA_OPEN_DOWNLOADS)
        activity.binding.root.post { showSheet(activity) }
    }

    /** Saves the playing VOD or clip, asking for a quality when there are several. */
    fun startFromPlayer(activity: MobilePlayerActivity) {
        val vm = activity.vodManager
        val kind = when (vm.currentPlaybackMode) {
            VodManager.PlaybackMode.VOD -> DownloadCenter.Kind.VOD
            VodManager.PlaybackMode.CLIP -> DownloadCenter.Kind.CLIP
            else -> return
        }
        val url = vm.currentSourceUrl
        if (url.isNullOrBlank()) {
            Toast.makeText(activity, R.string.download_unavailable, Toast.LENGTH_SHORT).show()
            return
        }
        if (DownloadCenter.items.value.any { it.active && (it.source == url || it.title == titleOf(activity) && it.channel == channelOf(activity)) }) {
            Toast.makeText(activity, R.string.download_already, Toast.LENGTH_SHORT).show()
            return
        }
        val title = titleOf(activity)
        val channel = channelOf(activity)
        val thumb = vm.currentVideo?.thumbnail?.src ?: vm.currentClip?.thumbnailUrl
        activity.lifecycleScope.launch {
            val variants = withContext(Dispatchers.IO) { DownloadCenter.variants(url) }
            fun go(v: DownloadCenter.Variant?) {
                DownloadCenter.enqueue(activity, kind, title, channel, thumb, url, v)
                Toast.makeText(activity, R.string.download_started, Toast.LENGTH_SHORT).show()
            }
            if (variants.size <= 1) {
                go(variants.firstOrNull())
                return@launch
            }
            // All renditions last the same, so one duration gives every size estimate.
            val seconds = withContext(Dispatchers.IO) { DownloadCenter.duration(variants.first()) }
            pickQuality(activity, title, variants, seconds) { go(it) }
        }
    }

    private fun pickQuality(
        activity: MobilePlayerActivity,
        title: String,
        variants: List<DownloadCenter.Variant>,
        seconds: Double,
        picked: (DownloadCenter.Variant) -> Unit,
    ) {
        val d = activity.resources.displayMetrics.density
        fun dp(v: Float) = (v * d).toInt()
        val sheet = dev.xacnio.kciktv.mobile.ui.glass.GlassSheet.dialog(activity)
        val root = LinearLayout(activity).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundResource(R.drawable.bg_bottom_sheet)
            setPadding(dp(18f), 0, dp(18f), dp(18f))
        }
        root.addView(View(activity).apply { setBackgroundResource(R.drawable.bg_handle_bar) },
            LinearLayout.LayoutParams(dp(40f), dp(4f)).apply { gravity = Gravity.CENTER_HORIZONTAL; topMargin = dp(12f) })
        root.addView(TextView(activity).apply {
            text = activity.getString(R.string.download_pick_quality)
            setTextColor(Color.WHITE)
            textSize = 18f
            typeface = android.graphics.Typeface.create("sans-serif-medium", android.graphics.Typeface.NORMAL)
        }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = dp(16f); marginStart = dp(4f) })
        val about = listOfNotNull(
            title.takeIf { it.isNotBlank() },
            if (seconds > 0) activity.getString(R.string.download_length, clock(seconds)) else null,
        ).joinToString("  ·  ")
        if (about.isNotEmpty()) {
            root.addView(TextView(activity).apply {
                text = about
                setTextColor(0xFFA6ABB3.toInt())
                textSize = 13f
                maxLines = 2
                ellipsize = android.text.TextUtils.TruncateAt.END
            }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = dp(4f); marginStart = dp(4f); marginEnd = dp(4f) })
        }
        val list = LinearLayout(activity).apply { orientation = LinearLayout.VERTICAL }
        variants.forEachIndexed { i, v ->
            val row = LinearLayout(activity).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                setPadding(dp(14f), dp(11f), dp(14f), dp(11f))
                background = android.graphics.drawable.RippleDrawable(
                    android.content.res.ColorStateList.valueOf(0x22FFFFFF),
                    android.graphics.drawable.GradientDrawable().apply {
                        cornerRadius = dp(14f).toFloat()
                        setColor(if (i == 0) 0x1453FC18 else 0x0DFFFFFF)
                        if (i == 0) setStroke(dp(1f), 0x4053FC18)
                    },
                    null,
                )
                isClickable = true
                setOnClickListener {
                    sheet.dismiss()
                    picked(v)
                }
            }
            val texts = LinearLayout(activity).apply { orientation = LinearLayout.VERTICAL }
            val name = LinearLayout(activity).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
            }
            name.addView(TextView(activity).apply {
                text = v.label
                setTextColor(Color.WHITE)
                textSize = 16f
                typeface = android.graphics.Typeface.create("sans-serif-medium", android.graphics.Typeface.NORMAL)
            })
            if (i == 0) {
                name.addView(TextView(activity).apply {
                    text = activity.getString(R.string.download_best)
                    setTextColor(0xFF0B0C0E.toInt())
                    textSize = 10.5f
                    typeface = android.graphics.Typeface.DEFAULT_BOLD
                    setPadding(dp(7f), dp(1.5f), dp(7f), dp(1.5f))
                    background = android.graphics.drawable.GradientDrawable().apply {
                        cornerRadius = dp(8f).toFloat()
                        setColor(GREEN)
                    }
                }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { marginStart = dp(8f) })
            }
            texts.addView(name)
            val details = listOfNotNull(
                if (v.width > 0 && v.height > 0) "${v.width}×${v.height}" else null,
                if (v.rate > 0) rateText(v.rate) else null,
            ).joinToString(" · ")
            if (details.isNotEmpty()) {
                texts.addView(TextView(activity).apply {
                    text = details
                    setTextColor(0xFF8C9099.toInt())
                    textSize = 12.5f
                }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = dp(2f) })
            }
            row.addView(texts, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
            if (seconds > 0 && v.rate > 0) {
                val bytes = (v.rate * seconds / 8).toLong()
                row.addView(TextView(activity).apply {
                    text = activity.getString(R.string.download_size_about, android.text.format.Formatter.formatShortFileSize(activity, bytes))
                    setTextColor(if (i == 0) GREEN else 0xE6FFFFFF.toInt())
                    textSize = 14f
                    typeface = android.graphics.Typeface.create("sans-serif-medium", android.graphics.Typeface.NORMAL)
                })
            }
            row.addView(ImageView(activity).apply {
                setImageResource(R.drawable.ic_download)
                imageTintList = android.content.res.ColorStateList.valueOf(if (i == 0) GREEN else 0x99FFFFFF.toInt())
            }, LinearLayout.LayoutParams(dp(20f), dp(20f)).apply { marginStart = dp(12f) })
            list.addView(row, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = dp(if (i == 0) 0f else 8f) })
        }
        val scroll = androidx.core.widget.NestedScrollView(activity).apply { addView(list) }
        root.addView(scroll, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = dp(14f) })
        if (seconds > 0) {
            root.addView(TextView(activity).apply {
                text = activity.getString(R.string.download_size_note)
                setTextColor(0xFF6E737B.toInt())
                textSize = 11.5f
            }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = dp(10f); marginStart = dp(4f) })
        }
        sheet.setContentView(root)
        sheet.show()
    }

    /** 1:23:45 or 12:34. */
    private fun clock(seconds: Double): String {
        val s = seconds.toLong()
        val h = s / 3600
        val m = (s % 3600) / 60
        val sec = s % 60
        return if (h > 0) String.format(java.util.Locale.ROOT, "%d:%02d:%02d", h, m, sec) else String.format(java.util.Locale.ROOT, "%d:%02d", m, sec)
    }

    /** 6.2 Mbps / 850 kbps. */
    private fun rateText(bits: Long): String =
        if (bits >= 1_000_000) String.format(java.util.Locale.ROOT, "%.1f Mbps", bits / 1_000_000.0) else "${bits / 1000} kbps"

    private fun titleOf(activity: MobilePlayerActivity): String {
        val vm = activity.vodManager
        return (vm.currentVideo?.sessionTitle ?: vm.currentClip?.title ?: activity.binding.infoStreamTitle.text?.toString()).orEmpty()
    }

    private fun channelOf(activity: MobilePlayerActivity): String =
        activity.currentChannel?.username ?: activity.binding.infoChannelName.text?.toString().orEmpty()

    @SuppressLint("InflateParams")
    fun showSheet(activity: MobilePlayerActivity) {
        val sheet = dev.xacnio.kciktv.mobile.ui.glass.GlassSheet.dialog(activity, R.style.BottomSheetDialogTheme)
        val view = activity.layoutInflater.inflate(R.layout.bottom_sheet_downloads, null)
        sheet.setContentView(view)
        val list = view.findViewById<LinearLayout>(R.id.downloadsList)
        val empty = view.findViewById<View>(R.id.downloadsEmpty)
        val clear = view.findViewById<View>(R.id.downloadsClear)
        val scroll = view.findViewById<View>(R.id.downloadsScroll)
        val where = view.findViewById<TextView>(R.id.downloadsWhere)
        where.text = activity.getString(R.string.downloads_saved_to)
        clear.setOnClickListener { DownloadCenter.clearFinished() }
        // Cap the height so a long list scrolls inside the sheet.
        val maxH = (activity.resources.displayMetrics.heightPixels * 0.62f).toInt()
        scroll.viewTreeObserver.addOnGlobalLayoutListener {
            val lp = scroll.layoutParams
            val want = if (list.height > maxH) maxH else ViewGroup.LayoutParams.WRAP_CONTENT
            if (lp.height != want) {
                lp.height = want
                scroll.layoutParams = lp
            }
        }

        val rows = LinkedHashMap<Long, View>()
        val thumbs = HashMap<Long, String?>()
        var job: Job? = null
        job = activity.lifecycleScope.launch {
            DownloadCenter.items.collect { items ->
                empty.visibility = if (items.isEmpty()) View.VISIBLE else View.GONE
                clear.visibility = if (items.any { !it.active }) View.VISIBLE else View.GONE
                val ids = items.map { it.id }.toHashSet()
                rows.keys.filter { it !in ids }.forEach { id -> rows.remove(id)?.let { list.removeView(it) } }
                items.forEachIndexed { index, item ->
                    val row = rows.getOrPut(item.id) {
                        activity.layoutInflater.inflate(R.layout.item_download, list, false).also { list.addView(it, index.coerceAtMost(list.childCount)) }
                    }
                    if (list.indexOfChild(row) != index) {
                        list.removeView(row)
                        list.addView(row, index.coerceAtMost(list.childCount))
                    }
                    bindRow(activity, row, item, thumbs)
                }
            }
        }
        sheet.setOnDismissListener { job?.cancel() }
        sheet.show()
    }

    private fun bindRow(activity: MobilePlayerActivity, row: View, item: DownloadCenter.Item, thumbs: HashMap<Long, String?>) {
        val thumb = row.findViewById<ImageView>(R.id.downloadThumb)
        if (!thumbs.containsKey(item.id)) {
            thumbs[item.id] = item.thumbnail
            thumb.clipToOutline = true
            thumb.outlineProvider = object : android.view.ViewOutlineProvider() {
                override fun getOutline(view: View, outline: android.graphics.Outline) {
                    outline.setRoundRect(0, 0, view.width, view.height, 8 * view.resources.displayMetrics.density)
                }
            }
            if (!item.thumbnail.isNullOrBlank()) Glide.with(activity).load(item.thumbnail).centerCrop().into(thumb)
        }
        row.findViewById<TextView>(R.id.downloadKind).text = activity.getString(
            if (item.kind == DownloadCenter.Kind.VOD) R.string.download_kind_vod else R.string.download_kind_clip
        )
        row.findViewById<TextView>(R.id.downloadTitle).text = item.title
        row.findViewById<TextView>(R.id.downloadSub).text =
            listOfNotNull(item.channel.takeIf { it.isNotBlank() }, item.quality).joinToString(" · ")

        val bar = row.findViewById<ProgressBar>(R.id.downloadProgress)
        val state = row.findViewById<TextView>(R.id.downloadState)
        val pct = (item.progress * 100).toInt()
        when (item.state) {
            DownloadCenter.State.QUEUED -> state.text = activity.getString(R.string.download_queued)
            DownloadCenter.State.DOWNLOADING -> state.text = DownloadService.formatProgress(activity, item)
            DownloadCenter.State.CONVERTING -> state.text = activity.getString(R.string.download_converting) + " · %$pct".let {
                if (java.util.Locale.getDefault().language == "tr") it else " · $pct%"
            }
            DownloadCenter.State.DONE -> state.text = activity.getString(R.string.download_done) + " · " + DownloadService.formatBytes(item.bytes) +
                (item.fileName?.let { " · $it" } ?: "")
            DownloadCenter.State.FAILED -> state.text = activity.getString(R.string.download_failed) + (item.error?.let { " · $it" } ?: "")
            DownloadCenter.State.CANCELLED -> state.text = activity.getString(R.string.download_cancelled)
        }
        state.setTextColor(
            when (item.state) {
                DownloadCenter.State.DONE -> GREEN
                DownloadCenter.State.FAILED -> 0xFFFF6B5E.toInt()
                else -> 0xB3FFFFFF.toInt()
            }
        )
        bar.visibility = if (item.active) View.VISIBLE else View.GONE
        bar.isIndeterminate = item.state == DownloadCenter.State.QUEUED
        bar.progress = (item.progress * 1000).toInt()

        val action = row.findViewById<ImageButton>(R.id.downloadAction)
        action.contentDescription = activity.getString(if (item.active) R.string.download_cancel else R.string.download_remove)
        action.setOnClickListener {
            if (item.active) DownloadCenter.cancel(item.id) else DownloadCenter.remove(item.id)
        }
        val done = item.state == DownloadCenter.State.DONE && item.output != null
        row.isClickable = done
        row.setOnClickListener(if (done) View.OnClickListener {
            val i = DownloadService.viewIntent(activity, item.output!!)
            if (i == null || runCatching { activity.startActivity(i) }.isFailure) {
                Toast.makeText(activity, R.string.download_no_player, Toast.LENGTH_SHORT).show()
            }
        } else null)
    }
}
