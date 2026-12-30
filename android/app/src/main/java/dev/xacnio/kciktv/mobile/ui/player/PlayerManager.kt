package dev.xacnio.kciktv.mobile.ui.player

import android.animation.ObjectAnimator
import android.content.Context
import android.media.audiofx.DynamicsProcessing
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.util.Log
import android.view.Surface
import android.view.SurfaceView
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import androidx.constraintlayout.widget.ConstraintLayout
import com.amazonaws.ivs.player.Player
import com.amazonaws.ivs.player.Quality
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.shared.data.prefs.AppPreferences
import dev.xacnio.kciktv.databinding.ActivityMobilePlayerBinding
import java.nio.ByteBuffer
import dev.xacnio.kciktv.shared.data.model.ChannelItem
import androidx.core.net.toUri
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import com.bumptech.glide.Glide
import dev.xacnio.kciktv.shared.data.repository.ChannelRepository
import androidx.lifecycle.LifecycleCoroutineScope
import dev.xacnio.kciktv.mobile.BlerpBottomSheetFragment
import android.net.Uri

class PlayerManager(
    private val activity: MobilePlayerActivity,
    private val binding: ActivityMobilePlayerBinding,
    private val prefs: AppPreferences,
    private val repository: ChannelRepository,
    private val lifecycleScope: LifecycleCoroutineScope
) {
    private val TAG = "PlayerManager"
    private val DEFAULT_OFFLINE_BANNER = "https://kick.com/img/default-channel-banners/offline-banner.webp"
    private val mainHandler = Handler(Looper.getMainLooper())

    var ivsPlayer: Player? = null
    var manualMaxQuality: Quality? = null
    var userSelectedQualityLimit: Quality? = null
    var forcedQualityLimit: String? = null
    var shouldSeekToLiveEdge = false
    var externalListener: Player.Listener? = null
    // DynamicsProcessing is the only audio effect that works with IVS Player.
    private var audioProcessor: DynamicsProcessing? = null
    private var activeSessionId = 0
    
    private var loadStreamJob: Job? = null

    // True from resetPlayer() until PLAYING. Re-attaching the listener replays a stale IDLE from
    // the pause() just before it — this guard stops that from clearing the loading cover early.
    private var isLoadingNewChannel = false
        set(value) {
            if (field == value) return
            field = value
            // Opening counts as active for PiP: let the system's auto-enter follow it.
            activity.updatePiPUi()
        }

    /** A channel is being opened: its stream asked for, not playing yet. */
    val isOpening: Boolean get() = isLoadingNewChannel

    private var bufferingSpinnerAnimator: android.animation.ValueAnimator? = null
    private var bufferingMark: BufferingMark? = null

    fun startBufferingSpinner() {
        if (bufferingSpinnerAnimator != null) return
        val logo = binding.bufferingLogo
        val mark = bufferingMark ?: BufferingMark(activity).also { bufferingMark = it }
        if (logo.drawable !== mark) {
            androidx.core.widget.ImageViewCompat.setImageTintList(logo, null)
            logo.setImageDrawable(mark)
        }
        logo.visibility = View.VISIBLE
        logo.animate().cancel()
        logo.alpha = 0f
        logo.scaleX = 0.9f
        logo.scaleY = 0.9f
        logo.animate().alpha(1f).scaleX(1f).scaleY(1f).setDuration(220L)
            .setInterpolator(android.view.animation.PathInterpolator(0.2f, 0f, 0f, 1f)).start()
        bufferingSpinnerAnimator = android.animation.ValueAnimator.ofFloat(0f, 1f).apply {
            duration = 1400L
            repeatCount = android.animation.ValueAnimator.INFINITE
            interpolator = android.view.animation.LinearInterpolator()
            addUpdateListener { mark.phase = it.animatedValue as Float }
            start()
        }
    }

    fun stopBufferingSpinner() {
        bufferingSpinnerAnimator?.cancel()
        bufferingSpinnerAnimator = null
        binding.bufferingLogo.animate().cancel()
        binding.bufferingLogo.visibility = View.GONE
        binding.bufferingLogo.alpha = 1f
        binding.bufferingLogo.scaleX = 1f
        binding.bufferingLogo.scaleY = 1f
    }

    private val playerListener = object : Player.Listener() {
        override fun onStateChanged(state: Player.State) {
            activity.runOnUiThread {
                when (state) {
                    Player.State.PLAYING -> {
                        isLoadingNewChannel = false
                        activity.hideLoading()
                        // A picture flown in from where the player was opened fades into this one.
                        PlayerTransition.onPlaying()
                        stopBufferingSpinner()
                        activity.isErrorStateActive = false
                        // Audio-only keeps the player view hidden behind the placeholder — don't
                        // let a PLAYING transition (rebuffer recovery, resume, etc.) undo that.
                        if (!isAudioOnlyActive) binding.playerView.visibility = View.VISIBLE
                        binding.offlineBanner.visibility = View.GONE
                        binding.errorOverlay.visibility = View.GONE
                        binding.errorDetailsButton.visibility = View.GONE
                        binding.playPauseButton.setImageResource(R.drawable.ic_pause)

                        activity.window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)

                        // Cap display refresh to the stream fps (released in mini-player); onQualityChanged re-applies once fps is known.
                        applyPlaybackRefreshForCurrentState()

                        checkAndApplyQualityLimit()
                        // The resetPlayer() pin was by quality name before the manifest loaded; re-pin now that qualities are known.
                        reapplyAudioOnlyIfNeeded()

                        activity.playbackNotificationManager.setBackgroundAudioEnabled(true)
                        activity.updateMediaSessionState()

                        if (!CustomEqDialogManager(activity, prefs).allEqSettingsFlat() || prefs.noiseReductionLevel > 0) {
                            updateAudioProcessing()
                        }

                        if (shouldSeekToLiveEdge) {
                            ivsPlayer?.let { player ->
                                val duration = player.duration
                                if (duration > 0) {
                                    val targetPosition = (duration - 10000).coerceAtLeast(0)
                                    Log.d(TAG, "Seeking to 10s before live edge: $targetPosition ms")
                                    player.seekTo(targetPosition)
                                    shouldSeekToLiveEdge = false

                                    mainHandler.postDelayed({
                                        activity.updateSeekBarProgress()
                                    }, 200)
                                }
                            }
                        }
                    }
                    Player.State.BUFFERING -> {
                        hideInternalSpinners(binding.playerView)
                        binding.playerView.visibility = View.VISIBLE
                        binding.loadingIndicator.visibility = View.GONE
                        // loadingOverlay is owned by showLoading()/hideLoading(); clearing it here would expose the previous channel's last frame.
                        startBufferingSpinner()
                    }
                    Player.State.IDLE -> {
                        // Ignore a stale IDLE replayed by re-attaching the listener in resetPlayer().
                        if (!isLoadingNewChannel) {
                            activity.hideLoading()
                            stopBufferingSpinner()
                        }
                        binding.playPauseButton.setImageResource(R.drawable.ic_play_arrow)
                        activity.window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
                        // Clear the frame-rate hint so the UI gets its normal (higher) refresh rate back.
                        applyDisplayFrameRate(0f)
                    }
                    Player.State.ENDED -> {
                        activity.hideLoading()
                        stopBufferingSpinner()
                        binding.playPauseButton.setImageResource(R.drawable.ic_play_arrow)
                        applyDisplayFrameRate(0f)
                    }
                    else -> {}
                }
                
                // Update PIP params so setAutoEnterEnabled reflects current state
                activity.updatePiPUi()
            }
        }

        override fun onError(exception: com.amazonaws.ivs.player.PlayerException) {
            activity.runOnUiThread {
                isLoadingNewChannel = false
                Log.e(TAG, "Player Error: ${exception.message} (${exception.code})")

                // Anonymous: error code only.
                activity.analytics.logError("player_error_${exception.code}")

                if (exception.code == 404 || exception.message?.contains("Failed to load playlist", ignoreCase = true) == true) {
                    val channel = activity.currentChannel
                    showOfflineState(channel?.offlineBannerUrl, null, channel?.getEffectiveOfflineBannerUrl())
                } else {
                    val fullMessage = activity.getString(R.string.error_format, exception.message)
                    binding.errorOverlay.visibility = View.VISIBLE
                    binding.errorText.text = fullMessage
                    binding.retryButton.visibility = View.VISIBLE
                    binding.loadingIndicator.visibility = View.GONE
                    binding.playerView.visibility = View.INVISIBLE
                    activity.window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)

                    // errorText is capped at 2 lines — offer the full message via a dialog instead.
                    binding.errorDetailsButton.visibility = View.VISIBLE
                    binding.errorDetailsButton.setOnClickListener {
                        androidx.appcompat.app.AlertDialog.Builder(activity)
                            .setTitle(R.string.error_view_details)
                            .setMessage(fullMessage)
                            .setPositiveButton(android.R.string.ok, null)
                            .show()
                    }
                }
            }
        }

        override fun onQualityChanged(quality: Quality) {
            activity.runOnUiThread {
                // Re-apply the refresh cap for the new fps; it stays released in mini-player mode.
                if (ivsPlayer?.state == Player.State.PLAYING || ivsPlayer?.state == Player.State.BUFFERING) {
                    applyPlaybackRefreshForCurrentState()
                }
            }
        }
        override fun onCue(cue: com.amazonaws.ivs.player.Cue) {}
        override fun onDurationChanged(duration: Long) {}
        override fun onMetadata(type: String, data: ByteBuffer) {}
        override fun onRebuffering() {}
        override fun onSeekCompleted(position: Long) {}
        override fun onVideoSizeChanged(width: Int, height: Int) {
            if (width <= 0 || height <= 0) return
            activity.runOnUiThread {
                activity.fullscreenToggleManager.updateVideoSize(width, height)
                
                // Auto-enter theatre mode for portrait streams, once per session.
                if (!activity.fullscreenToggleManager.hasAutoEnteredTheatreMode) {
                    val isPortrait = height > width
                    if (isPortrait && !activity.fullscreenToggleManager.isTheatreMode) {
                         activity.fullscreenToggleManager.hasAutoEnteredTheatreMode = true
                         activity.fullscreenToggleManager.enterTheatreMode()
                    }
                }
            }
        }
    }

    fun setupPlayer() {
        binding.playerView.controlsEnabled = false
        resetPlayer()
    }

    /** Finds the IVS PlayerView's inner SurfaceView surface for the frame-rate hint (API 31+). */
    private fun findPlayerSurface(view: View): Surface? {
        if (view is SurfaceView) {
            val s = view.holder?.surface
            if (s?.isValid == true) return s
        }
        if (view is ViewGroup) {
            for (i in 0 until view.childCount) {
                findPlayerSurface(view.getChildAt(i))?.let { return it }
            }
        }
        return null
    }

    /** In mini-player mode the home feed is on screen, so the panel should run at its full rate. */
    fun releasePlaybackRefreshCap() = applyDisplayFrameRate(0f)

    fun reapplyPlaybackRefreshCap() {
        val state = ivsPlayer?.state
        if (state == Player.State.PLAYING || state == Player.State.BUFFERING) {
            applyPlaybackRefreshForCurrentState()
        }
    }

    /** Released in mini-player mode (home feed on screen), otherwise capped to the stream's frame rate. */
    private fun applyPlaybackRefreshForCurrentState() {
        val mini = try { activity.miniPlayerManager.isMiniPlayerMode } catch (e: Exception) { false }
        applyDisplayFrameRate(if (mini) 0f else refreshRateForFps(ivsPlayer?.quality?.framerate ?: 0f))
    }

    /** Never caps below the content rate: 60 fps shown at 30 Hz judders. */
    private fun refreshRateForFps(fps: Float): Float = when {
        fps >= 50f -> 60f
        fps >= 1f -> if (prefs.lowBatteryModeEnabled && prefs.batterySaverLimitQuality) 30f else 60f
        else -> 60f
    }

    private fun applyDisplayFrameRate(rate: Float) {
        // 1) Surface-level hint (API 31+): tells the compositor the video's content rate so a
        // 120 Hz panel can seamlessly drop to a matching mode. ONLY_IF_SEAMLESS avoids a black
        // flicker, but is silently ignored by panels that can't switch seamlessly.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            try {
                findPlayerSurface(binding.playerView)?.setFrameRate(
                    rate,
                    Surface.FRAME_RATE_COMPATIBILITY_DEFAULT,
                    Surface.CHANGE_FRAME_RATE_ONLY_IF_SEAMLESS
                )
            } catch (e: Exception) {
                Log.w(TAG, "setFrameRate hint failed: ${e.message}")
            }
        }

        // 2) Window-level cap: many adaptive displays (e.g. Samsung 120 Hz) ignore the surface hint,
        // so pin the window to a real display mode at ~rate Hz.
        applyWindowRefreshCap(rate)
    }

    /** Pins (rate > 0) or releases the window to the closest display mode not above [rate] at the current resolution. */
    private fun applyWindowRefreshCap(rate: Float) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.M) return
        try {
            val window = activity.window
            val lp = window.attributes
            if (rate <= 0f) {
                if (lp.preferredDisplayModeId == 0 && lp.preferredRefreshRate == 0f) return
                lp.preferredDisplayModeId = 0
                lp.preferredRefreshRate = 0f
                window.attributes = lp
                return
            }
            val display = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) activity.display
                else @Suppress("DEPRECATION") activity.windowManager.defaultDisplay
            val current = display?.mode
            val modes = display?.supportedModes
            var modeId = 0
            if (current != null && modes != null) {
                val sameRes = modes.filter {
                    it.physicalWidth == current.physicalWidth &&
                        it.physicalHeight == current.physicalHeight
                }
                val target = sameRes.filter { it.refreshRate <= rate + 1f }
                    .maxByOrNull { it.refreshRate }
                    ?: sameRes.minByOrNull { it.refreshRate }
                modeId = target?.modeId ?: 0
            }
            if (lp.preferredDisplayModeId == modeId && lp.preferredRefreshRate == rate) return
            lp.preferredDisplayModeId = modeId
            lp.preferredRefreshRate = rate
            window.attributes = lp
        } catch (e: Exception) {
            Log.w(TAG, "applyWindowRefreshCap failed: ${e.message}")
        }
    }

    fun resetPlayer() {
        try {
            forcedQualityLimit = null
            manualMaxQuality = null
            isLoadingNewChannel = true

            // Listener removal below means the IDLE callback won't clear the refresh-rate hint, so drop it here.
            applyDisplayFrameRate(0f)

            ivsPlayer?.removeListener(playerListener)
            ivsPlayer?.pause()

            // Safe access - may not be initialized during onCreate
            activity.isBackgroundAudioEnabled = false
            androidx.core.app.NotificationManagerCompat.from(activity).cancel(101)

            // Detach + re-add PlayerView on every reset — the old decoder keeps compositing to its
            // Surface until something actually tears it down, which View.GONE alone doesn't do.
            (binding.playerView.parent as? ViewGroup)?.removeView(binding.playerView)
            binding.videoContainer.addView(binding.playerView, 0)
            binding.playerView.visibility = View.INVISIBLE
            binding.errorOverlay.visibility = View.GONE
            binding.errorDetailsButton.visibility = View.GONE
            binding.offlineBanner.visibility = View.GONE
            binding.retryButton.visibility = View.GONE
            activity.isErrorStateActive = false

            ivsPlayer = binding.playerView.player
            binding.playerView.controlsEnabled = false

            // Audio-only has no video track, so ABR capping can't reach it: always hard-pin it, even with Dynamic Quality.
            // The manifest isn't loaded yet; reapplyAudioOnlyIfNeeded() fixes the pin on PLAYING.
            val userLimit = userSelectedQualityLimit
            val isAutoDesired = when {
                isAudioOnlyActive -> false
                userLimit == null -> true
                else -> prefs.dynamicQualityEnabled
            }
            ivsPlayer?.isAutoQualityMode = isAutoDesired

            userLimit?.let { if (!isAutoDesired) ivsPlayer?.quality = it }
            updateAudioOnlyVisual(isAudioOnlyActive)

            // Default buffer strategy: Low Latency for Live, High Buffer for VOD/Clip/DVR
            val isLiveMode = activity.vodManager.currentPlaybackMode == dev.xacnio.kciktv.mobile.ui.player.VodManager.PlaybackMode.LIVE && activity.dvrPlaybackUrl == null
            ivsPlayer?.setRebufferToLive(isLiveMode)
            // Low-latency mode keeps live playback closer to wall-clock (feed previews use it too).
            if (isLiveMode) ivsPlayer?.setLiveLowLatencyEnabled(true)
            ivsPlayer?.setLooping(false)
            
            if (!isLiveMode) {
                Log.d(TAG, "High buffer mode enabled (VOD/DVR/Clip)")
            }
            ivsPlayer?.playbackRate = 1.0f
            ivsPlayer?.addListener(playerListener)
            externalListener?.let { ivsPlayer?.addListener(it) }
            
            ivsPlayer?.addListener(object : Player.Listener() {
                override fun onStateChanged(state: Player.State) {
                     if (state == Player.State.PLAYING) {
                         binding.root.postDelayed({ updateAudioProcessing() }, 500)
                         activity.liveDvrManager.onPlayerPlaying()
                         
                         activity.playbackControlManager.startProgressUpdater()
                     }
                }
                override fun onCue(cue: com.amazonaws.ivs.player.Cue) {}
                override fun onDurationChanged(duration: Long) {}
                override fun onError(exception: com.amazonaws.ivs.player.PlayerException) {}
                override fun onMetadata(type: String, data: ByteBuffer) {}
                override fun onQualityChanged(quality: Quality) {}
                override fun onRebuffering() {}
                override fun onSeekCompleted(position: Long) {}
                override fun onVideoSizeChanged(width: Int, height: Int) {}
            })

            checkAndApplyQualityLimit()
            hideInternalSpinners(binding.playerView)
        } catch (e: Exception) {
            Log.e(TAG, "Error resetting player", e)
        }
    }

    fun checkAndApplyQualityLimit() {
         val forced = forcedQualityLimit
         val mobileLimitPref = prefs.mobileQualityLimit

         val systemLimitHeight = when {
             forced != null -> forced.replace("p", "").toIntOrNull()
             isUsingMobileData() && mobileLimitPref != "none" -> mobileLimitPref.replace("p", "").toIntOrNull()
             else -> null
         }

         // Battery saver caps to 720p regardless of network — even on WiFi a 1080p60
         // stream pulls ~5-8 Mbps, while 720p halves that and drops decode CPU notably.
         val batterySaverCap = if (prefs.lowBatteryModeEnabled && prefs.batterySaverLimitQuality) 720 else null

         val userLimitHeight = userSelectedQualityLimit?.height
         val combinedSystemLimit = when {
             systemLimitHeight != null && batterySaverCap != null -> Math.min(systemLimitHeight, batterySaverCap)
             systemLimitHeight != null -> systemLimitHeight
             batterySaverCap != null -> batterySaverCap
             else -> null
         }
         val effectiveLimitHeight = when {
             combinedSystemLimit != null && userLimitHeight != null -> Math.min(combinedSystemLimit, userLimitHeight)
             combinedSystemLimit != null -> combinedSystemLimit
             userLimitHeight != null -> userLimitHeight
             else -> null
         }

         if (effectiveLimitHeight == null) {
             manualMaxQuality = null
             ivsPlayer?.setAutoMaxQuality(null)
             return
         }

         val availableQualities = ivsPlayer?.qualities ?: return
         availableQualities
             .filter { 
                 // Compare the short edge so portrait (360x640) counts as 360p.
                 val shortEdge = Math.min(it.width, it.height)
                 shortEdge <= effectiveLimitHeight 
             }
             .maxByOrNull { it.height }
             ?.let { targetQuality ->
                 if (targetQuality != manualMaxQuality || (ivsPlayer?.quality?.height ?: 0) > effectiveLimitHeight) {
                      manualMaxQuality = targetQuality
                      ivsPlayer?.setAutoMaxQuality(targetQuality)
                      // Skip while audio-only: auto mode can't reach a video-less rendition, and the playing quality
                      // lags a fresh pin by up to a segment, so this would bounce the pin back to auto.
                      if (!isAudioOnlyActive && ivsPlayer?.isAutoQualityMode == false && (ivsPlayer?.quality?.height ?: 0) > effectiveLimitHeight) {
                           ivsPlayer?.isAutoQualityMode = true
                      }
                 }
             }
    }

    /** Audio-only has no video, so the surface is hidden behind an avatar placeholder instead of a frozen frame. */
    private var audioOnlyShrunk = false
    var isAudioOnlyActive = false
        private set

    /** Not every manifest has an "audio_only" rendition; then use the tier above the lowest, since Kick's audio bitrate
     *  scales with video (160p ~51 kbps, 360p ~65 kbps, 480p ~163 kbps) and the lowest tier sounds degraded. */
    fun resolveAudioOnlyQuality(): Quality? {
        val qualities = ivsPlayer?.qualities ?: return null
        qualities.firstOrNull { it.height <= 0 }?.let { return it }
        val realQualities = qualities.filter { it.height > 0 }.sortedBy { it.height }
        return realQualities.getOrNull(1) ?: realQualities.firstOrNull()
    }

    /** The pre-manifest pin from resetPlayer() is by quality name and may not exist on this channel (IVS then picks
     *  its own, often the lowest tier); re-pin to [resolveAudioOnlyQuality] once qualities are known. */
    fun reapplyAudioOnlyIfNeeded() {
        if (!isAudioOnlyActive) return
        val resolved = resolveAudioOnlyQuality() ?: return
        if (ivsPlayer?.quality?.name != resolved.name) {
            ivsPlayer?.isAutoQualityMode = false
            ivsPlayer?.quality = resolved
            userSelectedQualityLimit = resolved
        }
    }

    fun updateAudioOnlyVisual(active: Boolean) {
        isAudioOnlyActive = active
        binding.playerView.visibility = if (active) View.INVISIBLE else View.VISIBLE
        binding.audioOnlyPlaceholder.visibility = if (active) View.VISIBLE else View.GONE
        if (active) {
            Glide.with(activity)
                .load(activity.currentChannel?.getEffectiveProfilePicUrl())
                .circleCrop()
                .into(binding.audioOnlyAvatar)
        }

        // Shrink to a strip so chat gets the space, only in the default layout: fullscreen/theatre/mini/PiP own this sizing.
        val inDefaultLayout = !activity.fullscreenManager.isFullscreen &&
            !activity.fullscreenToggleManager.isTheatreMode &&
            !activity.miniPlayerManager.isMiniPlayerMode &&
            !activity.isInPictureInPictureMode
        val params = binding.videoContainer.layoutParams as? ConstraintLayout.LayoutParams
        if (active && inDefaultLayout) {
            if (params != null) {
                params.dimensionRatio = "16:5"
                binding.videoContainer.layoutParams = params
                audioOnlyShrunk = true
            }
        } else if (audioOnlyShrunk) {
            if (params != null) {
                params.dimensionRatio = "16:9"
                binding.videoContainer.layoutParams = params
            }
            audioOnlyShrunk = false
        }
    }

    fun updateAudioProcessing() {
        // Installs the ART hook that taps IVS's decoded PCM; idempotent and independent of API level.
        AudioNrTap.setPreset(prefs.noiseReductionLevel)
        if (prefs.noiseReductionLevel > 0) {
            AudioNrTap.install()
            ivsPlayer?.let { AudioNrTap.logFormat(it) }
        }

        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.P) {
            return
        }

        val sessionId = ivsPlayer?.audioSessionId ?: 0
        if (sessionId == 0) {
            Log.w(TAG, "Cannot update audio processing: audioSessionId is 0")
            return
        }

        // Flat EQ: release the processor. Noise reduction runs in RNNoise, independent of DynamicsProcessing.
        if (CustomEqDialogManager(activity, prefs).allEqSettingsFlat()) {
            if (audioProcessor != null) {
                try {
                    audioProcessor?.enabled = false
                    audioProcessor?.release()
                } catch (e: Exception) {
                    Log.e(TAG, "Audio flat-release failed", e)
                }
                audioProcessor = null
                activeSessionId = 0
            }
            return
        }

        // Only release effects when Session ID changed (new player instance)
        val needsReinit = activeSessionId != sessionId

        if (needsReinit) {
            Log.d(TAG, "Releasing audio effects: needsReinit=$needsReinit")
            try {
                audioProcessor?.enabled = false
                audioProcessor?.release()
                audioProcessor = null
            } catch (e: Exception) {
                Log.e(TAG, "Audio Cleanup Failed", e)
            }
            activeSessionId = sessionId
        }
        
        try {
            if (audioProcessor == null) {
                // PreEq = custom EQ (5 bands), MBC (4 bands) kept neutral, limiter for safety.
                val config = DynamicsProcessing.Config.Builder(
                    DynamicsProcessing.VARIANT_FAVOR_FREQUENCY_RESOLUTION,
                    1, true, 5, true, 4, false, 0, true
                ).build()
                audioProcessor = DynamicsProcessing(10000, sessionId, config)
                audioProcessor?.enabled = true
                Log.d(TAG, "DynamicsProcessing created for session $sessionId")
            }
            
            audioProcessor?.let { processor ->
                if (!processor.enabled) processor.enabled = true
                
                val limiter = DynamicsProcessing.Limiter(true, true, 0, 1f, 50f, 10f, -0.1f, 0f)
                processor.setLimiterAllChannelsTo(limiter)
                processor.setInputGainAllChannelsTo(prefs.eqPreAmpGain)
                
                val eq = DynamicsProcessing.Eq(true, true, 5)
                eq.getBand(0).apply { cutoffFrequency = 60f; gain = prefs.eqBassGain }
                eq.getBand(1).apply { cutoffFrequency = 230f; gain = prefs.eqLowMidGain }
                eq.getBand(2).apply { cutoffFrequency = 910f; gain = prefs.eqMidGain }
                eq.getBand(3).apply { cutoffFrequency = 4000f; gain = prefs.eqHighMidGain }
                eq.getBand(4).apply { cutoffFrequency = 14000f; gain = prefs.eqTrebleGain }
                processor.setPreEqAllChannelsTo(eq)

                applyNoiseReduction(processor)

                Log.d(TAG, "EQ updated: PreAmp=${prefs.eqPreAmpGain}, Bass=${prefs.eqBassGain}, LowMid=${prefs.eqLowMidGain}, Mid=${prefs.eqMidGain}, HighMid=${prefs.eqHighMidGain}, Treble=${prefs.eqTrebleGain}, NR=${prefs.noiseReductionLevel}")
            }
        } catch (e: Exception) {
            Log.e(TAG, "Audio Init Failed", e)
        }
    }

    /** Keeps the 4-band MBC stage neutral: RNNoise (AudioNrTap) does noise reduction, so this must not double-gate. */
    private fun applyNoiseReduction(processor: DynamicsProcessing) {
        val cutoffs = floatArrayOf(150f, 1000f, 4000f, 20000f)
        for (i in cutoffs.indices) {
            val band = DynamicsProcessing.MbcBand(
                true, cutoffs[i], 5f, 120f, 1f, 0f, 0f, -100f, 1f, 0f, 0f
            )
            processor.setMbcBandAllChannelsTo(i, band)
        }
    }

    private fun isUsingMobileData(): Boolean {
        return try {
            val cm = activity.getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager
            val activeNetwork = cm.activeNetwork ?: return false
            val caps = cm.getNetworkCapabilities(activeNetwork) ?: return false
            caps.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR)
        } catch (e: Exception) {
            false
        }
    }

    fun cancelLoadingOperations() {
        loadStreamJob?.cancel()
        loadStreamJob = null
    }
    
    fun loadStreamUrl(channel: ChannelItem) {
        cancelLoadingOperations()
        
        activity.isErrorStateActive = false
        resetPlayer()
        activity.vodManager.currentPlaybackMode = dev.xacnio.kciktv.mobile.ui.player.VodManager.PlaybackMode.LIVE
        activity.dvrPlaybackUrl = null
        
        loadStreamJob = lifecycleScope.launch {
            activity.currentBlerpUrl = null
            activity.currentBlerpOwnerId = null
            activity.currentBlerpPointsDisabled = false
            activity.currentBlerpStandardMs = null
            activity.updateBlerpManualRewardHint(false)
            activity.stopBlerpEarnTicker()
            activity.blerpCleanupHandler.removeCallbacks(activity.blerpCleanupRunnable)
            activity.cachedBlerpFragment?.let { if (it.isAdded) it.dismissAllowingStateLoss() }
            activity.cachedBlerpFragment = null
            activity.runOnUiThread {
                binding.blerpButtonContainer.visibility = View.GONE
                binding.blerpPointsBadge.visibility = View.GONE
            }

            // Own child coroutine, so this non-essential Blerp lookup can't delay the playback URL fetch below.
            launch {
                repository.getBlerpInfo(channel.slug, prefs.savedBlerpCookies).onSuccess { blerpInfo ->
                    if (blerpInfo != null) {
                        activity.currentBlerpUrl = blerpInfo.url
                        activity.currentBlerpOwnerId = blerpInfo.channelOwnerId
                        activity.currentBlerpPointsDisabled = blerpInfo.channelPointsDisabled
                        activity.currentBlerpStandardMs = blerpInfo.standardMs
                        activity.runOnUiThread { binding.blerpButtonContainer.visibility = if (prefs.blerpEnabled) View.VISIBLE else View.GONE }
                        activity.updateBlerpPointsBadge(blerpInfo.points)
                        activity.updateBlerpManualRewardHint(blerpInfo.showManualButton)

                        blerpInfo.channelOwnerId?.let { activity.startBlerpEarnTicker(it) }
                    }
                }
            }

            var apiPlaybackUrl: String? = null
            try {
                repository.getChannelDetails(channel.slug).onSuccess { details ->
                    val isLive = details.livestream?.isLive == true
                    apiPlaybackUrl = details.playbackUrl
                    
                    val lsId = details.livestream?.id
                    if (lsId != null) {
                        try {
                            val videos = repository.getChannelVideos(channel.slug).getOrNull()
                            val matched = videos?.find { it.id == lsId }
                            Log.d(TAG, "Rewind matched video: ${matched?.uuid} (lsId: $lsId)")
                            val dvrUuid = matched?.video?.uuid ?: matched?.uuid
                            // The video list returns no source; resolve the DVR archive from the id.
                            activity.dvrPlaybackUrl = matched?.source?.takeIf { it.isNotBlank() }
                                ?: dvrUuid?.let { repository.getVideoPlaybackUrl(it, preferDvr = true).getOrNull() }
                            activity.dvrVideoUuid = dvrUuid
                            if (activity.dvrPlaybackUrl != null) {
                                activity.runOnUiThread {
                                    activity.playbackControlManager.updateSeekBarProgress()
                                }
                            }
                        } catch (e: Exception) {
                            Log.e(TAG, "Rewind check failed", e)
                        }
                    }
                    
                    activity.runOnUiThread {
                        activity.isSubscriptionEnabled = details.subscriptionEnabled == true
                        details.livestream?.startTime?.let { startTimeStr ->
                            try {
                                val sdf = java.text.SimpleDateFormat("yyyy-MM-dd HH:mm:ss", java.util.Locale.US).apply { timeZone = java.util.TimeZone.getTimeZone("UTC") }
                                sdf.parse(startTimeStr)?.time?.let { startTime ->
                                    activity.playbackStatusManager.streamCreatedAtMillis = startTime
                                    activity.playbackStatusManager.startUptimeUpdater()
                                    binding.streamTimeBadge.visibility = View.VISIBLE
                                    binding.uptimeDivider.visibility = View.VISIBLE
                                }
                            } catch (e: Exception) { Log.e(TAG, "Error parsing start time", e) }
                        }
                        
                        details.livestream?.id?.let { lsIdValue ->
                            if (activity.currentLivestreamId != lsIdValue) {
                                activity.currentLivestreamId = lsIdValue
                                activity.viewerCountHandler.removeCallbacks(activity.viewerCountRunnable)
                                activity.viewerCountHandler.post(activity.viewerCountRunnable)
                            }
                        }
                        
                        val tagsList = mutableListOf<String>()
                        details.livestream?.langIso?.let { lang ->
                            val loc = activity.getLocalizedLanguageName(lang)
                            if (loc.isNotEmpty()) tagsList.add(loc)
                        }
                        details.livestream?.tags?.take(4)?.let { tagsList.addAll(it) }
                        // Marquee posts frames every ~50ms even when hidden, so only start it while the overlay is visible.
                        val overlayVisible = binding.videoOverlay.visibility == View.VISIBLE
                        if (tagsList.isNotEmpty()) {
                            binding.infoTagsText.text = tagsList.joinToString(" • ")
                            binding.infoTagsText.isSelected = overlayVisible
                        }

                        details.livestream?.sessionTitle?.let {
                            if (it.isNotEmpty()) {
                                binding.infoStreamTitle.text = it
                                binding.infoStreamTitle.isSelected = overlayVisible
                            }
                        }
                    }

                    if (!isLive) {
                        showOfflineState(details.offlineBannerImage?.url, details.offlineBannerImage?.src, channel.offlineBannerUrl, details.offlineBannerImage?.srcset)
                    }
                }
            } catch (e: Exception) { Log.e(TAG, "Error fetching details", e) }

            try {
                val url = apiPlaybackUrl ?: repository.getStreamUrl(channel.slug).getOrNull() ?: channel.getStreamUrl()
                if (url == null) {
                    activity.runOnUiThread {
                        if (dev.xacnio.kciktv.shared.data.mock.MockConfig.enabled) {
                            showMockImageState(channel.thumbnailUrl ?: channel.offlineBannerUrl)
                        } else {
                            showOfflineState(channel.offlineBannerUrl, null, channel.getEffectiveOfflineBannerUrl())
                        }
                    }
                } else {
                    activity.runOnUiThread {
                        activity.currentStreamUrl = url
                        ivsPlayer?.load(url.toUri())
                        ivsPlayer?.play()
                    }
                }
            } catch (e: Exception) { Log.e(TAG, "Error loading stream", e) }
        }
    }

    private fun showMockImageState(imageUrl: String?) {
        activity.hideLoading()
        val url = imageUrl ?: "https://picsum.photos/1280/720"
        binding.offlineBanner.visibility = View.VISIBLE
        Glide.with(activity).load(url).into(binding.offlineBanner)
        binding.playerView.visibility = View.GONE
        ivsPlayer?.pause()
    }

    fun showOfflineState(bannerUrl: String?, bannerSrc: String?, defaultBannerUrl: String?, bannerSrcset: String? = null) {
        activity.runOnUiThread {
            isLoadingNewChannel = false
            activity.hideLoading()
            activity.isErrorStateActive = true
            activity.playbackStatusManager.stopUptimeUpdater()
            activity.playbackStatusManager.streamCreatedAtMillis = null
            binding.streamTimeBadge.visibility = View.GONE
            binding.uptimeDivider.visibility = View.GONE
            binding.errorText.text = activity.getString(R.string.stream_offline)
            activity.showOverlay()
            
            var finalBanner = bannerUrl ?: bannerSrc
            if (!bannerSrcset.isNullOrEmpty()) {
                try {
                    val sources = bannerSrcset.split(",")
                    if (sources.isNotEmpty()) {
                        val lastSource = sources.last().trim()
                        val url = lastSource.split(" ").firstOrNull()
                        if (!url.isNullOrEmpty()) finalBanner = url
                    }
                } catch (e: Exception) { Log.e(TAG, "Error parsing srcset", e) }
            }
            
            binding.errorDetailsButton.visibility = View.GONE
            binding.offlineBanner.visibility = View.VISIBLE
            binding.playerView.visibility = View.GONE
            ivsPlayer?.pause()

            val known = finalBanner ?: defaultBannerUrl?.takeIf { it != DEFAULT_OFFLINE_BANNER }
            val slug = activity.currentChannel?.slug
            if (known != null || slug == null) {
                Glide.with(activity).load(known ?: DEFAULT_OFFLINE_BANNER).into(binding.offlineBanner)
                return@runOnUiThread
            }
            // A stream that ends while watched: the channel came from a list that carries no
            // offline banner. Ask for the channel's own before falling back to Kick's default.
            offlineBannerBySlug[slug]?.let {
                Glide.with(activity).load(it).into(binding.offlineBanner)
                return@runOnUiThread
            }
            Glide.with(activity).clear(binding.offlineBanner)
            binding.offlineBanner.setImageDrawable(null)
            lifecycleScope.launch {
                val d = activity.repository.getChannelDetails(slug).getOrNull()
                val url = d?.offlineBannerImage?.let { ChannelItem.getBestImageUrl(it.src, it.srcset) ?: it.url }
                    ?: DEFAULT_OFFLINE_BANNER
                offlineBannerBySlug[slug] = url
                // Still this channel, still offline.
                if (activity.currentChannel?.slug != slug || !activity.isErrorStateActive) return@launch
                Glide.with(activity).load(url)
                    .transition(com.bumptech.glide.load.resource.drawable.DrawableTransitionOptions.withCrossFade(250))
                    .into(binding.offlineBanner)
            }
        }
    }

    /** Channel offline banners already asked for (slug to URL), so a stream ending twice asks once. */
    private val offlineBannerBySlug = HashMap<String, String>()

    private fun hideInternalSpinners(view: View) {
        if (view is android.widget.ProgressBar) {
            view.visibility = View.GONE
        } else if (view is android.view.ViewGroup) {
            for (i in 0 until view.childCount) {
                hideInternalSpinners(view.getChildAt(i))
            }
        }
    }
}
