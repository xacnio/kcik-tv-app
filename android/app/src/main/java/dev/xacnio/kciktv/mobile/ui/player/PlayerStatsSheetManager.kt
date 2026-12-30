package dev.xacnio.kciktv.mobile.ui.player

import android.annotation.SuppressLint
import android.os.Handler
import android.os.Looper
import android.view.View
import android.widget.TextView
import com.amazonaws.ivs.player.Player
import com.google.android.material.bottomsheet.BottomSheetDialog
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.R

class PlayerStatsSheetManager(private val activity: MobilePlayerActivity) {

    @SuppressLint("InflateParams")
    fun showPlayerStatsSheet() {
        val bottomSheet = dev.xacnio.kciktv.mobile.ui.glass.GlassSheet.dialog(activity, R.style.BottomSheetDialogTheme)
        val view = activity.layoutInflater.inflate(R.layout.bottom_sheet_player_stats, null)
        bottomSheet.setContentView(view)

        val statResolution = view.findViewById<TextView>(R.id.statResolution)
        val statFps = view.findViewById<TextView>(R.id.statFps)
        val statBitrate = view.findViewById<TextView>(R.id.statBitrate)
        val statLatency = view.findViewById<TextView>(R.id.statLatency)
        val statLatencyRow = view.findViewById<View>(R.id.statLatencyRow)
        val statBuffer = view.findViewById<TextView>(R.id.statBuffer)
        val statDroppedFrames = view.findViewById<TextView>(R.id.statDroppedFrames)
        val statPlaybackRate = view.findViewById<TextView>(R.id.statPlaybackRate)
        val statPlayerState = view.findViewById<TextView>(R.id.statPlayerState)
        val statVolume = view.findViewById<TextView>(R.id.statVolume)
        val btnClose = view.findViewById<View>(R.id.btnCloseStats)
        val statLatencyNote = view.findViewById<TextView>(R.id.statLatencyNote)
        val bitrateSpark = view.findViewById<StatSparkView>(R.id.statBitrateSpark)
        val latencySpark = view.findViewById<StatSparkView>(R.id.statLatencySpark).apply { color = 0xFFFFA41B.toInt() }
        val bufferSpark = view.findViewById<StatSparkView>(R.id.statBufferSpark).apply { color = 0xFF3B9CFF.toInt() }
        val density = activity.resources.displayMetrics.density
        val stateDot = android.graphics.drawable.GradientDrawable().apply {
            shape = android.graphics.drawable.GradientDrawable.OVAL
            setSize((7 * density).toInt(), (7 * density).toInt())
        }
        statPlayerState.setCompoundDrawablesRelativeWithIntrinsicBounds(stateDot, null, null, null)
        
        // Latency is only meaningful for live (not VOD, Clip or DVR).
        val currentPlaybackMode = activity.vodManager.currentPlaybackMode
        val isDvrMode = activity.currentStreamUrl == activity.dvrPlaybackUrl && activity.dvrPlaybackUrl != null
        val isLiveMode = currentPlaybackMode == VodManager.PlaybackMode.LIVE && !isDvrMode
        statLatencyRow.visibility = if (isLiveMode) View.VISIBLE else View.GONE

        val statsHandler = Handler(Looper.getMainLooper())
        var isStatsSheetOpen = true

        fun updateStats() {
            val player = activity.ivsPlayer ?: return
            val quality = player.quality
            val stats = player.statistics
            val statsStr = stats.toString()

            statResolution.text = if (quality.height > 0) "${quality.width}×${quality.height}" else "—"

            fun parseField(key: String): String {
                return Regex("$key=([\\d.]+)").find(statsStr)?.groupValues?.get(1) ?: "0"
            }
            val frameRate = parseField("frameRate")
            val fps = frameRate.toDoubleOrNull()?.let { kotlin.math.round(it).toInt() } ?: 0
            statFps.text = "$fps fps"

            val rawBitrate = parseField("bitRate").toDoubleOrNull() ?: 0.0
            val bitrate = String.format("%.2f Mbps", rawBitrate / 1000000.0)
            statBitrate.text = bitrate
            bitrateSpark.push((rawBitrate / 1000000.0).toFloat())

            // The catch-up manager's estimate also counts lag a stall added (IVS forgets it).
            val latencyMs = activity.liveCatchUpManager.latencyMs.takeIf { it > 0 } ?: player.liveLatency
            val latency = String.format("%.2fs", latencyMs / 1000.0)
            statLatency.text = latency
            val catchingUp = activity.liveCatchUpManager.isCatchingUp
            statLatencyNote.visibility = if (catchingUp) View.VISIBLE else View.GONE
            statLatencyNote.contentDescription = activity.getString(R.string.player_catching_up)
            latencySpark.push(latencyMs.coerceAtLeast(0L) / 1000f)

            val bufferMs = player.bufferedPosition - player.position
            val buffer = String.format("%.2fs", (if (bufferMs > 0) bufferMs else 0L) / 1000.0)
            statBuffer.text = buffer
            bufferSpark.push((if (bufferMs > 0) bufferMs else 0L) / 1000f)

            val decoded = parseField("decodedFrames").toLongOrNull() ?: 0L
            val dropped = parseField("droppedFrames").toLongOrNull() ?: 0L
            val dropPercent = if (decoded > 0) String.format("%.2f%%", (dropped.toDouble() / (decoded + dropped).toDouble()) * 100.0) else "0.00%"
            statDroppedFrames.text = "$dropped / $decoded ($dropPercent)"

            statPlaybackRate.text = String.format(java.util.Locale.US, "%.2f", player.playbackRate).trimEnd('0').trimEnd('.') + "x"

            val state = player.state
            statPlayerState.text = state.name.lowercase().replaceFirstChar { it.uppercase() }
            stateDot.setColor(when (state) {
                Player.State.PLAYING -> 0xFF53FC18.toInt()
                Player.State.BUFFERING -> 0xFFFFA41B.toInt()
                else -> 0xFF8C9099.toInt()
            })

            statVolume.text = "${(player.volume * 100).toInt()}%"
        }

        val statsRunnable = object : Runnable {
            override fun run() {
                if (isStatsSheetOpen) {
                    updateStats()
                    statsHandler.postDelayed(this, 1000L)
                }
            }
        }

        statsHandler.post(statsRunnable)

        btnClose.setOnClickListener {
            bottomSheet.dismiss()
        }

        bottomSheet.setOnDismissListener {
            isStatsSheetOpen = false
            statsHandler.removeCallbacks(statsRunnable)
            activity.activeBottomSheets.remove(bottomSheet)
        }

        activity.activeBottomSheets.add(bottomSheet)
        bottomSheet.show()
    }
}
