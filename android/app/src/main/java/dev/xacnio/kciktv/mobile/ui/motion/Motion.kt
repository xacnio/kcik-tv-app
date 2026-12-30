package dev.xacnio.kciktv.mobile.ui.motion

import android.animation.ValueAnimator
import android.os.Build

/** "Reduce animations" (Settings → Appearance) or system animations off: the big transitions are skipped. */
object Motion {
    @Volatile
    var userReduced = false

    val reduced: Boolean
        get() = userReduced || (Build.VERSION.SDK_INT >= 26 && !ValueAnimator.areAnimatorsEnabled())
}
