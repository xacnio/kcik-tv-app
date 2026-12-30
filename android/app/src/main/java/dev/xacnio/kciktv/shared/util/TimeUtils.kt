package dev.xacnio.kciktv.shared.util

import android.content.Context
import dev.xacnio.kciktv.R

object TimeUtils {
    /** e.g. "2d 5h 30m". */
    fun formatDuration(context: Context, totalMinutes: Int): String {
        if (totalMinutes <= 0) return ""

        val days = totalMinutes / 1440
        val remainingAfterDays = totalMinutes % 1440
        val hours = remainingAfterDays / 60
        val minutes = remainingAfterDays % 60

        val parts = mutableListOf<String>()
        if (days > 0) parts.add(context.getString(R.string.duration_days, days))
        if (hours > 0) parts.add(context.getString(R.string.duration_hours, hours))
        if (minutes > 0) parts.add(context.getString(R.string.duration_minutes, minutes))

        return parts.joinToString(" ")
    }

    /** e.g. "1m 30s". */
    fun formatSlowModeDuration(context: Context, totalSeconds: Int): String {
        if (totalSeconds <= 0) return ""

        val minutes = totalSeconds / 60
        val seconds = totalSeconds % 60

        val parts = mutableListOf<String>()
        if (minutes > 0) parts.add(context.getString(R.string.duration_minutes, minutes))
        if (seconds > 0) parts.add(context.getString(R.string.duration_seconds, seconds))
        
        if (parts.isEmpty() && totalSeconds == 0) {
            parts.add(context.getString(R.string.duration_seconds, 0))
        }

        return parts.joinToString(" ")
    }
    /** Localized, e.g. "1d 2h 30m 15s". */
    fun formatRemainingTime(context: Context, remainingMs: Long): String {
        if (remainingMs <= 0) return ""

        val days = (remainingMs / 86400000).toInt()
        val hours = ((remainingMs % 86400000) / 3600000).toInt()
        val minutes = ((remainingMs % 3600000) / 60000).toInt()
        val seconds = ((remainingMs % 60000) / 1000).toInt()

        val parts = mutableListOf<String>()
        if (days > 0) parts.add(context.getString(R.string.duration_days, days))
        if (hours > 0) parts.add(context.getString(R.string.duration_hours, hours))
        if (minutes > 0) parts.add(context.getString(R.string.duration_minutes, minutes))
        if (seconds > 0 || parts.isEmpty()) parts.add(context.getString(R.string.duration_seconds, seconds))

        return parts.joinToString(" ")
    }
    
    fun parseIso8601ToMillis(isoDateString: String?): Long? {
        if (isoDateString.isNullOrEmpty()) return null
        // The Rust core's parser (ISO with or without fraction/offset, and `yyyy-MM-dd HH:mm:ss`); whole seconds.
        val millis = uniffi.kciktv_mobile.parseIsoMillis(isoDateString) ?: return null
        return Math.floorDiv(millis, 1000L) * 1000L
    }

    fun getRelativeTimeSpan(context: Context, timeMillis: Long): String {
        val now = System.currentTimeMillis()
        val diff = now - timeMillis
        
        val seconds = diff / 1000
        val minutes = seconds / 60
        val hours = minutes / 60
        val days = hours / 24
        val months = days / 30
        val years = days / 365
        
        return when {
            years > 0 -> context.getString(R.string.time_ago_years, years)
            months > 0 -> context.getString(R.string.time_ago_months, months)
            days > 0 -> context.getString(R.string.time_ago_days, days)
            hours > 0 -> context.getString(R.string.time_ago_hours, hours)
            minutes > 0 -> context.getString(R.string.time_ago_minutes, minutes)
            else -> context.getString(R.string.time_ago_just_now)
        }
    }

    fun getRelativeTimeSpan(context: Context, isoDateString: String?): String {
        val time = parseIso8601ToMillis(isoDateString) ?: return ""
        return getRelativeTimeSpan(context, time)
    }
}
