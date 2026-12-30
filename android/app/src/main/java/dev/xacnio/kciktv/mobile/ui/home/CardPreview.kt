package dev.xacnio.kciktv.mobile.ui.home

import android.annotation.SuppressLint
import android.graphics.Matrix
import android.graphics.Outline
import android.graphics.SurfaceTexture
import android.media.MediaPlayer
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.text.TextUtils
import android.view.Gravity
import android.view.MotionEvent
import android.view.Surface
import android.view.TextureView
import android.view.View
import android.view.ViewConfiguration
import android.view.ViewGroup
import android.view.ViewOutlineProvider
import android.widget.FrameLayout
import android.widget.TextView
import dev.xacnio.kciktv.shared.util.Constants

/** Holding a live card plays Kick's muted, looped `preview.mp4` over it, like desktop hover. One at a time. */
object CardPreview {
    /** Held this long before it plays (a tap or a scroll plays nothing). */
    private const val DELAY_MS = 380L

    private val main = Handler(Looper.getMainLooper())
    private var pending: Runnable? = null
    private var overlay: FrameLayout? = null
    private var player: MediaPlayer? = null
    private var surface: Surface? = null
    /** The card whose preview shows (its finger-up opens nothing). */
    private var playingFor: View? = null
    /** The card whose hold went through (preview and/or scrolling texts), held or left showing. */
    private var heldCard: View? = null
    /** Over the screen while a preview is left showing: the next touch elsewhere closes it. */
    private var catcher: View? = null
    private var watcher: android.view.ViewTreeObserver.OnPreDrawListener? = null
    private var focusWatcher: android.view.ViewTreeObserver.OnWindowFocusChangeListener? = null
    private var watchedTree: android.view.ViewTreeObserver? = null
    private var downX = 0f
    private var downY = 0f

    /** Plays the preview while [card] is held; a null [channelId] plays nothing. */
    @SuppressLint("ClickableViewAccessibility")
    fun attach(card: View, thumbnail: View, marquee: List<TextView> = emptyList(), channelId: () -> Long?) {
        card.setOnTouchListener { v, ev -> onTouch(v, thumbnail, channelId, ev, marquee) }
    }

    /** [url] is the clip's mp4 or HLS; plays from its start. */
    @SuppressLint("ClickableViewAccessibility")
    fun attachClip(card: View, thumbnail: View, marquee: List<TextView> = emptyList(), url: () -> String?) {
        card.setOnTouchListener { v, ev -> onTouchUrl(v, thumbnail, url, ev, marquee) }
    }

    /** Nothing plays: held, the texts that don't fit scroll. */
    @SuppressLint("ClickableViewAccessibility")
    fun attachMarquee(card: View, marquee: List<TextView>) {
        card.setOnTouchListener { v, ev -> onTouchUrl(v, v, { null }, ev, marquee) }
    }

    /** For cards with their own touch listener. True when the event is taken (finger lifting off a preview: no click). */
    fun onTouch(card: View, thumbnail: View, channelId: () -> Long?, ev: MotionEvent, marquee: List<TextView> = emptyList()): Boolean =
        onTouchUrl(card, thumbnail, {
            channelId()?.takeIf { it > 0 }?.let { "https://web.kick.com/api/v1/channels/$it/preview.mp4" }
        }, ev, marquee)

