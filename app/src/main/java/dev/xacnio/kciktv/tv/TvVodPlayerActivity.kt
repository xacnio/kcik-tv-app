/**
 * File: TvVodPlayerActivity.kt
 *
 * Description: Fullscreen past-broadcast (VOD) playback for Android TV.
 * OK / play-pause toggles playback, left / right (and rewind / fast-forward) seek,
 * holding them seeks faster. Down moves to the Chat / Speed / Quality actions, Back leaves them
 * and then returns to the channel profile. Chat is replayed in sync with the video.
 * Also plays clips, and the ongoing broadcast from its DVR archive ("rewind" from live).
 * Watch progress is shared with the mobile UI through [AppPreferences].
 *
 * Author: Xacnio
 *
 */
package dev.xacnio.kciktv.tv

import android.content.Context
import android.content.Intent
import android.content.res.ColorStateList
import android.graphics.Color
import android.graphics.drawable.GradientDrawable
import android.net.Uri
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.view.KeyEvent
import android.view.View
import android.view.ViewGroup
import android.widget.Toast
import androidx.fragment.app.FragmentActivity
import androidx.lifecycle.lifecycleScope
import androidx.recyclerview.widget.LinearLayoutManager
import com.amazonaws.ivs.player.Cue
import com.amazonaws.ivs.player.Player
import com.amazonaws.ivs.player.PlayerException
import com.amazonaws.ivs.player.Quality
import com.amazonaws.ivs.player.ResizeMode
import com.bumptech.glide.Glide
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.databinding.ActivityTvVodPlayerBinding
import dev.xacnio.kciktv.databinding.ItemTvVodActionBinding
import dev.xacnio.kciktv.shared.data.prefs.AppPreferences
import dev.xacnio.kciktv.shared.data.repository.ChannelRepository
import dev.xacnio.kciktv.shared.ui.adapter.ChatAdapter
import dev.xacnio.kciktv.shared.ui.adapter.GenericSelectionAdapter
import dev.xacnio.kciktv.shared.ui.adapter.SelectionItem
import dev.xacnio.kciktv.shared.util.DateParseUtils
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.nio.ByteBuffer
import java.util.Locale

class TvVodPlayerActivity : FragmentActivity() {

