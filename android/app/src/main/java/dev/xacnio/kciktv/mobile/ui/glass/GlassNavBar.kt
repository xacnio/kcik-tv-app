package dev.xacnio.kciktv.mobile.ui.glass

import android.annotation.SuppressLint
import android.os.Build
import android.view.Choreographer
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.view.animation.OvershootInterpolator
import android.widget.ImageView
import android.widget.TextView
import androidx.core.graphics.ColorUtils
import kotlin.math.abs
import kotlin.math.min
import kotlin.math.sqrt

/** The bottom bar's selection as a drop of glass, after iOS 26's tab bar; springs move only the lens's RenderNode properties. */
class GlassNavBar(
    private val lens: LiquidLensView,
    private val tabs: List<View>,
    private val icons: List<ImageView>,
    private val labels: List<TextView>,
    private val search: ImageView?,
    private val accent: () -> Int,
    /** What the swollen lens shows: the screens under the bar, the bar's own glass, then its tabs. */
    backdrop: () -> List<View>,
    /** A drag ended on another tab. */
    private val onPick: (Int) -> Unit,
) {
    private val density = lens.resources.displayMetrics.density
    private var selected = -1
    private var shown = -1 // the tab drawn as selected (follows a drag before it is picked)

    // The drop's edges in the lens's translation space, and its swell (0 = resting, 1 = lens).
    private val left = Spring()
    private val right = Spring()
    private val swell = Spring(stiffness = 520f, damping = 0.72f)
    private var placed = false
    private var holding = false
    private var traveling = false

    private var downX = 0f
    private var dragging = false
    private val slop = ViewConfiguration.get(lens.context).scaledTouchSlop.toFloat()

    init {
        lens.glass.apply {
            cornerRadius = -1f
            blurRadius = 0f
            saturation = 1.2f
            sheen = true
            fallbackTint = REST_TINT
            tint = REST_TINT
            rimAlpha = REST_RIM
            sources = { if (swell.value > 0.02f) backdrop() else emptyList() }
        }
        lens.alpha = 0f
    }

    fun select(index: Int, animated: Boolean = true) {
        paint(index)
        if (index !in tabs.indices) {
            lens.animate().alpha(0f).setDuration(150L).start()
            selected = index
            return
        }
        val tab = tabs[index]
        val was = selected
        selected = index
        if (tab.width == 0) {
            // Not laid out yet (first frame): place it once it is.
            tab.post { if (selected == index) jump(index) }
            return
        }
        if (!placed || !animated || was !in tabs.indices || lens.alpha < 1f && was != index) {
            jump(index)
            return
        }
        // Asked again for the tab it is already on or going to (a tap selects through two paths).
        if (abs(left.target - tab.left) < 0.5f) return
        traveling = true
        moveTo(tab.left.toFloat(), tab.width.toFloat())
        bounce(icons[index])
    }

    private fun paint(index: Int) {
        shown = index
        val color = accent()
        for (i in tabs.indices) {
            val on = i == index
            icons[i].setColorFilter(if (on) color else IDLE)
            labels[i].setTextColor(if (on) ACTIVE_LABEL else IDLE)
            tabs[i].isSelected = on
        }
        search?.setColorFilter(if (index == tabs.size) color else SEARCH_IDLE)
    }

    private fun jump(index: Int) {
        val tab = tabs[index]
        if (tab.width <= 0) return
        if (lens.layoutParams.width != tab.width) {
            lens.layoutParams = lens.layoutParams.also { it.width = tab.width }
        }
        left.snap(tab.left.toFloat())
        right.snap((tab.left + tab.width).toFloat())
        traveling = false
        placed = true
        lens.animate().alpha(1f).setDuration(150L).start()
        render()
    }

    /** Sends the edges towards [x]..[x]+[w]: the edge in front leads, the one behind lags. */
    private fun moveTo(x: Float, w: Float) {
        val forward = x > left.target
        val front = if (forward) right else left
        val back = if (forward) left else right
        front.stiffness = 640f
        front.damping = 0.62f
        back.stiffness = 260f
        back.damping = 0.86f
        left.target = x
        right.target = x + w
        kick()
    }

    /** Lets the bar's tabs drive the lens; their own clicks still open them. */
    @SuppressLint("ClickableViewAccessibility")
    fun attachTouch() {
        tabs.forEachIndexed { i, tab ->
            tab.setOnTouchListener { v, e -> onTabTouch(i, v, e) }
        }
    }

    private fun onTabTouch(index: Int, v: View, e: MotionEvent): Boolean {
        if (!placed) return false
        when (e.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                downX = e.rawX
                dragging = false
                if (index == selected) hold(true)
                return false
            }
            MotionEvent.ACTION_MOVE -> {
                if (!dragging && abs(e.rawX - downX) > slop) {
                    dragging = true
                    v.parent?.requestDisallowInterceptTouchEvent(true)
                    // The tab the drag started on gets no click from this touch.
                    val cancel = MotionEvent.obtain(e).apply { action = MotionEvent.ACTION_CANCEL }
                    v.onTouchEvent(cancel)
                    cancel.recycle()
                    hold(true)
                }
                if (dragging) {
                    follow(e.rawX)
                    return true
                }
                return false
            }
            MotionEvent.ACTION_UP -> {
                if (dragging) {
                    dragging = false
                    drop()
                    return true
                }
                hold(false)
                return false
            }
            MotionEvent.ACTION_CANCEL -> {
                hold(false)
                if (dragging) {
                    dragging = false
                    if (selected in tabs.indices) {
                        traveling = true
                        moveTo(tabs[selected].left.toFloat(), tabs[selected].width.toFloat())
                        paint(selected)
                    }
                    return true
                }
                return false
            }
        }
        return false
    }

    private fun hold(on: Boolean) {
        holding = on
        kick()
    }

    private val at = IntArray(2)

    private fun follow(rawX: Float) {
        val w = lens.width.toFloat().takeIf { it > 0f } ?: return
        val row = tabs.first().parent as? View ?: return
        row.getLocationOnScreen(at)
        val x = (rawX - at[0] - w / 2f).coerceIn(tabs.first().left.toFloat(), tabs.last().left.toFloat())
        moveTo(x, w)
        val near = nearest(x)
        if (near != shown) paint(near)
    }

    private fun nearest(x: Float): Int {
        var best = 0
        var dist = Float.MAX_VALUE
        tabs.forEachIndexed { i, t ->
            val d = abs(t.left - x)
            if (d < dist) {
                dist = d
                best = i
            }
        }
        return best
    }

    private fun drop() {
        holding = false
        val idx = nearest(left.target)
        traveling = true
        moveTo(tabs[idx].left.toFloat(), tabs[idx].width.toFloat())
        if (idx != selected) {
            bounce(icons[idx])
            onPick(idx)
        } else {
            paint(idx)
        }
    }

    private var running = false
    private var lastFrame = 0L

    private val frame = object : Choreographer.FrameCallback {
        override fun doFrame(now: Long) {
            val dt = if (lastFrame == 0L) 1f / 60f else ((now - lastFrame) / 1e9f).coerceIn(0.001f, 0.05f)
            lastFrame = now
            if (traveling) {
                val w = lens.width.toFloat().coerceAtLeast(1f)
                val centre = (left.value + right.value) / 2f
                val goal = (left.target + right.target) / 2f
                if (abs(centre - goal) < w * 0.3f) traveling = false
            }
            swell.target = when {
                holding -> 1f
                traveling -> TRAVEL_SWELL
                else -> 0f
            }
            val a = left.step(dt)
            val b = right.step(dt)
            val c = swell.step(dt)
            render()
            if (a || b || c || holding || traveling) {
                Choreographer.getInstance().postFrameCallback(this)
            } else {
                running = false
                lastFrame = 0L
            }
        }
    }

    private fun kick() {
        if (running) return
        running = true
        lastFrame = 0L
        Choreographer.getInstance().postFrameCallback(frame)
    }

    private fun render() {
        val w = lens.width.toFloat().takeIf { it > 0f } ?: tabs.firstOrNull()?.width?.toFloat() ?: return
        if (w <= 0f) return
        val p = swell.value.coerceIn(0f, 1.2f)
        val span = (right.value - left.value).coerceAtLeast(w * 0.6f)
        val stretch = span / w
        lens.pivotX = w / 2f
        lens.pivotY = lens.height / 2f
        lens.translationX = (left.value + right.value) / 2f - w / 2f
        // Swells into a lens; a stretched drop gets a little thinner (it keeps its volume).
        lens.scaleX = stretch * (1f + GROW_X * p)
        lens.scaleY = (1f + GROW_Y * p) * (1f - 0.14f * (stretch - 1f).coerceIn(0f, 1.2f))

        val t = p.coerceIn(0f, 1f)
        val glass = lens.glass
        if (GlassBackdrop.enabled(lens.context)) {
            // Raised over the tabs it shows them magnified through the lens; at rest it lies under them.
            lens.translationZ = if (t > 0.02f) 1f else 0f
            glass.fallbackTint = REST_TINT
            glass.tint = ColorUtils.blendARGB(REST_TINT, LENS_TINT, t)
            glass.magnify = 1f + MAGNIFY * t
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                glass.refraction = 14f * density
                glass.refractionAmount = 16f * density * t
                glass.chromatic = 0.14f * t
            }
        } else {
            lens.translationZ = 0f
            glass.fallbackTint = ColorUtils.blendARGB(REST_TINT, FALLBACK_ACTIVE_TINT, t)
        }
        glass.rimAlpha = REST_RIM + (1f - REST_RIM) * t
        lens.invalidate()
    }

    private fun bounce(icon: View) {
        icon.animate().cancel()
        icon.scaleX = 0.82f
        icon.scaleY = 0.82f
        icon.animate().scaleX(1f).scaleY(1f).setDuration(320L)
            .setInterpolator(OvershootInterpolator(3f)).start()
    }

    /** Press feedback for a glass button: it gives under the finger and springs back. */
    @SuppressLint("ClickableViewAccessibility")
    fun pressable(view: View) {
        view.setOnTouchListener { v, e ->
            when (e.actionMasked) {
                MotionEvent.ACTION_DOWN ->
                    v.animate().scaleX(0.92f).scaleY(0.92f).setDuration(90L).start()
                MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL ->
                    v.animate().scaleX(1f).scaleY(1f).setDuration(260L)
                        .setInterpolator(OvershootInterpolator(2.5f)).start()
            }
            false
        }
    }

    /** A damped spring (mass 1), stepped in small fixed slices for stability. */
    private class Spring(var stiffness: Float = 400f, var damping: Float = 0.8f) {
        var value = 0f
        var target = 0f
        private var velocity = 0f

        fun snap(v: Float) {
            value = v
            target = v
            velocity = 0f
        }

        /** Advances [dt] seconds; false once it has come to rest on its target. */
        fun step(dt: Float): Boolean {
            if (value == target && velocity == 0f) return false
            val c = 2f * damping * sqrt(stiffness)
            var rest = dt
            while (rest > 0f) {
                val h = min(rest, 1f / 240f)
                val a = -stiffness * (value - target) - c * velocity
                velocity += a * h
                value += velocity * h
                rest -= h
            }
            if (abs(value - target) < 0.05f && abs(velocity) < 2f) {
                value = target
                velocity = 0f
                return false
            }
            return true
        }
    }

    private companion object {
        const val IDLE = 0x99FFFFFF.toInt()
        const val SEARCH_IDLE = 0xE6FFFFFF.toInt()
        const val ACTIVE_LABEL = 0xFFFFFFFF.toInt()

        const val REST_TINT = 0x24FFFFFF
        const val LENS_TINT = 0x0AFFFFFF
        const val FALLBACK_ACTIVE_TINT = 0x3DFFFFFF
        const val REST_RIM = 0.55f

        const val GROW_X = 0.16f
        const val GROW_Y = 0.26f
        const val MAGNIFY = 0.14f
        const val TRAVEL_SWELL = 0.7f
    }
}