    fun onTouchUrl(card: View, thumbnail: View, url: () -> String?, ev: MotionEvent, marquee: List<TextView> = emptyList()): Boolean {
        when (ev.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                dismiss()
                downX = ev.rawX
                downY = ev.rawY
                val src = url()?.takeIf { it.isNotBlank() }
                if (src == null && marquee.isEmpty()) return false
                val r = Runnable {
                    pending = null
                    if (card.isAttachedToWindow && card.isPressed) {
                        heldCard = card
                        startMarquee(marquee)
                        if (src != null) {
                            card.parent?.requestDisallowInterceptTouchEvent(true)
                            start(card, thumbnail, src)
                        }
                    }
                }
                pending = r
                main.postDelayed(r, DELAY_MS)
            }
            MotionEvent.ACTION_MOVE -> {
                val slop = ViewConfiguration.get(card.context).scaledTouchSlop
                if (pending != null && (kotlin.math.abs(ev.rawX - downX) > slop || kotlin.math.abs(ev.rawY - downY) > slop)) {
                    cancelPending()
                }
                if (heldCard === card) return true
            }
            MotionEvent.ACTION_UP -> {
                cancelPending()
                if (heldCard === card) {
                    card.isPressed = false
                    card.parent?.requestDisallowInterceptTouchEvent(false)
                    pin(card)
                    return true
                }
                // A tap: if it opens the player, the picture flies into it.
                dev.xacnio.kciktv.mobile.ui.player.PlayerTransition.fromImage(thumbnail)
            }
            MotionEvent.ACTION_CANCEL -> {
                cancelPending()
                if (heldCard === card) {
                    card.parent?.requestDisallowInterceptTouchEvent(false)
                    dismiss()
                }
            }
        }
        return false
    }

    /** The held card's texts that scroll, with how each was before. */
    private class Held(val view: TextView, val maxLines: Int, val height: Int, val ellipsize: TextUtils.TruncateAt?)
    private var marqueeing: List<Held> = emptyList()

    /** Only a text cut short scrolls; one of two lines keeps its box (nothing under it moves). */
    private fun startMarquee(views: List<TextView>) {
        endMarquee()
        marqueeing = views.mapNotNull { tv ->
            val layout = tv.layout ?: return@mapNotNull null
            val last = tv.lineCount - 1
            if (tv.visibility != View.VISIBLE || last < 0 || layout.getEllipsisCount(last) <= 0) return@mapNotNull null
            val held = Held(tv, tv.maxLines, tv.layoutParams?.height ?: ViewGroup.LayoutParams.WRAP_CONTENT, tv.ellipsize)
            if (tv.maxLines != 1) tv.layoutParams?.let { it.height = tv.height; tv.layoutParams = it }
            tv.isSingleLine = true
            tv.ellipsize = TextUtils.TruncateAt.MARQUEE
            tv.marqueeRepeatLimit = -1
            tv.isSelected = true
            held
        }
    }

    private fun endMarquee() {
        val held = marqueeing
        marqueeing = emptyList()
        held.forEach { h ->
            val tv = h.view
            tv.isSelected = false
            tv.isSingleLine = false
            tv.maxLines = h.maxLines
            tv.ellipsize = h.ellipsize ?: TextUtils.TruncateAt.END
            tv.layoutParams?.let { if (it.height != h.height) { it.height = h.height; tv.layoutParams = it } }
        }
    }

    /** The finger is off: what shows stays until a touch elsewhere, a scroll or the card going. */
    private fun pin(card: View) {
        val decor = card.rootView as? ViewGroup ?: return dismiss()
        if (catcher == null) {
            val c = View(card.context)
            c.setOnTouchListener { _, e ->
                // Closes, and lets the touch through to what is under it (a scroll, another card).
                if (e.actionMasked == MotionEvent.ACTION_DOWN) dismiss()
                false
            }
            val at = overlay?.let { decor.indexOfChild(it) }?.takeIf { it >= 0 } ?: decor.childCount
            decor.addView(c, at, ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
            catcher = c
        }
        overlay?.setOnClickListener { v ->
            val target = heldCard
            // The preview's picture flies into the player it opens.
            val tex = (v as? ViewGroup)?.getChildAt(0) as? TextureView
            dev.xacnio.kciktv.mobile.ui.player.PlayerTransition.fromBitmap(v, runCatching { tex?.bitmap }.getOrNull())
            dismiss()
            target?.performClick()
        }
        // Closes when the card moves or goes (a screen change, back, the list refreshing).
        val start = IntArray(2).also { card.getLocationInWindow(it) }
        val now = IntArray(2)
        val tree = decor.viewTreeObserver
        val pd = android.view.ViewTreeObserver.OnPreDrawListener {
            card.getLocationInWindow(now)
            if (!card.isShown || !card.isAttachedToWindow || now[0] != start[0] || now[1] != start[1]) dismiss()
            true
        }
        val fw = android.view.ViewTreeObserver.OnWindowFocusChangeListener { has -> if (!has) dismiss() }
        tree.addOnPreDrawListener(pd)
        tree.addOnWindowFocusChangeListener(fw)
        watcher = pd
        focusWatcher = fw
        watchedTree = tree
    }

    /** Ends everything: the waiting hold, the preview, the scrolling texts. */
    fun dismiss() {
        cancelPending()
        endMarquee()
        heldCard = null
        stop()
        watchedTree?.takeIf { it.isAlive }?.let { t ->
            watcher?.let { t.removeOnPreDrawListener(it) }
            focusWatcher?.let { t.removeOnWindowFocusChangeListener(it) }
        }
        watchedTree = null
        watcher = null
        focusWatcher = null
        catcher?.let { c ->
            catcher = null
            // Not during the touch dispatch that may have called this.
            main.post { (c.parent as? ViewGroup)?.removeView(c) }
        }
    }

    private fun cancelPending() {
        pending?.let { main.removeCallbacks(it) }
        pending = null
    }

    private fun start(card: View, thumbnail: View, url: String) {
        stop()
        val decor = card.rootView as? ViewGroup ?: return
        val ctx = card.context
        val density = ctx.resources.displayMetrics.density
        dev.xacnio.kciktv.shared.util.VibrationUtils.lightTick(ctx)

        // Over the picture, where it is on screen, with its rounded corners.
        val at = IntArray(2)
        thumbnail.getLocationInWindow(at)
        val w = thumbnail.width
        val h = thumbnail.height
        if (w <= 0 || h <= 0) return
        val frame = FrameLayout(ctx).apply {
            outlineProvider = object : ViewOutlineProvider() {
                override fun getOutline(view: View, outline: Outline) {
                    outline.setRoundRect(0, 0, view.width, view.height, 12f * density)
                }
            }
            clipToOutline = true
            elevation = 24f * density
            setBackgroundColor(0xFF000000.toInt())
            alpha = 0f
        }
        val texture = TextureView(ctx)
        frame.addView(texture, FrameLayout.LayoutParams(w, h, Gravity.CENTER))
        decor.addView(frame, FrameLayout.LayoutParams(w, h).apply {
            leftMargin = at[0]
            topMargin = at[1]
        })
        overlay = frame
        playingFor = card

        // The card lifts a little while its preview plays.
        frame.scaleX = 0.97f
        frame.scaleY = 0.97f

        texture.surfaceTextureListener = object : TextureView.SurfaceTextureListener {
            override fun onSurfaceTextureAvailable(st: SurfaceTexture, sw: Int, sh: Int) {
                if (overlay !== frame) return
                val s = Surface(st)
                surface = s
                val mp = MediaPlayer()
                player = mp
                try {
                    mp.setDataSource(
                        ctx,
                        Uri.parse(url),
                        mapOf("User-Agent" to Constants.USER_AGENT),
                    )
                    mp.setSurface(s)
                    mp.setVolume(0f, 0f)
                    mp.isLooping = true
                    mp.setOnVideoSizeChangedListener { _, vw, vh -> crop(texture, vw, vh) }
                    mp.setOnPreparedListener {
                        if (player !== mp) return@setOnPreparedListener
                        it.start()
                        // Shows once it has a picture: no black box while it loads.
                        frame.animate().alpha(1f).scaleX(1.03f).scaleY(1.03f).setDuration(220L)
                            .setInterpolator(android.view.animation.DecelerateInterpolator(2f)).start()
                    }
                    mp.setOnErrorListener { _, _, _ -> if (player === mp) stop(); true }
                    mp.prepareAsync()
                } catch (e: Exception) {
                    stop()
                }
            }
            override fun onSurfaceTextureSizeChanged(st: SurfaceTexture, sw: Int, sh: Int) {}
            override fun onSurfaceTextureDestroyed(st: SurfaceTexture) = true
            override fun onSurfaceTextureUpdated(st: SurfaceTexture) {}
        }
    }

    /** Fills the picture's box (centre crop), as the thumbnail under it does. */
    private fun crop(view: TextureView, vw: Int, vh: Int) {
        if (vw <= 0 || vh <= 0 || view.width <= 0 || view.height <= 0) return
        val sx = view.width.toFloat() / vw
        val sy = view.height.toFloat() / vh
        val s = maxOf(sx, sy)
        val m = Matrix()
        m.setScale(s * vw / view.width, s * vh / view.height, view.width / 2f, view.height / 2f)
        view.setTransform(m)
    }

    /** The preview only (a new one starts after it). */
    private fun stop() {
        playingFor = null
        val s = surface
        surface = null
        val mp = player
        player = null
        if (mp != null) {
            runCatching { mp.setOnPreparedListener(null); mp.setOnErrorListener(null) }
            // Off the main thread: a player still connecting can take a while to let go. Its
            // surface goes after it, never while it may still draw into it.
            Thread {
                runCatching { mp.stop() }
                runCatching { mp.release() }
                runCatching { s?.release() }
            }.start()
        } else {
            s?.release()
        }
        overlay?.let { f ->
            overlay = null
            f.setOnClickListener(null)
            f.isClickable = false
            f.animate().cancel()
            f.animate().alpha(0f).scaleX(0.97f).scaleY(0.97f).setDuration(150L).withEndAction {
                (f.parent as? ViewGroup)?.removeView(f)
            }.start()
        }
    }
}