    companion object {
        private const val EXTRA_VIDEO_ID = "video_id"
        private const val EXTRA_TITLE = "title"
        private const val EXTRA_THUMBNAIL = "thumbnail"
        private const val EXTRA_CHANNEL_SLUG = "channel_slug"
        private const val EXTRA_CHANNEL_NAME = "channel_name"
        private const val EXTRA_CHANNEL_ID = "channel_id"
        private const val EXTRA_PROFILE_PIC = "profile_pic"
        private const val EXTRA_CATEGORY_NAME = "category_name"
        private const val EXTRA_CATEGORY_SLUG = "category_slug"
        private const val EXTRA_START_MS = "start_ms"
        /** Set for clips: a directly playable URL, no URL resolving and no saved progress. */
        private const val EXTRA_DIRECT_URL = "direct_url"
        /** Broadcast start, e.g. "2026-12-11 23:26:07" (UTC); used for chat replay. */
        private const val EXTRA_STREAM_START = "stream_start"
        /** Rewind mode: plays the live broadcast's DVR archive, starting near the live edge. */
        private const val EXTRA_DVR = "dvr"
        /** DVR playback starts this far behind the live edge. */
        private const val DVR_START_BEHIND_MS = 20_000L

        private const val PREF_CHAT_VISIBLE = "tv_vod_chat_visible"
        private const val PREF_FILL_SCREEN = "tv_vod_fill_screen"
        private const val CHAT_WIDTH_DP = 300
        private val SPEEDS = listOf(0.5f, 0.75f, 1f, 1.25f, 1.5f, 2f)

        private const val HUD_HIDE_DELAY_MS = 4_000L
        private const val SEEK_APPLY_DELAY_MS = 450L
        private const val PROGRESS_SAVE_INTERVAL_MS = 10_000L
        /** Progress closer than this to the end counts as finished and is not kept. */
        private const val END_MARGIN_MS = 10_000L

        fun intent(
            context: Context,
            videoId: String,
            title: String?,
            thumbnailUrl: String?,
            channelSlug: String,
            channelName: String?,
            channelId: String?,
            profilePicUrl: String?,
            categoryName: String?,
            categorySlug: String?,
            startPositionMs: Long,
            streamStart: String? = null
        ): Intent = Intent(context, TvVodPlayerActivity::class.java)
            .putExtra(EXTRA_VIDEO_ID, videoId)
            .putExtra(EXTRA_TITLE, title)
            .putExtra(EXTRA_THUMBNAIL, thumbnailUrl)
            .putExtra(EXTRA_CHANNEL_SLUG, channelSlug)
            .putExtra(EXTRA_CHANNEL_NAME, channelName)
            .putExtra(EXTRA_CHANNEL_ID, channelId)
            .putExtra(EXTRA_PROFILE_PIC, profilePicUrl)
            .putExtra(EXTRA_CATEGORY_NAME, categoryName)
            .putExtra(EXTRA_CATEGORY_SLUG, categorySlug)
            .putExtra(EXTRA_START_MS, startPositionMs)
            .putExtra(EXTRA_STREAM_START, streamStart)

        fun clipIntent(
            context: Context,
            clipId: String,
            url: String,
            title: String?,
            channelName: String?,
            channelSlug: String?
        ): Intent =
            Intent(context, TvVodPlayerActivity::class.java)
                .putExtra(EXTRA_VIDEO_ID, clipId)
                .putExtra(EXTRA_CHANNEL_SLUG, channelSlug)
                .putExtra(EXTRA_DIRECT_URL, url)
                .putExtra(EXTRA_TITLE, title)
                .putExtra(EXTRA_CHANNEL_NAME, channelName)

        /** Rewinds the ongoing broadcast of [channelSlug]; Back or reaching the end returns to live. */
        fun dvrIntent(context: Context, channelSlug: String, channelName: String?, title: String?, profilePicUrl: String?): Intent =
            Intent(context, TvVodPlayerActivity::class.java)
                .putExtra(EXTRA_DVR, true)
                .putExtra(EXTRA_CHANNEL_SLUG, channelSlug)
                .putExtra(EXTRA_CHANNEL_NAME, channelName)
                .putExtra(EXTRA_TITLE, title)
                .putExtra(EXTRA_PROFILE_PIC, profilePicUrl)
    }

    private lateinit var binding: ActivityTvVodPlayerBinding
    private lateinit var prefs: AppPreferences
    private val repository = ChannelRepository()
    private var player: Player? = null
    private lateinit var videoId: String
    private var directUrl: String? = null
    private val isClip get() = directUrl != null
    private var isDvr = false
    /** Only past broadcasts keep a watch position. */
    private val savesProgress get() = !isClip && !isDvr
    /** In DVR mode: seek this far behind the end once the archive is ready. */
    private var pendingStartFromEndMs = 0L
    /** Wall-clock time of position 0, once known (used for "behind live" in DVR mode). */
    private var streamStartMs = 0L

    private val handler = Handler(Looper.getMainLooper())
    /** Position to seek to once the stream is ready (resume, or recovery after an error). */
    private var pendingStartMs = 0L
    /** Seek target while left/right is being pressed; applied after a short pause. */
    private var pendingSeekMs: Long? = null
    private var recoveredFromError = false

    private val chatAdapter = ChatAdapter()
    private var chatReplay: TvVodChatReplay? = null
    private var chatVisible = false
    private var playbackUrl: String? = null
    /** Action button that opened the selection popup; focus returns to it. */
    private var popupOwner: View? = null

