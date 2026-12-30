package dev.xacnio.kciktv.mobile.ui.chat

import android.annotation.SuppressLint
import android.graphics.Rect
import android.graphics.drawable.Animatable
import android.graphics.drawable.Drawable
import android.os.Build
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.view.ViewGroup
import android.view.animation.DecelerateInterpolator
import android.view.animation.OvershootInterpolator
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import androidx.core.content.ContextCompat
import com.bumptech.glide.Glide
import com.bumptech.glide.load.DataSource
import com.bumptech.glide.load.engine.GlideException
import com.bumptech.glide.request.RequestListener
import com.bumptech.glide.request.target.Target
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.mobile.ui.glass.GlassFrameLayout
import dev.xacnio.kciktv.shared.data.model.Emote
import dev.xacnio.kciktv.shared.ui.utils.EmoteManager

/** Folded dock: a pen that opens the input and the most used emote (tap sends it). Holding the
 *  emote opens a panel of all quick emotes; slide onto one and release to send it. */
class ChatDockMini(
    private val host: ViewGroup,
    private val sources: () -> List<View>,
) {
    private val ctx = host.context
    private val density = ctx.resources.displayMetrics.density
    private fun dp(v: Float) = (v * density).toInt()

    var emotes: () -> List<Emote> = { emptyList() }
    var onSend: ((Emote) -> Unit)? = null
    var onWrite: (() -> Unit)? = null

    private val buttonH = dp(42f)

    /** Holds the two buttons over the whole input row; [reveal] fades and swells them in. */
    val bar = FrameLayout(ctx).apply {
        clipChildren = false
        clipToPadding = false
        layoutDirection = View.LAYOUT_DIRECTION_LTR
        visibility = View.GONE
        alpha = 0f
    }

    private val writeButton = glassDrop().apply {
        contentDescription = ctx.getString(R.string.send_message)
        addView(ImageView(ctx).apply {
            setImageResource(R.drawable.ic_chat_write)
            imageTintList = android.content.res.ColorStateList.valueOf(0xE6FFFFFF.toInt())
            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
        }, FrameLayout.LayoutParams(dp(20f), dp(20f), Gravity.CENTER))
        setOnClickListener {
            press(this)
            onWrite?.invoke()
        }
    }

    private val emoteImage = ImageView(ctx).apply {
        importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
        scaleType = ImageView.ScaleType.FIT_CENTER
    }
    private val emoteButton = glassDrop().apply {
        addView(emoteImage, FrameLayout.LayoutParams(dp(28f), dp(28f), Gravity.CENTER))
    }
    private var shownEmote: Emote? = null

    init {
        bar.addView(writeButton, FrameLayout.LayoutParams(buttonH, buttonH, Gravity.START or Gravity.CENTER_VERTICAL).apply {
            marginStart = dp(12f)
        })
        bar.addView(emoteButton, FrameLayout.LayoutParams(dp(62f), buttonH, Gravity.CENTER))
        host.addView(bar, FrameLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT,
        ))
        installHold()
        refresh()
    }

    /** How far the buttons have come in, 0..1 (the fold animation drives it). */
    fun reveal(f: Float) {
        bar.visibility = if (f > 0.001f) View.VISIBLE else View.GONE
        bar.alpha = f
        val sc = 0.6f + 0.4f * f
        listOf(writeButton, emoteButton).forEach { it.scaleX = sc; it.scaleY = sc }
    }

    private fun glassDrop() = GlassFrameLayout(ctx).apply {
        glass.cornerRadius = buttonH / 2f
        glass.tint = ContextCompat.getColor(ctx, R.color.glass_bar_tint)
        glass.fallbackTint = ContextCompat.getColor(ctx, R.color.glass_bar_fallback)
        glass.blurRadius = 16f * density
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            glass.refraction = 12f * density
            glass.refractionAmount = 12f * density
        }
        glass.sources = this@ChatDockMini.sources
        isClickable = true
        isFocusable = true
    }

    /** The emote button shows the bar's first emote (none loaded yet: only the pen). */
    fun refresh() {
        val top = emotes().firstOrNull()
        emoteButton.visibility = if (top == null) View.GONE else View.VISIBLE
        if (top == null || top.id == shownEmote?.id) return
        shownEmote = top
        emoteButton.contentDescription = top.name
        loadEmote(emoteImage, top, dp(28f))
    }

    private fun press(v: View) {
        v.animate().cancel()
        v.scaleX = 0.88f
        v.scaleY = 0.88f
        v.animate().scaleX(1f).scaleY(1f).setDuration(260L).setInterpolator(OvershootInterpolator(2.4f)).start()
    }

    private var overlay: FrameLayout? = null
    private var cells: List<Pair<View, Emote>> = emptyList()
    private var hovered = -1
    private var namePill: android.widget.TextView? = null
    private var panelView: View? = null
    private val rect = Rect()

    @SuppressLint("ClickableViewAccessibility")
    private fun installHold() {
        val holdMs = ViewConfiguration.getLongPressTimeout().toLong()
        val slop = ViewConfiguration.get(ctx).scaledTouchSlop
        var downX = 0f
        var downY = 0f
        var held = false
        val hold = Runnable {
            held = true
            emoteButton.parent?.requestDisallowInterceptTouchEvent(true)
            dev.xacnio.kciktv.shared.util.VibrationUtils.lightTick(ctx)
            openPanel()
        }
        emoteButton.setOnTouchListener { v, ev ->
            when (ev.actionMasked) {
                MotionEvent.ACTION_DOWN -> {
                    downX = ev.rawX; downY = ev.rawY
                    held = false
                    v.animate().cancel()
                    v.animate().scaleX(0.92f).scaleY(0.92f).setDuration(120L).start()
                    v.postDelayed(hold, holdMs)
                }
                MotionEvent.ACTION_MOVE -> {
                    if (held) hover(ev.rawX, ev.rawY)
                    else if (kotlin.math.abs(ev.rawX - downX) > slop * 2 || kotlin.math.abs(ev.rawY - downY) > slop * 2) {
                        // Dragged off before the hold: nothing happens.
                        v.removeCallbacks(hold)
                    }
                }
                MotionEvent.ACTION_UP -> {
                    v.removeCallbacks(hold)
                    v.animate().scaleX(1f).scaleY(1f).setDuration(260L).setInterpolator(OvershootInterpolator(2.4f)).start()
                    if (held) {
                        // Let go: the one under the finger is sent, and the panel closes either way.
                        val pick = cells.getOrNull(hovered)?.second
                        closeRow()
                        if (pick != null) send(pick)
                    } else if (kotlin.math.abs(ev.rawX - downX) <= slop * 2 && kotlin.math.abs(ev.rawY - downY) <= slop * 2) {
                        shownEmote?.let { send(it) }
                    }
                    held = false
                }
                MotionEvent.ACTION_CANCEL -> {
                    v.removeCallbacks(hold)
                    v.animate().scaleX(1f).scaleY(1f).setDuration(200L).start()
                    held = false
                    closeRow()
                }
            }
            true
        }
    }

    private fun send(e: Emote) {
        closeRow()
        onSend?.invoke(e)
        // The bar reorders itself a moment after a use: the button follows it.
        bar.postDelayed({ refresh() }, 450L)
    }

    private fun openPanel() {
        if (overlay != null) return
        val list = emotes().take(MAX_PANEL)
        if (list.isEmpty()) return
        val decor = host.rootView as? ViewGroup ?: return

        val at = IntArray(2)
        emoteButton.getLocationOnScreen(at)
        val decorAt = IntArray(2)
        decor.getLocationOnScreen(decorAt)
        val bx = at[0] - decorAt[0] + emoteButton.width / 2f
        val by = at[1] - decorAt[1].toFloat()

        val scrim = FrameLayout(ctx).apply {
            setBackgroundColor(0x33000000)
            isClickable = true
            setOnClickListener { closeRow() }
            alpha = 0f
        }

        val cols = minOf(COLUMNS, list.size)
        val rows = (list.size + cols - 1) / cols
        val cell = dp(48f)
        val pad = dp(10f)
        val grid = android.widget.GridLayout(ctx).apply {
            columnCount = cols
            rowCount = rows
            setPadding(pad, pad, pad, pad)
            clipChildren = false
            clipToPadding = false
        }
        val made = ArrayList<Pair<View, Emote>>()
        list.forEach { e ->
            val iv = ImageView(ctx).apply {
                scaleType = ImageView.ScaleType.FIT_CENTER
                contentDescription = e.name
            }
            val f = FrameLayout(ctx).apply {
                clipChildren = false
                addView(iv, FrameLayout.LayoutParams(dp(32f), dp(32f), Gravity.CENTER))
            }
            loadEmote(iv, e, dp(32f))
            grid.addView(f, android.widget.GridLayout.LayoutParams().apply { width = cell; height = cell })
            made += f to e
        }
        cells = made

        val panelW = cols * cell + pad * 2
        val panelH = rows * cell + pad * 2
        val panel = GlassFrameLayout(ctx).apply {
            glass.cornerRadius = 24f * density
            glass.tint = 0xA6141519.toInt()
            glass.fallbackTint = 0xF5141519.toInt()
            glass.blurRadius = 26f * density
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                glass.refraction = 16f * density
                glass.refractionAmount = 14f * density
            }
            glass.sources = this@ChatDockMini.sources
            clipChildren = false
            addView(grid, FrameLayout.LayoutParams(panelW, panelH))
        }

        // Over the emote button, centred on it and kept on screen.
        val margin = dp(10f)
        val left = (bx - panelW / 2f).toInt().coerceIn(margin, (decor.width - panelW - margin).coerceAtLeast(margin))
        val top = (by - panelH - dp(14f)).toInt().coerceAtLeast(margin)
        scrim.addView(panel, FrameLayout.LayoutParams(panelW, panelH, Gravity.TOP or Gravity.START).apply {
            leftMargin = left
            topMargin = top
        })
        panelView = panel

        // The hovered one's name, in a pill just over the panel.
        val pill = android.widget.TextView(ctx).apply {
            setTextColor(0xF2FFFFFF.toInt())
            textSize = 12.5f
            setTypeface(typeface, android.graphics.Typeface.BOLD)
            maxLines = 1
            ellipsize = android.text.TextUtils.TruncateAt.END
            setPadding(dp(12f), dp(5f), dp(12f), dp(5f))
            background = android.graphics.drawable.GradientDrawable().apply {
                cornerRadius = 999f
                setColor(0xE61C1E24.toInt())
                setStroke(density.toInt().coerceAtLeast(1), 0x26FFFFFF)
            }
            alpha = 0f
        }
        scrim.addView(pill, FrameLayout.LayoutParams(
            ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.TOP or Gravity.START,
        ).apply { topMargin = (top - dp(34f)).coerceAtLeast(0) })
        namePill = pill

        decor.addView(scrim, ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        overlay = scrim
        hovered = -1

        // Rises out of the button; the emotes come in row by row from the bottom.
        scrim.animate().alpha(1f).setDuration(140L).start()
        panel.pivotX = (bx - left).coerceIn(0f, panelW.toFloat())
        panel.pivotY = panelH.toFloat()
        panel.scaleX = 0.8f
        panel.scaleY = 0.8f
        panel.alpha = 0f
        panel.translationY = dp(16f).toFloat()
        panel.animate().scaleX(1f).scaleY(1f).alpha(1f).translationY(0f).setDuration(240L)
            .setInterpolator(OvershootInterpolator(1.0f)).start()
        made.forEachIndexed { i, (v, _) ->
            val row = i / cols
            v.alpha = 0f
            v.scaleX = 0.5f
            v.scaleY = 0.5f
            v.animate().alpha(1f).scaleX(1f).scaleY(1f)
                .setStartDelay(40L + (rows - 1 - row) * 35L + (i % cols) * 10L)
                .setDuration(200L).setInterpolator(OvershootInterpolator(1.6f)).start()
        }
    }

    /** The cell under the finger (the panel's padding counts for its edge cells). */
    private fun hover(x: Float, y: Float) {
        if (cells.isEmpty()) return
        var hit = -1
        val panel = panelView
        if (panel != null && panel.getGlobalVisibleRect(rect) && rect.contains(x.toInt(), y.toInt())) {
            var best = Float.MAX_VALUE
            cells.forEachIndexed { i, (v, _) ->
                v.getGlobalVisibleRect(rect)
                val d = kotlin.math.hypot(x - rect.exactCenterX(), y - rect.exactCenterY())
                if (d < best) { best = d; hit = i }
            }
        }
        if (hit == hovered) return
        cells.getOrNull(hovered)?.first?.let { v ->
            v.background = null
            v.animate().setStartDelay(0L).scaleX(1f).scaleY(1f).translationY(0f).setDuration(140L).start()
        }
        hovered = hit
        val pill = namePill
        val target = cells.getOrNull(hit)
        if (target != null) {
            dev.xacnio.kciktv.shared.util.VibrationUtils.lightTick(ctx)
            target.first.background = android.graphics.drawable.GradientDrawable().apply {
                cornerRadius = 14f * density
                setColor(0x2EFFFFFF)
            }
            target.first.animate().setStartDelay(0L).scaleX(1.3f).scaleY(1.3f).translationY(-dp(4f).toFloat())
                .setDuration(150L).setInterpolator(DecelerateInterpolator(2f)).start()
            if (pill != null) {
                pill.text = target.second.name
                pill.measure(View.MeasureSpec.UNSPECIFIED, View.MeasureSpec.UNSPECIFIED)
                // Over the hovered cell, kept on screen.
                target.first.getGlobalVisibleRect(rect)
                val decorW = (overlay?.width ?: 0).takeIf { it > 0 } ?: Int.MAX_VALUE
                val lp = pill.layoutParams as FrameLayout.LayoutParams
                lp.leftMargin = (rect.centerX() - pill.measuredWidth / 2).coerceIn(dp(8f), (decorW - pill.measuredWidth - dp(8f)).coerceAtLeast(dp(8f)))
                pill.layoutParams = lp
                pill.animate().alpha(1f).setDuration(120L).start()
            }
        } else {
            pill?.animate()?.alpha(0f)?.setDuration(120L)?.start()
        }
    }

    fun closeRow() {
        val scrim = overlay ?: return
        overlay = null
        hovered = -1
        namePill = null
        panelView = null
        cells.forEach { EmoteManager.unregisterViewer((it.first as ViewGroup).getChildAt(0)) }
        cells = emptyList()
        scrim.isClickable = false
        scrim.animate().alpha(0f).setDuration(140L).withEndAction {
            (scrim.parent as? ViewGroup)?.removeView(scrim)
        }.start()
    }

    private fun loadEmote(iv: ImageView, e: Emote, size: Int) {
        val token = Any()
        iv.setTag(R.id.emote_render_token, token)
        if (EmoteManager.quickPanelEmotesAnimated) {
            EmoteManager.loadSynchronizedEmote(ctx, e.id.toString(), size, iv, com.bumptech.glide.Priority.IMMEDIATE) { d ->
                if (iv.getTag(R.id.emote_render_token) === token) iv.setImageDrawable(d)
            }
            return
        }
        EmoteManager.unregisterViewer(iv)
        val url = com.bumptech.glide.load.model.GlideUrl(
            EmoteManager.emoteUrl(e.id.toString()),
            com.bumptech.glide.load.model.LazyHeaders.Builder()
                .addHeader("User-Agent", dev.xacnio.kciktv.shared.util.Constants.USER_AGENT)
                .build(),
        )
        Glide.with(iv).asDrawable().load(url).dontAnimate()
            .priority(com.bumptech.glide.Priority.IMMEDIATE)
            .signature(com.bumptech.glide.signature.ObjectKey("v12_shared_sync_${e.id}"))
            .diskCacheStrategy(com.bumptech.glide.load.engine.DiskCacheStrategy.DATA)
            .listener(object : RequestListener<Drawable> {
                override fun onResourceReady(resource: Drawable, model: Any, target: Target<Drawable>?, dataSource: DataSource, isFirstResource: Boolean): Boolean {
                    if (resource is Animatable) resource.stop()
                    if (iv.getTag(R.id.emote_render_token) === token) iv.setImageDrawable(resource)
                    return true
                }
                override fun onLoadFailed(e: GlideException?, model: Any?, target: Target<Drawable>, isFirstResource: Boolean): Boolean = false
            })
            .into(iv)
    }

    private companion object {
        /** The quick bar keeps up to 20; the panel shows them all. */
        const val MAX_PANEL = 24
        const val COLUMNS = 6
    }
}
