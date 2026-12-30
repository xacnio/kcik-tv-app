package dev.xacnio.kciktv.mobile.ui.glass

import android.animation.ValueAnimator
import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.graphics.Shader
import android.util.AttributeSet
import android.view.HapticFeedbackConstants
import android.view.View
import android.view.ViewTreeObserver
import android.view.animation.LinearInterpolator
import android.view.animation.OvershootInterpolator
import android.view.animation.PathInterpolator
import androidx.swiperefreshlayout.widget.SwipeRefreshLayout
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.sin

class GlassRefreshLayout @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null,
) : SwipeRefreshLayout(context, attrs) {

    /** SwipeRefreshLayout's own spinner: still does all the work, just never seen; it drives the glass button. */
    private val spinner: View? = if (childCount > 0) getChildAt(0) else null

    /** Where the page's visible top is (e.g. under a header that overlaps it). */
    var topInset: Int = 0
        set(value) {
            if (field != value) {
                field = value
                invalidate()
            }
        }

    private val dp = resources.displayMetrics.density
    /** How far the spinner travels to its refreshing place (SwipeRefreshLayout's default 64dp). */
    private val restTravel = 64f * dp
    private val radius = 20f * dp

    private var shift = 0f
    private var progress = 0f
    private var armed = false
    /** A refresh ran and the button is now leaving: it stays a ball on the way out. */
    private var settling = false

    private var detach = 0f
    private var detachAnim: ValueAnimator? = null
    private var spin = 0f
    private var spinAnim: ValueAnimator? = null

    private val fill = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = Color.parseColor("#E61A1C21") }
    private val sheen = Paint(Paint.ANTI_ALIAS_FLAG)
    private val rim = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = 1f * dp
    }
    private val arc = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = 2.3f * dp
        strokeCap = Paint.Cap.ROUND
    }
    private val head = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
    private val body = RectF()
    private val arcRect = RectF()
    private val arrow = Path()

    private val watcher = ViewTreeObserver.OnPreDrawListener {
        sync()
        true
    }

    init {
        spinner?.alpha = 0f
        setWillNotDraw(false)
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        viewTreeObserver.addOnPreDrawListener(watcher)
    }

    override fun onDetachedFromWindow() {
        viewTreeObserver.removeOnPreDrawListener(watcher)
        stopSpin()
        detachAnim?.cancel()
        super.onDetachedFromWindow()
    }

    private fun sync() {
        val s = spinner ?: return
        if (s.alpha != 0f) s.alpha = 0f
        val visible = s.visibility == View.VISIBLE
        val travel = if (visible) (s.top - progressViewStartOffset).toFloat().coerceAtLeast(0f) else 0f
        val scale = if (visible) s.scaleX.coerceIn(0f, 1f) else 0f
        val newShift = travel * scale
        val newProgress = travel / restTravel

        if (newShift != shift) {
            for (i in 0 until childCount) {
                val child = getChildAt(i)
                if (child !== s) child.translationY = newShift
            }
        }

        // The drop pops into a ball once the pull would refresh, and drops back if pulled back.
        if (isRefreshing) settling = true
        val ready = isRefreshing || settling || newProgress >= 1f
        if (ready && !armed) {
            armed = true
            if (!isRefreshing) performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK)
            animateDetach(1f)
        } else if (!ready && armed && newShift > 0f && !isRefreshing) {
            armed = false
            animateDetach(0f)
        }
        if (newShift <= 0.5f && !isRefreshing) {
            armed = false
            settling = false
            detachAnim?.cancel()
            detach = 0f
        }

        if (isRefreshing && spinAnim == null) startSpin()
        if (!isRefreshing && newShift <= 0.5f) stopSpin()

        if (newShift != shift || newProgress != progress) {
            shift = newShift
            progress = newProgress
            invalidate()
        }
    }

    private fun animateDetach(target: Float) {
        detachAnim?.cancel()
        detachAnim = ValueAnimator.ofFloat(detach, target).apply {
            duration = if (target > 0f) 420L else 220L
            interpolator = if (target > 0f) OvershootInterpolator(2.4f) else PathInterpolator(0.2f, 0f, 0f, 1f)
            addUpdateListener {
                detach = it.animatedValue as Float
                invalidate()
            }
            start()
        }
    }

    private fun startSpin() {
        spinAnim = ValueAnimator.ofFloat(0f, 1f).apply {
            duration = 1100L
            repeatCount = ValueAnimator.INFINITE
            interpolator = LinearInterpolator()
            addUpdateListener {
                spin = it.animatedValue as Float
                invalidate()
            }
            start()
        }
    }

    private fun stopSpin() {
        spinAnim?.cancel()
        spinAnim = null
    }

    override fun dispatchDraw(canvas: Canvas) {
        super.dispatchDraw(canvas)
        if (shift <= 0.5f) return

        val p = progress.coerceIn(0f, 1f)
        val refreshing = spinAnim != null
        val r = radius * (if (refreshing || armed) 1f else 0.6f + 0.4f * p)
        val cx = width / 2f
        val top = topInset.toFloat()
        val cy = top + shift / 2f
        val appear = ((cy + r - top) / (r * 1.6f)).coerceIn(0f, 1f)

        canvas.save()
        canvas.clipRect(0f, top, width.toFloat(), height.toFloat())

        // A drop hanging from the top edge (detach 0) that pops into a ball (detach 1).
        val hangTop = top - r
        val ballTop = cy - r
        var bodyTop = hangTop + (ballTop - hangTop) * detach
        bodyTop = bodyTop.coerceAtMost(cy + r - 1.6f * r)
        body.set(cx - r, bodyTop, cx + r, cy + r)

        val alpha = (appear * 255).toInt()
        fill.alpha = (0xE6 * appear).toInt()
        canvas.drawRoundRect(body, r, r, fill)

        sheen.shader = LinearGradient(
            0f, body.top, 0f, body.top + (body.height() * 0.55f),
            Color.argb((0x26 * appear).toInt(), 255, 255, 255), Color.TRANSPARENT, Shader.TileMode.CLAMP,
        )
        canvas.drawRoundRect(body, r, r, sheen)

        rim.shader = LinearGradient(
            0f, body.top, 0f, body.bottom,
            Color.argb((0x66 * appear).toInt(), 255, 255, 255),
            Color.argb((0x14 * appear).toInt(), 255, 255, 255),
            Shader.TileMode.CLAMP,
        )
        val inset = rim.strokeWidth / 2f
        body.inset(inset, inset)
        canvas.drawRoundRect(body, r - inset, r - inset, rim)

        // An arc that winds up with the pull, green once releasing would refresh; spins while refreshing.
        val ar = r * 0.46f
        arcRect.set(cx - ar, cy - ar, cx + ar, cy + ar)
        val green = Color.parseColor("#53FC18")
        val idle = blend(Color.parseColor("#8C9099"), Color.WHITE, p)
        val color = if (refreshing || armed) green else idle
        arc.color = color
        arc.alpha = alpha
        head.color = color
        head.alpha = alpha
        if (refreshing) {
            val t = spin
            val start = t * 360f * 2f - 90f
            val sweep = 40f + 220f * abs(sin(t * Math.PI)).toFloat()
            canvas.drawArc(arcRect, start, sweep, false, arc)
        } else {
            val start = -90f + p * 200f
            val sweep = 30f + 240f * p
            canvas.drawArc(arcRect, start, sweep, false, arc)
            drawArrowHead(canvas, cx, cy, ar, start + sweep)
        }
        canvas.restore()
    }

    private fun drawArrowHead(canvas: Canvas, cx: Float, cy: Float, ar: Float, angleDeg: Float) {
        val a = Math.toRadians(angleDeg.toDouble())
        val ex = cx + ar * cos(a).toFloat()
        val ey = cy + ar * sin(a).toFloat()
        // Tangent (direction of travel) and the outward normal at the arc's end.
        val tx = -sin(a).toFloat()
        val ty = cos(a).toFloat()
        val nx = cos(a).toFloat()
        val ny = sin(a).toFloat()
        val len = 3.6f * dp
        val half = 3.2f * dp
        arrow.reset()
        arrow.moveTo(ex + tx * len, ey + ty * len)
        arrow.lineTo(ex + nx * half, ey + ny * half)
        arrow.lineTo(ex - nx * half, ey - ny * half)
        arrow.close()
        canvas.drawPath(arrow, head)
    }

    private fun blend(a: Int, b: Int, t: Float): Int {
        val k = t.coerceIn(0f, 1f)
        return Color.rgb(
            (Color.red(a) + (Color.red(b) - Color.red(a)) * k).toInt(),
            (Color.green(a) + (Color.green(b) - Color.green(a)) * k).toInt(),
            (Color.blue(a) + (Color.blue(b) - Color.blue(a)) * k).toInt(),
        )
    }
}
