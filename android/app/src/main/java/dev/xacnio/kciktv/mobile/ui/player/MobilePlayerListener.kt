package dev.xacnio.kciktv.mobile.ui.player

import android.os.Build
import android.util.Log
import androidx.lifecycle.lifecycleScope
import com.amazonaws.ivs.player.Cue
import com.amazonaws.ivs.player.Player
import com.amazonaws.ivs.player.PlayerException
import com.amazonaws.ivs.player.Quality
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.R
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

class MobilePlayerListener(private val activity: MobilePlayerActivity) : Player.Listener() {

    private val TAG = "MobilePlayerListener"

    override fun onStateChanged(state: Player.State) {
        activity.runOnUiThread {
            when (state) {
                Player.State.PLAYING -> {
                    activity.hideLoading()
                    activity.binding.playPauseButton.setImageResource(R.drawable.ic_pause)
                    activity.startProgressUpdater()
                }
                Player.State.ENDED -> {
                    activity.hideLoading()
                    activity.binding.playPauseButton.setImageResource(R.drawable.ic_play_arrow)
                    
                    val isNormalVodMode = activity.vodManager.currentPlaybackMode != dev.xacnio.kciktv.mobile.ui.player.VodManager.PlaybackMode.LIVE
                    val isDvrMode = activity.currentStreamUrl == activity.dvrPlaybackUrl && activity.dvrPlaybackUrl != null
                    val isVodMode = isNormalVodMode || isDvrMode
                    
                    Log.d(TAG, "Player ENDED - mode: ${activity.vodManager.currentPlaybackMode}, isDvr: $isDvrMode, isVodMode: $isVodMode")
                    
                    if (activity.isReturningToLive) {
                        Log.d(TAG, "Returning to live in progress, ignoring ENDED state")
                    } else if (isVodMode) {
                        if (isDvrMode) {
                            val start = activity.playbackStatusManager.streamCreatedAtMillis
                            val playPos = activity.ivsPlayer?.position ?: 0
                            val now = System.currentTimeMillis()
                            val realLatency = if (start != null) (now - start) - playPos else 0
                            
                            // Near the live edge (<30s): switch to the live manifest, which handles segment waiting better.
                            if (realLatency < 30000) {
                                Log.d(TAG, "DVR Ended near live edge -> Switching to Live Source")
                                activity.liveDvrManager.returnToLive()
                            } else {
                                // Behind live: reload DVR to fetch new segments.
                                Log.d(TAG, "DVR playback ended behind live - reloading to fetch new segments")
                                activity.showLoading()
                                
                                activity.binding.root.postDelayed({
                                    if (activity.isDestroyed || activity.isFinishing) return@postDelayed
                                    
                                    val url = activity.currentStreamUrl
                                    if (url != null) {
                                        try {
                                            activity.ivsPlayer?.load(android.net.Uri.parse(url))
                                            val resumePos = (playPos - 2000).coerceAtLeast(0)
                                            activity.ivsPlayer?.seekTo(resumePos)
                                            activity.ivsPlayer?.play()
                                        } catch (e: Exception) {
                                            Log.e(TAG, "Failed to reload DVR", e)
                                        }
                                    }
                                }, 2000)
                            }
                        } else {
                            Log.d(TAG, "VOD playback ended")
                            activity.showOverlay()
                        }
                    } else {
                        // Stream ended: poll up to 10 times (3s apart), stop on 404, resume if the playlist changes.
                        val streamUrl = activity.currentStreamUrl
                        if (streamUrl != null) {
                            activity.lifecycleScope.launch {
                                var cachedBody: String? = null
                                val maxAttempts = 10

                                for (attempt in 1..maxAttempts) {
                                    val (code, body) = activity.repository.checkStreamStatus(streamUrl)
                                    Log.d(TAG, "Stream Check Attempt $attempt/$maxAttempts -> Status: $code, BodyLength: ${body?.length}")

                                    val channel = activity.currentChannel

                                    if (attempt == 1) {
                                        // Show offline state only once: showOverlay()'s 3s auto-hide matches the
                                        // retry interval, so repeated calls make the offline text flicker.
                                        activity.showOfflineState(null, null, channel?.offlineBannerUrl)
                                        cachedBody = body
                                    } else {
                                        // Playlist changed (and not 404): the stream is back.
                                        if (body != cachedBody && code != -1 && code != 404) {
                                            Log.d(TAG, "Analysis: Playlist content changed -> Restarting Playback")
                                            activity.runOnUiThread {
                                                channel?.let { activity.loadStreamUrl(it) }
                                            }
                                            return@launch
                                        }
                                    }

                                    if (attempt < maxAttempts) {
                                        kotlinx.coroutines.delay(3000L)
                                    }
                                }
                            }
                        }
                    }
                }
                else -> {}
            }
        }
    }

    override fun onError(error: PlayerException) {
        Log.e(TAG, "Player error: ${error.errorMessage} code: ${error.code}")
        activity.runOnUiThread {
            if (error.code == 404 || error.errorMessage.contains("Failed to load playlist", ignoreCase = true) == true) {
                // No technical error; just show the offline state.
                val channel = activity.currentChannel
                activity.showOfflineState(channel?.offlineBannerUrl, null, channel?.getEffectiveOfflineBannerUrl())
            } else {
                activity.showError("Player Error: ${error.errorMessage}")
            }
        }
    }

    override fun onCue(cue: Cue) {}
    override fun onDurationChanged(duration: Long) {}
    override fun onQualityChanged(quality: Quality) {
        activity.runOnUiThread {
            activity.binding.videoQualityBadge.text = if (quality.height <= 0 || activity.playerManager.isAudioOnlyActive) {
                activity.getString(R.string.quality_audio_only)
            } else {
                activity.getString(R.string.video_quality_format, quality.height, quality.framerate.toInt())
            }
            activity.checkAndApplyQualityLimit()
            
            if (activity.isBackgroundAudioEnabled || (Build.VERSION.SDK_INT >= Build.VERSION_CODES.N && activity.isInPictureInPictureMode)) {
                 activity.showNotification()
            }
        }
    }
    
    override fun onRebuffering() {}
    override fun onSeekCompleted(position: Long) {}
    override fun onVideoSizeChanged(width: Int, height: Int) {
        activity.runOnUiThread {
        }
    }
    
    override fun onMetadata(type: String, data: java.nio.ByteBuffer) {
        val dataCopy = data.duplicate()
        activity.lifecycleScope.launch(Dispatchers.Default) {
            try {
                val metadataString = java.nio.charset.StandardCharsets.UTF_8.decode(dataCopy).toString()
                if (metadataString.trim().startsWith("{")) {
                    val json = org.json.JSONObject(metadataString)
                    
                    val streamTime = when {
                        json.has("STREAM-TIME") -> json.optDouble("STREAM-TIME", -1.0)
                        json.has("X-STREAM-TIME") -> json.optDouble("X-STREAM-TIME", -1.0)
                        else -> -1.0
                    }
                    
                    if (streamTime >= 0) {
                        withContext(Dispatchers.Main) {
                            activity.playbackStatusManager.onMetadataTimeReceived(streamTime)
                        }
                    }
                }
            } catch (e: Exception) {
                Log.e(TAG, "Metadata parse error", e)
            }
        }
    }
}
