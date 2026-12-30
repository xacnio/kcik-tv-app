package dev.xacnio.kciktv.mobile.ui.glass

import android.animation.ValueAnimator
import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.RectF
import android.util.AttributeSet
import android.view.HapticFeedbackConstants
import android.view.MotionEvent
import android.view.View
import android.view.animation.DecelerateInterpolator
import kotlin.math.roundToInt

/** Kick's stepped KICKs slider, as in the desktop app; the thumb snaps to the nearest stop on release. */
class TierSlider @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null,
) : View(context, attrs) {

    private val d = resources.displayMetrics.density
    private val trackH = 6f * d
    private val thumbR = 10f * d
    private val dotR = 2f * d

    var accent: Int = 0xFF53FC18.toInt()
        set(value) { field = value; invalidate() }

    var stops: Int = 0
        set(value) {
            field = value.coerceAtLeast(0)
            index = index.coerceIn(0, (field - 1).coerceAtLeast(0))
            pos = fractionOf(index)
            invalidate()
        }

    /** The chosen stop. Setting it moves the thumb without calling [onChange]. */
    var index: Int = 0
        private set

    var onChange: ((Int) -> Unit)? = null

    private var pos = 0f // 0..1 along the track, where the thumb is drawn
    private var dragging = false
    private var press = 0f // 0..1, the thumb grows a little while held
    private var settle: ValueAnimator? = null
    private var pressAnim: ValueAnimator? = null

    private val trackPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = 0x1FFFFFFF }
    private val fillPaint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val dotPaint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val thumbPaint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val ringPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        color = 0xFFFFFFFF.toInt()
        strokeWidth = 2.5f * d
    }
    private val haloPaint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val rect = RectF()

    init {
        isClickable = true
        isFocusable = true
        minimumHeight = (44 * d).toInt()
    }

    fun setIndex(i: Int, animate: Boolean = false) {
        val n = i.coerceIn(0, (stops - 1).coerceAtLeast(0))
        index = n
        if (animate) settleTo(fractionOf(n)) else {
            settle?.cancel()
            pos = fractionOf(n)
            invalidate()
        }
    }

    private fun fractionOf(i: Int): Float = if (stops <= 1) 0f else i / (stops - 1).toFloat()

    private val left get() = paddingLeft + thumbR + 2 * d
    private val right get() = width - paddingRight - thumbR - 2 * d

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val h = resolveSize((44 * d).toInt(), heightMeasureSpec)
        setMeasuredDimension(getDefaultSize(suggestedMinimumWidth, widthMeasureSpec), h)
    }

    override fun onDraw(canvas: Canvas) {
        val cy = height / 2f
        val l = left
        val r = right
        if (r <= l) return
        val x = l + (r - l) * pos

        rect.set(l - trackH / 2, cy - trackH / 2, r + trackH / 2, cy + trackH / 2)
        canvas.drawRoundRect(rect, trackH / 2, trackH / 2, trackPaint)
        fillPaint.color = accent
        rect.set(l - trackH / 2, cy - trackH / 2, x, cy + trackH / 2)
        canvas.drawRoundRect(rect, trackH / 2, trackH / 2, fillPaint)

        if (stops > 2) {
            for (k in 1 until stops - 1) {
                val f = k / (stops - 1).toFloat()
                dotPaint.color = if (f <= pos) 0x59000000 else 0x66FFFFFF
                canvas.drawCircle(l + (r - l) * f, cy, dotR, dotPaint)
            }
        }

        val tr = thumbR * (1f + 0.18f * press)
        if (press > 0f) {
            haloPaint.color = (accent and 0x00FFFFFF) or ((0x33 * press).toInt() shl 24)
            canvas.drawCircle(x, cy, tr + 8f * d * press, haloPaint)
        }
        thumbPaint.color = accent
        canvas.drawCircle(x, cy, tr, thumbPaint)
        canvas.drawCircle(x, cy, tr - ringPaint.strokeWidth / 2, ringPaint)
    }

    @SuppressLint("ClickableViewAccessibility")
    override fun onTouchEvent(e: MotionEvent): Boolean {
        if (stops <= 0 || !isEnabled) return false
        when (e.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                parent?.requestDisallowInterceptTouchEvent(true)
                dragging = true
                settle?.cancel()
                animatePress(1f)
                follow(e.x)
                return true
            }
            MotionEvent.ACTION_MOVE -> if (dragging) follow(e.x)
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> if (dragging) {
                dragging = false
                parent?.requestDisallowInterceptTouchEvent(false)
                animatePress(0f)
                settleTo(fractionOf(index))
                if (e.actionMasked == MotionEvent.ACTION_UP) performClick()
            }
        }
        return true
    }

    override fun performClick(): Boolean = super.performClick()

    private fun follow(x: Float) {
        val l = left
        val r = right
        if (r <= l) return
        pos = ((x - l) / (r - l)).coerceIn(0f, 1f)
        val nearest = if (stops <= 1) 0 else (pos * (stops - 1)).roundToInt()
        if (nearest != index) {
            index = nearest
            performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK)
            onChange?.invoke(nearest)
        }
        invalidate()
    }

    private fun settleTo(target: Float) {
        settle?.cancel()
        settle = ValueAnimator.ofFloat(pos, target).apply {
            duration = 160
            interpolator = DecelerateInterpolator()
            addUpdateListener { pos = it.animatedValue as Float; invalidate() }
            start()
        }
    }

    private fun animatePress(to: Float) {
        pressAnim?.cancel()
        pressAnim = ValueAnimator.ofFloat(press, to).apply {
            duration = 140
            addUpdateListener { press = it.animatedValue as Float; invalidate() }
            start()
        }
    }

    override fun onDetachedFromWindow() {
        settle?.cancel()
        pressAnim?.cancel()
        super.onDetachedFromWindow()
    }
}
