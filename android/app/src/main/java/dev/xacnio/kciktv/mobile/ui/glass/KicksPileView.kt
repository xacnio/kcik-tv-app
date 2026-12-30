package dev.xacnio.kciktv.mobile.ui.glass

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.os.SystemClock
import android.util.AttributeSet
import android.view.MotionEvent
import android.view.View
import androidx.core.content.ContextCompat
import androidx.core.graphics.drawable.toBitmap
import dev.xacnio.kciktv.R
import kotlin.math.sqrt

/** KICKs gift coin pile: a small Verlet solver (fixed arrays, uniform contact grid) that runs only while on screen. */
class KicksPileView @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null,
) : View(context, attrs) {

    private val d = resources.displayMetrics.density
    private val r = COIN_RADIUS * d
    private val bitmap: Bitmap? = ContextCompat.getDrawable(context, R.drawable.ic_kicks)
        ?.toBitmap((r * 2.6f).toInt(), (r * 2.6f).toInt())
    private val paint = Paint(Paint.FILTER_BITMAP_FLAG or Paint.ANTI_ALIAS_FLAG)

    private val x = FloatArray(MAX)
    private val y = FloatArray(MAX)
    private val px = FloatArray(MAX)
    private val py = FloatArray(MAX)
    private val angle = FloatArray(MAX)
    private var count = 0      // coins in play
    private var target = 0     // coins this gift pours

    private var gridCols = 0
    private var gridRows = 0
    private var cellHead = IntArray(0)
    private val cellNext = IntArray(MAX)

    private var phase = Phase.POUR
    private var phaseAt = 0f
    private var clock = 0f
    private var spawnAcc = 0f
    private var lastFrame = 0L
    private var seed = 1

    private enum class Phase { POUR, HOLD, DROP, REST }

    private var amount = 0L

    /** A bigger amount pours more onto the heap; a smaller one takes the top coins away. */
    fun setAmount(value: Long) {
        if (value == amount && count > 0) return
        amount = value.coerceAtLeast(0)
        target = coinsFor(amount)
        when (phase) {
            Phase.DROP, Phase.REST -> count = 0
            else -> if (count > target) count = target
        }
        next(Phase.POUR)
        invalidate()
    }

    /** 85% of a tight hex packing: squeezed coins keep pushing each other and shiver. */
    private fun capacity(): Int {
        if (width <= 0 || height <= 0) return 0
        val cols = (width / (2f * r)).toInt().coerceAtLeast(1)
        val rows = ((height - r) / (r * 1.732f)).toInt() + 1
        return ((cols * rows - rows / 2) * 0.85f).toInt().coerceIn(1, MAX)
    }

    /** One coin per KICK up to 50, then slower (50,000 ≈ 185), capped by what fits. */
    private fun coinsFor(a: Long): Int {
        if (a <= 0) return 0
        val n = if (a <= 50) a.toInt()
        else (50 + 45 * kotlin.math.log10(a / 50.0)).toInt()
        return n.coerceAtMost(capacity())
    }

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        super.onSizeChanged(w, h, oldw, oldh)
        val cell = r * 2f
        gridCols = (w / cell).toInt() + 1
        gridRows = (h / cell).toInt() + 1
        cellHead = IntArray(gridCols * gridRows)
        count = 0
        target = coinsFor(amount)
        next(Phase.POUR)
    }

    private fun rnd(): Float {
        seed = seed * 1103515245 + 12345
        return ((seed ushr 8) and 0xFFFF) / 65535f
    }

    private fun spawn() {
        if (count >= target || count >= MAX) return
        val i = count++
        val w = width.toFloat()
        // Poured from a band in the middle, so the heap builds up as a mound.
        val cx = w * (0.5f + (rnd() - 0.5f) * 0.7f)
        x[i] = cx
        y[i] = -r - rnd() * r * 2f
        // Initial velocity (per step): a little sideways, already falling.
        px[i] = cx - (rnd() - 0.5f) * 3f * d
        py[i] = y[i] - (2f + rnd() * 2f) * d
        angle[i] = rnd() * 360f
    }

    private fun step(dt: Float) {
        val w = width.toFloat()
        val h = height.toFloat()
        val g = GRAVITY * d * dt * dt
        val floorOn = phase != Phase.DROP && phase != Phase.REST

        for (i in 0 until count) {
            val vx = (x[i] - px[i]) * DAMPING
            val vy = (y[i] - py[i]) * DAMPING
            px[i] = x[i]
            py[i] = y[i]
            x[i] += vx
            y[i] += vy + g
        }

        for (i in 0 until count) {
            val vx = x[i] - px[i]
            if (x[i] < r) {
                x[i] = r
                px[i] = x[i] + vx * BOUNCE
            } else if (x[i] > w - r) {
                x[i] = w - r
                px[i] = x[i] + vx * BOUNCE
            }
            if (floorOn && y[i] > h - r) {
                val vy = y[i] - py[i]
                y[i] = h - r
                py[i] = y[i] + vy * BOUNCE
                px[i] = x[i] - (x[i] - px[i]) * FLOOR_FRICTION
            }
        }

        repeat(ITERATIONS) {
            buildGrid()
            for (i in 0 until count) {
                val ci = cellOf(x[i], y[i])
                if (ci < 0) continue
                val gx = ci % gridCols
                val gy = ci / gridCols
                for (oy in -1..1) {
                    val ny = gy + oy
                    if (ny < 0 || ny >= gridRows) continue
                    for (ox in -1..1) {
                        val nx = gx + ox
                        if (nx < 0 || nx >= gridCols) continue
                        var j = cellHead[ny * gridCols + nx]
                        while (j != -1) {
                            if (j > i) collide(i, j)
                            j = cellNext[j]
                        }
                    }
                }
            }
            for (i in 0 until count) {
                if (x[i] < r) x[i] = r else if (x[i] > w - r) x[i] = w - r
                if (floorOn && y[i] > h - r) y[i] = h - r
            }
        }

        // Contact pushes leave tiny speeds that make a still heap shiver; damp them below a walking pace.
        val slow = REST_SPEED * d * dt
        val slow2 = slow * slow
        for (i in 0 until count) {
            val vx = x[i] - px[i]
            val vy = y[i] - py[i]
            if (vx * vx + vy * vy < slow2) {
                px[i] = x[i] - vx * REST_DAMP
                py[i] = y[i] - vy * REST_DAMP
            }
        }

        for (i in 0 until count) angle[i] += (x[i] - px[i]) / r * 57.3f
    }

    private fun collide(i: Int, j: Int) {
        val dx = x[j] - x[i]
        val dy = y[j] - y[i]
        val dist2 = dx * dx + dy * dy
        val min = r * 2f
        if (dist2 >= min * min || dist2 < 1e-6f) return
        val dist = sqrt(dist2)
        val push = (min - dist) * 0.5f / dist
        val sx = dx * push
        val sy = dy * push
        x[i] -= sx; y[i] -= sy
        x[j] += sx; y[j] += sy
    }

    /** The grid cell a point falls in, or -1 off the grid (coins above the top share row 0). */
    private fun cellOf(cx: Float, cy: Float): Int {
        val gx = (cx / (r * 2f)).toInt()
        val gy = (cy / (r * 2f)).toInt().coerceAtLeast(0)
        if (gx < 0 || gx >= gridCols || gy >= gridRows) return -1
        return gy * gridCols + gx
    }

    private fun buildGrid() {
        java.util.Arrays.fill(cellHead, -1)
        for (i in 0 until count) {
            val c = cellOf(x[i], y[i])
            if (c < 0) {
                cellNext[i] = -1
                continue
            }
            cellNext[i] = cellHead[c]
            cellHead[c] = i
        }
    }

    private fun advance(frameDt: Float) {
        clock += frameDt
        val since = clock - phaseAt
        when (phase) {
            Phase.POUR -> {
                // Everything poured within ~1.3 s, whatever the amount.
                spawnAcc += frameDt * (target / POUR_TIME).coerceAtLeast(14f)
                while (spawnAcc >= 1f && count < target) {
                    spawn()
                    spawnAcc -= 1f
                }
                if (count >= target && since > POUR_TIME + SETTLE) next(Phase.HOLD)
                if (target == 0) next(Phase.REST)
            }
            Phase.HOLD -> if (since > HOLD) next(Phase.DROP)
            Phase.DROP -> {
                val gone = (0 until count).all { y[it] - r > height }
                if (gone || since > 3f) next(Phase.REST)
            }
            Phase.REST -> if (since > REST) {
                count = 0
                next(Phase.POUR)
            }
        }
        // Fixed sub-steps for a steady solver at any frame rate.
        var left = frameDt
        while (left > 1e-4f) {
            val dt = minOf(left, 1f / 120f)
            step(dt)
            left -= dt
        }
    }

    private fun next(p: Phase) {
        phase = p
        phaseAt = clock
        spawnAcc = 0f
    }

    override fun onDraw(canvas: Canvas) {
        val bmp = bitmap ?: return
        if (width <= 0 || height <= 0) return
        val now = SystemClock.uptimeMillis()
        val dt = if (lastFrame == 0L) 1f / 60f else ((now - lastFrame) / 1000f).coerceIn(0f, 1f / 30f)
        lastFrame = now
        advance(dt)

        canvas.save()
        canvas.clipRect(0, 0, width, height)
        coinRect.set(-r, -r, r, r)
        for (i in 0 until count) {
            if (y[i] - r > height) continue
            canvas.save()
            canvas.translate(x[i], y[i])
            canvas.rotate(angle[i])
            canvas.drawBitmap(bmp, null, coinRect, paint)
            canvas.restore()
        }
        canvas.restore()
        if (isShown) postInvalidateOnAnimation() else lastFrame = 0L
    }

    private val coinRect = android.graphics.RectF()

    @SuppressLint("ClickableViewAccessibility")
    override fun onTouchEvent(e: MotionEvent): Boolean {
        if (e.actionMasked == MotionEvent.ACTION_DOWN) {
            val reach = 70f * d
            for (i in 0 until count) {
                val dx = x[i] - e.x
                val dy = y[i] - e.y
                val dist = sqrt(dx * dx + dy * dy)
                if (dist < reach) {
                    val k = (1f - dist / reach) * 9f * d
                    val nx = if (dist > 1f) dx / dist else 0f
                    px[i] -= nx * k * 0.6f
                    py[i] += k
                }
            }
            if (phase == Phase.HOLD) phaseAt = clock // let them land again before the floor opens
            invalidate()
            return true
        }
        return super.onTouchEvent(e)
    }

    override fun onVisibilityChanged(changedView: View, visibility: Int) {
        super.onVisibilityChanged(changedView, visibility)
        lastFrame = 0L
        if (visibility == VISIBLE) invalidate()
    }

    override fun onDetachedFromWindow() {
        lastFrame = 0L
        super.onDetachedFromWindow()
    }

    private companion object {
        /** A coin's radius, dp. */
        const val COIN_RADIUS = 9f
        const val MAX = 420
        /** dp/s². */
        const val GRAVITY = 2600f
        const val DAMPING = 0.995f
        const val BOUNCE = 0.35f
        const val FLOOR_FRICTION = 0.93f
        const val ITERATIONS = 6
        /** Below this speed (dp/s) a coin counts as resting and its motion is damped away. */
        const val REST_SPEED = 40f
        const val REST_DAMP = 0.5f
        const val POUR_TIME = 1.3f
        const val SETTLE = 1.0f
        const val HOLD = 1.4f
        const val REST = 0.35f
    }
}
