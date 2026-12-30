package dev.xacnio.kciktv.mobile.ui.glass

import android.graphics.drawable.GradientDrawable
import androidx.core.graphics.ColorUtils

object GlassStyle {

    /** A capsule washed in [color]: the selected segment of a tab row or a chip. */
    @JvmStatic
    fun tintedPill(color: Int, density: Float): GradientDrawable = GradientDrawable().apply {
        shape = GradientDrawable.RECTANGLE
        cornerRadius = 999f * density
        setColor(ColorUtils.setAlphaComponent(color, 0x2E))
        setStroke(density.toInt().coerceAtLeast(1), ColorUtils.setAlphaComponent(color, 0x59))
    }

    /** A neutral glass capsule (unselected chips, small buttons). */
    @JvmStatic
    fun pill(density: Float): GradientDrawable = GradientDrawable().apply {
        shape = GradientDrawable.RECTANGLE
        cornerRadius = 999f * density
        setColor(0x14FFFFFF)
        setStroke(density.toInt().coerceAtLeast(1), 0x1AFFFFFF)
    }
}
