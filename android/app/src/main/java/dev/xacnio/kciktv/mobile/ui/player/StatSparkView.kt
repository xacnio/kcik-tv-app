package dev.xacnio.kciktv.mobile.ui.player

import android.content.Context
import android.graphics.Canvas
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Shader
import android.util.AttributeSet
import android.view.View

class StatSparkView @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null,
) : View(context, attrs) {

    private val density = resources.displayMetrics.density
    private val values = ArrayDeque<Float>()
    private val capacity = 60

    var color: Int = 0xFF53FC18.toInt()
        set(value) {
            field = value
            linePaint.color = value
            fillShaderHeight = -1
            invalidate()
        }

    private val linePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = 1.6f * density
        strokeJoin = Paint.Join.ROUND
        strokeCap = Paint.Cap.ROUND
        color = this@StatSparkView.color
    }
    private val fillPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
    private var fillShaderHeight = -1
    private val line = Path()
    private val fill = Path()

    fun push(value: Float) {
        values.addLast(value.coerceAtLeast(0f))
        while (values.size > capacity) values.removeFirst()
        invalidate()
    }

    override fun onDraw(canvas: Canvas) {
        if (values.size < 2) return
        val w = width.toFloat()
        val h = height.toFloat()
        val pad = linePaint.strokeWidth
        val peak = (values.maxOrNull() ?: 0f).coerceAtLeast(0.0001f) * 1.15f
        val step = w / (capacity - 1)
        // Newest sample at the right edge; a short history starts part way in.
        val startX = w - step * (values.size - 1)

        line.reset()
        fill.reset()
        values.forEachIndexed { i, v ->
            val x = startX + i * step
            val y = pad + (h - 2 * pad) * (1f - v / peak)
            if (i == 0) {
                line.moveTo(x, y)
                fill.moveTo(x, h)
                fill.lineTo(x, y)
            } else {
                line.lineTo(x, y)
                fill.lineTo(x, y)
            }
        }
        fill.lineTo(w, h)
        fill.close()

        if (fillShaderHeight != height) {
            fillShaderHeight = height
            val top = (color and 0x00FFFFFF) or 0x40000000
            fillPaint.shader = LinearGradient(0f, 0f, 0f, h, top, color and 0x00FFFFFF, Shader.TileMode.CLAMP)
        }
        canvas.drawPath(fill, fillPaint)
        canvas.drawPath(line, linePaint)
    }
}
