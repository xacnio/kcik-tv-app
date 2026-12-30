package dev.xacnio.kciktv.mobile.ui.glass

import android.content.Context
import android.graphics.Canvas
import android.util.AttributeSet
import android.view.ViewOutlineProvider
import android.widget.FrameLayout
import android.widget.LinearLayout

open class GlassFrameLayout @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null,
    defStyle: Int = 0,
) : FrameLayout(context, attrs, defStyle), GlassHost {

    override val glass = GlassBackdrop(this, context, attrs)

    init {
        setWillNotDraw(false)
        // Elevation only orders it above the screens; glass casts no grey shadow box.
        outlineProvider = ViewOutlineProvider.BACKGROUND
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        glass.onAttached()
    }

    override fun onDetachedFromWindow() {
        glass.onDetached()
        super.onDetachedFromWindow()
    }

    override fun draw(canvas: Canvas) {
        if (glass.skipDraw()) return
        glass.drawBehind(canvas)
        super.draw(canvas)
        glass.drawOver(canvas)
    }
}

open class GlassLinearLayout @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null,
    defStyle: Int = 0,
) : LinearLayout(context, attrs, defStyle), GlassHost {

    override val glass = GlassBackdrop(this, context, attrs)

    init {
        setWillNotDraw(false)
        outlineProvider = ViewOutlineProvider.BACKGROUND
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        glass.onAttached()
    }

    override fun onDetachedFromWindow() {
        glass.onDetached()
        super.onDetachedFromWindow()
    }

    override fun draw(canvas: Canvas) {
        if (glass.skipDraw()) return
        glass.drawBehind(canvas)
        super.draw(canvas)
        glass.drawOver(canvas)
    }
}

/** The bottom bar's selection lens: only its glass, no shadow when raised above the tabs. */
class LiquidLensView @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null,
) : android.view.View(context, attrs) {

    val glass = GlassBackdrop(this, context, attrs)

    init {
        outlineProvider = null
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        glass.onAttached()
    }

    override fun onDetachedFromWindow() {
        glass.onDetached()
        super.onDetachedFromWindow()
    }

    override fun draw(canvas: Canvas) {
        if (glass.skipDraw()) return
        glass.drawBehind(canvas)
        super.draw(canvas)
        glass.drawOver(canvas)
    }
}

/** Keeps the ImageView API so a plain icon button can become glass in place. */
open class GlassImageView @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null,
    defStyle: Int = 0,
) : androidx.appcompat.widget.AppCompatImageView(context, attrs, defStyle), GlassHost {

    override val glass = GlassBackdrop(this, context, attrs)

    init {
        outlineProvider = ViewOutlineProvider.BACKGROUND
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        glass.onAttached()
    }

    override fun onDetachedFromWindow() {
        glass.onDetached()
        super.onDetachedFromWindow()
    }

    override fun draw(canvas: Canvas) {
        if (glass.skipDraw()) return
        glass.drawBehind(canvas)
        super.draw(canvas)
        glass.drawOver(canvas)
    }
}
