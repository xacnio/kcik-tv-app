package dev.xacnio.kciktv.mobile.ui.player

import android.annotation.SuppressLint
import android.os.Handler
import android.os.Looper
import android.util.Log
import android.view.View
import android.widget.Toast
import androidx.lifecycle.lifecycleScope
import com.amazonaws.ivs.player.Player
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.shared.data.model.ChannelItem
import dev.xacnio.kciktv.shared.data.model.ChatMessage
import dev.xacnio.kciktv.shared.data.model.ChannelClip
import dev.xacnio.kciktv.shared.data.repository.ChannelRepository
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import dev.xacnio.kciktv.R
import java.text.SimpleDateFormat
import java.util.Collections
import java.util.Date
import java.util.Locale
import java.util.TimeZone

import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import com.bumptech.glide.Glide
import com.bumptech.glide.request.target.CustomTarget
import com.bumptech.glide.request.transition.Transition
import android.graphics.Bitmap
import android.graphics.drawable.Drawable
import dev.xacnio.kciktv.shared.data.model.ChannelDetailResponse
import dev.xacnio.kciktv.shared.data.model.ChannelVideo
import dev.xacnio.kciktv.shared.data.prefs.AppPreferences
import dev.xacnio.kciktv.shared.util.DateParseUtils

class VodManager(
    private val activity: MobilePlayerActivity,
    private val repository: ChannelRepository
) : DefaultLifecycleObserver {

    init {
        activity.lifecycle.addObserver(this)
    }

    override fun onDestroy(owner: LifecycleOwner) {
        stopVodChatReplay()
        super.onDestroy(owner)
    }
    private val TAG = "VodManager"
    /** Path of Kick's signed, expiring VOD manifests (web.kick.com/api/v1/stream/manifest.m3u8?init=...). */
    private val SIGNED_MANIFEST_PATH = "/api/v1/stream/manifest.m3u8"
    private val binding = activity.binding
    private val prefs = activity.prefs
    private val lifecycleScope = activity.lifecycleScope

    enum class PlaybackMode { LIVE, VOD, CLIP }

    var currentPlaybackMode = PlaybackMode.LIVE

    private var vodChatStartTime: String? = null
    private var vodChannelId: Long? = null
    private var lastVodChatFetchPosition: Long = 0
    private var vodChatStartTimeMillis: Long = 0L
    private val vodChatFetchedIds = mutableSetOf<String>()
    private val vodChatBuckets =
        java.util.concurrent.ConcurrentHashMap<Long, MutableList<ChatMessage>>()
    private var lastProcessedSecond: Long = -1L
    
    // Read by MobilePlayerActivity for clip creation.
    var currentVideo: dev.xacnio.kciktv.shared.data.model.ChannelVideo? = null
    var currentClip: dev.xacnio.kciktv.shared.data.model.ChannelClip? = null

    data class PlaybackState(
        val mode: PlaybackMode,
        val channel: ChannelItem,
        val video: dev.xacnio.kciktv.shared.data.model.ChannelVideo? = null,
        val clip: dev.xacnio.kciktv.shared.data.model.ChannelClip? = null,
        val position: Long = 0L
    )

    private var previousPlaybackState: PlaybackState? = null

    fun saveCurrentState() {
        val channel = activity.currentChannel ?: return
        previousPlaybackState = PlaybackState(
            mode = currentPlaybackMode,
            channel = channel,
            video = currentVideo,
            clip = currentClip,
            position = activity.ivsPlayer?.position ?: 0L
        )
        Log.d(TAG, "Saved playback state: mode=$currentPlaybackMode, channel=${channel.slug}")
    }

    fun canRestorePreviousState(): Boolean = previousPlaybackState != null

    fun restorePreviousState(): Boolean {
        val state = previousPlaybackState ?: return false
        previousPlaybackState = null 
        
        Log.d(TAG, "Restoring playback state: mode=${state.mode}, channel=${state.channel.slug}")
        
        when (state.mode) {
            PlaybackMode.LIVE -> activity.playChannel(state.channel)
            PlaybackMode.VOD -> state.video?.let { playVideo(it, state.channel, state.position) }
            PlaybackMode.CLIP -> state.clip?.let { playClip(it, state.channel) }
        }
        return true
    }

    // Absolute ms up to which chat has been fetched.
    private var vodChatBufferedUntilMs: Long = 0L
    private val BUFFER_AHEAD_MS = 60_000L
    private var isVodFetching = false
    private var vodFetchJob: kotlinx.coroutines.Job? = null

    private var lastKnownPositionMs: Long = 0L

    private val vodChatHandler = Handler(Looper.getMainLooper())
    private val vodChatRunnable = object : Runnable {
        override fun run() {
            checkAndFetchVodChat()
            vodChatHandler.postDelayed(this, 2000)
        }
    }

    private val vodProgressHandler = Handler(Looper.getMainLooper())
    private val vodProgressRunnable = object : Runnable {
        override fun run() {
            // Chat isn't visible in mini player mode.
            if (!activity.miniPlayerManager.isMiniPlayerMode) {
                updateVodProgress()
            }
            vodProgressHandler.postDelayed(this, 500)
        }
    }

    private val vodSimulationHandler = Handler(Looper.getMainLooper())
    private val vodSimulationRunnable = object : Runnable {
        override fun run() {
            if (!activity.miniPlayerManager.isMiniPlayerMode) {
                simulateVodChat()
            }
            vodSimulationHandler.postDelayed(this, 200)
        }
    }

    fun startVodChatReplay(channelId: Long, startTime: String) {
        // Legacy string start time.
        var clean = startTime
        if (!clean.contains("T")) clean = clean.replace(" ", "T") + ".000Z"
        startVodChatReplay(channelId, dev.xacnio.kciktv.shared.util.DateParseUtils.parseIsoDate(clean))
    }

    fun startVodChatReplay(channelId: Long, startTimeMillis: Long, initialOffsetMs: Long = 0L) {
        // Stop the live chat WebSocket first.
        activity.stopChatWebSocket()

        vodChannelId = channelId
        vodChatStartTimeMillis = startTimeMillis
        vodChatStartTime = dev.xacnio.kciktv.shared.util.DateParseUtils.toIsoString(startTimeMillis)

        lastVodChatFetchPosition = 0
        vodChatBufferedUntilMs = vodChatStartTimeMillis + initialOffsetMs
        vodChatFetchedIds.clear()
        vodChatShownIds.clear()
        vodChatBuckets.clear()
        lastProcessedSecond = -1L
        isVodFetching = false
        lastKnownPositionMs = 0L

        Log.d(
            TAG,
            "VOD Chat: Starting replay - channelId=$channelId, startTimeMillis=$vodChatStartTimeMillis"
        )

        activity.chatUiManager.chatAdapter.clearMessages()
        vodChatHandler.removeCallbacks(vodChatRunnable)
        vodSimulationHandler.removeCallbacks(vodSimulationRunnable)

        vodChatHandler.postDelayed(vodChatRunnable, 500)

        vodSimulationHandler.postDelayed(vodSimulationRunnable, 200)

        activity.binding.chatContainer.visibility = View.VISIBLE
    }

    fun stopVodChatReplay() {
        vodChatHandler.removeCallbacks(vodChatRunnable)
        vodProgressHandler.removeCallbacks(vodProgressRunnable)
        vodSimulationHandler.removeCallbacks(vodSimulationRunnable)
        vodChatStartTime = null
        vodChannelId = null
        lastVodChatFetchPosition = 0
        vodChatBufferedUntilMs = 0L
        vodChatFetchedIds.clear()
        vodChatShownIds.clear()
        vodChatBuckets.clear()
        lastProcessedSecond = -1L
        isVodFetching = false
        lastKnownPositionMs = 0L
        saveWatchProgress()
        currentVideo = null
        
        activity.binding.mentionsButton.visibility = View.VISIBLE
        // Removes the VOD padding.
        activity.chatUiManager.setVodMode(false)
    }

    private fun checkAndFetchVodChat() {
        val player = activity.ivsPlayer
        if (player == null) {
            Log.d(TAG, "VOD Chat Check: Player is null")
            return
        }
        if (vodChatStartTimeMillis == 0L) {
            Log.d(TAG, "VOD Chat Check: startTimeMillis is 0")
            return
        }

        val playerState = player.state
        Log.d(TAG, "VOD Chat Check: playerState=$playerState")

        // Paused or idle: don't fetch.
        if (playerState == com.amazonaws.ivs.player.Player.State.IDLE ||
            playerState == com.amazonaws.ivs.player.Player.State.ENDED
        ) {
            Log.d(TAG, "VOD Chat Check: Player paused/ended, skipping")
            return
        }

        val currentPositionMs = player.position
        if (currentPositionMs <= 0) {
            Log.d(TAG, "VOD Chat Check: Position is 0 or negative: $currentPositionMs")
            return
        }

        val currentReplayTimeMs = vodChatStartTimeMillis + currentPositionMs
        val targetBufferTimeMs = currentReplayTimeMs + BUFFER_AHEAD_MS

        Log.d(
            TAG,
            "VOD Chat Check: position=$currentPositionMs, bufferedUntil=$vodChatBufferedUntilMs, target=$targetBufferTimeMs, isFetching=$isVodFetching"
        )

        if (vodChatBufferedUntilMs < targetBufferTimeMs && !isVodFetching) {
            Log.d(TAG, "VOD Chat Check: Starting fetch...")
            fetchVodChatMessagesUntil(targetBufferTimeMs)
        }
    }

    private fun fetchVodChatMessagesUntil(targetTimeMs: Long) {
        val channelId = vodChannelId ?: return
        if (isVodFetching) return

        isVodFetching = true

        vodFetchJob = lifecycleScope.launch(Dispatchers.IO) {
            try {
                val sdf =
                    java.text.SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss.SSS'Z'", java.util.Locale.US)
                sdf.timeZone = java.util.TimeZone.getTimeZone("UTC")

                var nextFetchMillis = vodChatBufferedUntilMs

                while (vodChatBufferedUntilMs < targetTimeMs) {

                    val nextFetchIso = sdf.format(java.util.Date(nextFetchMillis))
                    Log.d(TAG, "VOD Chat Fetch: channelId=$channelId, startTime=$nextFetchIso")

                    val result = repository.getChatHistoryForVod(channelId, nextFetchIso)
                    var fetchContinued = false

                    result.onSuccess { chatResult ->
                        val messages = chatResult.messages
                        val cursor = chatResult.cursor

                        // Same first message as before: skip ahead so the loop can't get stuck.
                        val firstMsg = messages.firstOrNull()
                        val isDuplicateStart =
                            firstMsg != null && vodChatFetchedIds.contains(firstMsg.id)

                        if (isDuplicateStart) {
                            Log.w(TAG, "VOD Chat: Duplicate start message detected. Advancing +1s.")
                            nextFetchMillis += 1000
                            fetchContinued = true
                        } else {
                            val newMessages = messages.filter { !vodChatFetchedIds.contains(it.id) }

                            if (newMessages.isNotEmpty()) {
                                val debugBuckets = mutableMapOf<Long, Int>()

                                newMessages.forEachIndexed { _, msg ->
                                    vodChatFetchedIds.add(msg.id)

                                    val offsetSeconds =
                                        (msg.createdAt - vodChatStartTimeMillis) / 1000
                                    val bucketSec = if (offsetSeconds < 0) 0L else offsetSeconds

                                    val randomMs = (0..200).random().toLong()
                                    val baseTime = (msg.createdAt / 1000) * 1000
                                    val randomizedMsg = msg.copy(createdAt = baseTime + randomMs)

                                    vodChatBuckets.computeIfAbsent(bucketSec) {
                                        java.util.concurrent.CopyOnWriteArrayList()
                                    }.add(randomizedMsg)

                                    debugBuckets[bucketSec] = (debugBuckets[bucketSec] ?: 0) + 1
                                }

                                debugBuckets.toSortedMap().forEach { (sec, count) ->
                                    val timeStr = formatDuration(sec * 1000)
                                    val sample = vodChatBuckets[sec]?.take(3)
                                        ?.map { "${it.createdAt}(${it.content})" }
                                    Log.d(
                                        TAG,
                                        "VOD Dump: Bucket $sec ($timeStr) -> Added $count msgs. Samples: $sample"
                                    )
                                }

                                val max = newMessages.maxOf { it.createdAt }
                                if (max > vodChatBufferedUntilMs) {
                                    vodChatBufferedUntilMs = max
                                }
                            } else {
                                // No new messages: advance past the gap using the cursor (µs).
                                cursor?.toLongOrNull()?.let { micros ->
                                    val millis = micros / 1000
                                    if (millis > vodChatBufferedUntilMs) vodChatBufferedUntilMs =
                                        millis
                                }
                            }

                            val latestMsgTime = messages.maxOfOrNull { it.createdAt }

                            if (latestMsgTime != null) {
                                nextFetchMillis = latestMsgTime + 1000
                                fetchContinued = true
                            } else if (cursor != null) {
                                val micros = cursor.toLongOrNull()
                                if (micros != null) {
                                    val millis = micros / 1000
                                    nextFetchMillis = millis + 1000
                                    fetchContinued = true
                                }
                            }
                        }
                    }.onFailure { e ->
                        Log.e(TAG, "VOD Chat: Error fetching history: ${e.message}", e)
                    }

                    if (!fetchContinued) break

                    kotlinx.coroutines.delay(100)
                }

            } catch (e: Exception) {
                Log.e(TAG, "VOD Chat: Fetch loop error: ${e.message}")
            } finally {
                isVodFetching = false
            }
        }
    }

    private val vodChatShownIds = mutableSetOf<String>()

    private fun simulateVodChat() {
        val player = activity.ivsPlayer ?: return
        if (vodChatStartTimeMillis == 0L) return

        val currentPositionMs = player.position
        if (currentPositionMs < 0) return

        val currentVideoSecond = currentPositionMs / 1000
        val currentReplayTimeMs = vodChatStartTimeMillis + currentPositionMs

        val positionDiff = kotlin.math.abs(currentPositionMs - lastKnownPositionMs)
        if (positionDiff > 2000 && lastKnownPositionMs > 0) {
            Log.d(TAG, "VOD Chat: Seek detected! Resetting state.")

            // Stop the old fetch loop.
            vodFetchJob?.cancel()
            isVodFetching = false

            activity.chatUiManager.chatAdapter.clearMessages()
            vodChatShownIds.clear()

            if (currentReplayTimeMs < vodChatBufferedUntilMs - BUFFER_AHEAD_MS || currentReplayTimeMs > vodChatBufferedUntilMs) {
                vodChatBufferedUntilMs = currentReplayTimeMs
                vodChatFetchedIds.clear()
                vodChatBuckets.clear()
            }
        }
        lastKnownPositionMs = currentPositionMs

        // Scan -5s..+2s around the playhead.
        val startScan = (currentVideoSecond - 5).coerceAtLeast(0)
        val endScan = currentVideoSecond + 2

        if (currentVideoSecond % 5 == 0L) {
            Log.d(
                TAG,
                "VOD Sim: Scanning buckets $startScan..$endScan. ReplayTime=$currentReplayTimeMs"
            )
        }

        val messagesToShow = mutableListOf<ChatMessage>()
        var skippedFuture = 0
        var skippedShown = 0

        for (sec in startScan..endScan) {
            val bucket = vodChatBuckets[sec]
            bucket?.forEach { msg ->
                if (msg.createdAt <= currentReplayTimeMs) {
                    if (!vodChatShownIds.contains(msg.id)) {
                        messagesToShow.add(msg)
                    } else {
                        skippedShown++
                    }
                } else {
                    skippedFuture++
                    if (skippedFuture == 1 && currentVideoSecond % 5 == 0L) {
                        val diff = msg.createdAt - currentReplayTimeMs
                        Log.d(TAG, "VOD Sim: Future msg ${msg.id} in bucket $sec. Diff=${diff}ms")
                    }
                }
            }
        }

        if (messagesToShow.isNotEmpty()) {
            messagesToShow.sortBy { it.createdAt }

            Log.d(
                TAG,
                "VOD Sim: Adding ${messagesToShow.size} messages to UI. (Future=$skippedFuture, Shown=$skippedShown)"
            )

            messagesToShow.forEach { msg ->
                vodChatShownIds.add(msg.id)
            }

            activity.chatUiManager.chatAdapter.addMessages(messagesToShow)
            if (activity.chatUiManager.isChatAutoScrollEnabled) {
                val itemCnt = activity.chatUiManager.chatAdapter.itemCount
                if (itemCnt > 0) {
                    binding.chatRecyclerView.scrollToPosition(itemCnt - 1)
                }
            }
        }
    }

    private var lastSaveTime = 0L
    /** Last write to prefs; at most once a minute (core's `vod_store_every_ms`), or at once when the video
     *  is left or the app goes away. */
    private var lastStoredTime = 0L

    fun updateVodProgress() {
        val player = activity.ivsPlayer ?: return
        if (currentPlaybackMode == PlaybackMode.LIVE) return

        val currentPos = player.position
        val duration = player.duration

        if (duration > 0) {
            val progress = ((currentPos.toFloat() / duration) * 1000).toInt()
            binding.playerSeekBar.progress = progress

            val currentTimeStr = formatDuration(currentPos)
            val totalTimeStr = formatDuration(duration)
            binding.streamTimeBadge.text = "$currentTimeStr / $totalTimeStr"
            binding.streamTimeBadge.visibility = View.VISIBLE
            // uptimeDivider is live-only.
            binding.uptimeDivider.visibility = View.GONE
            
            // Watched to the end (core rule): forget the position.
            if (uniffi.kciktv_mobile.vodFinished(currentPos, duration)) {
                 val videoId = currentVideo?.uuid ?: currentVideo?.id?.toString()
                 if (videoId != null) {
                     prefs.removeVodProgress(videoId)
                     if (activity.currentScreen == MobilePlayerActivity.AppScreen.FOLLOWING) {
                         activity.followingManager.loadContinueWatching()
                         Log.d(TAG, "VOD Sim: Refreshed continue watching list")
                     }
                 }
                 // Push the next save back.
                 lastSaveTime = System.currentTimeMillis() + 60000
            } else {
                // Position every 5s for the screen; to prefs only once a minute.
                if (System.currentTimeMillis() - lastSaveTime > 5000) {
                    if (System.currentTimeMillis() - lastStoredTime >= uniffi.kciktv_mobile.vodStoreEveryMs()) {
                        saveWatchProgress()
                    }
                    if (activity.currentScreen == MobilePlayerActivity.AppScreen.FOLLOWING) {
                         val videoId = currentVideo?.uuid ?: currentVideo?.id?.toString()
                         if (videoId != null) {
                             activity.followingManager.updateVideoProgress(videoId, currentPos, duration)
                             Log.d(TAG, "VOD Sim: Updated video progress for video $videoId")
                         }
                    }
                    lastSaveTime = System.currentTimeMillis()
                }
            }
        }
    }
    
    fun saveWatchProgress() {
        if (currentPlaybackMode != PlaybackMode.VOD) return
        val video = currentVideo ?: return
        val player = activity.ivsPlayer ?: return
        val channel = activity.currentChannel ?: return
        
        val duration = player.duration
        val position = player.position
        
        if (position > 0 && duration > 0) {
            // Not started or watched to the end: nothing to resume (core rule).
            if (!uniffi.kciktv_mobile.vodResumable(position, duration)) {
                return
            }
            lastStoredTime = System.currentTimeMillis()

            val state = dev.xacnio.kciktv.shared.data.prefs.AppPreferences.VodWatchState(
                videoId = video.uuid ?: video.id?.toString() ?: return,
                videoTitle = video.sessionTitle ?: "VOD",
                thumbnailUrl = video.thumbnail?.src,
                duration = duration,
                watchedDuration = position,
                sourceUrl = video.source,
                channelName = channel.username,
                channelSlug = channel.slug,
                profilePic = channel.getEffectiveProfilePicUrl(),
                categoryName = video.categories?.firstOrNull()?.name,
                categorySlug = video.categories?.firstOrNull()?.slug,
                channelId = channel.id
            )
            prefs.saveVodProgress(state)
        }
    }

    private fun formatDuration(ms: Long): String {
        val totalSeconds = ms / 1000
        val hours = totalSeconds / 3600
        val minutes = (totalSeconds % 3600) / 60
        val seconds = totalSeconds % 60

        return if (hours > 0) {
            String.format("%02d:%02d:%02d", hours, minutes, seconds)
        } else {
            String.format("%02d:%02d", minutes, seconds)
        }
    }

    fun parseIsoDateToMillis(isoString: String): Long {
        return dev.xacnio.kciktv.shared.util.DateParseUtils.parseIsoDate(isoString)
    }

    fun playVideo(video: dev.xacnio.kciktv.shared.data.model.ChannelVideo, channelData: Any, startPositionMs: Long = 0L) {
        val channel: ChannelItem
        val fullChannel: dev.xacnio.kciktv.shared.data.model.ChannelDetailResponse?

        if (channelData is dev.xacnio.kciktv.shared.data.model.ChannelDetailResponse) {
            fullChannel = channelData
            channel = ChannelItem.fromChannelDetailResponse(channelData)
        } else if (channelData is ChannelItem) {
            channel = channelData
            fullChannel = null
        } else {
            Log.e(TAG, "playVideo: Invalid channelData type: ${channelData.javaClass.name}")
            return
        }

        // Stop the live WebSocket first.
        activity.stopChatWebSocket()
        activity.overlayManager.resetForNewChannel()
        
        // Avoids races with a pending load.
        activity.playerManager.cancelLoadingOperations()
        
        stopVodChatReplay()
        
        activity.playbackStatusManager.streamCreatedAtMillis = null
        activity.playbackStatusManager.stopUptimeUpdater()
        activity.playbackControlManager.stopProgressUpdater()
        activity.viewerCountHandler.removeCallbacks(activity.viewerCountRunnable)
        activity.currentLivestreamId = null

        if (activity.miniPlayerManager.isMiniPlayerMode) {
             activity.miniPlayerManager.exitMiniPlayerMode()
        }

        activity.chatUiManager.reset()
        activity.chatUiManager.resumeChatUi()
        activity.chatUiManager.chatAdapter.setSubscriberBadges(emptyMap())
        
        currentPlaybackMode = PlaybackMode.VOD
        activity.updatePlaybackUI()
        
        activity.chatUiManager.setVodMode(true)

        activity.ivsPlayer?.pause()
        currentVideo = video
        currentClip = null

        activity.currentChannel = channel

        showPlayerScreen()
        activity.isHomeScreenVisible = false

        activity.showLoading()
        
        activity.analytics.logVodView()

        binding.mentionsButton.visibility = View.GONE
        // Kick's video lists return an empty source and saved signed manifests expire,
        // so those are resolved again from the video id below.
        val knownUrl = video.source?.takeIf { it.isNotBlank() && !it.contains(SIGNED_MANIFEST_PATH) }
        if (knownUrl != null) {
            loadDirectUrl(knownUrl, startPositionMs)
        }

        binding.root.post {
            binding.infoChannelName.text = channel.username
            binding.infoStreamTitle.text = video.sessionTitle ?: activity.getString(R.string.vod_title)
            activity.currentVodTitle = video.sessionTitle ?: activity.getString(R.string.vod_title)
            binding.infoCategoryName.text = video.categories?.firstOrNull()?.name ?: activity.getString(R.string.unknown_category)
            binding.viewerCount.text = activity.formatViewerCount((video.views ?: 0).toLong())
            
            Glide.with(activity)
                .asBitmap()
                .load(channel.getEffectiveProfilePicUrl())
                .circleCrop()
                .into(object : CustomTarget<Bitmap>() {
                    override fun onResourceReady(resource: Bitmap, transition: Transition<in Bitmap>?) {
                        try {
                            activity.currentProfileBitmap = resource
                            binding.infoProfileImage.setImageBitmap(resource)
                        } catch (e: Exception) {}
                    }
                    override fun onLoadCleared(placeholder: Drawable?) {
                    }
                })
        }

        val vodCreatedStr = video.video?.createdAt
        lifecycleScope.launch(Dispatchers.IO) {
            val playbackUrl = knownUrl
                ?: video.uuid?.takeIf { it.isNotBlank() }?.let { repository.getVideoPlaybackUrl(it).getOrNull() }
            if (playbackUrl == null) {
                withContext(Dispatchers.Main) {
                    if (currentVideo === video) {
                        activity.hideLoading()
                        Toast.makeText(activity, activity.getString(R.string.video_url_not_found), Toast.LENGTH_SHORT).show()
                    }
                }
                return@launch
            }
            if (knownUrl == null) {
                val stillCurrent = withContext(Dispatchers.Main) {
                    if (currentVideo !== video) false
                    else { loadDirectUrl(playbackUrl, startPositionMs); true }
                }
                if (!stillCurrent) return@launch
            }

            var chatroomIdValue = channel.id.toLongOrNull()
            
            // ID can be missing (e.g. from Continue Watching): fetch it by slug.
            if (chatroomIdValue == null && !channel.slug.isNullOrEmpty()) {
                 try {
                     val result: Result<dev.xacnio.kciktv.shared.data.model.ChannelDetailResponse> = repository.getChannelDetails(channel.slug)
                     result.onSuccess { ch ->
                         chatroomIdValue = ch.id
                         Log.d(TAG, "playVideo: Fetched missing channel ID: $chatroomIdValue")
                     }
                 } catch(e: Exception) {
                     Log.e(TAG, "playVideo: Failed to fetch channel ID", e)
                 }
            }

            Log.d(TAG, "playVideo: vodCreatedStr=$vodCreatedStr, chatroomId=$chatroomIdValue")
            
            val finalChatroomId = chatroomIdValue

            if (finalChatroomId != null) {
                var finalStartTime = 0L

                // Precise start time from the m3u8, else createdAt.
                try {
                    val hlsTime = fetchHlsStartTime(playbackUrl)
                    if (hlsTime != null && hlsTime > 0) {
                        Log.d(TAG, "playVideo: Found precise HLS time: $hlsTime")
                        finalStartTime = hlsTime
                    }
                } catch (e: Exception) {
                    Log.w(TAG, "playVideo: HLS fetch failed", e)
                }

                if (finalStartTime == 0L && vodCreatedStr != null) {
                    var cleanStr = vodCreatedStr
                    if (!cleanStr.contains("T")) {
                         cleanStr = cleanStr.trim().replace(" ", "T") + ".000Z"
                    }
                    finalStartTime = parseIsoDateToMillis(cleanStr)
                    Log.d(TAG, "playVideo: Fallback to createdAt: $finalStartTime (str=$cleanStr)")
                }
                
                refreshChatIdentity(channel.slug, fullChannel)
                
                withContext(Dispatchers.Main) {
                    activity.chatUiManager.setVodMode(true)
                    
                    if (finalStartTime > 0) {
                        startVodChatReplay(finalChatroomId, finalStartTime, startPositionMs)
                    } else {
                        Log.e(TAG, "playVideo: Could not determine start time")
                    }
                }
            }
        }
    }

    fun playClipById(clipId: String) {
        activity.playerManager.cancelLoadingOperations()
        
        saveCurrentState()
        activity.showLoading()
        lifecycleScope.launch {
            repository.getClipPlayDetails(clipId).onSuccess { response ->
                val clipDetails = response.clip ?: return@onSuccess
                val channel = clipDetails.channel
                
                withContext(Dispatchers.Main) {
                    val channelItem = if (channel != null) {
                        ChannelItem(
                            id = channel.id?.toString() ?: "",
                            slug = channel.slug ?: "",
                            username = channel.username ?: "",
                            title = null,
                            viewerCount = 0,
                            thumbnailUrl = null,
                            profilePicUrl = channel.profilePicture,
                            playbackUrl = null,
                            categoryName = null,
                            categorySlug = null,
                            language = null
                        )
                    } else {
                        activity.currentChannel ?: ChannelItem(
                            id = "",
                            slug = "",
                            username = "",
                            title = null,
                            viewerCount = 0,
                            thumbnailUrl = null,
                            profilePicUrl = null,
                            playbackUrl = null,
                            categoryName = null,
                            categorySlug = null,
                            language = null
                        )
                    }
                    
                    val clip = ChannelClip(
                        id = clipId,
                        title = clipDetails.title,
                        thumbnailUrl = clipDetails.thumbnailUrl,
                        duration = clipDetails.duration,
                        views = clipDetails.viewCount,
                        createdAt = null,
                        url = clipDetails.videoUrl ?: clipDetails.clipUrl,
                        creator = null,
                        channel = channel
                    )
                    
                    playClip(clip, channelItem)
                }
            }.onFailure {
                withContext(Dispatchers.Main) {
                    activity.hideLoading()
                    Toast.makeText(activity, activity.getString(R.string.error_loading_clip, it.message), Toast.LENGTH_SHORT).show()
                }
            }
        }
    }

    /** Flies in from the thumbnail it was opened from when there is one, else shows at once. */
    private fun showPlayerScreen(toFront: Boolean = false) {
        val wasVisible = binding.playerScreenContainer.visibility == View.VISIBLE
        binding.playerScreenContainer.visibility = View.VISIBLE
        if (toFront) binding.playerScreenContainer.bringToFront()
        val hideOthers = {
            binding.mobileHeader.visibility = View.GONE
            binding.channelProfileContainer.root.visibility = View.GONE
            binding.homeScreenContainer.root.visibility = View.GONE
            binding.browseScreenContainer.root.visibility = View.GONE
            binding.followingScreenContainer.root.visibility = View.GONE
            binding.searchContainer.visibility = View.GONE
            binding.categoryDetailsContainer.root.visibility = View.GONE
            binding.bottomNavContainer.visibility = View.GONE
            binding.bottomNavGradient.visibility = View.GONE
        }
        if (wasVisible || !PlayerTransition.run(binding.playerScreenContainer, binding.videoContainer, hideOthers, activity.transitionUi())) {
            PlayerTransition.drop()
            hideOthers()
        }
    }

    fun playClip(clip: dev.xacnio.kciktv.shared.data.model.ChannelClip, channelData: Any?) {
        val channel: ChannelItem
        val fullChannel: dev.xacnio.kciktv.shared.data.model.ChannelDetailResponse?

        if (channelData is dev.xacnio.kciktv.shared.data.model.ChannelDetailResponse) {
            fullChannel = channelData
            channel = ChannelItem.fromChannelDetailResponse(channelData)
        } else if (channelData is ChannelItem) {
            channel = channelData
            fullChannel = null
        } else {
            val clipChannel = clip.channel
            if (clipChannel != null) {
                channel = ChannelItem(
                    id = clipChannel.id?.toString() ?: "",
                    slug = clipChannel.slug ?: "",
                    username = clipChannel.username ?: "",
                    title = null,
                    viewerCount = 0,
                    thumbnailUrl = null,
                    profilePicUrl = clipChannel.profilePicture,
                    playbackUrl = null,
                    categoryName = null,
                    categorySlug = null,
                    language = null
                )
                fullChannel = null
            } else {
                Log.e(TAG, "playClip: Invalid channelData type: ${channelData?.javaClass?.name}")
                return
            }
        }

        // Stop the live WebSocket first to avoid races.
        activity.stopChatWebSocket()
        activity.overlayManager.resetForNewChannel()
        
        activity.playerManager.cancelLoadingOperations()
        
        stopVodChatReplay()
        
        activity.playbackStatusManager.streamCreatedAtMillis = null
        activity.playbackStatusManager.stopUptimeUpdater()
        activity.playbackControlManager.stopProgressUpdater()
        activity.viewerCountHandler.removeCallbacks(activity.viewerCountRunnable)
        activity.currentLivestreamId = null
        
        if (activity.miniPlayerManager.isMiniPlayerMode) {
             activity.miniPlayerManager.exitMiniPlayerMode()
        }

        activity.chatUiManager.reset()
        activity.chatUiManager.resumeChatUi()
        activity.chatUiManager.chatAdapter.setSubscriberBadges(emptyMap())
        
        currentPlaybackMode = PlaybackMode.CLIP
        currentClip = clip
        currentVideo = null
        activity.updatePlaybackUI()

        activity.ivsPlayer?.pause()
        activity.currentChannel = channel

        showPlayerScreen(toFront = true)
        activity.isHomeScreenVisible = false
        
        binding.videoTopBar.visibility = View.GONE
        binding.mentionsButton.visibility = View.GONE
        activity.showLoading()
        
        activity.analytics.logClipView()

        lifecycleScope.launch {
            repository.getClipPlayDetails(clip.id).onSuccess { response ->
                val clipDetails = response.clip
                withContext(Dispatchers.Main) {
                     Glide.with(activity)
                        .asBitmap()
                        .load(channel.getEffectiveProfilePicUrl())
                        .circleCrop()
                        .into(object : CustomTarget<Bitmap>() {
                            override fun onResourceReady(resource: Bitmap, transition: Transition<in Bitmap>?) {
                                try {
                                    activity.currentProfileBitmap = resource
                                    binding.infoProfileImage.setImageBitmap(resource)
                                } catch (e: Exception) {}
                            }
                            override fun onLoadCleared(placeholder: Drawable?) {}
                        })
                    
                    val streamUrl = clipDetails?.videoUrl ?: clipDetails?.clipUrl ?: clip.url
                    if (streamUrl != null) {
                        loadDirectUrl(streamUrl)
                        binding.root.post {
                            binding.infoChannelName.text =
                                clipDetails?.channel?.username ?: channel.username
                            binding.infoStreamTitle.text = clipDetails?.title ?: clip.title
                            binding.infoCategoryName.text = clipDetails?.category?.name ?: activity.getString(R.string.category_clip)
                            binding.viewerCount.text = activity.formatViewerCount(
                                (clipDetails?.viewCount ?: clip.views ?: 0).toLong()
                            )
                            
                            if (clipDetails?.vod?.id != null) {
                                setupWatchFullVodButton(clipDetails.vod.id, clipDetails.vodStartsAt ?: 0, fullChannel = fullChannel)
                            }
                        }
                        val startedAt = clipDetails?.startedAt
                        // The chat history API takes the channel id.
                        val chatroomIdValue = channel.id.toLongOrNull()
                        Log.d(TAG, "playClip: startedAt=$startedAt, chatroomId=$chatroomIdValue")
                        if (startedAt != null && chatroomIdValue != null) {
                            startVodChatReplay(chatroomIdValue, startedAt)
                        }
                        
                        refreshChatIdentity(channel.slug, fullChannel)
                    } else {
                        Toast.makeText(activity, activity.getString(R.string.clip_url_not_found), Toast.LENGTH_SHORT)
                            .show()
                    }
                }
            }.onFailure {
                withContext(Dispatchers.Main) {
                    val playbackUrl = clip.url
                    if (playbackUrl != null) {
                        loadDirectUrl(playbackUrl)
                        binding.root.post {
                            binding.infoChannelName.text = channel.username
                            binding.infoStreamTitle.text = clip.title
                            binding.infoCategoryName.text = activity.getString(R.string.category_clip)
                            binding.viewerCount.text =
                                activity.formatViewerCount((clip.views ?: 0).toLong())
                        }
                    } else {
                        Toast.makeText(activity, activity.getString(R.string.clip_url_not_found), Toast.LENGTH_SHORT)
                            .show()
                    }
                }
            }
        }
    }

    /** Last URL given to the player for a VOD or clip; what a download saves. */
    var currentSourceUrl: String? = null
        private set

    fun loadDirectUrl(url: String, startPositionMs: Long = 0L) {
        currentSourceUrl = url
        activity.playerManager.resetPlayer()
        activity.ivsPlayer?.load(android.net.Uri.parse(url))
        activity.ivsPlayer?.play()
        
        if (startPositionMs > 0) {
            vodProgressHandler.postDelayed({
                try {
                    activity.ivsPlayer?.seekTo(startPositionMs)
                } catch(e: Exception) {}
            }, 1000)
        }

        if (!activity.fullscreenToggleManager.isTheatreMode) {
            binding.playerSeekBar.visibility = View.VISIBLE
        }
        binding.rewindButton.visibility = View.VISIBLE
        binding.forwardButton.visibility = View.VISIBLE
        binding.playPauseOverlay.visibility = View.VISIBLE

        vodProgressHandler.removeCallbacks(vodProgressRunnable)
        vodProgressHandler.postDelayed(vodProgressRunnable, 500)
    }

    private fun fetchHlsStartTime(masterUrl: String): Long? {
        try {
            val masterContent = java.net.URL(masterUrl).readText()

            // Takes the first variant (first non-# line).
            val lines = masterContent.lines()
            var variantUrl: String? = null

            for (line in lines) {
                if (line.isNotBlank() && !line.startsWith("#")) {
                    variantUrl = line.trim()
                    break
                }
            }

            if (variantUrl == null) return null

            val finalVariantUrl = if (variantUrl.startsWith("http")) {
                variantUrl
            } else {
                val base = masterUrl.substringBeforeLast("/")
                "$base/$variantUrl"
            }

            val variantContent = java.net.URL(finalVariantUrl).readText()

            // e.g. #EXT-X-PROGRAM-DATE-TIME:2025-06-13T14:12:35.054Z
            val programDatePrefix = "#EXT-X-PROGRAM-DATE-TIME:"
            val dateLine = variantContent.lines().find { it.startsWith(programDatePrefix) }

            if (dateLine != null) {
                val isoDate = dateLine.removePrefix(programDatePrefix).trim()
                return dev.xacnio.kciktv.shared.util.DateParseUtils.parseIsoDateWithMs(isoDate)
            }

        } catch (e: Exception) {
            Log.e(TAG, "IVS HLS fetch failed: ${e.message}")
        }
        return null
    }
    private fun setupWatchFullVodButton(vodId: String, offsetSeconds: Long, fullChannel: dev.xacnio.kciktv.shared.data.model.ChannelDetailResponse? = null) {
         val parent = binding.infoCategoryName.parent as? android.view.ViewGroup
         if (parent != null) {
              var btn = parent.findViewWithTag<android.widget.Button>("vod_btn")
              if (btn == null) {
                   // A chip like the category's, before the chevron.
                   val d = activity.resources.displayMetrics.density
                   btn = android.widget.Button(activity).apply {
                       tag = "vod_btn"
                       textSize = 11f
                       isAllCaps = false
                       setTextColor(android.graphics.Color.WHITE)
                       background = androidx.core.content.ContextCompat.getDrawable(activity, R.drawable.bg_info_chip)
                       stateListAnimator = null
                       minHeight = 0
                       minimumHeight = 0
                       minWidth = 0
                       minimumWidth = 0
                       setPadding((9 * d).toInt(), (2 * d).toInt(), (9 * d).toInt(), (2 * d).toInt())
                       layoutParams = android.widget.LinearLayout.LayoutParams(
                           android.widget.LinearLayout.LayoutParams.WRAP_CONTENT,
                           android.widget.LinearLayout.LayoutParams.WRAP_CONTENT
                       ).apply { marginStart = (6 * d).toInt() }
                   }
                   val at = parent.indexOfChild(binding.infoExpandButton)
                   if (at >= 0) parent.addView(btn, at) else parent.addView(btn)
              }
              btn.text = activity.getString(R.string.watch_full_vod)
              btn.visibility = View.VISIBLE
              btn.setOnClickListener {
                   watchFullVod(vodId, offsetSeconds, fullChannel = fullChannel) 
               }
         }
    }

    private fun watchFullVod(vodId: String, offsetSeconds: Long, fullChannel: dev.xacnio.kciktv.shared.data.model.ChannelDetailResponse? = null) {
         activity.showLoading()
         lifecycleScope.launch {
             repository.getVideo(vodId).onSuccess { video ->
                 withContext(Dispatchers.Main) {
                      val vChannel = video.channel
                      val currentChannel = if (vChannel != null) {
                          ChannelItem(
                              id = vChannel.id?.toString() ?: "0",
                              slug = vChannel.slug ?: "unknown",
                              username = vChannel.username ?: "unknown",
                              title = video.sessionTitle ?: "VOD",
                              viewerCount = video.views ?: 0,
                              thumbnailUrl = video.thumbnail?.src,
                              profilePicUrl = vChannel.profilePicture,
                              playbackUrl = null,
                              categoryName = video.categories?.firstOrNull()?.name,
                              categorySlug = video.categories?.firstOrNull()?.slug,
                              language = video.language
                          )
                      } else {
                          activity.currentChannel ?: ChannelItem(
                              id = "0",
                              slug = "unknown", 
                              username = "unknown",
                              title = "Saved Video",
                              viewerCount = 0,
                              thumbnailUrl = null,
                              profilePicUrl = null,
                              playbackUrl = null,
                              categoryName = null,
                              categorySlug = null,
                              language = null
                          )
                      }
                      
                       playVideo(video, fullChannel ?: currentChannel, offsetSeconds * 1000L)
                 }
             }.onFailure {
                 withContext(Dispatchers.Main) {
                      Toast.makeText(activity, activity.getString(R.string.video_load_failed), Toast.LENGTH_SHORT).show()
                 }
             }
         }
    }
    private fun refreshChatIdentity(channelSlug: String, fullChannel: dev.xacnio.kciktv.shared.data.model.ChannelDetailResponse? = null) {
        lifecycleScope.launch(Dispatchers.IO) {
            val token = prefs.authToken ?: return@launch
            
            if (fullChannel != null) {
                fullChannel.subscriberBadges?.let { badges ->
                    val badgeMap = badges.associate { (it.months ?: 0) to (it.badgeImage?.src ?: "") }
                    withContext(Dispatchers.Main) {
                        activity.chatUiManager.chatAdapter.setSubscriberBadges(badgeMap)
                    }
                }
            } else {
                // Chat info carries the subscriber badge icons.
                try {
                    repository.getChatInfo(channelSlug, token).onSuccess { chatInfo ->
                        withContext(Dispatchers.Main) {
                            activity.chatUiManager.chatAdapter.setSubscriberBadges(chatInfo.subscriberBadges)
                        }
                    }.onFailure { e ->
                        Log.e(TAG, "ChatInfo fetch failed for $channelSlug: ${e.message}")
                    }
                } catch (e: Exception) {
                    Log.e(TAG, "Error fetching chat badges", e)
                }
            }

            // Moderator/identity info for this user-channel pair.
            try {
                repository.getChannelUserMe(channelSlug, token).onSuccess { me ->
                    withContext(Dispatchers.Main) {
                        val badges = mutableListOf<dev.xacnio.kciktv.shared.data.model.ChatBadge>()
                        if (me.isBroadcaster == true) badges.add(dev.xacnio.kciktv.shared.data.model.ChatBadge("broadcaster", "Broadcaster", null))
                        if (me.isModerator == true) badges.add(dev.xacnio.kciktv.shared.data.model.ChatBadge("moderator", "Moderator", null))
                        if (me.isSuperAdmin == true) badges.add(dev.xacnio.kciktv.shared.data.model.ChatBadge("staff", "Staff", null))
                        if (me.subscription != null) badges.add(dev.xacnio.kciktv.shared.data.model.ChatBadge("subscriber", "Subscriber", null))
                        
                        val sender = dev.xacnio.kciktv.shared.data.model.ChatSender(
                            id = prefs.userId,
                            username = prefs.username ?: "User",
                            color = "#53fc18",
                            badges = badges
                        )
                        activity.chatUiManager.setCurrentUserSender(sender)
                        val isMod = me.isModerator == true || me.isBroadcaster == true
                        activity.chatUiManager.setModeratorStatus(isMod)
                    }
                }.onFailure { e ->
                    Log.e(TAG, "Identity fetch failed for $channelSlug: ${e.message}")
                }
            } catch (e: Exception) {
                Log.e(TAG, "Error fetching user identity", e)
            }
        }
    }
}