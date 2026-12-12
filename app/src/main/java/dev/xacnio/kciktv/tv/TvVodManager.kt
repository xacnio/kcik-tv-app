/**
 * File: TvVodManager.kt
 *
 * Description: Manages Android TV VOD playback, resume progress, seeking, and playback speed.
 *
 */
package dev.xacnio.kciktv.tv

import android.net.Uri
import android.util.Log
import android.widget.Toast
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.lifecycleScope
import com.amazonaws.ivs.player.Player
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.shared.data.model.ChannelItem
import dev.xacnio.kciktv.shared.data.model.ChannelVideo
import dev.xacnio.kciktv.shared.data.model.ListChannelVideo
import dev.xacnio.kciktv.shared.data.prefs.AppPreferences
import dev.xacnio.kciktv.shared.data.repository.ChannelRepository
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.util.Locale
import java.util.concurrent.atomic.AtomicInteger

class TvVodManager(
    private val activity: PlayerActivity,
    private val repository: ChannelRepository
) : DefaultLifecycleObserver {

    companion object {
        private const val TAG = "TvVodManager"
        val SUPPORTED_SPEEDS = listOf(0.5f, 0.75f, 1.0f, 1.25f, 1.5f, 2.0f)

        fun formatDurationMs(ms: Long): String {
            val clampedSec = ms.coerceAtLeast(0L) / 1000L
            val h = clampedSec / 3600L
            val m = (clampedSec % 3600L) / 60L
            val s = clampedSec % 60L
            return if (h > 0L) {
                String.format(Locale.US, "%d:%02d:%02d", h, m, s)
            } else {
                String.format(Locale.US, "%02d:%02d", m, s)
            }
        }
    }

    init {
        activity.lifecycle.addObserver(this)
    }

    var isVodMode: Boolean = false
        private set

    var currentVideo: ChannelVideo? = null
        private set

    var currentChannel: ChannelItem? = null
        private set

    var playbackSpeed: Float = 1.0f
        private set

    private var pendingInitialSeekMs: Long = 0L
    private val loadGeneration = AtomicInteger(0)
    private var vodLoadJob: Job? = null

    override fun onDestroy(owner: LifecycleOwner) {
        stopVodPlayback(restoreLiveFlags = false)
        super.onDestroy(owner)
    }

    fun playListVideo(
        item: ListChannelVideo,
        channel: ChannelItem,
        forceFromStart: Boolean = false,
        explicitStartPositionMs: Long = -1L
    ) {
        playVod(
            video = item.toChannelVideo(),
            channel = channel,
            forceFromStart = forceFromStart,
            explicitStartPositionMs = explicitStartPositionMs
        )
    }

    fun playVod(
        video: ChannelVideo,
        channel: ChannelItem,
        forceFromStart: Boolean = false,
        explicitStartPositionMs: Long = -1L
    ) {
        if (isVodMode) {
            saveWatchProgress()
        }

        val gen = loadGeneration.incrementAndGet()
        vodLoadJob?.cancel()

        isVodMode = true
        currentVideo = video
        currentChannel = channel
        playbackSpeed = 1.0f

        val videoKey = video.uuid ?: video.id?.toString()
        val savedProgress = if (!forceFromStart && explicitStartPositionMs < 0L && videoKey != null) {
            activity.prefs.getVodProgress(videoKey)
        } else {
            null
        }

        val resumeMs = when {
            explicitStartPositionMs >= 0L -> explicitStartPositionMs
            savedProgress != null && savedProgress.watchedDuration > 15_000L -> savedProgress.watchedDuration
            else -> 0L
        }
        pendingInitialSeekMs = resumeMs

        val vodTitle = video.sessionTitle ?: activity.getString(R.string.vod_title)
        val catName = video.categories?.firstOrNull()?.name ?: channel.categoryName
        val views = video.views ?: video.viewerCount ?: 0

        activity.preparePlayerForVod(
            channel = channel,
            vodTitle = vodTitle,
            categoryName = catName,
            views = views,
            thumbnailUrl = video.thumbnail?.src ?: channel.thumbnailUrl
        )

        vodLoadJob = activity.lifecycleScope.launch {
            try {
                var resolvedSource = video.source?.takeIf { it.isNotBlank() }
                var resolvedVideo = video

                val videoUuid = video.uuid
                if (resolvedSource.isNullOrBlank() && !videoUuid.isNullOrBlank()) {
                    repository.getVideo(videoUuid).onSuccess { fullVideo ->
                        resolvedSource = fullVideo.source?.takeIf { it.isNotBlank() }
                        resolvedVideo = video.copy(
                            source = fullVideo.source ?: video.source,
                            uuid = fullVideo.uuid ?: video.uuid
                        )
                    }
                }
                if (resolvedSource.isNullOrBlank() && video.isLive == true && channel.slug.isNotBlank()) {
                    repository.getStreamUrl(channel.slug).onSuccess { liveUrl ->
                        resolvedSource = liveUrl
                    }
                }

                if (gen != loadGeneration.get() || !isVodMode) return@launch

                val finalPlaybackUrl = resolvedSource
                if (finalPlaybackUrl.isNullOrBlank()) {
                    withContext(Dispatchers.Main) {
                        Toast.makeText(
                            activity,
                            activity.getString(R.string.video_url_not_found),
                            Toast.LENGTH_LONG
                        ).show()
                    }
                    return@launch
                }

                currentVideo = resolvedVideo.copy(source = finalPlaybackUrl)

                withContext(Dispatchers.Main) {
                    if (gen != loadGeneration.get() || !isVodMode) return@withContext
                    activity.ivsPlayer?.apply {
                        pause()
                        setRebufferToLive(false)
                        playbackRate = playbackSpeed
                        setAutoQualityMode(true)
                        load(Uri.parse(finalPlaybackUrl))
                        play()
                    }
                }
            } catch (ce: CancellationException) {
                throw ce
            } catch (e: Exception) {
                Log.e(TAG, "Error starting VOD playback: ${e.message}", e)
                withContext(Dispatchers.Main) {
                    if (gen == loadGeneration.get() && isVodMode) {
                        Toast.makeText(
                            activity,
                            activity.getString(R.string.error_generic),
                            Toast.LENGTH_SHORT
                        ).show()
                    }
                }
            }
        }
    }

    fun stopVodPlayback(restoreLiveFlags: Boolean = true) {
        if (isVodMode) {
            saveWatchProgress()
        }
        loadGeneration.incrementAndGet()
        vodLoadJob?.cancel()
        vodLoadJob = null
        isVodMode = false
        currentVideo = null
        currentChannel = null
        pendingInitialSeekMs = 0L
        playbackSpeed = 1.0f

        if (restoreLiveFlags) {
            activity.ivsPlayer?.apply {
                setRebufferToLive(true)
                playbackRate = 1.0f
            }
        }
    }

    fun onPlayerReadyOrPlaying() {
        if (!isVodMode) return
        val player = activity.ivsPlayer ?: return

        if (player.playbackRate != playbackSpeed) {
            player.playbackRate = playbackSpeed
        }

        val seekTarget = pendingInitialSeekMs
        if (seekTarget > 0L) {
            val dur = player.duration.takeIf { it > 0L } ?: (currentVideo?.duration ?: 0L)
            val clamped = if (dur > 0L) seekTarget.coerceAtMost((dur - 5_000L).coerceAtLeast(0L)) else seekTarget
            pendingInitialSeekMs = 0L
            if (clamped > 0L) {
                player.seekTo(clamped)
            }
        }
    }

    fun togglePlayPause(): Boolean {
        if (!isVodMode) return false
        val player = activity.ivsPlayer ?: return false
        return if (player.state == Player.State.PLAYING || player.state == Player.State.BUFFERING) {
            player.pause()
            saveWatchProgress()
            false
        } else {
            player.play()
            true
        }
    }

    fun seekBy(deltaMs: Long) {
        if (!isVodMode) return
        val player = activity.ivsPlayer ?: return
        val duration = player.duration.takeIf { it > 0L } ?: (currentVideo?.duration ?: 0L)
        val currentPos = player.position.coerceAtLeast(0L)
        val target = if (duration > 0L) {
            (currentPos + deltaMs).coerceIn(0L, (duration - 1_000L).coerceAtLeast(0L))
        } else {
            (currentPos + deltaMs).coerceAtLeast(0L)
        }
        player.seekTo(target)
    }

    fun setPlaybackSpeed(speed: Float) {
        if (!isVodMode) return
        playbackSpeed = speed.coerceIn(0.5f, 2.0f)
        activity.ivsPlayer?.playbackRate = playbackSpeed
    }

    fun saveWatchProgress() {
        if (!isVodMode) return
        val video = currentVideo ?: return
        val channel = currentChannel ?: return
        val player = activity.ivsPlayer ?: return

        val pos = player.position
        val dur = player.duration.takeIf { it > 0L } ?: (video.duration ?: 0L)
        if (pos <= 5_000L || dur <= 0L) return

        val videoId = video.uuid ?: video.id?.toString() ?: return
        if (dur - pos < 15_000L) {
            activity.prefs.removeVodProgress(videoId)
            return
        }

        val state = AppPreferences.VodWatchState(
            videoId = videoId,
            videoTitle = video.sessionTitle ?: activity.getString(R.string.vod_title),
            thumbnailUrl = video.thumbnail?.src ?: channel.thumbnailUrl,
            duration = dur,
            watchedDuration = pos,
            sourceUrl = video.source,
            channelName = channel.username,
            channelSlug = channel.slug,
            profilePic = channel.getEffectiveProfilePicUrl(),
            categoryName = video.categories?.firstOrNull()?.name ?: channel.categoryName,
            categorySlug = video.categories?.firstOrNull()?.slug ?: channel.categorySlug,
            channelId = channel.id
        )
        activity.prefs.saveVodProgress(state)
    }

    fun clearCurrentWatchProgress() {
        val video = currentVideo ?: return
        val videoId = video.uuid ?: video.id?.toString() ?: return
        activity.prefs.removeVodProgress(videoId)
    }
}
