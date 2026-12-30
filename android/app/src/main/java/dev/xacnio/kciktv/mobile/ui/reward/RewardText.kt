package dev.xacnio.kciktv.mobile.ui.reward

import android.content.Context
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.shared.data.model.ChallengeDropTableEntry
import dev.xacnio.kciktv.shared.data.model.DailyChallenge
import java.text.SimpleDateFormat
import java.util.Locale
import java.util.TimeZone

object RewardText {

    /** "Daily Reward Case" / "Weekly Reward Case" in the UI language; a seasonal case by its own name. */
    fun caseTitle(ctx: Context, c: DailyChallenge): String = when {
        c.recurrence == "daily" -> ctx.getString(R.string.rewards_case_daily)
        c.recurrence == "weekly" -> ctx.getString(R.string.rewards_case_weekly)
        !c.name.isNullOrBlank() -> c.name
        else -> ctx.getString(R.string.rewards_case_daily)
    }

    /** Level-progress-only payouts still send a winner, with `watch_time`, an all-zero id and an XP picture. */
    fun wonCard(c: DailyChallenge): Boolean {
        val w = c.winner ?: return false
        if (w.watchTime != null) return false
        if (w.id != null && w.id.all { it == '0' || it == '-' }) return false
        if (w.cardUrl?.contains("/placeholder/") == true) return false
        return true
    }

    /** Watch time added to the level instead of (or for a duplicate of) a card. */
    fun bonusMinutes(c: DailyChallenge): Long =
        c.consolation?.watchTimeMinutes?.takeIf { it > 0 } ?: c.winner?.watchTime?.watchTimeMinutes ?: 0

    fun bonusBadgeUrl(c: DailyChallenge): String? =
        (c.consolation?.nextLevelBadge ?: c.winner?.watchTime?.nextLevelBadge)?.imageUrl?.takeIf { it.isNotEmpty() }

    /** 95 → "1h 35m"; 40 → "40m". */
    fun minutes(ctx: Context, m: Long): String =
        if (m >= 60) {
            if (m % 60 == 0L) ctx.getString(R.string.duration_h, (m / 60).toInt())
            else ctx.getString(R.string.duration_hm, (m / 60).toInt(), (m % 60).toInt())
        } else ctx.getString(R.string.duration_m, m.toInt())

    /** Seconds as "3d 4h", "5h 12m" or "8m". */
    fun span(ctx: Context, secs: Long): String {
        val m = secs / 60
        val h = m / 60
        val d = h / 24
        return when {
            d > 0 -> ctx.getString(R.string.duration_dh, d.toInt(), (h % 24).toInt())
            h > 0 -> ctx.getString(R.string.duration_hm, h.toInt(), (m % 60).toInt())
            else -> ctx.getString(R.string.duration_m, m.coerceAtLeast(1).toInt())
        }
    }

    /** Seconds from now until an RFC 3339 time (API 23 has no `XXX` in SimpleDateFormat). */
    fun secondsUntil(iso: String?): Long? {
        if (iso.isNullOrEmpty()) return null
        return try {
            var s = iso.trim().replace(Regex("\\.\\d+"), "")
            s = if (s.endsWith("Z")) s.dropLast(1) + "+0000"
            else s.replace(Regex("([+-]\\d{2}):(\\d{2})$"), "$1$2")
            val fmt = SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ssZ", Locale.US)
            fmt.timeZone = TimeZone.getTimeZone("UTC")
            val at = fmt.parse(s) ?: return null
            (at.time - System.currentTimeMillis()) / 1000
        } catch (e: Exception) {
            null
        }
    }

    /** Share of the whole table in %: the daily case's weights sum to a million, other cases' don't. */
    fun percentOf(entry: ChallengeDropTableEntry, table: List<ChallengeDropTableEntry>): Double {
        val total = table.sumOf { it.weighting.coerceAtLeast(0) }
        return if (total > 0) entry.weighting * 100.0 / total else 0.0
    }
}
