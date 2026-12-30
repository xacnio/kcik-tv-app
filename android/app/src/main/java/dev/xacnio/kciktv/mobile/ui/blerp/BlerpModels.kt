package dev.xacnio.kciktv.mobile.ui.blerp

import kotlin.math.ceil
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToLong

/** A channel's soundboard, the viewer's Blerp account and balances (`blerp_channel`). */
internal data class BlerpBoard(
    val url: String?,
    val urlKey: String?,
    val loginUrl: String?,
    val ownerId: String?,
    val profileId: String?,
    val streamerName: String?,
    val pointsDisabled: Boolean?,
    var points: Long?,
    val pointsName: String?,
    var showManualButton: Boolean?,
    val canClaim: Boolean?,
    val watchEarnOn: Boolean?,
    val signedInAs: String?,
    val avatar: String?,
    val viewerId: String?,
    val beets: Long?,
    val beetsDisabled: Boolean?,
    val wallet: Long?,
    val gifting: Boolean?,
    val channelCredits: Long?,
    val creditsEnabled: Boolean?,
    val online: Boolean?,
    val paused: Boolean?,
    val channelCooldownMs: Long?,
    val userCooldownMs: Long?,
    var channelShareAtMs: Long?,
    var viewerShareAtMs: Long?,
    val tabs: List<String>?,
    val chips: List<BlerpChip>?,
    val libraryEnabled: Boolean?,
    val libraries: List<String>?,
    val bottomLibrary: String?
) {
    val signedIn: Boolean get() = signedInAs != null
    val pointsOff: Boolean get() = pointsDisabled == true

    /** Whole seconds before the viewer can play again: the longer of the viewer's and the channel's cooldowns. */
    fun cooldownLeftSecs(now: Long): Long {
        if ((userCooldownMs ?: 0L) == 0L && (channelCooldownMs ?: 0L) == 0L) return 0
        return max(cooldownSecs(viewerShareAtMs, userCooldownMs, now), cooldownSecs(channelShareAtMs, channelCooldownMs, now))
    }

    /** The streamer is the viewer (their own browser source is what's offline). */
    val own: Boolean get() = viewerId != null && viewerId == ownerId

    /** The curated sections shown under the grid for [tab] ("" or ALL is All) and a search. */
    fun librarySections(tab: String, searching: Boolean): List<String> {
        if (libraryEnabled != true) return emptyList()
        val all = tab.isEmpty() || tab == TAB_ALL
        return libraries.orEmpty().filter { kind ->
            when {
                all && !searching -> bottomLibrary == kind
                all -> true
                else -> sectionTab(kind) == tab
            }
        }
    }

    private fun cooldownSecs(at: Long?, cooldown: Long?, now: Long): Long {
        if (at == null || cooldown == null || cooldown <= 0) return 0
        val left = (cooldown / 1000.0 - (now - at) / 1000.0).roundToLong()
        return if (left > 0) left else 0
    }

    companion object {
        const val TAB_ALL = "ALL"
        const val TAB_SOUND = "SOUND"
        const val TAB_TTS = "TTS"
        const val TAB_VIDEO = "VISUAL_AUDIO"
        const val TAB_OTHER = "OTHER"

        fun sectionTab(kind: String) = when (kind) {
            "tts" -> TAB_TTS
            "video" -> TAB_VIDEO
            else -> TAB_SOUND
        }
    }
}

/** A tab the streamer made; shown once content it's about was seen (or always). */
internal data class BlerpChip(val key: String?, val label: String?, val always: Boolean?, val kinds: List<String>?) {
    fun visible(seen: Set<String>) = always == true || kinds.orEmpty().any { it in seen }
}

internal data class BlerpItem(
    val id: String?,
    val kind: String?,
    val kinds: List<String>?,
    val title: String?,
    val imageUrl: String?,
    val audioUrl: String?,
    val durationMs: Long?,
    val pointsCost: Long?,
    val beetsCost: Long?,
    val canPlay: Boolean?,
    val buttonId: String?,
    val assetId: String?,
    var saved: Boolean?,
    var saveCount: Long?,
    val rule: BlerpRule?,
    val pageUrl: String?
) {
    val key: String get() = buttonId ?: id.orEmpty()
    val isSound: Boolean get() = kind == "sound"
    val playable: Boolean get() = canPlay != false
}

/** The streamer's limits on a button: uses, cooldown, who may press it. */
internal data class BlerpRule(
    val used: Long?,
    val limit: Long?,
    val cooldownSecs: Long?,
    val readyAtMs: Long?,
    val usage: String?,
    val usedUp: Boolean?,
    val accessLabel: String?,
    val accessLine: String?
) {
    fun readyInSecs(now: Long): Long {
        val at = readyAtMs ?: return 0
        val cooldown = cooldownSecs ?: return 0
        val left = at - now
        return if (left <= 0) 0 else min(ceil(left / 1000.0).toLong(), cooldown)
    }
}

internal data class BlerpPage(val sounds: List<BlerpItem>?, val hasNextPage: Boolean?, val currentPage: Int?)

internal data class BlerpCollection(val id: String?, val title: String?, val imageUrl: String?, val premium: Boolean?, val owned: Boolean?)

internal data class BlerpLibraryPage(val sounds: List<BlerpItem>?, val collections: List<BlerpCollection>?, val hasNextPage: Boolean?)

internal data class BlerpPlayed(val success: Boolean?, val points: Long?, val error: String?)

internal data class BlerpSaved(val saved: Boolean?, val saveCount: Long?)

internal data class BlerpEarned(
    val kind: String?,
    val added: Long?,
    val total: Long?,
    val showManualButton: Boolean?,
    val retryAfterMs: Long?,
    val error: String?
)

internal object BlerpNumbers {
    /** "1.2K", "136K", "12M" (`Intl.NumberFormat("en", { notation: "compact" })`). */
    fun compact(value: Long): String {
        val n = max(value, 0)
        val units = listOf(1_000_000_000_000L to "T", 1_000_000_000L to "B", 1_000_000L to "M", 1_000L to "K")
        for ((ix, unit) in units.withIndex()) {
            val (size, suffix) = unit
            if (n < size) continue
            val scaled = n.toDouble() / size
            val text = if (scaled < 9.95) {
                val tenths = (scaled * 10).roundToLong()
                if (tenths % 10 == 0L) "${tenths / 10}" else "${tenths / 10}.${tenths % 10}"
            } else {
                val whole = scaled.roundToLong()
                if (whole >= 1000 && ix > 0) return "1${units[ix - 1].second}"
                whole.toString()
            }
            return text + suffix
        }
        return n.toString()
    }

    /** "1,234", as en-US writes it. */
    fun grouped(value: Long): String = "%,d".format(java.util.Locale.US, value)

    /** "1:05" / "1:02:03". */
    fun cooldown(secs: Long): String {
        val h = secs / 3600
        val m = secs % 3600 / 60
        val s = secs % 60
        return if (h > 0) "%d:%02d:%02d".format(h, m, s) else "%d:%02d".format(m, s)
    }
}
