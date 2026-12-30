package dev.xacnio.kciktv.shared.util

import android.content.Context
import dev.xacnio.kciktv.R
import java.text.DecimalFormat

object FormatUtils {
    
    /** 1234 -> "1.2K", 1234567 -> "1.2M". */
    fun formatViewerCount(count: Long, forceFull: Boolean = false): String {
        // LTR mark (\u200E) prevents bidirectional text issues when mixed with RTL languages like Arabic
        val ltrMark = "\u200E"
        
        if (forceFull) return ltrMark + DecimalFormat("#,###").format(count)

        return ltrMark + uniffi.kciktv_mobile.formatViewerCount(count)
    }
    
    fun formatViewerCount(count: Int, forceFull: Boolean = false): String = formatViewerCount(count.toLong(), forceFull)
    
    /** HH:MM:SS. */
    fun formatStreamTime(seconds: Long): String = uniffi.kciktv_mobile.formatStreamTime(seconds)
    
    /** MM:SS. */
    fun formatDurationShort(seconds: Int): String = uniffi.kciktv_mobile.formatDurationShort(seconds.toLong())
    
    /** HH:MM:SS. */
    fun formatDurationLong(seconds: Int): String = uniffi.kciktv_mobile.formatStreamTime(seconds.toLong())

    /** MM:SS or HH:MM:SS depending on length. */
    fun formatDuration(millis: Long): String = uniffi.kciktv_mobile.formatDurationMs(millis)
    
    fun formatDecimal(value: Double, decimals: Int = 2): String {
        val pattern = if (decimals > 0) "#." + "#".repeat(decimals) else "#"
        return DecimalFormat(pattern).format(value)
    }
    
    fun formatFileSize(bytes: Long): String = uniffi.kciktv_mobile.formatFileSize(bytes)
    
    fun formatPercentage(value: Int): String {
        return "$value%"
    }
    
    fun formatPercentageFromRatio(ratio: Double): String {
        return "${(ratio * 100).toInt()}%"
    }
    
    fun dpToPx(dp: Int, context: Context): Int {
        return (dp * context.resources.displayMetrics.density).toInt()
    }
    
    fun pxToDp(px: Int, context: Context): Int {
        return (px / context.resources.displayMetrics.density).toInt()
    }
}
