package dev.xacnio.kciktv.mobile.ui.player

import android.content.Context
import android.util.AttributeSet
import android.view.MotionEvent
import android.view.ViewConfiguration
import androidx.constraintlayout.widget.ConstraintLayout
import kotlin.math.abs

/**
 * Reports a vertical swipe anywhere on it, over clickable children too: once the finger clearly moves,
 * the children get a cancel (no click) and [onSwipe] runs once. Taps and sideways moves pass through.
 */
class SwipeRevealLayout @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null,
    defStyleAttr: Int = 0,
) : ConstraintLayout(context, attrs, defStyleAttr) {

    /** Called once per gesture: `true` for a swipe down, `false` for up. */
    var onSwipe: ((down: Boolean) -> Unit)? = null

    private val slop = ViewConfiguration.get(context).scaledTouchSlop
    private val trigger = 16 * resources.displayMetrics.density
    private var downX = 0f
    private var downY = 0f
    private var dragging = false
    private var fired = false

    override fun dispatchTouchEvent(ev: MotionEvent): Boolean {
        when (ev.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                downX = ev.x
                downY = ev.y
                dragging = false
                fired = false
            }
            MotionEvent.ACTION_MOVE -> if (!dragging && onSwipe != null) {
                val dy = ev.y - downY
                val dx = ev.x - downX
                if (abs(dy) > slop && abs(dy) > abs(dx) * 1.4f) {
                    dragging = true
                    parent?.requestDisallowInterceptTouchEvent(true)
                    val cancel = MotionEvent.obtain(ev).apply { action = MotionEvent.ACTION_CANCEL }
                    super.dispatchTouchEvent(cancel)
                    cancel.recycle()
                }
            }
        }
        if (!dragging) return super.dispatchTouchEvent(ev)
        if (!fired && abs(ev.y - downY) >= trigger) {
            fired = true
            onSwipe?.invoke(ev.y > downY)
        }
        if (ev.actionMasked == MotionEvent.ACTION_UP || ev.actionMasked == MotionEvent.ACTION_CANCEL) {
            dragging = false
        }
        return true
    }
}
