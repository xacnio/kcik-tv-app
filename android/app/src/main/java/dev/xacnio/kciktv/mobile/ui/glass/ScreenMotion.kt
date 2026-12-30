package dev.xacnio.kciktv.mobile.ui.glass

import android.view.View
import android.view.animation.PathInterpolator

/** Tab switch entrance: a shared-axis glide from the tab's side, or a slight scale-up when there's no side. */
object ScreenMotion {

    /** Material 3 "emphasized decelerate". */
    private val ease = PathInterpolator(0.05f, 0.7f, 0.1f, 1f)

    /** [direction]: 1 = right of the old screen, -1 = left, 0 = no side. */
    @JvmStatic
    @JvmOverloads
    fun enter(view: View, direction: Int, distanceDp: Float = 28f, duration: Long = 320L) {
        val density = view.resources.displayMetrics.density
        view.animate().cancel()
        view.alpha = 0f
        if (direction != 0) {
            view.translationX = direction * distanceDp * density
            view.scaleX = 1f
            view.scaleY = 1f
        } else {
            view.translationX = 0f
            view.scaleX = 0.96f
            view.scaleY = 0.96f
        }
        view.animate()
            .alpha(1f)
            .translationX(0f)
            .scaleX(1f)
            .scaleY(1f)
            .setDuration(duration)
            .setInterpolator(ease)
            .withLayer()
            .withEndAction { reset(view) }
            .start()
    }

    private fun reset(view: View) {
        view.alpha = 1f
        view.translationX = 0f
        view.scaleX = 1f
        view.scaleY = 1f
    }
}
