package dev.xacnio.kciktv.shared.util

import android.content.res.Resources

fun Int.dpToPx(resources: Resources): Int {
    return (this * resources.displayMetrics.density).toInt()
}

fun Float.dpToPx(resources: Resources): Float {
    return this * resources.displayMetrics.density
}