    private val hideHudRunnable = Runnable {
        if (player?.state == Player.State.PLAYING && pendingSeekMs == null && !actionsFocused() && !qualityOpen()) {
            binding.vodHud.visibility = View.GONE
        }
    }
    private val hudTicker = object : Runnable {
        override fun run() {
            updateHud()
            if (binding.vodHud.visibility == View.VISIBLE) handler.postDelayed(this, 500L)
        }
    }
    private val applySeekRunnable = Runnable { applyPendingSeek() }
    private val saveProgressRunnable = object : Runnable {
        override fun run() {
            saveProgress()
            handler.postDelayed(this, PROGRESS_SAVE_INTERVAL_MS)
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        binding = ActivityTvVodPlayerBinding.inflate(layoutInflater)
        setContentView(binding.root)
        prefs = AppPreferences(this)

        videoId = intent.getStringExtra(EXTRA_VIDEO_ID).orEmpty()
        isDvr = intent.getBooleanExtra(EXTRA_DVR, false)
        if (isDvr) pendingStartFromEndMs = DVR_START_BEHIND_MS
        if (videoId.isBlank() && !isDvr) {
            finish()
            return
        }
        binding.vodHudChannel.text = intent.getStringExtra(EXTRA_CHANNEL_NAME).orEmpty()
        binding.vodHudTitle.text = intent.getStringExtra(EXTRA_TITLE) ?: getString(R.string.vod_title)
        intent.getStringExtra(EXTRA_PROFILE_PIC)?.takeIf { it.isNotBlank() }?.let { url ->
            binding.vodHudAvatar.visibility = View.VISIBLE
            Glide.with(this).load(url).circleCrop().into(binding.vodHudAvatar)
        }
        binding.vodHudLiveBadge.visibility = if (isDvr) View.VISIBLE else View.GONE
        val accent = prefs.themeColor
        binding.vodHudProgress.progressTintList = ColorStateList.valueOf(accent)
        binding.vodSeekThumb.background = GradientDrawable().apply {
            shape = GradientDrawable.OVAL
            setColor(accent)
            setStroke((2 * resources.displayMetrics.density).toInt(), Color.WHITE)
        }
        pendingStartMs = intent.getLongExtra(EXTRA_START_MS, 0L)
        directUrl = intent.getStringExtra(EXTRA_DIRECT_URL)?.takeIf { it.isNotBlank() }

        binding.vodPlayerView.controlsEnabled = false
        player = binding.vodPlayerView.player.apply {
            setAutoQualityMode(true)
            addListener(playerListener)
        }

        // The root holds focus while watching so OK toggles playback instead of
        // clicking an action button; Down moves focus to the actions.
        binding.root.isFocusable = true
        binding.root.isFocusableInTouchMode = true
        if (android.os.Build.VERSION.SDK_INT >= 26) binding.root.defaultFocusHighlightEnabled = false
        binding.root.requestFocus()

        binding.vodChatList.layoutManager = LinearLayoutManager(this).apply { stackFromEnd = true }
        binding.vodChatList.adapter = chatAdapter
        binding.vodChatList.itemAnimator = null
        if (isDvr) {
            setupAction(binding.btnVodLive, R.drawable.ic_live) { finish() }
            binding.btnVodLive.actionLabel.setText(R.string.pip_action_return_to_live)
            binding.btnVodLive.root.visibility = View.VISIBLE
        }
        setupAction(binding.btnVodChat, R.drawable.ic_chat) { setChatVisible(!chatVisible) }
        setupAction(binding.btnVodSpeed, R.drawable.ic_tv_speed) { showSpeedMenu() }
        setupAction(binding.btnVodQuality, R.drawable.ic_settings) { showQualityMenu() }
        setupAction(binding.btnVodFormat, R.drawable.ic_tv_aspect_ratio) { setFillScreen(!fillScreen) }
        binding.btnVodChat.actionLabel.setText(R.string.go_to_chat)
        updateSpeedLabel()
        setFillScreen(prefsFile().getBoolean(PREF_FILL_SCREEN, false), save = false)
        updateQualityLabel()
        setChatVisible(prefsFile().getBoolean(PREF_CHAT_VISIBLE, true), save = false)

        showHud()
        loadPlayback()
        loadChatBadges()
    }

    /** Resolves a fresh signed manifest; the URLs expire, so this is also used to recover. */
    private fun loadPlayback() {
        binding.vodLoading.visibility = View.VISIBLE
        directUrl?.let { url ->
            player?.load(Uri.parse(url))
            player?.play()
            startChatReplay(url)
            return
        }
        lifecycleScope.launch {
            if (isDvr && videoId.isBlank()) {
                videoId = resolveLiveVideoId() ?: run {
                    Toast.makeText(this@TvVodPlayerActivity, R.string.dvr_not_available, Toast.LENGTH_SHORT).show()
                    finish()
                    return@launch
                }
            }
            repository.getVideoPlaybackUrl(videoId, preferDvr = isDvr)
                .onSuccess { url ->
                    player?.load(Uri.parse(url))
                    player?.play()
                    if (playbackUrl == null) startChatReplay(url)
                    playbackUrl = url
                }
                .onFailure {
                    Toast.makeText(this@TvVodPlayerActivity, R.string.video_url_not_found, Toast.LENGTH_SHORT).show()
                    finish()
                }
        }
    }

    /** The video id of the ongoing broadcast, for its DVR archive. */
    private suspend fun resolveLiveVideoId(): String? {
        val slug = intent.getStringExtra(EXTRA_CHANNEL_SLUG)?.takeIf { it.isNotBlank() } ?: return null
        val details = repository.getChannelDetails(slug).getOrNull() ?: return null
        val live = details.livestream ?: return null
        if (intent.getStringExtra(EXTRA_CHANNEL_ID) == null) intent.putExtra(EXTRA_CHANNEL_ID, details.id?.toString())
        if (intent.getStringExtra(EXTRA_TITLE).isNullOrBlank()) live.sessionTitle?.let { binding.vodHudTitle.text = it }
        val videos = repository.getChannelVideos(slug).getOrNull().orEmpty()
        val match = videos.find { it.id == live.id } ?: videos.firstOrNull { it.isLive == true }
        return (match?.video?.uuid ?: match?.uuid)?.takeIf { it.isNotBlank() }
    }

    private val playerListener = object : Player.Listener() {
        override fun onStateChanged(state: Player.State) {
            when (state) {
                Player.State.READY, Player.State.PLAYING -> {
                    if (pendingStartMs > 0L) {
                        player?.seekTo(pendingStartMs)
                        pendingStartMs = 0L
                    } else if (pendingStartFromEndMs > 0L && (player?.duration ?: 0L) > 0L) {
                        val duration = player?.duration ?: 0L
                        player?.seekTo((duration - pendingStartFromEndMs).coerceAtLeast(0L))
                        pendingStartFromEndMs = 0L
                    }
                }
                else -> Unit
            }
            when (state) {
                Player.State.BUFFERING -> binding.vodLoading.visibility = View.VISIBLE
                Player.State.READY, Player.State.PLAYING, Player.State.ENDED -> binding.vodLoading.visibility = View.GONE
                else -> Unit // IDLE is also the paused state; keep whatever is shown.
            }
            if (state == Player.State.PLAYING) {
                binding.vodPausedIcon.visibility = View.GONE
                recoveredFromError = false
                scheduleHudHide()
            }
            if (state == Player.State.ENDED) {
                // A finished DVR archive has caught up with live: go back to the live player.
                if (savesProgress) prefs.removeVodProgress(videoId)
                finish()
            }
            updateHud()
        }

        override fun onError(exception: PlayerException) {
            // A signed manifest may have expired during a long session: resolve it again once.
            if (!recoveredFromError && !isClip) {
                recoveredFromError = true
                pendingStartMs = player?.position ?: 0L
                loadPlayback()
            } else {
                Toast.makeText(this@TvVodPlayerActivity, R.string.video_load_failed, Toast.LENGTH_SHORT).show()
                finish()
            }
        }

        override fun onQualityChanged(quality: Quality) { updateQualityLabel() }
        override fun onCue(cue: Cue) {}
        override fun onDurationChanged(duration: Long) { updateHud() }
        override fun onMetadata(type: String, data: ByteBuffer) {}
        override fun onRebuffering() {}
        override fun onSeekCompleted(position: Long) { updateHud() }
        override fun onVideoSizeChanged(width: Int, height: Int) {}
        override fun onAnalyticsEvent(name: String, properties: String) {}
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent?): Boolean {
        val repeat = event?.repeatCount ?: 0
        if (keyCode == KeyEvent.KEYCODE_BACK) {
            when {
                qualityOpen() -> { hideQualityMenu(); return true }
                actionsFocused() -> { leaveActions(); return true }
            }
            return super.onKeyDown(keyCode, event)
        }
        // While the quality list or an action button has focus, arrows move focus.
        if (qualityOpen()) {
            showHud()
            return super.onKeyDown(keyCode, event)
        }
        if (actionsFocused()) {
            showHud()
            when (keyCode) {
                KeyEvent.KEYCODE_DPAD_UP -> { leaveActions(); return true }
                KeyEvent.KEYCODE_DPAD_DOWN -> return true
                KeyEvent.KEYCODE_DPAD_LEFT -> if (firstAction().hasFocus()) return true
                KeyEvent.KEYCODE_DPAD_RIGHT -> if (binding.btnVodFormat.root.hasFocus()) return true
            }
            return super.onKeyDown(keyCode, event)
        }
        when (keyCode) {
            KeyEvent.KEYCODE_DPAD_CENTER, KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_NUMPAD_ENTER,
            KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE -> {
                if (repeat == 0) togglePlayPause()
                return true
            }
            KeyEvent.KEYCODE_MEDIA_PLAY -> { player?.play(); showHud(); return true }
            KeyEvent.KEYCODE_MEDIA_PAUSE -> { pause(); return true }
            KeyEvent.KEYCODE_DPAD_LEFT, KeyEvent.KEYCODE_MEDIA_REWIND -> {
                seekBy(-seekStepMs(repeat))
                return true
            }
            KeyEvent.KEYCODE_DPAD_RIGHT, KeyEvent.KEYCODE_MEDIA_FAST_FORWARD -> {
                seekBy(seekStepMs(repeat))
                return true
            }
            in KeyEvent.KEYCODE_0..KeyEvent.KEYCODE_9 -> {
                seekToPercent((keyCode - KeyEvent.KEYCODE_0) * 10)
                return true
            }
            KeyEvent.KEYCODE_DPAD_DOWN, KeyEvent.KEYCODE_MENU -> {
                showHud()
                firstAction().requestFocus()
                return true
            }
            KeyEvent.KEYCODE_DPAD_UP, KeyEvent.KEYCODE_INFO -> {
                showHud()
                return true
            }
        }
        return super.onKeyDown(keyCode, event)
    }

    /**
     * 10 s per press. Holding the key speeds up to 30 s, 1 min, 5 min and 10 min per key
     * repeat (about 20 per second), so five hours pass in a few seconds of holding.
     */
    private fun seekStepMs(repeat: Int): Long = when {
        repeat >= 50 -> 600_000L
        repeat >= 30 -> 300_000L
        repeat >= 15 -> 60_000L
        repeat >= 5 -> 30_000L
        else -> 10_000L
    }

    /** Number keys jump to 0 %, 10 % … 90 % of the video. */
    private fun seekToPercent(percent: Int) {
        val duration = player?.duration?.takeIf { it > 0L } ?: return
        pendingSeekMs = duration * percent / 100
        showHud()
        handler.removeCallbacks(applySeekRunnable)
        handler.postDelayed(applySeekRunnable, SEEK_APPLY_DELAY_MS)
    }

    private fun seekBy(deltaMs: Long) {
        val p = player ?: return
        val duration = p.duration.takeIf { it > 0L } ?: return
        val base = pendingSeekMs ?: p.position
        pendingSeekMs = (base + deltaMs).coerceIn(0L, (duration - 1_000L).coerceAtLeast(0L))
        showHud()
        handler.removeCallbacks(applySeekRunnable)
        handler.postDelayed(applySeekRunnable, SEEK_APPLY_DELAY_MS)
    }

    private fun applyPendingSeek() {
        val target = pendingSeekMs ?: return
        pendingSeekMs = null
        player?.seekTo(target)
        updateHud()
        scheduleHudHide()
    }

    private fun togglePlayPause() {
        val p = player ?: return
        if (p.state == Player.State.PLAYING || p.state == Player.State.BUFFERING) pause()
        else {
            p.play()
            binding.vodPausedIcon.visibility = View.GONE
            showHud()
        }
    }

    private fun pause() {
        player?.pause()
        binding.vodPausedIcon.visibility = View.VISIBLE
        saveProgress()
        showHud()
    }

    private fun showHud() {
        binding.vodHud.visibility = View.VISIBLE
        handler.removeCallbacks(hudTicker)
        handler.post(hudTicker)
        scheduleHudHide()
    }

    private fun scheduleHudHide() {
        handler.removeCallbacks(hideHudRunnable)
        handler.postDelayed(hideHudRunnable, HUD_HIDE_DELAY_MS)
    }

    private fun updateHud() {
        val p = player ?: return
        val duration = p.duration.coerceAtLeast(0L)
        val position = pendingSeekMs ?: p.position
        val fraction = if (duration > 0L) (position.toFloat() / duration).coerceIn(0f, 1f) else 0f
        binding.vodHudProgress.progress = (fraction * 1000).toInt()
        if (duration <= 0L) {
            binding.vodHudTime.text = ""
            binding.vodHudDuration.text = ""
        } else {
            binding.vodHudTime.text = formatTime(position)
            // DVR: how far behind live; otherwise the total length.
            binding.vodHudDuration.text = if (isDvr) {
                val behind = if (streamStartMs > 0L) System.currentTimeMillis() - (streamStartMs + position) else duration - position
                "-" + formatTime(behind.coerceAtLeast(0L))
            } else formatTime(duration)
        }

        // Thumb and, while seeking, the target time above it.
        val track = binding.vodHudProgress
        val thumb = binding.vodSeekThumb
        val x = track.left + fraction * track.width
        thumb.translationX = x - thumb.width / 2f
        val chip = binding.vodSeekChip
        val target = pendingSeekMs
        if (target != null && duration > 0L) {
            val delta = target - p.position
            val sign = if (delta >= 0) "+" else "-"
            chip.text = "${formatTime(target)}  ($sign${formatTime(kotlin.math.abs(delta))})"
            chip.visibility = View.VISIBLE
            val area = binding.vodSeekArea.width.toFloat()
            chip.translationX = (x - chip.width / 2f).coerceIn(0f, (area - chip.width).coerceAtLeast(0f))
            thumb.scaleX = 1.3f
            thumb.scaleY = 1.3f
        } else {
            chip.visibility = View.INVISIBLE
            thumb.scaleX = 1f
            thumb.scaleY = 1f
        }
    }

    private fun saveProgress() {
        if (!savesProgress || videoId.isBlank()) return
        val p = player ?: return
        val duration = p.duration
        val position = p.position
        if (duration <= 0L || position <= 0L) return
        if (duration - position < END_MARGIN_MS) {
            prefs.removeVodProgress(videoId)
            return
        }
        prefs.saveVodProgress(
            AppPreferences.VodWatchState(
                videoId = videoId,
                videoTitle = intent.getStringExtra(EXTRA_TITLE),
                thumbnailUrl = intent.getStringExtra(EXTRA_THUMBNAIL),
                duration = duration,
                watchedDuration = position,
                // Signed playback URLs expire; players resolve a fresh one from the video id.
                sourceUrl = null,
                channelName = intent.getStringExtra(EXTRA_CHANNEL_NAME),
                channelSlug = intent.getStringExtra(EXTRA_CHANNEL_SLUG),
                profilePic = intent.getStringExtra(EXTRA_PROFILE_PIC),
                categoryName = intent.getStringExtra(EXTRA_CATEGORY_NAME),
                categorySlug = intent.getStringExtra(EXTRA_CATEGORY_SLUG),
                channelId = intent.getStringExtra(EXTRA_CHANNEL_ID)
            )
        )
    }

    private fun actionsFocused() = actionViews().any { it.hasFocus() }

    private fun actionViews() = listOf(binding.btnVodLive.root, binding.btnVodChat.root, binding.btnVodSpeed.root, binding.btnVodQuality.root, binding.btnVodFormat.root)

    private fun firstAction(): View = if (isDvr) binding.btnVodLive.root else binding.btnVodChat.root

    private fun prefsFile() = getSharedPreferences("kick_tv_prefs", MODE_PRIVATE)

    /** Round icon that fills with the theme colour when focused, like the live quick menu. */
    private fun setupAction(action: ItemTvVodActionBinding, icon: Int, onClick: () -> Unit) {
        action.actionIcon.setImageResource(icon)
        action.root.setOnClickListener { onClick() }
        val idle = Color.parseColor("#BBBBBB")
        fun paint(focused: Boolean) {
            action.actionCircle.background = GradientDrawable().apply {
                shape = GradientDrawable.OVAL
                setColor(if (focused) prefs.themeColor else Color.parseColor("#33FFFFFF"))
            }
            action.actionIcon.setColorFilter(if (focused) Color.WHITE else idle)
            action.actionLabel.setTextColor(if (focused) Color.WHITE else idle)
        }
        paint(false)
        action.root.setOnFocusChangeListener { _, has ->
            paint(has)
            if (has) showHud()
        }
    }

    // --- Video format ---

    private var fillScreen = false

    private fun setFillScreen(fill: Boolean, save: Boolean = true) {
        fillScreen = fill
        binding.vodPlayerView.resizeMode = if (fill) ResizeMode.FILL else ResizeMode.FIT
        binding.btnVodFormat.actionLabel.text = if (fill) getString(R.string.format_fit) else "16:9"
        if (save) prefsFile().edit().putBoolean(PREF_FILL_SCREEN, fill).apply()
    }

    private fun qualityOpen() = binding.vodQualityPopup.visibility == View.VISIBLE

    private fun leaveActions() {
        binding.root.requestFocus()
        scheduleHudHide()
    }

    // --- Quality ---

    private fun showQualityMenu() {
        val p = player ?: return
        val qualities = p.qualities.toList().sortedWith(compareByDescending<Quality> { it.height }.thenByDescending { it.framerate })
        if (qualities.isEmpty()) return
        val auto = p.isAutoQualityMode
        val items = mutableListOf(SelectionItem("auto", getString(R.string.auto), auto))
        qualities.forEach { q -> items.add(SelectionItem(q.name, q.name.uppercase(), !auto && p.quality.name == q.name, q)) }
        showSelection(binding.btnVodQuality.root, items) { item ->
            if (item.id == "auto") player?.setAutoQualityMode(true)
            else (item.payload as? Quality)?.let { player?.setQuality(it) }
            updateQualityLabel()
        }
    }

    private fun showSpeedMenu() {
        val p = player ?: return
        val current = p.playbackRate
        val items = SPEEDS.map { rate -> SelectionItem(rate.toString(), speedLabel(rate), kotlin.math.abs(rate - current) < 0.01f, rate) }
        showSelection(binding.btnVodSpeed.root, items) { item ->
            (item.payload as? Float)?.let { player?.playbackRate = it }
            updateSpeedLabel()
        }
    }

    private fun speedLabel(rate: Float): String =
        getString(R.string.speed_x_format, if (rate % 1f == 0f) rate.toInt().toString() else rate.toString())

    private fun updateSpeedLabel() {
        binding.btnVodSpeed.actionLabel.text = speedLabel(player?.playbackRate ?: 1f)
    }

    private fun showSelection(owner: View, items: List<SelectionItem>, onPick: (SelectionItem) -> Unit) {
        popupOwner = owner
        binding.vodQualityList.layoutManager = LinearLayoutManager(this)
        binding.vodQualityList.adapter = GenericSelectionAdapter(items, prefs.themeColor) { item ->
            onPick(item)
            hideQualityMenu()
        }
        binding.vodQualityPopup.visibility = View.VISIBLE
        // Open above the button that asked for it.
        binding.vodQualityPopup.post {
            val ownerLoc = IntArray(2).also { owner.getLocationInWindow(it) }
            val stageLoc = IntArray(2).also { binding.vodStage.getLocationInWindow(it) }
            val popup = binding.vodQualityPopup
            val left = ownerLoc[0] - stageLoc[0] + owner.width / 2f - popup.width / 2f
            val max = (binding.vodStage.width - popup.width).toFloat().coerceAtLeast(0f)
            popup.translationX = left.coerceIn(0f, max) - popup.left
        }
        showHud()
        val selected = items.indexOfFirst { it.isSelected }.coerceAtLeast(0)
        binding.vodQualityList.post {
            binding.vodQualityList.findViewHolderForAdapterPosition(selected)?.itemView?.requestFocus()
        }
    }

    private fun hideQualityMenu() {
        binding.vodQualityPopup.visibility = View.GONE
        (popupOwner ?: binding.btnVodQuality.root).requestFocus()
    }

    private fun updateQualityLabel() {
        val p = player
        val current = p?.quality?.takeIf { it.height > 0 }?.let { "${it.height}p" }
        val label = when {
            p == null || current == null -> getString(R.string.auto)
            p.isAutoQualityMode -> "${getString(R.string.auto)} · $current"
            else -> current
        }
        binding.btnVodQuality.actionLabel.text = label
    }

    // --- Chat replay ---

    private fun setChatVisible(visible: Boolean, save: Boolean = true) {
        chatVisible = visible
        binding.vodChatPanel.visibility = if (visible) View.VISIBLE else View.GONE
        // Reassigning the params makes the relative (end) margin resolve again.
        binding.vodStage.layoutParams = (binding.vodStage.layoutParams as ViewGroup.MarginLayoutParams).apply {
            marginEnd = if (visible) (CHAT_WIDTH_DP * resources.displayMetrics.density).toInt() else 0
        }
        if (visible) chatReplay?.start() else chatReplay?.stop()
        if (save) prefsFile().edit().putBoolean(PREF_CHAT_VISIBLE, visible).apply()
    }

    private fun loadChatBadges() {
        val slug = intent.getStringExtra(EXTRA_CHANNEL_SLUG)?.takeIf { it.isNotBlank() } ?: return
        lifecycleScope.launch {
            repository.getChatInfo(slug).onSuccess { chatAdapter.setSubscriberBadges(it.subscriberBadges) }
        }
    }

    /** Works out the channel and the wall-clock time of position 0, then starts the replay. */
    private fun startChatReplay(url: String) {
        lifecycleScope.launch {
            var channelId: Long? = intent.getStringExtra(EXTRA_CHANNEL_ID)?.toLongOrNull()
            var startMs = 0L
            if (isClip) {
                repository.getClipPlayDetails(videoId).getOrNull()?.clip?.let { clip ->
                    channelId = clip.channelId ?: channelId
                    startMs = parseTime(clip.startedAt)
                }
            } else {
                // The playlist's program date is exact; the listed start time is a fallback.
                startMs = withContext(Dispatchers.IO) { hlsStartTime(url) } ?: 0L
                if (startMs <= 0L) startMs = parseTime(intent.getStringExtra(EXTRA_STREAM_START))
            }
            if (channelId == null) {
                intent.getStringExtra(EXTRA_CHANNEL_SLUG)?.takeIf { it.isNotBlank() }?.let { slug ->
                    channelId = repository.getChannelDetails(slug).getOrNull()?.id?.toLong()
                }
            }
            if (startMs > 0L) streamStartMs = startMs
            val id = channelId ?: return@launch
            if (startMs <= 0L || isFinishing) return@launch
            chatReplay?.stop()
            chatReplay = TvVodChatReplay(lifecycleScope, repository, chatAdapter, binding.vodChatList, id, startMs) {
                player?.position
            }
            if (chatVisible) chatReplay?.start()
        }
    }

    private fun parseTime(value: String?): Long {
        val v = value?.trim()?.takeIf { it.isNotEmpty() } ?: return 0L
        val iso = if (v.contains('T')) v else v.replace(' ', 'T') + ".000Z"
        return DateParseUtils.parseIsoDateWithMs(iso).takeIf { it > 0L } ?: DateParseUtils.parseIsoDate(iso)
    }

    /** Reads #EXT-X-PROGRAM-DATE-TIME from the first variant playlist. */
    private fun hlsStartTime(masterUrl: String): Long? = try {
        val master = java.net.URL(masterUrl).readText()
        val variant = master.lines().firstOrNull { it.isNotBlank() && !it.startsWith("#") }?.trim()
        variant?.let {
            val variantUrl = if (it.startsWith("http")) it else masterUrl.substringBefore('?').substringBeforeLast('/') + "/" + it
            java.net.URL(variantUrl).readText().lines()
                .firstOrNull { line -> line.startsWith("#EXT-X-PROGRAM-DATE-TIME:") }
                ?.removePrefix("#EXT-X-PROGRAM-DATE-TIME:")?.trim()
                ?.let { date -> DateParseUtils.parseIsoDateWithMs(date) }
                ?.takeIf { ms -> ms > 0L }
        }
    } catch (e: Exception) {
        null
    }

    private fun formatTime(ms: Long): String {
        val total = ms / 1000
        val h = total / 3600
        val m = (total % 3600) / 60
        val s = total % 60
        return if (h > 0) String.format(Locale.US, "%d:%02d:%02d", h, m, s)
        else String.format(Locale.US, "%02d:%02d", m, s)
    }

    override fun onStart() {
        super.onStart()
        if (chatVisible) chatReplay?.start()
        handler.postDelayed(saveProgressRunnable, PROGRESS_SAVE_INTERVAL_MS)
    }

    override fun onStop() {
        super.onStop()
        handler.removeCallbacks(saveProgressRunnable)
        chatReplay?.stop()
        saveProgress()
        player?.pause()
        binding.vodPausedIcon.visibility = View.VISIBLE
    }

    override fun onDestroy() {
        handler.removeCallbacksAndMessages(null)
        player?.removeListener(playerListener)
        player?.release()
        player = null
        super.onDestroy()
    }
}
