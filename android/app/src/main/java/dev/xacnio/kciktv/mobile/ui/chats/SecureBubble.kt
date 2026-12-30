package dev.xacnio.kciktv.mobile.ui.chats

import android.content.Context
import android.graphics.Canvas
import android.graphics.ColorFilter
import android.graphics.Paint
import android.graphics.Path
import android.graphics.PixelFormat
import android.graphics.drawable.Drawable
import android.view.View
import android.view.ViewGroup
import android.widget.TextView
import kotlin.math.ceil
import kotlin.math.max

/** Encrypted chat bubble: the time sits on the text's last line when there's room, else under it. */
class SecureBubbleLayout(context: Context) : ViewGroup(context) {
    private val gap = (7 * resources.displayMetrics.density).toInt()
    private var inline = true

    private val quote get() = getChildAt(0)
    private val text get() = getChildAt(1) as TextView
    private val meta get() = getChildAt(2)

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val padH = paddingLeft + paddingRight
        val padV = paddingTop + paddingBottom
        val avail = when (MeasureSpec.getMode(widthMeasureSpec)) {
            MeasureSpec.UNSPECIFIED -> Int.MAX_VALUE / 4
            else -> MeasureSpec.getSize(widthMeasureSpec) - padH
        }.coerceAtLeast(0)
        val atMost = MeasureSpec.makeMeasureSpec(avail, MeasureSpec.AT_MOST)
        val free = MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED)

        meta.measure(free, free)
        val metaW = meta.measuredWidth
        val metaH = meta.measuredHeight

        var quoteW = 0
        var quoteH = 0
        if (quote.visibility != View.GONE) {
            quote.measure(atMost, free)
            quoteW = quote.measuredWidth
            quoteH = quote.measuredHeight + ((quote.layoutParams as? MarginLayoutParams)?.bottomMargin ?: 0)
        }

        val t = text
        t.measure(atMost, free)
        val textW = t.measuredWidth
        val textH = t.measuredHeight
        val layout = t.layout
        val lastW = if (layout != null && layout.lineCount > 0) {
            ceil(layout.getLineWidth(layout.lineCount - 1)).toInt() + t.totalPaddingLeft + t.totalPaddingRight
        } else textW

        inline = lastW + gap + metaW <= avail
        val contentW: Int
        val contentH: Int
        if (inline) {
            contentW = max(max(quoteW, textW), lastW + gap + metaW)
            contentH = quoteH + max(textH, metaH)
        } else {
            contentW = max(max(quoteW, textW), metaW)
            contentH = quoteH + textH + metaH
        }
        // A quote wider than the text: the text takes that width too (it lines up under it).
        if (quote.visibility != View.GONE && quoteW < contentW) {
            quote.measure(MeasureSpec.makeMeasureSpec(contentW, MeasureSpec.EXACTLY), free)
        }
        val w = resolveSize(max(contentW + padH, suggestedMinimumWidth), widthMeasureSpec)
        val h = resolveSize(max(contentH + padV, suggestedMinimumHeight), heightMeasureSpec)
        setMeasuredDimension(w, h)
    }

    override fun onLayout(changed: Boolean, l: Int, t: Int, r: Int, b: Int) {
        var y = paddingTop
        if (quote.visibility != View.GONE) {
            quote.layout(paddingLeft, y, paddingLeft + quote.measuredWidth, y + quote.measuredHeight)
            y += quote.measuredHeight + ((quote.layoutParams as? MarginLayoutParams)?.bottomMargin ?: 0)
        }
        text.layout(paddingLeft, y, paddingLeft + text.measuredWidth, y + text.measuredHeight)
        val mx = width - paddingRight - meta.measuredWidth
        val my = height - paddingBottom - meta.measuredHeight
        meta.layout(mx, my, mx + meta.measuredWidth, my + meta.measuredHeight)
    }

    override fun generateDefaultLayoutParams() = MarginLayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT)
    override fun generateLayoutParams(p: LayoutParams?) = MarginLayoutParams(p)
    override fun checkLayoutParams(p: LayoutParams?) = p is MarginLayoutParams
    override fun shouldDelayChildPressedState() = false
}

/** Message status mark; every kind uses the same 17×13dp box so the bubble never changes size. */
class TickDrawable(context: Context, var kind: Kind = Kind.SINGLE) : Drawable() {
    enum class Kind { PENDING, SINGLE, DOUBLE, FAILED }

    private val d = context.resources.displayMetrics.density
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = 1.5f * d
        strokeCap = Paint.Cap.ROUND
        strokeJoin = Paint.Join.ROUND
    }
    private val path = Path()

    var color: Int
        get() = paint.color
        set(v) {
            paint.color = v
            invalidateSelf()
        }

    override fun getIntrinsicWidth() = (17 * d).toInt()
    override fun getIntrinsicHeight() = (13 * d).toInt()

    override fun draw(canvas: Canvas) {
        val b = bounds
        val s = b.width() / 17f
        canvas.save()
        canvas.translate(b.left.toFloat(), b.top + (b.height() - 13 * s) / 2f)
        path.reset()
        fun line(vararg p: Float) {
            path.moveTo(p[0] * s, p[1] * s)
            var i = 2
            while (i < p.size) {
                path.lineTo(p[i] * s, p[i + 1] * s); i += 2
            }
        }
        when (kind) {
            Kind.PENDING -> {
                path.addCircle(9f * s, 6.5f * s, 4.6f * s, Path.Direction.CW)
                line(9f, 4.2f, 9f, 6.7f, 10.7f, 7.8f)
            }
            Kind.SINGLE -> line(4.6f, 6.6f, 7.5f, 9.5f, 13.5f, 3.3f)
            Kind.DOUBLE -> {
                line(1.6f, 6.6f, 4.5f, 9.5f, 10.5f, 3.3f)
                line(8.1f, 9f, 8.6f, 9.5f, 14.6f, 3.3f)
            }
            Kind.FAILED -> {
                path.addCircle(9f * s, 6.5f * s, 4.9f * s, Path.Direction.CW)
                line(9f, 4f, 9f, 7f)
                line(9f, 9.1f, 9f, 9.15f)
            }
        }
        canvas.drawPath(path, paint)
        canvas.restore()
    }

    override fun setAlpha(alpha: Int) {
        paint.alpha = alpha
    }

    override fun setColorFilter(cf: ColorFilter?) {
        paint.colorFilter = cf
    }

    @Deprecated("Deprecated in Java")
    override fun getOpacity() = PixelFormat.TRANSLUCENT
}
