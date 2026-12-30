package dev.xacnio.kciktv.mobile.ui.player

import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.view.View
import com.amazonaws.ivs.player.Player
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import java.util.Locale

class LiveCatchUpManager(private val activity: MobilePlayerActivity) {

    private val handler = Handler(Looper.getMainLooper())
    private var running = false

    /** True while this manager has the player sped up (so it never resets a speed the user picked). */
    var isCatchingUp = false
        private set

    private val tick = object : Runnable {
        override fun run() {
            update()
            handler.postDelayed(this, 1000L)
        }
    }

    fun start() {
        if (running) return
        running = true
        handler.postDelayed(tick, 1000L)
    }

    fun stop() {
        running = false
        handler.removeCallbacks(tick)
        release()
    }

    /** Drops back to normal speed, e.g. when the mode is switched off. */
    fun release() {
        if (isCatchingUp) {
            activity.ivsPlayer?.let { if (it.playbackRate == CATCH_UP_SPEED) it.playbackRate = 1.0f }
            isCatchingUp = false
        }
        hideBadges()
    }

    // IVS liveLatency re-bases itself after a stall, so wall-clock time the playhead didn't move also counts
    // as lag. The estimate is the larger of the two; it re-anchors on a new stream or a dry buffer at 1.1x.
    private var anchorLatency = -1L
    private var anchorWall = 0L
    private var anchorPos = 0L
    private var anchorUrl: String? = null
    private var dryTicks = 0

    /** The best estimate of how far behind live the picture is, in ms (0 or less: unknown). */
    var latencyMs = 0L
        private set

    private fun anchor(latency: Long, now: Long, pos: Long, url: String?) {
        anchorLatency = latency
        anchorWall = now
        anchorPos = pos
        anchorUrl = url
    }

    private fun estimateLatency(player: Player): Long {
        val ivs = player.liveLatency
        val now = SystemClock.elapsedRealtime()
        val pos = player.position
        val url = activity.currentStreamUrl
        if (anchorLatency < 0 || url != anchorUrl || pos < anchorPos) {
            if (ivs > 0) anchor(ivs, now, pos, url) else anchorLatency = -1L
            return ivs
        }
        val drift = anchorLatency + (now - anchorWall) - (pos - anchorPos)
        if (ivs > drift || drift < 0) {
            if (ivs > 0) anchor(ivs, now, pos, url)
            return ivs
        }
        return drift
    }

    private fun resetEstimate() {
        anchorLatency = -1L
        dryTicks = 0
        latencyMs = 0L
    }

    private fun update() {
        val player = activity.ivsPlayer
        val onLive = player != null &&
            !activity.isVodPlaying &&
            !activity.isReturningToLive &&
            !(activity.dvrPlaybackUrl != null && activity.currentStreamUrl == activity.dvrPlaybackUrl)

        if (!onLive) {
            // Left the live edge (VOD, rewind): never keep a stale 1.1x around.
            if (isCatchingUp) {
                player?.let { if (it.playbackRate == CATCH_UP_SPEED) it.playbackRate = 1.0f }
                isCatchingUp = false
            }
            hideBadges()
            resetEstimate()
            return
        }
        player!!
        val state = player.state
        if (state != Player.State.PLAYING && state != Player.State.BUFFERING) {
            // Paused or idle: the anchor still holds (a pause is real lag), the badge goes.
            hideBadges()
            return
        }
        var latency = estimateLatency(player)
        latencyMs = latency
        if (state != Player.State.PLAYING) {
            showBadges(latency)
            return
        }

        // Far behind (a long freeze): 1.1x would take minutes, go straight to the live edge.
        // Not again within a minute, in case the estimate is off after the reload.
        if (activity.prefs.catchUpMode != "off" && latency >= AUTO_JUMP_MS &&
            SystemClock.elapsedRealtime() - lastJumpAt > 60_000L) {
            jumpToLive()
            return
        }

        // Sped up with nothing left to play: this is the live edge, trust IVS again.
        if (isCatchingUp && player.bufferedPosition - player.position < 300) {
            if (++dryTicks >= 2) {
                dryTicks = 0
                val ivs = player.liveLatency
                if (ivs > 0) anchor(ivs, SystemClock.elapsedRealtime(), player.position, activity.currentStreamUrl)
                latency = ivs
                latencyMs = ivs
                if (player.playbackRate == CATCH_UP_SPEED) player.playbackRate = 1.0f
                isCatchingUp = false
            }
        } else {
            dryTicks = 0
        }
        val mode = activity.prefs.catchUpMode
        if (mode == "off") {
            if (isCatchingUp) {
                if (player.playbackRate == CATCH_UP_SPEED) player.playbackRate = 1.0f
                isCatchingUp = false
            }
        } else if (latency > 0) {
            val high = mode == "high"
            val startMs = if (high) 2500L else 5000L
            val stopMs = if (high) 1500L else 2500L
            val rate = player.playbackRate
            if (!isCatchingUp && latency > startMs && rate == 1.0f) {
                player.playbackRate = CATCH_UP_SPEED
                isCatchingUp = true
            } else if (isCatchingUp && latency < stopMs) {
                if (rate == CATCH_UP_SPEED) player.playbackRate = 1.0f
                isCatchingUp = false
            } else if (isCatchingUp && rate != CATCH_UP_SPEED) {
                // Something else changed the speed; let it win.
                isCatchingUp = false
            }
        }

        showBadges(latency)
    }

