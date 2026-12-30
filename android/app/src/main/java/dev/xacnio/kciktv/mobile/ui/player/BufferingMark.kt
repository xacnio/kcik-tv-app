package dev.xacnio.kciktv.mobile.ui.player

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.ColorFilter
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.PixelFormat
import android.graphics.PorterDuff
import android.graphics.PorterDuffXfermode
import android.graphics.RectF
import android.graphics.Shader
import android.graphics.SweepGradient
import android.graphics.drawable.Drawable
import androidx.core.content.ContextCompat
import dev.xacnio.kciktv.R

/** Loading mark: the reversed K on a dark disc with a sheen and a circling green arc, both driven by [phase]. */
class BufferingMark(context: Context) : Drawable() {
    private val density = context.resources.displayMetrics.density
    private val k: Drawable = ContextCompat.getDrawable(context, R.drawable.ic_kick_k_rev)!!.mutate().apply {
        setTint(Color.WHITE)
    }
    private val disc = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = 0x59000000 }
    private val rim = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = 1f * density
        color = 0x26FFFFFF
    }
    private val arc = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = 2f * density
        strokeCap = Paint.Cap.ROUND
    }
    private val sheen = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        xfermode = PorterDuffXfermode(PorterDuff.Mode.DST_IN)
    }
    private val ring = RectF()
    private val kBox = RectF()
    private var arcCx = -1f

    /** Where the loop is (0..1). */
    var phase = 0f
        set(value) {
            field = value
            invalidateSelf()
        }

    override fun draw(canvas: Canvas) {
        val b = bounds
        if (b.isEmpty) return
        val cx = b.exactCenterX()
        val cy = b.exactCenterY()
        val r = b.width().coerceAtMost(b.height()) / 2f - 2f * density

        canvas.drawCircle(cx, cy, r, disc)
        canvas.drawCircle(cx, cy, r - rim.strokeWidth / 2f, rim)

        // The arc: a comet of green fading out behind it, going round once a loop.
        if (arcCx != cx) {
            arcCx = cx
            arc.shader = SweepGradient(
                cx, cy,
                intArrayOf(0x0053FC18, 0x0053FC18, 0xFF53FC18.toInt()),
                floatArrayOf(0f, 0.25f, 1f),
            )
        }
        ring.set(cx - r, cy - r, cx + r, cy + r)
        val inset = arc.strokeWidth / 2f
        ring.inset(inset, inset)
        canvas.save()
        canvas.rotate(phase * 360f - 90f, cx, cy)
        canvas.drawArc(ring, 0f, 330f, false, arc)
        canvas.restore()

        // The K, faint, with a sheen crossing it.
        val ks = r * 1.05f
        kBox.set(cx - ks / 2f, cy - ks / 2f, cx + ks / 2f, cy + ks / 2f)
        k.setBounds(kBox.left.toInt(), kBox.top.toInt(), kBox.right.toInt(), kBox.bottom.toInt())
        k.alpha = 110
        k.draw(canvas)
        val sweep = (phase / 0.7f).coerceAtMost(1.2f)
        if (sweep < 1.15f) {
            val save = canvas.saveLayer(kBox, null)
            k.alpha = 255
            k.draw(canvas)
            // A diagonal band of light from the lower left to the upper right.
            val span = ks * 2.2f
            val at = kBox.left - ks * 0.6f + span * sweep
            sheen.shader = LinearGradient(
                at - ks * 0.35f, kBox.bottom, at + ks * 0.35f, kBox.top - ks * 0.2f,
                intArrayOf(0x00FFFFFF, Color.WHITE, 0x00FFFFFF), floatArrayOf(0f, 0.5f, 1f),
                Shader.TileMode.CLAMP,
            )
            canvas.drawRect(kBox, sheen)
            canvas.restoreToCount(save)
        }
    }

    override fun setAlpha(alpha: Int) {}
    override fun setColorFilter(colorFilter: ColorFilter?) {}
    @Deprecated("Deprecated in Java")
    override fun getOpacity(): Int = PixelFormat.TRANSLUCENT
}
