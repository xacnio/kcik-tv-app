package dev.xacnio.kciktv.mobile.ui.chats

import android.content.Context
import android.util.AttributeSet
import android.widget.LinearLayout

/** A vertical LinearLayout never wider than [maxW] (set by the adapter). */
class BubbleLayout @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null,
) : LinearLayout(context, attrs) {

    var maxW = Int.MAX_VALUE
        set(value) {
            if (field == value) return
            field = value
            requestLayout()
        }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val size = MeasureSpec.getSize(widthMeasureSpec)
        val mode = MeasureSpec.getMode(widthMeasureSpec)
        val spec = if (maxW < Int.MAX_VALUE && (mode == MeasureSpec.UNSPECIFIED || size > maxW)) {
            MeasureSpec.makeMeasureSpec(maxW, MeasureSpec.AT_MOST)
        } else widthMeasureSpec
        super.onMeasure(spec, heightMeasureSpec)
    }
}