    private var chipCatchingUp: Boolean? = null

    private fun showBadges(latency: Long) {
        if (activity.miniPlayerManager.isMiniPlayerMode) return
        val b = activity.binding
        val chip = b.latencyBadge
        // One chip: latency, plus a green fast-forward mark while catching up (no room for a "1.1x" pill).
        b.catchUpBadge.visibility = View.GONE
        if (latency <= 0) {
            chip.visibility = View.GONE
            return
        }
        val text = String.format(Locale.US, "%.1fs", latency / 1000.0)
        if (chip.text != text) chip.text = text
        if (chipCatchingUp != isCatchingUp) {
            chipCatchingUp = isCatchingUp
            val density = activity.resources.displayMetrics.density
            if (isCatchingUp) {
                chip.setBackgroundResource(R.drawable.bg_catch_up_pill)
                chip.setTextColor(0xFF53FC18.toInt())
                val icon = androidx.core.content.ContextCompat.getDrawable(activity, R.drawable.ic_fast_forward)?.mutate()
                icon?.setBounds(0, 0, (11 * density).toInt(), (11 * density).toInt())
                icon?.setTint(0xFF53FC18.toInt())
                chip.setCompoundDrawablesRelative(icon, null, null, null)
                chip.compoundDrawablePadding = (4 * density).toInt()
            } else {
                chip.setBackgroundResource(R.drawable.bg_video_chip)
                chip.setTextColor(0xB3FFFFFF.toInt())
                chip.setCompoundDrawablesRelative(null, null, null, null)
            }
        }
        chip.contentDescription = activity.getString(R.string.stat_latency) + " " + text +
            if (isCatchingUp) ", " + activity.getString(R.string.player_catching_up) else ""
        if (!chip.hasOnClickListeners()) {
            chip.setOnClickListener { jumpToLive() }
        }
        chip.visibility = View.VISIBLE
    }

    private var lastJumpAt = 0L

    private fun jumpToLive() {
        lastJumpAt = SystemClock.elapsedRealtime()
        if (isCatchingUp) {
            activity.ivsPlayer?.let { if (it.playbackRate == CATCH_UP_SPEED) it.playbackRate = 1.0f }
            isCatchingUp = false
        }
        resetEstimate()
        activity.returnToLive()
    }

    private fun hideBadges() {
        val b = activity.binding
        if (b.latencyBadge.visibility != View.GONE) b.latencyBadge.visibility = View.GONE
        if (b.catchUpBadge.visibility != View.GONE) b.catchUpBadge.visibility = View.GONE
    }

    companion object {
        const val CATCH_UP_SPEED = 1.1f
        /** From this far behind (with catch-up on) the stream reloads at the live edge by itself. */
        const val AUTO_JUMP_MS = 12_000L
    }
}
