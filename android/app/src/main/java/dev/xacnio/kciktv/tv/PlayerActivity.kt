package dev.xacnio.kciktv.tv



import android.animation.ValueAnimator
import android.annotation.SuppressLint
import android.util.Log
import android.content.res.ColorStateList
import android.graphics.Color
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.InsetDrawable
import android.net.Uri
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.view.KeyEvent
import android.view.LayoutInflater
import android.view.View
import android.view.WindowManager
import android.view.ViewGroup
import android.view.animation.AccelerateDecelerateInterpolator
import android.view.animation.DecelerateInterpolator
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.TextView
import android.widget.Toast
import android.widget.CheckBox
import android.widget.LinearLayout
import androidx.fragment.app.FragmentActivity
import androidx.lifecycle.lifecycleScope
import androidx.recyclerview.widget.LinearLayoutManager
import androidx.recyclerview.widget.RecyclerView
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import com.amazonaws.ivs.player.Cue
import com.amazonaws.ivs.player.Player
import com.amazonaws.ivs.player.PlayerException
import com.amazonaws.ivs.player.Quality
import com.bumptech.glide.Glide
import com.bumptech.glide.request.RequestOptions
import com.bumptech.glide.request.target.CustomTarget
import com.bumptech.glide.request.transition.Transition
import jp.wasabeef.glide.transformations.BlurTransformation
import dev.xacnio.kciktv.shared.util.CategoryUtils
import android.graphics.Bitmap
import android.graphics.drawable.Drawable
import dev.xacnio.kciktv.shared.data.chat.KcikChatWebSocket
import dev.xacnio.kciktv.shared.data.model.ChannelItem
import dev.xacnio.kciktv.shared.data.model.ChatMessage
import dev.xacnio.kciktv.shared.data.model.LivestreamResponse
import dev.xacnio.kciktv.shared.data.model.LiveStreamsResponse
import dev.xacnio.kciktv.shared.data.prefs.AppPreferences
import dev.xacnio.kciktv.shared.data.repository.AuthRepository
import dev.xacnio.kciktv.shared.data.repository.ChannelRepository
import dev.xacnio.kciktv.shared.data.repository.UpdateRepository
import dev.xacnio.kciktv.shared.data.repository.LoginResult
import dev.xacnio.kciktv.shared.data.model.GithubRelease
import dev.xacnio.kciktv.databinding.ActivityPlayerBinding
import dev.xacnio.kciktv.shared.data.api.StreamerChannelData
import dev.xacnio.kciktv.shared.util.Constants


import android.content.Intent
import androidx.core.content.FileProvider
import java.io.File
import java.io.FileOutputStream
import okhttp3.OkHttpClient
import okhttp3.Request
import kotlinx.coroutines.withContext
import dev.xacnio.kciktv.shared.ui.adapter.ChannelSidebarAdapter
import dev.xacnio.kciktv.shared.ui.adapter.ChatAdapter
import dev.xacnio.kciktv.shared.ui.adapter.GenericSelectionAdapter
import dev.xacnio.kciktv.shared.ui.adapter.SelectionItem
import kotlinx.coroutines.launch
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import dev.xacnio.kciktv.shared.util.QRUtils
import dev.xacnio.kciktv.shared.util.SupportedLanguages
import java.net.NetworkInterface
import java.net.InetAddress
import java.util.Collections
import java.nio.ByteBuffer
import java.text.SimpleDateFormat
import java.util.TimeZone
import java.util.Locale
import android.view.GestureDetector
import android.view.MotionEvent
import android.view.ScaleGestureDetector
import kotlin.math.abs
import android.app.PendingIntent
import android.app.RemoteAction
import android.app.PictureInPictureParams
import android.util.Rational
import android.content.res.Configuration
import android.content.BroadcastReceiver
import android.content.Context
import android.content.IntentFilter
import android.graphics.drawable.Icon
import android.app.Service
import android.webkit.CookieManager
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import android.webkit.JavascriptInterface
import androidx.webkit.WebSettingsCompat
import androidx.webkit.WebViewFeature
import kotlinx.coroutines.CompletableDeferred
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.RequestBody.Companion.toRequestBody
import android.os.IBinder
import android.os.PowerManager
import android.support.v4.media.session.MediaSessionCompat
import android.support.v4.media.session.PlaybackStateCompat
import android.support.v4.media.MediaMetadataCompat
import androidx.media.session.MediaButtonReceiver
import android.app.NotificationChannel
import android.app.NotificationManager
import androidx.core.app.NotificationCompat
import androidx.media.app.NotificationCompat as MediaNotificationCompat
import android.app.Notification
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.shared.PlaybackService
import dev.xacnio.kciktv.shared.data.api.UserResponse
import dev.xacnio.kciktv.shared.data.model.ChannelDetailResponse
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.BuildConfig

class PlayerActivity : FragmentActivity() {
    
    private var lastSettingsFocusId: String? = null
    private var lastSubSettingsFocusId: String? = null
    private var originalThemeColor: Int = 0

    private lateinit var binding: ActivityPlayerBinding
    private lateinit var prefs: AppPreferences
    private var ivsPlayer: Player? = null

    private val isPipMode: Boolean
        get() = android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.N && isInPictureInPictureMode

    companion object {
        private const val TAG = "PlayerActivity"
    }

    private var mediaSession: MediaSessionCompat? = null
    
    private var streamCreatedAtMillis: Long? = null
    private var serverClockOffset: Long = 0L
    private val uptimeHandler = Handler(Looper.getMainLooper())
    private val uptimeRunnable = object : Runnable {
        override fun run() {
            updateUptimeDisplay()
            uptimeHandler.postDelayed(this, 1000L)
        }
    }
    private val repository = ChannelRepository()
    private val authRepository = AuthRepository()
    private val updateRepository = UpdateRepository()
    @Volatile
    private var capturedLoginBody: String? = null
    private val KICK_USER_AGENT = "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/132.0.6834.163 Mobile Safari/537.36"
    private var loginResultDeferred: CompletableDeferred<LoginResult>? = null
    private var loadingJob: Job? = null
    
    private var allChannels = mutableListOf<ChannelItem>()
    private var currentChannelIndex = 0
    private var nextCursor: String? = null
    private var isChatVisible = false
    private var isStatsVisible = false
    
    private val hideHandler = Handler(Looper.getMainLooper())
    private val hideRunnable = Runnable { hideAllOverlays() }
    private val statsHandler = Handler(Looper.getMainLooper())
    
    private enum class MenuState { NONE, INFO, QUICK_MENU, SIDEBAR, DRAWER, LOGIN, QUALITY, SEARCH, MATURE_WARNING, STRIP }
    
    private var lastIsMobile: Boolean? = null
    private var currentState = MenuState.NONE
    private var isChannelMenu = false
    
    private enum class ListMode { GLOBAL, FOLLOWING, SEARCH }
    private var currentListMode = ListMode.GLOBAL
    
    private var sidebarContext: String = ""
    private var channelSidebarAdapter: ChannelSidebarAdapter? = null
    private var isMatureAcceptedForSession = false
    private var tagScrollAnimator: ValueAnimator? = null
    private var currentProfileBitmap: Bitmap? = null

    private val refreshHandler = Handler(Looper.getMainLooper())
    
    private var channelInputBuffer = StringBuilder()
    private val channelInputHandler = Handler(Looper.getMainLooper())
    private val channelInputRunnable = Runnable { processChannelInput() }
    
    private var retryCount = 0
    private val maxRetryCount = 10
    private val retryDelayMs = 3000L
    private val retryHandler = Handler(Looper.getMainLooper())
    
    private val stabilityHandler = Handler(Looper.getMainLooper())
    private var zeroBitrateCount = 0
    private val stabilityRunnable = object : Runnable {
        override fun run() {
            val mode = prefs.catchUpMode

            
            val currentIsMobile = isMobileDataActive()
            if (lastIsMobile != currentIsMobile) {
                checkAndApplyTrafficLimits(currentIsMobile)
                lastIsMobile = currentIsMobile
            }
            
            val player = ivsPlayer
            if (player != null && player.state == Player.State.PLAYING) {
                    if (mode != "off") {
                        val latency = player.liveLatency
                        val startThreshold = if (mode == "high") 2500L else 5000L
                        val stopThreshold = if (mode == "high") 1500L else 2500L

                        if (latency > startThreshold) {
                            if (player.playbackRate != 1.1f) {
                                Log.d("PlayerActivity", "IVS Catch-up ($mode): High Latency ($latency ms). Speeding up.")
                                player.playbackRate = 1.1f
                            }
                        } else if (latency < stopThreshold && latency > 0) {
                            if (player.playbackRate != 1.0f) {
                                Log.d("PlayerActivity", "IVS Catch-up ($mode): Latency OK ($latency ms). Normal speed.")
                                player.playbackRate = 1.0f
                            }
                        }
                    }

                    val statsStr = player.statistics.toString()
                    val bitrate = Regex("bitRate=([\\d.]+)").find(statsStr)?.groupValues?.get(1)?.toLongOrNull() ?: 0L
                    if (bitrate <= 0) {
                        zeroBitrateCount++
                        if (zeroBitrateCount >= 10) {
                            Log.w("PlayerActivity", "IVS Stability watchdog triggered: 0 bitrate for 10s. Retrying...")
                            zeroBitrateCount = 0
                            scheduleRetry()
                            return
                        }
                    } else {
                        zeroBitrateCount = 0
                    }
                    stabilityHandler.postDelayed(this, 1000L)
                }
        }
    }
    private val zapHandler = Handler(Looper.getMainLooper())
    private val zapDelayMs: Long get() = prefs.zapDelay.toLong()
    
    private var backPressedTime = 0L
    
    private val activeChannelRefreshRunnable = object : Runnable {
        override fun run() {
            refreshActiveChannelDetails()
            refreshHandler.postDelayed(this, 30000L)
        }
    }
    
    private val globalListRefreshRunnable = object : Runnable {
        override fun run() {
            refreshGlobalList()
            if (prefs.autoRefreshInterval != -1) {
                val interval = prefs.autoRefreshInterval * 60000L
                refreshHandler.postDelayed(this, interval)
            }
        }
    }
    
    private var chatAdapter: ChatAdapter? = null
    private var chatWebSocket: KcikChatWebSocket? = null
    private var mockChatSource: dev.xacnio.kciktv.shared.data.mock.MockChatSource? = null
    private val chatHandler = Handler(Looper.getMainLooper())
    private val pendingChatMessages = mutableListOf<ChatMessage>()
    private var chatConnectJob: Job? = null
    private var lastSubscribedSlug: String? = null
    
    // Quick polling to recover from short disconnects.
    private val recoveryHandler = Handler(Looper.getMainLooper())
    private var recoveryAttempts = 0
    private val maxRecoveryAttempts = 12 // 12 * 5s = 60s
    private val recoveryRunnable: Runnable = object : Runnable {
        override fun run() {
            val self = this
            if (recoveryAttempts >= maxRecoveryAttempts) {
                Log.d("PlayerActivity", "Recovery polling timed out after 1 minute.")
                stopRecoveryPolling()
                return
            }
            
            recoveryAttempts++
            if (allChannels.isEmpty()) return
            val channel = allChannels[currentChannelIndex]
            
            Log.d("PlayerActivity", "Recovery attempt $recoveryAttempts/12 for: ${channel.slug}")
            
            lifecycleScope.launch {
                repository.getChannelDetails(channel.slug).onSuccess { details ->
                    if (details.livestream != null) {
                        Log.d("PlayerActivity", "Recovery successful! Stream is back online.")
                        stopRecoveryPolling()
                        chatHandler.post {
                            val updatedChannel = channel.copy(isLive = true)
                            allChannels[currentChannelIndex] = updatedChannel
                            playCurrentChannel(useZapDelay = false, showInfo = true, keepBanner = true)
                        }
                    } else {
                        // A null livestream means the broadcast has ended; stop polling.
                        Log.d("PlayerActivity", "Recovery: Channel is officially offline (livestream null). Stopping polling.")
                        stopRecoveryPolling()
                    }
                }.onFailure {
                    recoveryHandler.postDelayed(self, 5000L)
                }
            }
        }
    }
    
    private lateinit var gestureDetector: GestureDetector
    private lateinit var scaleGestureDetector: ScaleGestureDetector
    private var isFitToScreen = false // false = 16:9 (FIT), true = Fill screen (FILL)
    
    // Pan for FILL mode.
    private var videoPanX = 0f
    private var videoPanY = 0f
    private var isPanning = false
    private var lastTouchX = 0f
    private var lastTouchY = 0f
    
    private var isBackgroundAudioEnabled = false
    private val PIP_CONTROL_ACTION = "dev.xacnio.kciktv.PIP_CONTROL"
    private val EXTRA_CONTROL_TYPE = "type"
    private val CONTROL_TYPE_PLAY_PAUSE = 1
    private val CONTROL_TYPE_LIVE = 2
    private val CONTROL_TYPE_AUDIO_ONLY = 3
    private val CONTROL_TYPE_NEXT = 4
    private val CONTROL_TYPE_PREVIOUS = 5
    
    private val CHANNEL_ID = "kciktv_playback"
    private val NOTIFICATION_ID = 42
    
    private val pipReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) {
            if (intent == null || intent.action != PIP_CONTROL_ACTION) return
            
            when (intent.getIntExtra(EXTRA_CONTROL_TYPE, 0)) {
                CONTROL_TYPE_PLAY_PAUSE -> {
                    if (ivsPlayer?.state == com.amazonaws.ivs.player.Player.State.PLAYING) {
                        ivsPlayer?.pause()
                    } else {
                        ivsPlayer?.seekTo(ivsPlayer?.duration ?: 0L)
                        ivsPlayer?.play()
                    }
                    updatePictureInPictureParams()
                    updateMediaSessionState()
                }
                CONTROL_TYPE_LIVE -> {
                    ivsPlayer?.seekTo(ivsPlayer?.duration ?: 0L)
                    ivsPlayer?.play()
                    updateMediaSessionState()
                }
                CONTROL_TYPE_AUDIO_ONLY -> {
                    isBackgroundAudioEnabled = true
                    setPowerSavingPlayback(true)
                    // Leaves PiP and hides the app.
                    moveTaskToBack(true)
                    Toast.makeText(this@PlayerActivity, getString(R.string.background_audio_active), Toast.LENGTH_SHORT).show()
                    updateMediaSessionState()
                }
                CONTROL_TYPE_NEXT -> {
                    nextChannel()
                    updateMediaSessionState()
                }
                CONTROL_TYPE_PREVIOUS -> {
                    previousChannel()
                    updateMediaSessionState()
                }
            }
        }
    }

    private val screenStateReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) {
            if (intent?.action == Intent.ACTION_SCREEN_OFF) {
                // The service is already running; just make sure power saving is on.
                if (ivsPlayer?.state == com.amazonaws.ivs.player.Player.State.PLAYING) {
                    Log.d("PlayerActivity", "Screen turned off - ensuring power saving mode")
                    setPowerSavingPlayback(true)
                }
            }
        }
    }

    private val stopPlaybackReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) {
            if (intent?.action == PlaybackService.ACTION_STOP_PLAYBACK) {
                Log.d("PlayerActivity", "Received stop playback broadcast - stopping player")
                ivsPlayer?.pause()
                isBackgroundAudioEnabled = false
            }
        }
    }

    private val powerSavingHandler = Handler(Looper.getMainLooper())
    private var powerSavingRunnable: Runnable? = null

    private fun setPowerSavingPlayback(enabled: Boolean) {
        powerSavingRunnable?.let { powerSavingHandler.removeCallbacks(it) }
        
        // Quality is left alone: switching it interrupts the audio.
        if (enabled) {
            Log.d("PlayerActivity", "Background mode: Keeping current quality for seamless audio")
        } else {
            Log.d("PlayerActivity", "Foreground mode: Resuming normal playback")
        }
    }

    private fun setupMediaSession() {
        mediaSession = MediaSessionCompat(this, "KCIKTV").apply {
            setCallback(object : MediaSessionCompat.Callback() {
                override fun onPlay() {
                    ivsPlayer?.play()
                    updateMediaSessionState()
                    updatePictureInPictureParams()
                }
                override fun onPause() {
                    ivsPlayer?.pause()
                    updateMediaSessionState()
                    updatePictureInPictureParams()
                }
                override fun onSkipToNext() {
                    nextChannel()
                }
                override fun onSkipToPrevious() {
                    previousChannel()
                }
            })
            isActive = true
        }
    }

    private fun updateMediaSessionState() {
        val isPlaying = ivsPlayer?.state == com.amazonaws.ivs.player.Player.State.PLAYING
        val state = if (isPlaying) PlaybackStateCompat.STATE_PLAYING else PlaybackStateCompat.STATE_PAUSED
        
        if (allChannels.isNotEmpty() && currentChannelIndex < allChannels.size) {
            val channel = allChannels[currentChannelIndex]
            val metadataBuilder = MediaMetadataCompat.Builder()
                .putString(MediaMetadataCompat.METADATA_KEY_TITLE, channel.username)
                .putString(MediaMetadataCompat.METADATA_KEY_ARTIST, channel.title ?: "")
            
            currentProfileBitmap?.let {
                metadataBuilder.putBitmap(MediaMetadataCompat.METADATA_KEY_ALBUM_ART, it)
                metadataBuilder.putBitmap(MediaMetadataCompat.METADATA_KEY_DISPLAY_ICON, it)
            }
            
            mediaSession?.setMetadata(metadataBuilder.build())
        }

        val stateBuilder = PlaybackStateCompat.Builder()
            .setActions(
                PlaybackStateCompat.ACTION_PLAY or
                PlaybackStateCompat.ACTION_PAUSE or
                PlaybackStateCompat.ACTION_STOP or
                PlaybackStateCompat.ACTION_PLAY_PAUSE or
                PlaybackStateCompat.ACTION_SEEK_TO or
                PlaybackStateCompat.ACTION_SKIP_TO_NEXT or
                PlaybackStateCompat.ACTION_SKIP_TO_PREVIOUS
            )
            .setState(state, PlaybackStateCompat.PLAYBACK_POSITION_UNKNOWN, 1.0f)
        
        mediaSession?.setPlaybackState(stateBuilder.build())
        
        if (isBackgroundAudioEnabled || isPipMode) {
            showNotification()
        } else {
            val notificationManager = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
            notificationManager.cancel(NOTIFICATION_ID)
            stopService(Intent(this, PlaybackService::class.java))
        }
    }

    private fun showNotification() {
        val isPlaying = ivsPlayer?.state == com.amazonaws.ivs.player.Player.State.PLAYING
        val channel = if (allChannels.isNotEmpty() && currentChannelIndex < allChannels.size) allChannels[currentChannelIndex] else null
        
        val notificationIntent = Intent(this, PlayerActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_SINGLE_TOP
        }
        val pendingIntent = PendingIntent.getActivity(this, 0, notificationIntent, PendingIntent.FLAG_IMMUTABLE)

        val previousAction = NotificationCompat.Action(android.R.drawable.ic_media_previous, getString(R.string.action_previous),
            PendingIntent.getBroadcast(this, CONTROL_TYPE_PREVIOUS,
            Intent(PIP_CONTROL_ACTION).apply { setPackage(packageName); putExtra(EXTRA_CONTROL_TYPE, CONTROL_TYPE_PREVIOUS) },
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT))

        val playPauseAction = if (isPlaying) {
            NotificationCompat.Action(android.R.drawable.ic_media_pause, getString(R.string.pause), 
                PendingIntent.getBroadcast(this, CONTROL_TYPE_PLAY_PAUSE, 
                Intent(PIP_CONTROL_ACTION).apply { setPackage(packageName); putExtra(EXTRA_CONTROL_TYPE, CONTROL_TYPE_PLAY_PAUSE) }, 
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT))
        } else {
            NotificationCompat.Action(android.R.drawable.ic_media_play, getString(R.string.play), 
                PendingIntent.getBroadcast(this, CONTROL_TYPE_PLAY_PAUSE, 
                Intent(PIP_CONTROL_ACTION).apply { setPackage(packageName); putExtra(EXTRA_CONTROL_TYPE, CONTROL_TYPE_PLAY_PAUSE) }, 
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT))
        }

        val nextAction = NotificationCompat.Action(android.R.drawable.ic_media_next, getString(R.string.action_next),
            PendingIntent.getBroadcast(this, CONTROL_TYPE_NEXT,
            Intent(PIP_CONTROL_ACTION).apply { setPackage(packageName); putExtra(EXTRA_CONTROL_TYPE, CONTROL_TYPE_NEXT) },
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT))

        // Dismissing the notification stops playback.
        val deleteIntent = Intent(this, PlaybackService::class.java).apply {
            action = "STOP"
        }
        val deletePendingIntent = PendingIntent.getService(this, 100, deleteIntent, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)

        val notification = NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(channel?.username ?: "KCIKTV")
            .setContentText(channel?.title ?: getString(R.string.live_stream))
            .setContentIntent(pendingIntent)
            .setDeleteIntent(deletePendingIntent)
            .setOngoing(isPlaying)
            .setPriority(NotificationCompat.PRIORITY_LOW)
            .setCategory(NotificationCompat.CATEGORY_SERVICE)
            .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
            .setLargeIcon(currentProfileBitmap)
            .addAction(previousAction)
            .addAction(playPauseAction)
            .addAction(nextAction)
            .setStyle(MediaNotificationCompat.MediaStyle()
                .setMediaSession(mediaSession?.sessionToken)
                .setShowActionsInCompactView(0, 1, 2))
            .build()

        val notificationManager = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        notificationManager.notify(NOTIFICATION_ID, notification)
        
        if (isBackgroundAudioEnabled && isPlaying) {
            val serviceIntent = Intent(this, PlaybackService::class.java).apply {
                putExtra("notification", notification)
                putExtra("notificationId", NOTIFICATION_ID)
            }
            if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.O) {
                startForegroundService(serviceIntent)
            } else {
                startService(serviceIntent)
            }
        }
    }

    private fun createNotificationChannel() {
        if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.O) {
            val name = "KCIKTV Playback"
            val descriptionText = "Media controls for background playback"
            val importance = NotificationManager.IMPORTANCE_LOW
            val channel = NotificationChannel(CHANNEL_ID, name, importance).apply {
                description = descriptionText
                setShowBadge(false)
            }
            val notificationManager = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
            notificationManager.createNotificationChannel(channel)
        }
    }

    /** Starts the foreground service with playback so a locked screen doesn't interrupt audio. */
    private fun startBackgroundPlayback() {
        val isPlaying = ivsPlayer?.state == com.amazonaws.ivs.player.Player.State.PLAYING
        if (!isPlaying) return
        
        val channel = if (allChannels.isNotEmpty() && currentChannelIndex < allChannels.size) allChannels[currentChannelIndex] else null
        
        val notificationIntent = Intent(this, PlayerActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_SINGLE_TOP
        }
        val pendingIntent = PendingIntent.getActivity(this, 0, notificationIntent, PendingIntent.FLAG_IMMUTABLE)

        val previousAction = NotificationCompat.Action(android.R.drawable.ic_media_previous, getString(R.string.action_previous),
            PendingIntent.getBroadcast(this, CONTROL_TYPE_PREVIOUS,
            Intent(PIP_CONTROL_ACTION).apply { setPackage(packageName); putExtra(EXTRA_CONTROL_TYPE, CONTROL_TYPE_PREVIOUS) },
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT))

        val playPauseAction = NotificationCompat.Action(android.R.drawable.ic_media_pause, getString(R.string.pause), 
            PendingIntent.getBroadcast(this, CONTROL_TYPE_PLAY_PAUSE, 
            Intent(PIP_CONTROL_ACTION).apply { setPackage(packageName); putExtra(EXTRA_CONTROL_TYPE, CONTROL_TYPE_PLAY_PAUSE) }, 
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT))

        val nextAction = NotificationCompat.Action(android.R.drawable.ic_media_next, getString(R.string.action_next),
            PendingIntent.getBroadcast(this, CONTROL_TYPE_NEXT,
            Intent(PIP_CONTROL_ACTION).apply { setPackage(packageName); putExtra(EXTRA_CONTROL_TYPE, CONTROL_TYPE_NEXT) },
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT))

        // Dismissing the notification stops playback.
        val deleteIntent = Intent(this, PlaybackService::class.java).apply {
            action = "STOP"
        }
        val deletePendingIntent = PendingIntent.getService(this, 100, deleteIntent, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)

        val notification = NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(channel?.username ?: "KCIKTV")
            .setContentText(channel?.title ?: getString(R.string.live_stream))
            .setContentIntent(pendingIntent)
            .setDeleteIntent(deletePendingIntent)
            .setOngoing(true)
            .setPriority(NotificationCompat.PRIORITY_LOW)
            .setCategory(NotificationCompat.CATEGORY_SERVICE)
            .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
            .setLargeIcon(currentProfileBitmap)
            .addAction(previousAction)
            .addAction(playPauseAction)
            .addAction(nextAction)
            .setStyle(MediaNotificationCompat.MediaStyle()
                .setMediaSession(mediaSession?.sessionToken)
                .setShowActionsInCompactView(0, 1, 2))
            .build()

        val serviceIntent = Intent(this, PlaybackService::class.java).apply {
            putExtra("notification", notification)
            putExtra("notificationId", NOTIFICATION_ID)
        }
        if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.O) {
            startForegroundService(serviceIntent)
        } else {
            startService(serviceIntent)
        }
        
        Log.d("PlayerActivity", "Background playback service started immediately")
    }
    
    inner class LoginJsInterface {
        @JavascriptInterface
        fun onLoginBody(body: String) {
            Log.d("PlayerActivity", "📦 Login body captured from JS (${body.length} chars)")
            capturedLoginBody = body
        }

        @JavascriptInterface
        fun onKpsdkReady() {
            Log.d("PlayerActivity", "🟢 JS reports KPSDK is Ready!")
        }
    }

    @SuppressLint("UnspecifiedRegisterReceiverFlag")
    override fun onCreate(savedInstanceState: Bundle?) {
        prefs = AppPreferences(this)
        dev.xacnio.kciktv.shared.data.api.RetrofitClient.refreshProxy(prefs)
        applyLocale()
        super.onCreate(savedInstanceState)
        binding = ActivityPlayerBinding.inflate(layoutInflater)
        setContentView(binding.root)
        
        setupWebViewLogin()
        
        window.decorView.layoutDirection = View.LAYOUT_DIRECTION_LTR
        
        enableImmersiveMode()
        
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        
        try {
            currentListMode = ListMode.valueOf(prefs.lastListMode)
            if (currentListMode == ListMode.FOLLOWING && !prefs.isLoggedIn) {
                currentListMode = ListMode.GLOBAL
            }
        } catch (e: Exception) {
            currentListMode = ListMode.GLOBAL
        }

        val filter = IntentFilter(PIP_CONTROL_ACTION)
        if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.TIRAMISU) {
            // PiP actions are our own package-pinned PendingIntents: no need to accept other apps' broadcasts
            registerReceiver(pipReceiver, filter, Context.RECEIVER_NOT_EXPORTED)
        } else {
            registerReceiver(pipReceiver, filter)
        }
        
        if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.TIRAMISU) {
            registerReceiver(screenStateReceiver, IntentFilter(Intent.ACTION_SCREEN_OFF), Context.RECEIVER_NOT_EXPORTED)
        } else {
            registerReceiver(screenStateReceiver, IntentFilter(Intent.ACTION_SCREEN_OFF))
        }
        
        val stopFilter = IntentFilter(PlaybackService.ACTION_STOP_PLAYBACK)
        if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.TIRAMISU) {
            registerReceiver(stopPlaybackReceiver, stopFilter, Context.RECEIVER_NOT_EXPORTED)
        } else {
            registerReceiver(stopPlaybackReceiver, stopFilter)
        }

        createNotificationChannel()
        setupMediaSession()
        
        setupGestureDetectors()
        setupQuickMenu()
        setupRecyclerView()
        setupChat()
        binding.playerView.visibility = View.VISIBLE
        initializeIVSPlayer()
        applySettings()
        setupDrawer()
        setupSearch()
        setupMatureWarning()
        updateLanguageFilterButtonText()
        
        loadInitialChannels()
        
        checkForUpdates()
    }

    private fun enableImmersiveMode() {
        @Suppress("DEPRECATION")
        if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.R) {
            window.setDecorFitsSystemWindows(false)
            window.insetsController?.let {
                it.hide(android.view.WindowInsets.Type.statusBars() or android.view.WindowInsets.Type.navigationBars())
                it.systemBarsBehavior = android.view.WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            }
        } else {
            window.decorView.systemUiVisibility = (
                View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
                or View.SYSTEM_UI_FLAG_LAYOUT_STABLE
                or View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
                or View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
                or View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                or View.SYSTEM_UI_FLAG_FULLSCREEN
            )
        }
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus && !isPipMode) {
            enableImmersiveMode()
        }
    }

    private fun isTvDevice(): Boolean {
        val uiModeManager = getSystemService(Context.UI_MODE_SERVICE) as android.app.UiModeManager
        return uiModeManager.currentModeType == android.content.res.Configuration.UI_MODE_TYPE_TELEVISION
    }

    override fun onUserLeaveHint() {
        super.onUserLeaveHint()
        if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.O && !isTvDevice() && prefs.autoPipEnabled) {
            val isPlaying = ivsPlayer?.state == Player.State.PLAYING
            if (isPlaying) {
                enterPipMode()
            }
        }
    }

    private fun enterPipMode() {
        if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.O) {
            try {
                getPipParams()?.let { params ->
                    enterPictureInPictureMode(params)
                }
            } catch (e: Exception) {
                Log.e("PlayerActivity", "Failed to enter PIP mode: ${e.message}")
            }
        }
    }

    private fun getPipParams(): PictureInPictureParams? {
        if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.O) {
            val aspectRatio = Rational(16, 9)
            val actions = mutableListOf<RemoteAction>()
            
            val liveIntent = Intent(PIP_CONTROL_ACTION).apply {
                setPackage(packageName)
                putExtra(EXTRA_CONTROL_TYPE, CONTROL_TYPE_LIVE)
            }
            val livePendingIntent = PendingIntent.getBroadcast(this, CONTROL_TYPE_LIVE, liveIntent, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
            
            actions.add(RemoteAction(
                Icon.createWithResource(this, R.drawable.ic_pip_live),
                getString(R.string.live),
                getString(R.string.pip_action_return_to_live),
                livePendingIntent
            ))

            val isPlaying = ivsPlayer?.state == com.amazonaws.ivs.player.Player.State.PLAYING
            val iconRes = if (isPlaying) android.R.drawable.ic_media_pause else android.R.drawable.ic_media_play
            val title = if (isPlaying) "Duraklat" else "Oynat"
            
            val intent = Intent(PIP_CONTROL_ACTION).apply {
                setPackage(packageName)
                putExtra(EXTRA_CONTROL_TYPE, CONTROL_TYPE_PLAY_PAUSE)
            }
            val pendingIntent = PendingIntent.getBroadcast(this, CONTROL_TYPE_PLAY_PAUSE, intent, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
            
            actions.add(RemoteAction(
                Icon.createWithResource(this, iconRes),
                title,
                title,
                pendingIntent
            ))
            
            val audioIntent = Intent(PIP_CONTROL_ACTION).apply {
                setPackage(packageName)
                putExtra(EXTRA_CONTROL_TYPE, CONTROL_TYPE_AUDIO_ONLY)
            }
            val audioPendingIntent = PendingIntent.getBroadcast(this, CONTROL_TYPE_AUDIO_ONLY, audioIntent, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
            
            actions.add(RemoteAction(
                Icon.createWithResource(this, R.drawable.ic_pip_headset),
                "Ses",
                "Arka Plan Ses Modu",
                audioPendingIntent
            ))

            return PictureInPictureParams.Builder()
                .setAspectRatio(aspectRatio)
                .setActions(actions)
                .build()
        }
        return null
    }

    private fun updatePictureInPictureParams() {
        if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.O) {
            if (isPipMode) {
                getPipParams()?.let { setPictureInPictureParams(it) }
            }
        }
    }

    override fun onPictureInPictureModeChanged(isInPictureInPictureMode: Boolean, newConfig: Configuration) {
        if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.O) {
            super.onPictureInPictureModeChanged(isInPictureInPictureMode, newConfig)
        } else {
            @Suppress("DEPRECATION")
            super.onPictureInPictureModeChanged(isInPictureInPictureMode)
        }
        
        if (isInPictureInPictureMode) {
            binding.channelInfoOverlay.visibility = View.GONE
            binding.quickMenuOverlay.visibility = View.GONE
            binding.sidebarMenu.visibility = View.GONE
            binding.menuScrim.visibility = View.GONE
            binding.drawerPanel.visibility = View.GONE
            binding.loginPanel.visibility = View.GONE
            binding.qualityPopup.visibility = View.GONE
            binding.chatPanel.visibility = View.GONE
            binding.statsOverlay.visibility = View.GONE
            binding.searchPanel.visibility = View.GONE
            isChatVisible = false
            isStatsVisible = false
            currentState = MenuState.NONE
            
            if (ivsPlayer?.state != Player.State.PLAYING) {
                ivsPlayer?.play()
            }
        } else {
            enableImmersiveMode()
            
            // Without background audio, playback stops when PiP ends.
            if (!prefs.backgroundAudioEnabled && !isTvDevice()) {
                ivsPlayer?.pause()
                isBackgroundAudioEnabled = false
                stopService(Intent(this, PlaybackService::class.java))
            }
        }
    }

    private fun setupSearch() {
        binding.searchEditText.setOnEditorActionListener { _, actionId, _ ->
            if (actionId == android.view.inputmethod.EditorInfo.IME_ACTION_SEARCH) {
                performSearch(binding.searchEditText.text.toString())
                true
            } else false
        }
    }

    private fun setupGestureDetectors() {
        gestureDetector = GestureDetector(this, object : GestureDetector.SimpleOnGestureListener() {
            private val SWIPE_THRESHOLD = 100
            private val SWIPE_VELOCITY_THRESHOLD = 100
            private val EDGE_DEADZONE_DP = 24
            private val TOP_DEADZONE_DP = 80 // Top edge deadzone for notification panel



            private fun isInDeadzone(x: Float): Boolean {
                val deadzonePx = EDGE_DEADZONE_DP * resources.displayMetrics.density
                val screenWidth = resources.displayMetrics.widthPixels
                return x < deadzonePx || x > screenWidth - deadzonePx
            }
            
            private fun isInTopDeadzone(y: Float): Boolean {
                val deadzonePx = TOP_DEADZONE_DP * resources.displayMetrics.density
                return y < deadzonePx
            }

            override fun onFling(
                e1: MotionEvent?,
                e2: MotionEvent,
                velocityX: Float,
                velocityY: Float
            ): Boolean {
                if (scaleGestureDetector.isInProgress || isPanning) return false
                if (e1 == null) return false
                
                // Let an open menu handle touches inside it.
                val insideMenu = isInsideMenu(e1.x)
                val inDeadzone = isInDeadzone(e1.x)
                val inTopDeadzone = isInTopDeadzone(e1.y)
                
                if (insideMenu || inDeadzone || inTopDeadzone) {
                    return false
                }
                
                val diffX = e2.x - e1.x
                val diffY = e2.y - e1.y
                
                if (kotlin.math.abs(diffX) > kotlin.math.abs(diffY)) {
                    if (kotlin.math.abs(diffX) > SWIPE_THRESHOLD && kotlin.math.abs(velocityY) > SWIPE_VELOCITY_THRESHOLD) {
                        if (diffX > 0) {
                            // Right: chat when nothing is open, otherwise back.
                            if (currentState == MenuState.NONE) {
                                onKeyDown(KeyEvent.KEYCODE_DPAD_RIGHT, null)
                            } else {
                                onKeyDown(KeyEvent.KEYCODE_BACK, null)
                            }
                        } else {
                            if (currentState == MenuState.SEARCH) return true

                            if (currentState == MenuState.SIDEBAR && isChannelMenu) {
                                showDrawer()
                            } else if (currentState == MenuState.NONE || currentState == MenuState.INFO) {
                                showChannelStrip()
                            } else {
                                onKeyDown(KeyEvent.KEYCODE_DPAD_LEFT, null)
                            }
                        }
                        return true
                    }
                } else {
                    // Vertical: channel change with no menu open, list navigation with one.
                    if (currentState == MenuState.SEARCH) return true

                    if (kotlin.math.abs(diffY) > SWIPE_THRESHOLD && kotlin.math.abs(velocityY) > SWIPE_VELOCITY_THRESHOLD) {
                        if (diffY > 0) {
                            onKeyDown(KeyEvent.KEYCODE_DPAD_DOWN, null)
                        } else {
                            onKeyDown(KeyEvent.KEYCODE_DPAD_UP, null)
                        }
                        return true
                    }
                }
                return false
            }

            override fun onSingleTapConfirmed(e: MotionEvent): Boolean {
                if (scaleGestureDetector.isInProgress) return false
                
                if (currentState == MenuState.SEARCH) return true

                val insideMenu = isInsideMenu(e.x)
                
                if (insideMenu) return false
                
                // With a menu open, a tap in empty space acts as OK on its focused item.
                if (currentState == MenuState.SIDEBAR || currentState == MenuState.DRAWER || currentState == MenuState.QUICK_MENU || currentState == MenuState.QUALITY ||
                    currentState == MenuState.LOGIN) {
                    onKeyDown(KeyEvent.KEYCODE_DPAD_CENTER, null)
                    return true
                }
                
                // Otherwise act like the remote's OK (info -> quick menu).
                if (binding.channelInfoOverlay.visibility == View.VISIBLE) {
                    showQuickMenu()
                } else {
                    showInfoOverlay()
                }
                return true
            }

            override fun onDoubleTap(e: MotionEvent): Boolean {
                if (scaleGestureDetector.isInProgress) return false
                if (currentState != MenuState.NONE) return false
                toggleVideoFormat()
                return true
            }
        })

        scaleGestureDetector = ScaleGestureDetector(this, object : ScaleGestureDetector.SimpleOnScaleGestureListener() {
            private var scaleFactor = 1f

            override fun onScaleBegin(detector: ScaleGestureDetector): Boolean {
                scaleFactor = 1f
                return true
            }

            override fun onScale(detector: ScaleGestureDetector): Boolean {
                scaleFactor *= detector.scaleFactor
                return true
            }

            override fun onScaleEnd(detector: ScaleGestureDetector) {
                if (scaleFactor > 1.3f || scaleFactor < 0.7f) {
                    toggleVideoFormat()
                }
            }
        })
    }

    private fun toggleVideoFormat() {
        isFitToScreen = !isFitToScreen
        resetVideoPan()
        
        if (isFitToScreen) {
            binding.playerView.resizeMode = com.amazonaws.ivs.player.ResizeMode.FILL
            Toast.makeText(this, getString(R.string.format_fit), Toast.LENGTH_SHORT).show()
        } else {
            binding.playerView.resizeMode = com.amazonaws.ivs.player.ResizeMode.FIT
            Toast.makeText(this, "16:9", Toast.LENGTH_SHORT).show()
        }
    }

    private fun resetVideoPan() {
        videoPanX = 0f
        videoPanY = 0f
        binding.playerView.translationX = 0f
        binding.playerView.translationY = 0f
    }

    private fun isInsideMenu(x: Float): Boolean {
        val density = resources.displayMetrics.density
        var maxRight = 0f
        
        if (binding.drawerPanel.visibility == View.VISIBLE) {
            maxRight = kotlin.math.max(maxRight, binding.drawerPanel.x + 200f * density)
        }
        
        if (binding.sidebarMenu.visibility == View.VISIBLE) {
            maxRight = kotlin.math.max(maxRight, binding.sidebarMenu.x + 350f * density)
        }
        
        val result = x < maxRight
        return result
    }

    override fun dispatchTouchEvent(ev: MotionEvent): Boolean {
        scaleGestureDetector.onTouchEvent(ev)
        val handledByGesture = gestureDetector.onTouchEvent(ev)
        
        val insideMenu = isInsideMenu(ev.x)
        
        // Consume empty-area gestures so the views underneath don't react.
        if (!insideMenu && handledByGesture && currentState == MenuState.NONE) {
            handlePanning(ev)
            return true 
        }

        handlePanning(ev)
        
        if (ev.actionMasked == MotionEvent.ACTION_UP || ev.actionMasked == MotionEvent.ACTION_CANCEL) {
            isPanning = false
        }
        
        return super.dispatchTouchEvent(ev)
    }

    private fun handlePanning(ev: MotionEvent) {
        if (isFitToScreen && ev.pointerCount == 2) {
            when (ev.actionMasked) {
                MotionEvent.ACTION_POINTER_DOWN -> {
                    isPanning = true
                    lastTouchX = (ev.getX(0) + ev.getX(1)) / 2
                    lastTouchY = (ev.getY(0) + ev.getY(1)) / 2
                }
                MotionEvent.ACTION_MOVE -> {
                    if (isPanning && ev.pointerCount >= 2) {
                        val currentX = (ev.getX(0) + ev.getX(1)) / 2
                        val currentY = (ev.getY(0) + ev.getY(1)) / 2
                        
                        val deltaX = currentX - lastTouchX
                        val deltaY = currentY - lastTouchY
                        
                        val screenWidth = binding.playerContainer.width.toFloat()
                        val screenHeight = binding.playerContainer.height.toFloat()
                        
                        val quality = ivsPlayer?.quality
                        val videoAspect = (quality?.width?.toFloat() ?: 1920f) / (quality?.height?.toFloat() ?: 1080f)
                        val screenAspect = screenWidth / screenHeight
                        
                        var maxPanX = 0f
                        var maxPanY = 0f
                        
                        if (videoAspect > screenAspect) {
                            val scaledVideoWidth = screenHeight * videoAspect
                            maxPanX = (scaledVideoWidth - screenWidth) / 2
                        } else {
                            val scaledVideoHeight = screenWidth / videoAspect
                            maxPanY = (scaledVideoHeight - screenHeight) / 2
                        }
                        
                        videoPanX = (videoPanX + deltaX).coerceIn(-maxPanX, maxPanX)
                        videoPanY = (videoPanY + deltaY).coerceIn(-maxPanY, maxPanY)
                        
                        binding.playerView.translationX = videoPanX
                        binding.playerView.translationY = videoPanY
                        
                        lastTouchX = currentX
                        lastTouchY = currentY
                    }
                }
            }
        }
    }

    override fun onTouchEvent(event: MotionEvent): Boolean {
        return super.onTouchEvent(event)
    }

    private fun setupRecyclerView() {
        binding.sidebarRecyclerView.layoutManager = LinearLayoutManager(this)
        channelSidebarAdapter = ChannelSidebarAdapter(mutableListOf(), 0, prefs.themeColor, java.util.Locale.getDefault().language, nextCursor != null, { pos ->
            currentChannelIndex = pos
            playCurrentChannelInternal()
        }, { loadMoreChannels() }, { pos ->
            allChannels.getOrNull(pos)?.let { openChannelProfile(it) }
        })
        binding.sidebarRecyclerView.adapter = channelSidebarAdapter
    }
    
    private fun setupDrawer() {
        val drawerWidth = 200f * resources.displayMetrics.density
        binding.drawerPanel.translationX = -drawerWidth
        binding.drawerPanel.visibility = View.GONE
        
        binding.btnTogglePassword.setOnClickListener {
            val isPassword = binding.loginPasswordInput.inputType and android.text.InputType.TYPE_TEXT_VARIATION_PASSWORD != 0
            if (isPassword) {
                binding.loginPasswordInput.inputType = android.text.InputType.TYPE_CLASS_TEXT or android.text.InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD
                binding.btnTogglePassword.setImageResource(R.drawable.ic_eye)
            } else {
                binding.loginPasswordInput.inputType = android.text.InputType.TYPE_CLASS_TEXT or android.text.InputType.TYPE_TEXT_VARIATION_PASSWORD
                binding.btnTogglePassword.setImageResource(R.drawable.ic_eye_off)
            }
            binding.loginPasswordInput.setSelection(binding.loginPasswordInput.text.length)
        }
        
        binding.btnSortViewersDesc.setOnClickListener { switchGlobalSortMode("viewer_count_desc") }
        binding.btnSortViewersAsc.setOnClickListener { switchGlobalSortMode("viewer_count_asc") }
        binding.btnSortFeatured.setOnClickListener { switchGlobalSortMode("featured") }
        binding.btnListFollowing.setOnClickListener { switchListMode(ListMode.FOLLOWING) }
        binding.btnDrawerMyChannel.setOnClickListener { playMyChannel() }
        binding.btnDrawerSearch.setOnClickListener { showSearchPanel() }
        binding.btnDrawerLanguageFilter.setOnClickListener { showLanguageFilterSidebar() }
        binding.btnDrawerSettings.setOnClickListener { 
            hideDrawer(immediate = true)
            showSettingsSidebar() 
        }
        
        binding.drawerUserContainer.setOnClickListener {
            if (prefs.isLoggedIn) {
                android.app.AlertDialog.Builder(this)
                    .setTitle(getString(R.string.logout_confirm_title))
                    .setMessage(getString(R.string.logout_confirm_message))
                    .setPositiveButton(getString(R.string.yes)) { _, _ ->
                        prefs.clearAuth()
                        
                        val cookieManager = android.webkit.CookieManager.getInstance()
                        cookieManager.removeAllCookies(null)
                        cookieManager.flush()
                        
                        updateDrawerUserInfo()
                        Toast.makeText(this, getString(R.string.logged_out), Toast.LENGTH_SHORT).show()
                        if (currentListMode == ListMode.FOLLOWING) {
                            switchListMode(ListMode.GLOBAL)
                        }
                    }
                    .setNegativeButton(getString(R.string.no), null)
                    .show()
            } else {
                hideDrawer(immediate = true)
                showLoginPanel()
            }
        }
        
        binding.loginSubmitBtn.setOnClickListener { performLogin() }
        binding.loginCancelBtn.setOnClickListener { hideLoginPanel() }
        
        updateDrawerUserInfo()

        // Touch: a panel tap acts as OK.
        binding.drawerPanel.setOnClickListener { onKeyDown(KeyEvent.KEYCODE_DPAD_CENTER, null) }
        //binding.menuScrim.setOnClickListener { onKeyDown(KeyEvent.KEYCODE_BACK, null) }
    }

    private fun switchListMode(mode: ListMode) {
        if (currentListMode == mode && allChannels.isNotEmpty()) {
            hideDrawer()
            return
        }
        
        if (mode == ListMode.FOLLOWING && !prefs.isLoggedIn) {
            Toast.makeText(this, getString(R.string.not_logged_in), Toast.LENGTH_SHORT).show()
            return
        }
        
        currentListMode = mode
        prefs.lastListMode = mode.name 
        updateDrawerUserInfo()
        allChannels.clear()
        currentChannelIndex = 0
        channelSidebarAdapter?.replaceChannels(allChannels, 0, nextCursor != null)
        syncChannelStrip()
        
        hideDrawer()
        loadInitialChannels()
    }

    private fun switchGlobalSortMode(sortMode: String) {
        if (currentListMode == ListMode.GLOBAL && prefs.globalSortMode == sortMode && allChannels.isNotEmpty()) {
            hideDrawer()
            return
        }

        currentListMode = ListMode.GLOBAL
        prefs.lastListMode = ListMode.GLOBAL.name
        prefs.globalSortMode = sortMode
        
        updateDrawerUserInfo()
        allChannels.clear()
        currentChannelIndex = 0
        channelSidebarAdapter?.replaceChannels(allChannels, 0, nextCursor != null)
        syncChannelStrip()
        
        hideDrawer()
        loadInitialChannels()
    }


    private fun updateDrawerUserInfo() {
        val isLoggedIn = prefs.isLoggedIn
        val themeColor = prefs.themeColor

        if (isLoggedIn) {
            binding.drawerUsername.text = prefs.username ?: getString(R.string.guest)
            binding.btnDrawerLogin.text = getString(R.string.logout)
            binding.btnDrawerLogin.setTextColor(Color.parseColor("#FF4444"))
            
            val effectivePic = if (prefs.profilePic.isNullOrEmpty()) {
                uniffi.kciktv_mobile.defaultAvatarUrl(prefs.username ?: "Guest")
            } else {
                prefs.profilePic
            }

            Glide.with(this)
                .load(effectivePic)
                .placeholder(R.drawable.ic_user)
                .error(R.drawable.ic_user)
                .circleCrop()
                .into(binding.drawerProfileImage)
            
            binding.drawerProfileImage.strokeColor = android.content.res.ColorStateList.valueOf(themeColor)

            // Fall back to the channel API for a missing profile picture.
            if (prefs.profilePic.isNullOrEmpty() && !prefs.username.isNullOrEmpty()) {
                lifecycleScope.launch {
                    repository.getChannelDetails(prefs.username!!).onSuccess { details ->
                        val pic = details.user?.profilePic
                        if (!pic.isNullOrEmpty()) {
                            prefs.profilePic = pic
                            Glide.with(this@PlayerActivity)
                                .load(pic as String?)
                                .placeholder(R.drawable.ic_user)
                                .circleCrop()
                                .into(binding.drawerProfileImage)
                        }
                    }
                }
            }
                
            binding.btnListFollowing.visibility = View.VISIBLE
        } else {
            binding.drawerUsername.text = getString(R.string.guest)
            binding.btnDrawerLogin.text = getString(R.string.login)
            binding.btnDrawerLogin.setTextColor(themeColor)
            
            binding.drawerProfileImage.setImageResource(R.drawable.ic_user)
            binding.drawerProfileImage.strokeColor = android.content.res.ColorStateList.valueOf(themeColor)
            
            binding.btnListFollowing.visibility = View.VISIBLE
            
            if (currentListMode == ListMode.FOLLOWING) {
                currentListMode = ListMode.GLOBAL
                prefs.lastListMode = ListMode.GLOBAL.name
            }
        }

        val sort = prefs.globalSortMode
        applyThemeToDynamicButton(binding.btnSortViewersDesc, themeColor, currentListMode == ListMode.GLOBAL && sort == "viewer_count_desc")
        applyThemeToDynamicButton(binding.btnSortViewersAsc, themeColor, currentListMode == ListMode.GLOBAL && sort == "viewer_count_asc")
        applyThemeToDynamicButton(binding.btnSortFeatured, themeColor, currentListMode == ListMode.GLOBAL && sort == "featured")
        
        applyThemeToDynamicButton(binding.btnListFollowing, themeColor, currentListMode == ListMode.FOLLOWING)
        applyThemeToDynamicButton(binding.btnDrawerMyChannel, themeColor, false)
        applyThemeToDynamicButton(binding.btnDrawerSearch, themeColor, currentListMode == ListMode.SEARCH)
        applyThemeToDynamicButton(binding.btnDrawerLanguageFilter, themeColor, sidebarContext == "LANGUAGE_FILTER")
        applyThemeToDynamicButton(binding.btnDrawerSettings, themeColor, false)
        applyThemeToDynamicButton(binding.drawerUserContainer, themeColor, false)
    }

    private fun applyThemeToDynamicButton(view: View, color: Int, isActive: Boolean = false) {
        view.setOnFocusChangeListener { v, hasFocus ->
            updateButtonStyle(v, color, isActive, hasFocus)
        }
        updateButtonStyle(view, color, isActive, view.hasFocus())
    }

    private fun updateButtonStyle(view: View, color: Int, isActive: Boolean, isFocused: Boolean) {
        val bg = GradientDrawable()
        val density = resources.displayMetrics.density
        bg.cornerRadius = 14f * density
        
        if (isFocused) {
            // 30% alpha
            val alphaColor = (color and 0x00FFFFFF) or 0x4D000000 
            bg.setColor(alphaColor)
            bg.setStroke((2.5f * density).toInt(), color)
            
            view.setAllChildrenColor(Color.WHITE)
            (view as? ViewGroup)?.let { group ->
                for (i in 0 until group.childCount) {
                    val child = group.getChildAt(i)
                    if (child is TextView) child.typeface = android.graphics.Typeface.DEFAULT_BOLD
                }
            }
        } else {
            bg.setStroke(0, Color.TRANSPARENT)
            if (isActive) {
                // 15% alpha marks the current selection.
                val alphaColor = (color and 0x00FFFFFF) or 0x26000000 
                bg.setColor(alphaColor)
                view.setAllChildrenColor(color)
            } else {
                bg.setColor(Color.TRANSPARENT)
                view.setAllChildrenColor(Color.parseColor("#BBBBBB"))
            }
            
            (view as? ViewGroup)?.let { group ->
                for (i in 0 until group.childCount) {
                    val child = group.getChildAt(i)
                    if (child is TextView) child.typeface = android.graphics.Typeface.DEFAULT
                }
            }
        }
        
        view.background = bg
    }

    private fun showDrawer(focusType: String = "default") {
        val drawerWidth = 200f * resources.displayMetrics.density
        val isSidebarVisible = binding.sidebarMenu.visibility == View.VISIBLE
        
        binding.quickMenuOverlay.visibility = View.GONE
        binding.channelInfoOverlay.visibility = View.GONE
        binding.qualityPopup.visibility = View.GONE
        binding.searchPanel.visibility = View.GONE
        binding.errorPanel.visibility = View.GONE
        
        binding.menuScrim.visibility = View.VISIBLE
        binding.drawerPanel.visibility = View.VISIBLE
        currentState = MenuState.DRAWER
        
        if (prefs.animationsEnabled) {
            binding.menuScrim.animate().alpha(1f).setDuration(300).start()
            binding.drawerPanel.animate()
                .translationX(0f)
                .setDuration(300)
                .setInterpolator(DecelerateInterpolator())
                .start()
            
            if (isSidebarVisible) {
                binding.sidebarMenu.animate().translationX(drawerWidth).setDuration(300).start()
            }
        } else {
            binding.menuScrim.alpha = 1f
            binding.drawerPanel.translationX = 0f
            if (isSidebarVisible) {
                binding.sidebarMenu.translationX = drawerWidth
            }
        }
        
        binding.drawerPanel.postDelayed({
            val target = when (focusType) {
                "settings" -> binding.btnDrawerSettings
                "login" -> binding.drawerUserContainer
                else -> {
                    when (currentListMode) {
                        ListMode.GLOBAL -> binding.btnSortViewersDesc
                        ListMode.FOLLOWING -> binding.btnListFollowing
                        ListMode.SEARCH -> binding.btnDrawerSearch
                    }
                }
            }
            
            // Focusable in touch mode so UP/DOWN works inside the drawer.
            target.isFocusableInTouchMode = true
            target.requestFocus()
            
            if (!target.isFocused) {
                 target.requestFocusFromTouch()
            }
        }, 100)
    }

    private fun hideDrawer(immediate: Boolean = false, animateSidebar: Boolean = true) {
        val drawerWidth = 200f * resources.displayMetrics.density
        val sidebarVisible = binding.sidebarMenu.visibility == View.VISIBLE
        
        if (immediate || !prefs.animationsEnabled) {
            binding.drawerPanel.visibility = View.GONE
            binding.drawerPanel.translationX = -drawerWidth
            if (animateSidebar && sidebarVisible) binding.sidebarMenu.translationX = 0f
            else if (!sidebarVisible) binding.menuScrim.visibility = View.GONE
        } else {
            binding.drawerPanel.animate()
                .translationX(-drawerWidth)
                .setDuration(250)
                .withEndAction { 
                    binding.drawerPanel.visibility = View.GONE 
                    if (!sidebarVisible) binding.menuScrim.visibility = View.GONE
                }
                .start()
            if (animateSidebar && sidebarVisible) {
                binding.sidebarMenu.animate().translationX(0f).setDuration(250).start()
            } else if (!sidebarVisible) {
                binding.menuScrim.animate().alpha(0f).setDuration(250).start()
            }
        }
        
        if (binding.drawerLanguageContent.visibility == View.VISIBLE) {
            hideLanguageFilter()
        }
        
        if (sidebarVisible) {
            currentState = MenuState.SIDEBAR
            isChannelMenu = true
            binding.sidebarRecyclerView.requestFocus()
        } else {
            currentState = MenuState.NONE
            sidebarContext = ""
        }
    }

    private fun showLoginPanel() {
        hideAllOverlays()
        currentState = MenuState.LOGIN
        binding.loginPanel.visibility = View.VISIBLE
        binding.loginEmailInput.requestFocus()
        
        binding.loginErrorText.visibility = View.GONE
        binding.loginOtpContainer.visibility = View.GONE
        binding.loginLoadingSpinner.visibility = View.GONE
        binding.loginSubmitText.visibility = View.VISIBLE
        
        startTvLoginFlow()
        
        if (prefs.animationsEnabled) {
            binding.loginPanel.alpha = 0f
            binding.loginPanel.animate().alpha(1f).setDuration(200).start()
        } else {
            binding.loginPanel.alpha = 1f
        }
    }

    @SuppressLint("SetJavaScriptEnabled")
    private fun setupWebViewLogin() {
        val webView = binding.loginWebView
        val cookieManager = CookieManager.getInstance()
        
        cookieManager.removeAllCookies(null)
        cookieManager.flush()
        
        WebView.setWebContentsDebuggingEnabled(BuildConfig.DEBUG)
        cookieManager.setAcceptCookie(true)
        cookieManager.setAcceptThirdPartyCookies(webView, true)

        with(webView.settings) {
            javaScriptEnabled = true
            domStorageEnabled = true
            databaseEnabled = true
            userAgentString = KICK_USER_AGENT
            javaScriptCanOpenWindowsAutomatically = true
            setSupportMultipleWindows(false)
            loadWithOverviewMode = true
            useWideViewPort = true
            allowContentAccess = false
            allowFileAccess = false
            mixedContentMode = android.webkit.WebSettings.MIXED_CONTENT_COMPATIBILITY_MODE
            cacheMode = android.webkit.WebSettings.LOAD_DEFAULT
            mediaPlaybackRequiresUserGesture = true 
        }

        try {
            if (WebViewFeature.isFeatureSupported(WebViewFeature.REQUESTED_WITH_HEADER_ALLOW_LIST)) {
                WebSettingsCompat.setRequestedWithHeaderOriginAllowList(webView.settings, emptySet())
            }
        } catch (e: Exception) {}
        
        webView.addJavascriptInterface(LoginJsInterface(), "KCIKTVLogin")
        
        webView.webViewClient = object : WebViewClient() {
            override fun shouldInterceptRequest(view: WebView?, request: WebResourceRequest?): android.webkit.WebResourceResponse? {
                if (request == null) return null
                val url = request.url.toString()
                val method = request.method.uppercase()
                
                // Host check: the request is replayed with Kick's login headers
                if (!dev.xacnio.kciktv.shared.util.UrlSafety.isKickUrl(url)) return null
                if (method == "POST" && !url.contains("/mobile/login")) return null
                
                if (method == "POST" && url.contains("/mobile/login")) {
                    Log.d("PlayerActivity", "🎯 LOGIN REQUEST INTERCEPTED!")
                    
                    val headers = request.requestHeaders ?: emptyMap()
                    val kpsdkCd = headers["x-kpsdk-cd"] ?: headers["X-Kpsdk-Cd"]
                    val kpsdkCt = headers["x-kpsdk-ct"] ?: headers["X-Kpsdk-Ct"]
                    val kpsdkH = headers["x-kpsdk-h"] ?: headers["X-Kpsdk-H"]
                    val kpsdkV = headers["x-kpsdk-v"] ?: headers["X-Kpsdk-V"]
                    val xsrfToken = headers["x-xsrf-token"] ?: headers["X-Xsrf-Token"]
                    val referer = headers["referer"] ?: headers["Referer"]
                    val authorization = headers["authorization"] ?: headers["Authorization"]
                    val contentType = headers["content-type"] ?: headers["Content-Type"] ?: "application/json"
                    
                    val body = capturedLoginBody ?: "{}"
                    
                    try {
                        val client = okhttp3.OkHttpClient.Builder()
                            .connectionSpecs(listOf(okhttp3.ConnectionSpec.RESTRICTED_TLS, okhttp3.ConnectionSpec.CLEARTEXT))
                            .followRedirects(true)
                            .followSslRedirects(true)
                            .cookieJar(okhttp3.CookieJar.NO_COOKIES)
                            .build()
                        
                        val requestBuilder = Request.Builder()
                            .url(url)
                            .post(body.toRequestBody(contentType.toMediaType()))
                        
                        requestBuilder.header("User-Agent", KICK_USER_AGENT)
                        requestBuilder.header("Content-Type", contentType)
                        requestBuilder.header("Accept", "application/json, text/plain, */*")
                        if (referer != null) requestBuilder.header("Referer", referer)
                        
                        // XSRF and session tokens come from the cookies.
                        val cookieStr = cookieManager.getCookie("https://kick.com")
                        var extractedXsrf: String? = null
                        var extractedSession: String? = null
                        
                        if (cookieStr != null) {
                            val pairs = cookieStr.split(";")
                            for (pair in pairs) {
                                val parts = pair.trim().split("=")
                                if (parts.size >= 2) {
                                    val key = parts[0].trim()
                                    val value = parts.drop(1).joinToString("=")
                                    if (key == "XSRF-TOKEN") {
                                        extractedXsrf = try { java.net.URLDecoder.decode(value, "UTF-8") } catch(e: Exception) { value }
                                    } else if (key == "kick_session") {
                                        extractedSession = try { java.net.URLDecoder.decode(value, "UTF-8") } catch(e: Exception) { value }
                                    }
                                }
                            }
                        }

                        val finalXsrf = extractedXsrf ?: xsrfToken
                        if (!finalXsrf.isNullOrEmpty()) {
                            requestBuilder.header("X-XSRF-TOKEN", finalXsrf)
                        }

                        if (!extractedSession.isNullOrEmpty()) {
                            requestBuilder.header("Authorization", "Bearer $extractedSession")
                        } else if (authorization != null) {
                            requestBuilder.header("Authorization", authorization)
                        }
                        if (kpsdkCd != null) requestBuilder.header("x-kpsdk-cd", kpsdkCd)
                        if (kpsdkCt != null) requestBuilder.header("x-kpsdk-ct", kpsdkCt)
                        if (kpsdkH != null) requestBuilder.header("x-kpsdk-h", kpsdkH)
                        if (kpsdkV != null) requestBuilder.header("x-kpsdk-v", kpsdkV)
                        
                        if (cookieStr != null) requestBuilder.header("Cookie", cookieStr)
                        
                        val response = client.newCall(requestBuilder.build()).execute()
                        val responseBodyString = response.body?.string() ?: ""
                        
                        Log.d("PlayerActivity", "Login Response: ${response.code}")
                        
                        if (response.code in 200..299) {
                            if (responseBodyString.contains("\"2fa_required\":true") || responseBodyString.contains("\"otp_required\":true")) {
                                Log.d("PlayerActivity", "🚨 2FA/OTP Required!")
                                loginResultDeferred?.complete(LoginResult.TwoFARequired("OTP Verification Required"))
                            } else {
                                try {
                                    val json = org.json.JSONObject(responseBodyString)
                                    val token = json.getString("token")
                                    var username = "Kick User"
                                    var profilePic: String? = null
                                    
                                    var userEmail = ""
                                    var userId: Long? = null
                                    var slug: String? = null

                                    if (json.has("user")) {
                                        val u = json.getJSONObject("user")
                                        username = u.optString("username", username)
                                        profilePic = u.optString("profile_pic").takeIf { it.isNotEmpty() }
                                            ?: u.optString("profile_picture").takeIf { it.isNotEmpty() }
                                            ?: u.optString("profilepic").takeIf { it.isNotEmpty() }
                                        userEmail = u.optString("email", "")
                                        userId = u.optLong("id").takeIf { it > 0 }
                                    }

                                    try {
                                        Log.d("PlayerActivity", "🔍 Fetching Full User Details...")
                                        val userReq = Request.Builder()
                                            .url("https://kick.com/api/v1/user")
                                            .header("Authorization", "Bearer $token")
                                            .header("Accept", "application/json")
                                            .header("User-Agent", KICK_USER_AGENT)
                                            .header("Cookie", cookieStr ?: "")
                                            .build()
                                            
                                        val userRes = client.newCall(userReq).execute()
                                        if (userRes.isSuccessful) {
                                            val userBody = userRes.body?.string() ?: "{}"
                                            val userJson = org.json.JSONObject(userBody)
                                            
                                            username = userJson.optString("username", username)
                                            userId = userJson.optLong("id", userId ?: 0L).takeIf { it > 0 }
                                            if (userJson.has("profilepic") && !userJson.isNull("profilepic")) {
                                                profilePic = userJson.getString("profilepic")
                                            } else if (userJson.has("profile_picture") && !userJson.isNull("profile_picture")) {
                                                profilePic = userJson.getString("profile_picture")
                                            } else if (userJson.has("profile_pic") && !userJson.isNull("profile_pic")) {
                                                profilePic = userJson.getString("profile_pic")
                                            }
                                            val streamerChannel = userJson.optJSONObject("streamer_channel")
                                            slug = streamerChannel?.optString("slug")
                                            if (slug.isNullOrEmpty()) slug = username
                                            
                                            Log.d("PlayerActivity", "✅ User Details Fetched: $username (ID: $userId, Slug: $slug)")
                                        }
                                    } catch (e: Exception) {
                                        Log.e("PlayerActivity", "Error fetching user details", e)
                                    }

                                    val userObj = UserResponse(
                                        id = userId,
                                        username = username,
                                        email = userEmail.ifEmpty { null },
                                        bio = null,
                                        profilePic = profilePic,
                                        streamerChannel = slug?.let { 
                                            dev.xacnio.kciktv.shared.data.api.StreamerChannelData(
                                                id = null,
                                                userId = userId,
                                                slug = it,
                                                playbackUrl = null,
                                                isBanned = false,
                                                vodEnabled = null
                                            )
                                        }
                                    )
                                    
                                    val responseCookies = response.headers("Set-Cookie")
                                    for (c in responseCookies) {
                                        cookieManager.setCookie("https://kick.com", c)
                                        prefs.appendCookies("https://kick.com", c)
                                    }
                                    cookieManager.flush()
                                    
                                    loginResultDeferred?.complete(LoginResult.Success(token, userObj))
                                } catch (e: Exception) {
                                    e.printStackTrace()
                                    loginResultDeferred?.complete(LoginResult.Error("Parse Error: ${e.message}"))
                                }
                            }
                        } else {
                            var errorMsg = "Login Failed (${response.code})"
                            try {
                                val json = org.json.JSONObject(responseBodyString)
                                errorMsg = json.optString("message", json.optString("error", errorMsg))
                            } catch(e: Exception) {}
                            loginResultDeferred?.complete(LoginResult.Error(errorMsg))
                        }
                        
                        return android.webkit.WebResourceResponse(
                            "application/json", "UTF-8", response.code, "OK", null, java.io.ByteArrayInputStream(responseBodyString.toByteArray())
                        )
                        
                    } catch (e: Exception) {
                        loginResultDeferred?.complete(LoginResult.Error(e.message ?: "Unknown Error"))
                        return null
                    }
                }
                return null
            }
            
            override fun onPageFinished(view: WebView?, url: String?) {
                super.onPageFinished(view, url)
                view?.evaluateJavascript("""
                    (function() {
                        document.querySelectorAll('video, audio').forEach(el => { el.muted = true; el.pause(); });
                        if (window._KCIKTVIntercepted) return;
                        window._KCIKTVIntercepted = true;
                        var checkInterval = setInterval(function() {
                            if (window.KPSDK || document.querySelector('script[src*="fp"]')) {
                                clearInterval(checkInterval);
                                try { window.KCIKTVLogin.onKpsdkReady(); } catch(e) {}
                            }
                        }, 500);
                    })();
                """.trimIndent(), null)
            }
        }
        
        webView.loadUrl("https://kick.com")
    }

    private suspend fun performWebViewLogin(email: String, pass: String, otp: String?): LoginResult {
        return withContext(Dispatchers.Main) {
            val webView = binding.loginWebView
            val deferred = CompletableDeferred<LoginResult>()
            loginResultDeferred = deferred
            
            // Hit sanctum/csrf first for its cookies and the KPSDK config.
            lifecycleScope.launch(Dispatchers.IO) {
                try {
                    Log.d("PlayerActivity", "⚡ Requesting Sanctum CSRF...")
                    val cookieManager = CookieManager.getInstance()
                    val currentCookies = cookieManager.getCookie("https://kick.com")
                    
                    val client = okhttp3.OkHttpClient.Builder()
                        .connectionSpecs(listOf(okhttp3.ConnectionSpec.RESTRICTED_TLS, okhttp3.ConnectionSpec.CLEARTEXT))
                        .protocols(listOf(okhttp3.Protocol.HTTP_2, okhttp3.Protocol.HTTP_1_1))
                        .followRedirects(true)
                        .followSslRedirects(true)
                        .cookieJar(okhttp3.CookieJar.NO_COOKIES) 
                        .connectTimeout(30, java.util.concurrent.TimeUnit.SECONDS)
                        .build()

                    val request = Request.Builder()
                        .url("https://kick.com/sanctum/csrf")
                        .header("Accept", "application/json")
                        .header("Accept-Language", "en-GB,en;q=0.9")
                        .header("Cache-Control", "no-cache")
                        .header("Pragma", "no-cache")
                        .header("Priority", "u=1, i")
                        .header("Referer", "https://kick.com/")
                        .header("Sec-Ch-Ua", "\"Chromium\";v=\"132\", \"Android WebView\";v=\"132\", \"Not-A.Brand\";v=\"24\"")
                        .header("Sec-Ch-Ua-Mobile", "?1")
                        .header("Sec-Ch-Ua-Platform", "\"Android\"")
                        .header("Sec-Fetch-Dest", "empty")
                        .header("Sec-Fetch-Mode", "cors")
                        .header("Sec-Fetch-Site", "same-origin")
                        .header("User-Agent", KICK_USER_AGENT)
                        .header("Cookie", currentCookies ?: "")
                        .build()

                    val response = client.newCall(request).execute()
                    val bodyStr = response.peekBody(Long.MAX_VALUE).string()
                    
                    // The response may carry the KPSDK config script; run it in the WebView.
                    if (bodyStr.contains("window.KPSDK")) {
                        try {
                            val scriptRegex = Regex("<script[^>]*>(.*?)</script>", setOf(RegexOption.DOT_MATCHES_ALL, RegexOption.IGNORE_CASE))
                            val matches = scriptRegex.findAll(bodyStr)
                            val configScript = matches.map { it.groupValues[1] }.find { it.contains("window.KPSDK") }
                            if (configScript != null) {
                                withContext(Dispatchers.Main) {
                                    try { webView.evaluateJavascript(configScript, null) } catch (t: Throwable) {}
                                }
                            }
                        } catch (e: Exception) {}
                    }
                    
                    val newCookies = response.headers("Set-Cookie")
                    if (newCookies.isNotEmpty()) {
                         withContext(Dispatchers.Main) {
                            for (cookie in newCookies) {
                                cookieManager.setCookie("https://kick.com", cookie)
                            }
                            cookieManager.flush()
                        }
                    }
                } catch (e: Exception) {
                    Log.e("PlayerActivity", "Sanctum CSRF Check Failed", e)
                }

                withContext(Dispatchers.Main) {
                    val json = org.json.JSONObject()
                    json.put("email", email)
                    json.put("password", pass)
                    json.put("isMobileRequest", true)
                    if (!otp.isNullOrEmpty()) json.put("one_time_password", otp)
                    
                    val payload = json.toString()
                    capturedLoginBody = payload
                    
                    // A real fetch with the real body, so KPSDK computes matching headers; shouldInterceptRequest takes it from there.
                    webView.evaluateJavascript("""
                        var loginPayload = $payload;
                        fetch('https://kick.com/mobile/login', {
                            method: 'POST',
                            headers: { 'Content-Type': 'application/json' },
                            body: JSON.stringify(loginPayload)
                        }).catch(err => console.error(err));
                    """.trimIndent(), null)
                }
            }
            
            try {
                withContext(Dispatchers.IO) {
                    kotlinx.coroutines.withTimeout(30000) {
                        deferred.await()
                    }
                }
            } catch (e: Exception) {
                LoginResult.Error("Timeout: ${e.message}")
            } finally {
                loginResultDeferred = null
            }
        }
    }

    private var currentTvSetupUuid: String? = null
    private var currentTvSetupCode: String? = null

    private fun startTvLoginFlow() {
        val uuid = java.util.UUID.randomUUID().toString().uppercase()
        val code = (100000..999999).random().toString()
        
        currentTvSetupUuid = uuid
        currentTvSetupCode = code
        
        binding.qrLoadingSpinner.visibility = View.VISIBLE
        binding.loginQrImage.setImageBitmap(null)
        
        lifecycleScope.launch(Dispatchers.IO) {
            try {
                withContext(Dispatchers.Main) {
                    chatWebSocket?.subscribeToTvSetup(uuid)
                }
                
                val loginUrl = "https://kick.com/tv/login?uuid=$uuid&code=$code"
                val qrBitmap = QRUtils.generateQRCode(loginUrl, 512)
                
                withContext(Dispatchers.Main) {
                    binding.qrLoadingSpinner.visibility = View.GONE
                    binding.loginQrImage.setImageBitmap(qrBitmap)
                    
                    val formattedCode = if (code.length == 6) {
                        "${code.substring(0, 3)} ${code.substring(3)}"
                    } else code
                    
                    binding.tvLoginCode.text = formattedCode
                }
            } catch (e: Exception) {
                e.printStackTrace()
                withContext(Dispatchers.Main) {
                    binding.qrLoadingSpinner.visibility = View.GONE
                    binding.tvLoginCode.text = "ERROR"
                }
            }
        }
    }

    private fun performTvTokenExchange() {
        val uuid = currentTvSetupUuid ?: return
        val code = currentTvSetupCode ?: return
        
        lifecycleScope.launch(Dispatchers.IO) {
            try {
                val client = OkHttpClient()
                val jsonBody = org.json.JSONObject().apply {
                    put("key", code)
                }
                
                val request = Request.Builder()
                    .url("https://kick.com/api/tv/link/authenticate/$uuid")
                    .post(jsonBody.toString().toRequestBody("application/json".toMediaType()))
                    .addHeader("x-kick-auth", "pancho_moiqwmiodwqn89du180e9j1920ej190ej12")
                    .addHeader("x-ks-token", "d7f48984-086b-4694-8e65-bd2b8e2fc0c")
                    .build()

                Log.d(TAG, "Exchanging TV Token for UUID: $uuid")
                    
                val response = client.newCall(request).execute()
                val responseBody = response.body?.string()
                
                if (response.isSuccessful && responseBody != null) {
                    Log.d(TAG, "TV Token Exchange Success (${responseBody.length} chars)")
                    
                    // The response is just {"token": "..."}.
                    val json = org.json.JSONObject(responseBody)
                    
                    if (json.has("token")) {
                        val token = json.getString("token")
                        
                         try {
                            val userResponse = dev.xacnio.kciktv.shared.data.api.RetrofitClient.authService.getUser("Bearer $token")
                            
                            if (userResponse.isSuccessful && userResponse.body() != null) {
                                val user = userResponse.body()
                                val userId = user?.id ?: 0L
                                val username = user?.username ?: "User"
                                val profilePic = user?.profilePic
                                
                                val slug = user?.streamerChannel?.slug ?: username
                                
                                withContext(Dispatchers.Main) {
                                    prefs.saveAuth(token, username, profilePic, userId, slug)
                                    updateDrawerUserInfo()
                                    Toast.makeText(this@PlayerActivity, getString(R.string.login_success, username), Toast.LENGTH_SHORT).show()
                                    hideLoginPanel()
                                    
                                    chatWebSocket?.unsubscribeFromTvSetup(uuid)
                                }
                            } else {
                                Log.e(TAG, "Failed to fetch user details after TV login")
                            }
                        } catch (e: Exception) {
                            Log.e(TAG, "Error fetching user details", e)
                        }

                    } else {
                         Log.e(TAG, "TV Auth response missing token")
                    }
                } else {
                    Log.e(TAG, "TV Auth Failed: ${response.code} - $responseBody")
                }
            } catch (e: Exception) {
                Log.e(TAG, "Error in TV Token Exchange", e)
            }
        }
    }



    private fun hideLoginPanel() {
        if (currentState != MenuState.LOGIN) return
        
        currentState = MenuState.NONE
        if (prefs.animationsEnabled) {
            binding.loginPanel.animate().alpha(0f).setDuration(200).withEndAction { 
                binding.loginPanel.visibility = View.GONE 
            }.start()
        } else {
            binding.loginPanel.visibility = View.GONE
        }
        lastSettingsFocusId = "account"
        showSettingsSidebar()
    }

    private fun performLogin() {
        val email = binding.loginEmailInput.text.toString()
        val password = binding.loginPasswordInput.text.toString()
        val otp = binding.loginOtpInput.text.toString().takeIf { binding.loginOtpContainer.visibility == View.VISIBLE }

        if (email.isEmpty() || password.isEmpty()) {
            binding.loginErrorText.text = getString(R.string.login_fields_required)
            binding.loginErrorText.visibility = View.VISIBLE
            return
        }

        binding.loginLoadingSpinner.visibility = View.VISIBLE
        binding.loginSubmitText.visibility = View.GONE
        binding.loginErrorText.visibility = View.GONE

        lifecycleScope.launch {
            val result = performWebViewLogin(email, password, otp)
            
            binding.loginLoadingSpinner.visibility = View.GONE
            binding.loginSubmitText.visibility = View.VISIBLE
            
            when (result) {
                is LoginResult.Success -> {
                    val token = result.token
                    val user = result.user
                    val username = user?.username ?: email
                    
                    prefs.saveAuth(
                        token, 
                        username, 
                        user?.profilePic,
                        user?.id,
                        user?.streamerChannel?.slug ?: username
                    )
                    
                    updateDrawerUserInfo()
                    Toast.makeText(this@PlayerActivity, getString(R.string.login_success, username), Toast.LENGTH_SHORT).show()
                    hideLoginPanel()
                }
                is LoginResult.TwoFARequired -> {
                    binding.loginOtpContainer.visibility = View.VISIBLE
                    binding.loginOtpInput.requestFocus()
                    binding.loginErrorText.text = getString(R.string.two_fa_required)
                    binding.loginErrorText.visibility = View.VISIBLE
                }
                is LoginResult.Error -> {
                    binding.loginErrorText.text = result.message
                    binding.loginErrorText.visibility = View.VISIBLE
                }
            }
        }
    }

    private fun setupChat() {
        chatAdapter = ChatAdapter()
        binding.chatRecyclerView.apply {
            layoutManager = LinearLayoutManager(this@PlayerActivity).apply {
                stackFromEnd = true
            }
            adapter = chatAdapter
            itemAnimator = null
        }
        
        binding.chatPanel.translationX = 280f * resources.displayMetrics.density
        binding.chatPanel.visibility = View.GONE
        
        // Connected even while the chat is closed, for channel events.
        setupWebSocket()
    }

    private fun setupWebSocket() {
        if (dev.xacnio.kciktv.shared.data.mock.MockConfig.enabled) return
        chatWebSocket = KcikChatWebSocket(
            applicationContext,
            onMessageReceived = { message ->
                chatHandler.post {
                    addChatMessage(message)
                }
            },
            onEventReceived = { event, data ->
                chatHandler.post {
                    handleChannelEvent(event, data)
                }
            },
            onConnectionStateChanged = { isConnected ->
                chatHandler.post {
                    updateChatConnectionIndicator()
                    if (isConnected && currentState == MenuState.LOGIN && currentTvSetupUuid != null) {
                        chatWebSocket?.subscribeToTvSetup(currentTvSetupUuid!!)
                    }
                }
            }
        )
        chatWebSocket?.connect()
    }

    private fun handleChannelEvent(event: String, @Suppress("UNUSED_PARAMETER") data: String? = null) {
        if (event == "App\\Events\\SetupTvEvent") {
            Log.d(TAG, "Received SetupTvEvent! Exchanging token...")
            performTvTokenExchange()
            return
        }
        
        if (event.contains("StreamerIsLive")) {
            Log.d("PlayerActivity", "Received StreamerIsLive event! Refreshing channel to start playback...")
            stopRecoveryPolling()
            // Give the HLS playlist a moment to be ready after the event.
            hideHandler.postDelayed({
                if (allChannels.isNotEmpty() && currentChannelIndex in allChannels.indices) {
                    val channel = allChannels[currentChannelIndex]
                    // isLive = true, or playCurrentChannel returns early.
                    val updatedChannel = channel.copy(isLive = true)
                    allChannels[currentChannelIndex] = updatedChannel
                    
                    playCurrentChannel(useZapDelay = false, showInfo = true)
                    // Uptime starts at 0; getChatInfo refines it later.
                    streamCreatedAtMillis = System.currentTimeMillis()
                    updateUptimeDisplay()
                }
            }, 2500L)
        }
    }

    private fun applySettings() {
        // The fade under the text: the setting (50-100 %) only softens it, so the text stays readable.
        val alphaFloat = 0.5f + prefs.infoTransparency / 200f
        val alphaInt = (alphaFloat.coerceAtMost(1f) * 255).toInt()
        
        binding.channelInfoOverlay.background?.mutate()?.alpha = alphaInt
        binding.quickMenuOverlay.background?.mutate()?.alpha = alphaInt
        
        binding.channelInfoOverlay.alpha = 1.0f
        binding.quickMenuOverlay.alpha = 1.0f
        
        val themeColor = prefs.themeColor
        binding.channelLabel.setTextColor(themeColor)
        binding.channelNumber.setTextColor(themeColor)
        binding.stripChannelLabel.setTextColor(themeColor)
        binding.stripChannelNumber.setTextColor(themeColor)
        binding.quickChannelLabel.setTextColor(themeColor)
        binding.quickChannelNumber.setTextColor(themeColor)
        
        binding.viewerIcon.setColorFilter(themeColor)
        binding.sidebarLoadingBar.indeterminateTintList = ColorStateList.valueOf(themeColor)
        
        applyThemeToQuickButton(binding.btnProfileQuick, themeColor)
        applyThemeToQuickButton(binding.btnQualityQuick, themeColor)
        applyThemeToQuickButton(binding.btnRewindQuick, themeColor)
        applyThemeToQuickButton(binding.btnRefreshQuick, themeColor)
        applyThemeToQuickButton(binding.btnStatsQuick, themeColor)
        applyThemeToQuickButton(binding.btnPipQuick, themeColor)
        
        channelSidebarAdapter?.updateThemeColor(themeColor)
        (binding.sidebarRecyclerView.adapter as? GenericSelectionAdapter)?.updateThemeColor(themeColor)
        chatAdapter?.updateThemeColor(themeColor)
        
        updateDrawerUserInfo()
        
        if (binding.drawerLanguageContent.visibility == View.VISIBLE) {
            (binding.drawerLanguageRecyclerView.adapter as? GenericSelectionAdapter)?.updateThemeColor(themeColor)
        }
    }

    /** A pill in the options row: its drawables show focus (white); it grows a little when focused. */
    @Suppress("UNUSED_PARAMETER")
    private fun applyThemeToQuickButton(view: View, themeColor: Int) {
        view.setOnFocusChangeListener { v, hasFocus ->
            val scale = if (hasFocus) 1.08f else 1f
            if (prefs.animationsEnabled) {
                v.animate().scaleX(scale).scaleY(scale).setDuration(140).start()
            } else {
                v.scaleX = scale
                v.scaleY = scale
            }
        }
    }

    private fun View.setAllChildrenColor(color: Int) {
        if (this is android.view.ViewGroup) {
            for (i in 0 until childCount) {
                getChildAt(i).setAllChildrenColor(color)
            }
        } else if (this is TextView) {
            this.setTextColor(color)
        } else if (this is ImageView) {
            this.setColorFilter(color)
        }
    }

    private fun hideInternalSpinners(view: View) {
        if (view is android.widget.ProgressBar) {
            view.visibility = View.GONE
        } else if (view is android.view.ViewGroup) {
            for (i in 0 until view.childCount) {
                hideInternalSpinners(view.getChildAt(i))
            }
        }
    }

    private fun setupQuickMenu() {
        binding.btnProfileQuick.setOnClickListener {
            allChannels.getOrNull(currentChannelIndex)?.let { openChannelProfile(it) }
        }
        binding.btnQualityQuick.setOnClickListener { toggleQualityMenu() }
        binding.btnRefreshQuick.setOnClickListener { hideAllOverlays(); playCurrentChannel() }
        binding.btnRewindQuick.setOnClickListener {
            allChannels.getOrNull(currentChannelIndex)?.let { openRewind(it) }
        }
        binding.btnStatsQuick.setOnClickListener { toggleStats() }
    }
    
    private fun toggleStats() {
        isStatsVisible = !isStatsVisible
        binding.statsOverlay.visibility = if (isStatsVisible) View.VISIBLE else View.GONE
        if (isStatsVisible) {
            startStatsUpdate()
        } else {
            stopStatsUpdate()
        }
    }
    
    private val statsRunnable = object : Runnable {
        override fun run() {
            updateStats()
            if (isStatsVisible) {
                statsHandler.postDelayed(this, 1000L)
            }
        }
    }
    
    private fun startStatsUpdate() {
        statsHandler.removeCallbacks(statsRunnable)
        statsHandler.post(statsRunnable)
    }
    
    private fun stopStatsUpdate() {
        statsHandler.removeCallbacks(statsRunnable)
    }
    
    private fun updateStats() {
        val player = ivsPlayer ?: return
        val quality = player.quality
        val stats = player.statistics
        
        val statsStr = stats.toString()
        val resolution = "${quality.width}x${quality.height}"
        
        fun parseField(key: String): String {
            return Regex("$key=([\\d.]+)").find(statsStr)?.groupValues?.get(1) ?: "0"
        }
        
        val rawBitrate = parseField("bitRate").toDoubleOrNull() ?: 0.0
        val bitrate = String.format("%.2f Mbps", rawBitrate / 1000000.0)
        val frameRate = parseField("frameRate")
        val decoded = parseField("decodedFrames").toLongOrNull() ?: 0L
        val dropped = parseField("droppedFrames").toLongOrNull() ?: 0L
        val rendered = parseField("renderedFrames").toLongOrNull() ?: 0L
        
        val dropPercent = if (decoded > 0) String.format("%.2f%%", (dropped.toDouble() / (decoded + dropped).toDouble()) * 100.0) else "0.00%"
        val latency = String.format("%.2fs", player.liveLatency / 1000.0)
        
        val bufferMs = player.bufferedPosition - player.position
        val buffer = String.format("%.2fs", (if (bufferMs > 0) bufferMs else 0L) / 1000.0)
        
        val yesStr = getString(R.string.yes)
        val noStr = getString(R.string.no)

        val content = """
            ${getString(R.string.stat_resolution)}:      $resolution
            ${getString(R.string.stat_fps)}:             $frameRate fps
            ${getString(R.string.stat_bitrate)}:         $bitrate
            ${getString(R.string.stat_codec)}:           H.264
            
            ${getString(R.string.stat_dropped_frames)}:  $dropped / $decoded ($dropPercent)
            ${getString(R.string.stat_decoded_frames)}:  $decoded
            ${getString(R.string.stat_rendered_frames)}: $rendered
            
            ${getString(R.string.stat_buffer_health)}:   $buffer
            ${getString(R.string.stat_latency)}:         $latency
            ${getString(R.string.stat_playback_rate)}:   ${player.playbackRate}x
            
            ${getString(R.string.stat_ready_state)}:     ${player.state}
            ${getString(R.string.stat_volume)}:          ${(player.volume * 100).toInt()}%
            ${getString(R.string.stat_muted)}:           ${if (player.isMuted) yesStr else noStr}
        """.trimIndent()
        
        binding.statsContent.text = content
    }
    
    private fun initializeIVSPlayer() {
        binding.playerView.setControlsEnabled(false)
        binding.playerView.resizeMode = if (isFitToScreen) {
            com.amazonaws.ivs.player.ResizeMode.FILL
        } else {
            com.amazonaws.ivs.player.ResizeMode.FIT
        }
        ivsPlayer = binding.playerView.player
        ivsPlayer?.setAutoQualityMode(true)
        ivsPlayer?.setRebufferToLive(true) // Jump to the live edge instead of rebuffering
        ivsPlayer?.playbackRate = 1.0f
        
        ivsPlayer?.addListener(object : Player.Listener() {
            override fun onStateChanged(state: Player.State) {
                if (state == Player.State.BUFFERING) {
                    hideInternalSpinners(binding.playerView)
                    binding.sidebarLoadingBar.visibility = View.VISIBLE
                    stopStabilityWatchdog()
                } else if (state == Player.State.PLAYING) {
                    binding.loadingThumbnailView.visibility = View.GONE
                    binding.offlineBannerView.visibility = View.GONE
                    
                    checkAndApplyTrafficLimits(isMobileDataActive())
                    lastIsMobile = isMobileDataActive()

                    hideError()
                    resetRetryCount()
                    startStabilityWatchdog()
                    
                    // Started with playback so a locked screen doesn't interrupt the audio.
                    if (!isBackgroundAudioEnabled && prefs.backgroundAudioEnabled && !isTvDevice()) {
                        isBackgroundAudioEnabled = true
                        startBackgroundPlayback()
                    }
                    
                    // 150 ms for the first frame to reach the surface, so the previous channel's last frame isn't shown.
                    binding.playerView.postDelayed({
                        if (ivsPlayer?.state == Player.State.PLAYING) {
                            binding.playerView.visibility = View.VISIBLE
                            binding.loadingThumbnailView.visibility = View.GONE
                            binding.sidebarLoadingBar.visibility = View.GONE
                            binding.offlineBannerView.visibility = View.GONE
                            hideError()
                            resetRetryCount()
                            startStabilityWatchdog()
                        }
                    }, 150)
                } else if (state == Player.State.READY) {
                    binding.sidebarLoadingBar.visibility = View.GONE
                    stopStabilityWatchdog()
                } else if (state == Player.State.ENDED) {
                    stopStabilityWatchdog()
                    allChannels.getOrNull(currentChannelIndex)?.let { updateChannelUIForOffline(it) }
                    startRecoveryPolling()
                } else {
                    stopStabilityWatchdog()
                }
                updatePictureInPictureParams()
                updateMediaSessionState()
            }
            override fun onError(exception: PlayerException) {
                scheduleRetry()
            }
            override fun onQualityChanged(quality: Quality) {
                showQualityLabel(quality)
            }
            override fun onCue(cue: Cue) {}
            override fun onDurationChanged(duration: Long) {}
            override fun onMetadata(type: String, data: ByteBuffer) {
                // Parsed off the main thread.
                val dataCopy = data.duplicate()
                lifecycleScope.launch(Dispatchers.Default) {
                    try {
                        val metadataString = java.nio.charset.StandardCharsets.UTF_8.decode(dataCopy).toString()
                        if (metadataString.trim().startsWith("{")) {
                            val json = org.json.JSONObject(metadataString)
                            
                            val serverTimeSec = when {
                                json.has("X-SERVER-TIME") -> json.optDouble("X-SERVER-TIME", 0.0)
                                json.has("X-TIMESTAMP") -> json.optDouble("X-TIMESTAMP", 0.0)
                                else -> 0.0
                            }
                            
                            var serverTimeFromDate = 0L
                            if (json.has("START-DATE")) {
                                parseIsoDate(json.getString("START-DATE"))?.let { serverTimeFromDate = it }
                            }
                            
                            val finalServerTimeMillis = if (serverTimeSec > 0) (serverTimeSec * 1000).toLong() else serverTimeFromDate
                            
                            if (finalServerTimeMillis > 0) {
                                serverClockOffset = finalServerTimeMillis - System.currentTimeMillis()
                            }
                            
                            val streamTime = when {
                                json.has("STREAM-TIME") -> json.optDouble("STREAM-TIME", -1.0)
                                json.has("X-STREAM-TIME") -> json.optDouble("X-STREAM-TIME", -1.0)
                                else -> -1.0
                            }
                            
                            if (streamTime >= 0.0) {
                                withContext(Dispatchers.Main) {
                                    binding.streamTimeBadge.text = formatStreamTime(streamTime.toLong())
                                    binding.streamTimeBadge.visibility = View.VISIBLE
                                }
                            }
                        }
                    } catch (e: Exception) {
                        Log.e("PlayerActivity", "Metadata parse error", e)
                    }
                }
            }
            override fun onRebuffering() {}
            override fun onSeekCompleted(position: Long) {}
            override fun onVideoSizeChanged(width: Int, height: Int) {}
            override fun onAnalyticsEvent(name: String, properties: String) {}
        })
    }




    
    private fun loadInitialChannels() {
        nextCursor = null
        val languages = prefs.streamLanguages.toList().takeIf { it.isNotEmpty() }
        lifecycleScope.launch {
            val result = if (currentListMode == ListMode.FOLLOWING && prefs.authToken != null) {
                repository.getFollowingLiveStreams(prefs.authToken!!)
            } else {
            val resolvedLanguages = languages
            repository.getFilteredLiveStreams(resolvedLanguages, nextCursor, prefs.globalSortMode)
            }

            result.onSuccess { data: dev.xacnio.kciktv.shared.data.repository.ChannelListData ->
                val filtered = data.channels.filter { !prefs.isCategoryBlocked(it.categoryName) }
                nextCursor = data.nextCursor
                if (filtered.isNotEmpty()) {
                    allChannels.clear()
                    allChannels.addAll(filtered)
                    
                    // Start on the first non-mature channel unless the mature warning was accepted.
                    currentChannelIndex = 0
                    if (!isMatureAcceptedForSession) {
                        val firstNonMature = allChannels.indexOfFirst { !it.isMature }
                        if (firstNonMature != -1) {
                        currentChannelIndex = firstNonMature
                    }
                }
                
                channelSidebarAdapter?.replaceChannels(allChannels, currentChannelIndex, nextCursor != null)
                if (currentState == MenuState.STRIP) {
                    // A list picked on the strip: play its first channel behind it and stay there.
                    syncChannelStrip()
                    playCurrentChannel(useZapDelay = false, showInfo = false)
                    focusStripCard(currentChannelIndex)
                } else {
                    playCurrentChannel(useZapDelay = false)
                    showInfoOverlay()
                }
                } else if (nextCursor != null && currentListMode == ListMode.GLOBAL) {
                    loadInitialChannels()
                } else if (filtered.isEmpty()) {
                    showError(getString(R.string.list_empty))
                }
            }.onFailure {
                showError(getString(R.string.channels_load_failed))
            }
        }
    }

    private fun loadMoreChannels() {
        if (currentListMode == ListMode.SEARCH || nextCursor == null) return
        val currentCursor = nextCursor
        val languages = prefs.streamLanguages.toList().takeIf { it.isNotEmpty() }
        lifecycleScope.launch {
            val result = if (currentListMode == ListMode.FOLLOWING && prefs.authToken != null) {
            repository.getFollowingLiveStreams(prefs.authToken!!, currentCursor)
        } else {
            val resolvedLanguages = if (prefs.globalSortMode == "featured" && (languages == null || languages.isEmpty())) {
                val currentLang = prefs.language
                val resolved = if (currentLang == "system") java.util.Locale.getDefault().language else currentLang
                listOf(resolved)
            } else {
                languages
            }
            repository.getFilteredLiveStreams(resolvedLanguages, currentCursor, prefs.globalSortMode)
            }

            result.onSuccess { data: dev.xacnio.kciktv.shared.data.repository.ChannelListData ->
                val filtered = data.channels.filter { !prefs.isCategoryBlocked(it.categoryName) }
                val firstNewItemIndex = allChannels.size
                nextCursor = data.nextCursor
                if (filtered.isNotEmpty()) {
                    allChannels.addAll(filtered)
                    channelSidebarAdapter?.addChannels(filtered, nextCursor != null)
                    // The strip's "more" card becomes the first new channel: keep the focus there.
                    val strip = binding.stripRecyclerView
                    val onMoreCard = currentState == MenuState.STRIP &&
                        strip.focusedChild?.let { strip.getChildAdapterPosition(it) } == firstNewItemIndex
                    syncChannelStrip()
                    if (onMoreCard) focusStripCard(firstNewItemIndex)
                    
                        binding.sidebarRecyclerView.post {
                            binding.sidebarRecyclerView.scrollToPosition(firstNewItemIndex)
                            binding.sidebarRecyclerView.postDelayed({
                                binding.sidebarRecyclerView.findViewHolderForAdapterPosition(firstNewItemIndex)?.itemView?.requestFocus()
                            }, 100)
                        }
                    } else if (nextCursor != null) {
                        loadMoreChannels()
                    }
                }
        }
    }
    
    private fun playCurrentChannel(useZapDelay: Boolean = false, showInfo: Boolean = true, keepBanner: Boolean = false, isRetry: Boolean = false) {
        if (allChannels.isEmpty()) return
        
        stopRecoveryPolling()
        if (!isRetry) {
            hideError()
            resetRetryCount()
        }
        
        refreshHandler.removeCallbacks(activeChannelRefreshRunnable)
        refreshHandler.postDelayed(activeChannelRefreshRunnable, 30000L)
        
        channelSidebarAdapter?.setCurrentIndex(currentChannelIndex)
        
        if (currentChannelIndex < 0 || currentChannelIndex >= allChannels.size) {
            currentChannelIndex = 0
        }
        
        if (allChannels.isEmpty()) return
        val channel = allChannels[currentChannelIndex]

        if (channel.isMature && !isMatureAcceptedForSession) {
            showMatureWarning()
            return
        }
        
        ivsPlayer?.pause()
        // Hide the view at once so the old frame doesn't stay frozen on screen.
        binding.playerView.visibility = View.GONE
        if (!keepBanner) {
            binding.offlineBannerView.visibility = View.GONE
        }
        
        streamCreatedAtMillis = null
        binding.streamTimeBadge.visibility = View.GONE
        uptimeHandler.removeCallbacks(uptimeRunnable)
        
        binding.loadingThumbnailView.visibility = View.VISIBLE
        
        updateChannelUI(channel)
        if (showInfo) showInfoOverlay()

        // Also subscribes to channel events (StreamerIsLive).
        connectToChat(channel.slug)

        if (!channel.isLive) {
            updateChannelUIForOffline(channel)
            showError(offlineMessage())
            return
        }

        val defaultThumb = Constants.Urls.DEFAULT_LIVESTREAM_THUMBNAIL
        val thumbUrl = channel.thumbnailUrl ?: defaultThumb
        
        binding.loadingThumbnailView.visibility = View.VISIBLE
        Glide.with(this)
            .load(thumbUrl)
            .apply(RequestOptions.bitmapTransform(BlurTransformation(25, 4)))
            .placeholder(ColorDrawable(Color.BLACK))
            .error(Glide.with(this).load(defaultThumb).apply(RequestOptions.bitmapTransform(BlurTransformation(25, 4))))
            .into(binding.loadingThumbnailView)

        val playAction = Runnable {
            loadingJob?.cancel()
            lastIsMobile = null
            loadingJob = lifecycleScope.launch {
                repository.getStreamUrl(channel.slug).onSuccess { url ->
                    ivsPlayer?.pause()
                    ivsPlayer?.load(Uri.parse(url))
                    ivsPlayer?.play()
                }.onFailure {
                    scheduleRetry()
                }
            }
        }

        if (useZapDelay) {
            zapHandler.postDelayed(playAction, zapDelayMs)
        } else {
            playAction.run()
        }
    }
    
    /** "1080p60" on the info line: the height, then the frame rate right after it. */
    private fun showQualityLabel(quality: Quality) {
        binding.qualityBadge.text = "${quality.height}p"
        binding.fpsBadge.text = String.format(java.util.Locale.US, "%.0f", quality.framerate)
        binding.fpsBadge.visibility = if (quality.framerate > 0) View.VISIBLE else View.GONE
    }

    private fun updateChannelUI(channel: ChannelItem) {
        binding.channelName.text = channel.username
        binding.streamTitle.text = channel.title ?: getString(R.string.stream_offline)
        binding.channelNumber.text = String.format("%02d", currentChannelIndex + 1)
        binding.viewerCount.text = formatViewerCount(channel.viewerCount)
        
        val rawCategory = channel.categoryName ?: getString(R.string.live_stream)
        binding.categoryName.text = CategoryUtils.getLocalizedCategoryName(this, rawCategory, channel.categorySlug)
        
        currentProfileBitmap = null
        Glide.with(this)
            .asBitmap()
            .load(channel.getEffectiveProfilePicUrl())
            .circleCrop()
            .into(object : CustomTarget<Bitmap>() {
                override fun onResourceReady(resource: Bitmap, transition: Transition<in Bitmap>?) {
                    currentProfileBitmap = resource
                    binding.profileImage.setImageBitmap(resource)
                    if (isPipMode || isBackgroundAudioEnabled) {
                        updateMediaSessionState()
                    }
                }
                override fun onLoadCleared(placeholder: Drawable?) {
                    currentProfileBitmap = null
                    binding.profileImage.setImageDrawable(placeholder)
                }
            })
        
        binding.liveLabel.visibility = View.VISIBLE
        binding.viewerCount.visibility = View.VISIBLE
        binding.categoryName.visibility = View.VISIBLE
        binding.qualityBadge.visibility = View.VISIBLE
        binding.viewerIcon.visibility = View.VISIBLE
        binding.tagContainer.visibility = View.VISIBLE
        
        ivsPlayer?.quality?.let { quality ->
            showQualityLabel(quality)
        } ?: run {
            binding.qualityBadge.text = getString(R.string.quality_auto)
            binding.fpsBadge.visibility = View.GONE
        }

        binding.tagContainer.removeAllViews()
        val tagsToShow = mutableListOf<String>()
        
        channel.language?.let { code ->
            val langName = getStreamLanguages().find { it.first == code }?.second ?: code.uppercase()
            tagsToShow.add(langName)
        }
        
        channel.tags?.let { tagsToShow.addAll(it) }
        
        tagsToShow.forEach { tag ->
            val tagView = LayoutInflater.from(this).inflate(R.layout.item_tag, binding.tagContainer, false) as TextView
            // Plain text on the info line, like the other facts.
            tagView.background = null
            tagView.setPadding(8.toPx().toInt(), 0, 8.toPx().toInt(), 0)
            tagView.setTextColor(Color.parseColor("#D0D0D0"))
            tagView.textSize = 15f
            tagView.setTypeface(null, android.graphics.Typeface.NORMAL)
            tagView.text = tag
            binding.tagContainer.addView(tagView)
        }

        startTagMarquee()
        
        binding.channelName.isSelected = true
        binding.streamTitle.isSelected = true
        binding.categoryName.isSelected = true

        channel.startTimeMillis?.let {
            streamCreatedAtMillis = it
            updateUptimeDisplay()
        } ?: run {
            binding.streamTimeBadge.visibility = View.GONE
        }
        
        updateMediaSessionState()
    }

    private fun showFilterSidebar() {
        val categories = listOf(
            "Just Chatting", "Knight Online", "Pools, Hot Tubs & Bikinis", "Counter-Strike 2", 
            "League of Legends", "Grand Theft Auto V", "Slots & Casino", 
            "Art", "Music", "Sports"
        )
        
        val items = categories.map { cat -> 
            // Shown localized; stored under the English name.
            val displayName = CategoryUtils.getLocalizedCategoryName(this, cat, null)
            SelectionItem(cat, displayName, prefs.isCategoryBlocked(cat), cat, showCheckbox = true) 
        }
        
        // No animation inside settings_sub, to avoid flicker.
        val shouldAnimate = sidebarContext != "settings_sub"
        
        showSidebar(getString(R.string.sidebar_title_filter_hide), items, "settings_sub", shouldAnimate, initialFocusId = lastSubSettingsFocusId ?: items.firstOrNull()?.id) { item ->
            lastSubSettingsFocusId = item.id
            val isBlocked = prefs.isCategoryBlocked(item.id)
            if (isBlocked) prefs.removeBlockedCategory(item.id) else prefs.addBlockedCategory(item.id)
            
            (binding.sidebarRecyclerView.adapter as? GenericSelectionAdapter)?.toggleItemSelection(item.id)
        }
    }

    private fun formatViewerCount(count: Int): String {
        val ltrMark = "\u200E"
        return when {
            count >= 1000000 -> ltrMark + String.format("%.1fM", count / 1000000.0)
            count >= 1000 -> ltrMark + String.format("%.1fK", count / 1000.0)
            else -> ltrMark + count.toString()
        }
    }

    private fun showInfoOverlay() {
        hideHandler.removeCallbacks(hideRunnable)
        
        val isAlreadyVisible = binding.channelInfoOverlay.visibility == View.VISIBLE && binding.channelInfoOverlay.translationY == 0f

        // The info overlay can coexist with the sidebar and drawer.
        val isMenuOpen = currentState == MenuState.SIDEBAR || currentState == MenuState.DRAWER
        if (!isMenuOpen && currentState != MenuState.INFO) {
            hideAllOverlays()
        }
        
        binding.channelInfoOverlay.visibility = View.VISIBLE
        binding.channelInfoOverlay.translationX = 0f
        
        if (isAlreadyVisible) {
            binding.channelInfoOverlay.animate().cancel()
            binding.channelInfoOverlay.translationY = 0f
            binding.channelInfoOverlay.alpha = 1f
        } else if (prefs.animationsEnabled) {
            binding.channelInfoOverlay.translationY = 220.toPx()
            binding.channelInfoOverlay.alpha = 0f
            binding.channelInfoOverlay.animate()
                .translationY(0f)
                .alpha(1f)
                .setDuration(400)
                .setInterpolator(android.view.animation.DecelerateInterpolator())
                .withStartAction {
                    uptimeHandler.removeCallbacks(uptimeRunnable)
                    uptimeHandler.post(uptimeRunnable)
                }
                .start()
        } else {
            binding.channelInfoOverlay.translationY = 0f
            binding.channelInfoOverlay.alpha = 1f
            uptimeHandler.removeCallbacks(uptimeRunnable)
            uptimeHandler.post(uptimeRunnable)
        }
        
        // The sidebar and drawer keep key priority.
        if (!isMenuOpen) {
            currentState = MenuState.INFO
        }
        resetHideTimer()
    }

    private fun showQuickMenu() {
        hideHandler.removeCallbacks(hideRunnable) 
        hideAllOverlays()
        binding.quickMenuOverlay.visibility = View.VISIBLE
        
        currentState = MenuState.QUICK_MENU
        
        val currentChannel = allChannels.getOrNull(currentChannelIndex)
        val isLive = currentChannel?.isLive == true

        // The channel above the options, as on the info.
        binding.quickChannelNumber.text = String.format("%02d", currentChannelIndex + 1)
        binding.quickChannelName.text = currentChannel?.username ?: binding.channelName.text
        binding.quickLiveLabel.visibility = if (isLive) View.VISIBLE else View.GONE
        binding.quickMeta.text = if (isLive) {
            listOf(binding.viewerCount.text, binding.categoryName.text).filter { it.isNotBlank() }.joinToString("  ·  ")
        } else {
            getString(R.string.stream_offline)
        }
        val qualityText = "${binding.qualityBadge.text}${if (binding.fpsBadge.visibility == View.VISIBLE) binding.fpsBadge.text else ""}"
        binding.quickQualityValue.text = qualityText
        binding.quickQualityValue.visibility = if (isLive && qualityText.isNotBlank()) View.VISIBLE else View.GONE
        
        binding.btnQualityQuick.visibility = if (isLive) View.VISIBLE else View.GONE
        binding.btnStatsQuick.visibility = if (isLive) View.VISIBLE else View.GONE
        binding.btnRewindQuick.visibility = if (isLive) View.VISIBLE else View.GONE
        binding.btnRefreshQuick.visibility = View.VISIBLE
        
        // PiP button: always on TV, on mobile only in "Manual" mode.
        val showPipButton = android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.O && 
                           (isTvDevice() || !prefs.autoPipEnabled)
        binding.btnPipQuick.visibility = if (showPipButton) View.VISIBLE else View.GONE
        
        if (showPipButton) {
            if (isLive) {
                binding.btnStatsQuick.nextFocusRightId = R.id.btnPipQuick
                binding.btnPipQuick.nextFocusLeftId = R.id.btnStatsQuick
            } else {
                binding.btnRefreshQuick.nextFocusRightId = R.id.btnPipQuick
                binding.btnPipQuick.nextFocusLeftId = R.id.btnRefreshQuick
            }
        } else {
            binding.btnStatsQuick.nextFocusRightId = View.NO_ID
            binding.btnRefreshQuick.nextFocusRightId = View.NO_ID
        }
        
        binding.btnPipQuick.setOnClickListener {
            hideAllOverlays()
            enterPipMode()
        }
        
        val targetButton = if (isLive) binding.btnQualityQuick else binding.btnRefreshQuick
        
        if (prefs.animationsEnabled) {
            binding.quickMenuOverlay.translationY = 50f
            binding.quickMenuOverlay.alpha = 0f
            binding.quickMenuOverlay.animate()
                .translationY(0f)
                .alpha(1f)
                .setDuration(300)
                .withEndAction {
                    targetButton.requestFocus()
                }
                .start()
        } else {
            binding.quickMenuOverlay.translationY = 0f
            binding.quickMenuOverlay.alpha = 1f
            targetButton.requestFocus()
        }

        // Touch: an overlay tap acts as OK.
        binding.quickMenuOverlay.setOnClickListener { onKeyDown(KeyEvent.KEYCODE_DPAD_CENTER, null) }
    }

    // Channel strip (LEFT): the focused channel's info, list tabs and a row of channel cards.

    private var channelStripAdapter: TvChannelStripAdapter? = null
    private var stripLoadRequestedAt = -1
    private var stripFocusedPosition = 0

    private fun stripTabs(): List<View> = listOf(
        binding.tabMostViewed, binding.tabFeatured, binding.tabFollowing, binding.tabSearch, binding.tabSettings
    ).filter { it.visibility == View.VISIBLE }

    private fun selectedStripTab(): View = when {
        currentListMode == ListMode.FOLLOWING -> binding.tabFollowing
        currentListMode == ListMode.SEARCH -> binding.tabSearch
        prefs.globalSortMode == "featured" -> binding.tabFeatured
        else -> binding.tabMostViewed
    }

    private fun setupChannelStrip() {
        if (channelStripAdapter != null) return
        channelStripAdapter = TvChannelStripAdapter(
            currentIndex = { currentChannelIndex },
            formatViewers = { formatViewerCount(it) },
            onFocused = { pos ->
                stripFocusedPosition = pos
                updateStripHeader(pos)
            },
            onSelected = { pos -> playFromStrip(pos) },
            onLongPressed = { pos -> allChannels.getOrNull(pos)?.let { openChannelProfile(it) } },
            onLoadMore = {
                // Binding the last card asks for the next page once per list size.
                if (stripLoadRequestedAt != allChannels.size) {
                    stripLoadRequestedAt = allChannels.size
                    binding.stripRecyclerView.post { loadMoreChannels() }
                }
            },
            animate = { prefs.animationsEnabled },
        )
        binding.stripRecyclerView.layoutManager = LinearLayoutManager(this, LinearLayoutManager.HORIZONTAL, false)
        binding.stripRecyclerView.itemAnimator = null
        binding.stripRecyclerView.adapter = channelStripAdapter

        binding.tabMostViewed.setOnClickListener { switchListFromStrip { switchGlobalSortMode("viewer_count_desc") } }
        binding.tabFeatured.setOnClickListener { switchListFromStrip { switchGlobalSortMode("featured") } }
        binding.tabFollowing.setOnClickListener { switchListFromStrip { switchListMode(ListMode.FOLLOWING) } }
        binding.tabSearch.setOnClickListener { showSearchPanel() }
        binding.tabSettings.setOnClickListener {
            lastSettingsFocusId = null
            showSettingsSidebar()
        }
    }

    private fun syncChannelStrip() {
        if (binding.channelStrip.visibility != View.VISIBLE) return
        channelStripAdapter?.submit(allChannels, nextCursor != null && currentListMode != ListMode.SEARCH)
        updateStripTabs()
    }

    private fun updateStripTabs() {
        binding.tabFollowing.visibility = if (prefs.isLoggedIn) View.VISIBLE else View.GONE
        val selected = selectedStripTab()
        listOf(binding.tabMostViewed, binding.tabFeatured, binding.tabFollowing, binding.tabSearch, binding.tabSettings)
            .forEach { it.isSelected = it == selected }
    }

    private fun switchListFromStrip(switch: () -> Unit) {
        switch()
        // Switching closes the (already closed) drawer, which resets the state.
        if (binding.channelStrip.visibility == View.VISIBLE) currentState = MenuState.STRIP
        syncChannelStrip()
        selectedStripTab().requestFocus()
    }

    private fun updateStripHeader(pos: Int) {
        val channel = allChannels.getOrNull(pos) ?: return
        binding.stripChannelNumber.text = String.format("%02d", pos + 1)
        binding.stripChannelName.text = channel.username
        binding.stripLiveLabel.visibility = if (channel.isLive) View.VISIBLE else View.GONE
        binding.stripMeta.text = if (channel.isLive) {
            listOfNotNull(formatViewerCount(channel.viewerCount), channel.categoryName)
                .filter { it.isNotBlank() }.joinToString("  ·  ")
        } else {
            getString(R.string.stream_offline)
        }
        binding.stripTitle.text = channel.title.orEmpty()
        binding.stripTitle.visibility = if (channel.title.isNullOrBlank()) View.GONE else View.VISIBLE
    }

    private fun focusStripCard(pos: Int) {
        val rv = binding.stripRecyclerView
        val target = pos.coerceIn(0, maxOf(0, allChannels.size - 1))
        (rv.layoutManager as? LinearLayoutManager)?.scrollToPositionWithOffset(target, 0)
        rv.post {
            val holder = rv.findViewHolderForAdapterPosition(target)
            if (holder != null) {
                holder.itemView.requestFocus()
            } else {
                rv.postDelayed({ rv.findViewHolderForAdapterPosition(target)?.itemView?.requestFocus() }, 60)
            }
        }
    }

    private fun showChannelStrip() {
        hideHandler.removeCallbacks(hideRunnable)
        if (isChatVisible) hideChat()
        if (currentState != MenuState.NONE) hideAllOverlays()
        setupChannelStrip()

        val strip = binding.channelStrip
        strip.animate().cancel()
        strip.visibility = View.VISIBLE
        stripLoadRequestedAt = -1
        syncChannelStrip()
        currentState = MenuState.STRIP

        stripFocusedPosition = currentChannelIndex
        updateStripHeader(currentChannelIndex)
        focusStripCard(currentChannelIndex)

        if (prefs.animationsEnabled) {
            strip.alpha = 0f
            strip.translationY = 40.toPx()
            strip.animate().alpha(1f).translationY(0f).setDuration(250)
                .setInterpolator(DecelerateInterpolator()).start()
        } else {
            strip.alpha = 1f
            strip.translationY = 0f
        }
    }

    private fun hideChannelStrip() {
        val strip = binding.channelStrip
        if (strip.visibility != View.VISIBLE) return
        if (prefs.animationsEnabled) {
            strip.animate().alpha(0f).translationY(40.toPx()).setDuration(200)
                .withEndAction { strip.visibility = View.GONE }.start()
        } else {
            strip.visibility = View.GONE
        }
    }

    private fun playFromStrip(pos: Int) {
        if (pos !in allChannels.indices) return
        hideAllOverlays()
        if (pos == currentChannelIndex) {
            showInfoOverlay()
            return
        }
        currentChannelIndex = pos
        playCurrentChannel(useZapDelay = false)
    }

    /** Arrow keys on the strip: the tabs above, the cards below. OK and long OK go to the focused view. */
    private fun handleChannelStripKey(keyCode: Int): Boolean {
        val focused = currentFocus
        val tabs = stripTabs()
        val onTab = focused != null && focused in tabs
        val card = focused?.let { binding.stripRecyclerView.findContainingItemView(it) }
        val cardPos = card?.let { binding.stripRecyclerView.getChildAdapterPosition(it) } ?: RecyclerView.NO_POSITION
        val cardCount = binding.stripRecyclerView.adapter?.itemCount ?: 0
        return when (keyCode) {
            KeyEvent.KEYCODE_DPAD_UP -> {
                if (!onTab) selectedStripTab().requestFocus()
                true
            }
            KeyEvent.KEYCODE_DPAD_DOWN -> {
                if (card == null) focusStripCard(stripFocusedPosition)
                true
            }
            KeyEvent.KEYCODE_DPAD_LEFT -> when {
                onTab -> focused == tabs.firstOrNull()
                card != null -> cardPos <= 0
                else -> { focusStripCard(stripFocusedPosition); true }
            }
            KeyEvent.KEYCODE_DPAD_RIGHT -> when {
                onTab -> focused == tabs.lastOrNull()
                card != null -> cardPos >= cardCount - 1
                else -> { focusStripCard(stripFocusedPosition); true }
            }
            KeyEvent.KEYCODE_CHANNEL_UP, KeyEvent.KEYCODE_CHANNEL_DOWN,
            KeyEvent.KEYCODE_PAGE_UP, KeyEvent.KEYCODE_PAGE_DOWN -> true
            else -> false
        }
    }

    private fun showChannelSidebar(requestFocus: Boolean = true) {
        hideHandler.removeCallbacks(hideRunnable)
        
        // Hide the chat when the sidebar opens (mobile).
        if (isChatVisible) {
            hideChat()
        }
        
        binding.quickMenuOverlay.visibility = View.GONE
        binding.channelInfoOverlay.visibility = View.GONE
        binding.qualityPopup.visibility = View.GONE
        binding.searchPanel.visibility = View.GONE
        
        // Touch: a sidebar tap acts as OK.
        binding.sidebarMenu.setOnClickListener { onKeyDown(KeyEvent.KEYCODE_DPAD_CENTER, null) }
        
        sidebarContext = "channels"
        binding.sidebarTitle.text = getString(R.string.sidebar_channels)
        
        val drawerWidth = 200f * resources.displayMetrics.density
        val isDrawerVisible = binding.drawerPanel.visibility == View.VISIBLE
        val targetX = if (isDrawerVisible) drawerWidth else 0f
        
        channelSidebarAdapter?.setCurrentIndex(currentChannelIndex)
        
        if (prefs.animationsEnabled) {
            binding.sidebarMenu.translationX = targetX - 100f
            binding.sidebarMenu.alpha = 0f
            binding.menuScrim.alpha = binding.menuScrim.alpha // Keep current alpha if already visible
        } else {
            binding.sidebarMenu.translationX = targetX
            binding.sidebarMenu.alpha = 1f
            binding.menuScrim.alpha = 1f
        }
        
        binding.sidebarMenu.visibility = View.VISIBLE
        binding.menuScrim.visibility = View.VISIBLE
        currentState = MenuState.SIDEBAR
        isChannelMenu = true
        
        if (prefs.animationsEnabled) {
            binding.sidebarMenu.animate().translationX(targetX).alpha(1f).setDuration(200).start()
            binding.menuScrim.animate().alpha(1f).setDuration(200).start()
        }

        binding.sidebarRecyclerView.apply {
            if (adapter != channelSidebarAdapter) adapter = channelSidebarAdapter
            
            val lm = layoutManager as? LinearLayoutManager
            lm?.scrollToPositionWithOffset(currentChannelIndex, 200)
            
            if (requestFocus) {
                post {
                    val vh = findViewHolderForAdapterPosition(currentChannelIndex)
                    if (vh != null) {
                        vh.itemView.requestFocus()
                    } else {
                        postDelayed({
                            findViewHolderForAdapterPosition(currentChannelIndex)?.itemView?.requestFocus()
                        }, 50)
                    }
                }
            }
        }
    }

    private fun playCurrentChannelInternal() {
        // The sidebar is open, so no info overlay.
        playCurrentChannel(useZapDelay = false, showInfo = false)
    }

    private fun showSidebar(title: String, items: List<SelectionItem>, context: String, animate: Boolean = true, initialFocusId: String? = null, onFocused: ((SelectionItem) -> Unit)? = null, onSelected: (SelectionItem) -> Unit) {
        hideHandler.removeCallbacks(hideRunnable)
        if (sidebarContext != context) hideAllOverlays()
        
        sidebarContext = context
        binding.sidebarTitle.text = title
        
        val layoutManager = binding.sidebarRecyclerView.layoutManager as? LinearLayoutManager
        val savedState = if (!animate && currentState == MenuState.SIDEBAR) layoutManager?.onSaveInstanceState() else null

        val drawerWidth = 200f * resources.displayMetrics.density
        val targetX = if (binding.drawerPanel.visibility == View.VISIBLE) drawerWidth else 0f

        if (animate && prefs.animationsEnabled) {
            binding.sidebarMenu.translationX = targetX - 100f
            binding.sidebarMenu.alpha = 0f
            binding.sidebarMenu.animate().translationX(targetX).alpha(1f).setDuration(300).start()
            
            binding.menuScrim.alpha = 0f
            binding.menuScrim.animate().alpha(1f).duration = 300
        } else {
            binding.sidebarMenu.translationX = targetX
            binding.sidebarMenu.alpha = 1f
            binding.menuScrim.alpha = 1f
        }
        
        binding.sidebarMenu.visibility = View.VISIBLE
        binding.menuScrim.visibility = View.VISIBLE
        
        currentState = MenuState.SIDEBAR
        isChannelMenu = false
        binding.sidebarRecyclerView.apply {
            val currentAdapter = this.adapter as? GenericSelectionAdapter
            val isRefresh = !animate && sidebarContext == context && currentAdapter != null
            
            if (!isRefresh) {
                this.layoutManager = LinearLayoutManager(this@PlayerActivity)
                this.adapter = GenericSelectionAdapter(items, prefs.themeColor, onFocused) { onSelected(it) }
            } else {
                currentAdapter?.updateItems(items)
                // Sub-menus share context ids, so the listener must be replaced too.
                currentAdapter?.setOnItemSelectListener { onSelected(it) }
                currentAdapter?.setOnItemFocusListener(onFocused)
            }
            
            if (savedState != null) {
                (this.layoutManager as LinearLayoutManager).onRestoreInstanceState(savedState)
            }
            
            if (initialFocusId != null) {
                val index = items.indexOfFirst { it.id == initialFocusId }
                if (index != -1) {
                    val lm = this.layoutManager as LinearLayoutManager
                    lm.scrollToPositionWithOffset(index, 200)
                    
                    post {
                        val holder = findViewHolderForAdapterPosition(index)
                        if (holder != null) {
                            holder.itemView.requestFocus()
                        } else {
                            postDelayed({
                                findViewHolderForAdapterPosition(index)?.itemView?.requestFocus()
                            }, 50)
                        }
                    }
                } else {
                    requestFocus()
                }
            } else if (savedState == null && !isRefresh) {
                requestFocus()
            }
        }
    }

    private fun setupMatureWarning() {
        binding.btnMatureAccept.setOnClickListener {
            val channel = allChannels.getOrNull(currentChannelIndex)
            if (channel != null) {
                isMatureAcceptedForSession = true
                hideAllOverlays()
                playCurrentChannel()
            }
        }
        
        binding.btnMatureExit.setOnClickListener {
            hideAllOverlays()
        }
    }



    private fun showMatureWarning() {
        hideAllOverlays()
        binding.matureWarningOverlay.visibility = View.VISIBLE
        currentState = MenuState.MATURE_WARNING
        
        if (prefs.animationsEnabled) {
            binding.matureWarningOverlay.alpha = 0f
            binding.matureWarningOverlay.animate().alpha(1f).setDuration(400).start()
        } else {
            binding.matureWarningOverlay.alpha = 1f
        }
        
        binding.btnMatureAccept.requestFocus()
    }

    internal fun hideAllOverlays() {
        if (currentState == MenuState.NONE) {
            sidebarContext = ""
            tagScrollAnimator?.cancel()
            binding.tagScrollView.scrollTo(0, 0)
            return
        }
        
        tagScrollAnimator?.cancel()
        binding.tagScrollView.scrollTo(0, 0)
        hideChannelStrip()
        
        val animDuration = 250L
        if (prefs.animationsEnabled) {
            binding.menuScrim.animate().alpha(0f).setDuration(animDuration).withEndAction { binding.menuScrim.visibility = View.GONE }.start()
            
            if (binding.sidebarMenu.visibility == View.VISIBLE) 
                binding.sidebarMenu.animate().translationX(-400f).alpha(0f).setDuration(animDuration).withEndAction { binding.sidebarMenu.visibility = View.GONE }.start()
            
            if (binding.channelInfoOverlay.visibility == View.VISIBLE)
                 binding.channelInfoOverlay.animate().translationY(200.toPx()).alpha(0f).setDuration(animDuration).withEndAction { binding.channelInfoOverlay.visibility = View.GONE }.start()
            
            if (binding.quickMenuOverlay.visibility == View.VISIBLE)
                 binding.quickMenuOverlay.animate().translationY(50f).alpha(0f).setDuration(animDuration).withEndAction { binding.quickMenuOverlay.visibility = View.GONE }.start()
            
            if (binding.drawerPanel.visibility == View.VISIBLE)
                binding.drawerPanel.animate().translationX(-200f * resources.displayMetrics.density).setDuration(animDuration).withEndAction { binding.drawerPanel.visibility = View.GONE }.start()
            
            if (binding.loginPanel.visibility == View.VISIBLE)
                binding.loginPanel.animate().alpha(0f).setDuration(animDuration).withEndAction { binding.loginPanel.visibility = View.GONE }.start()
                
            if (binding.qualityPopup.visibility == View.VISIBLE)
                binding.qualityPopup.animate().alpha(0f).translationY(20f).setDuration(animDuration).withEndAction { binding.qualityPopup.visibility = View.GONE }.start()
            
            if (binding.matureWarningOverlay.visibility == View.VISIBLE)
                binding.matureWarningOverlay.animate().alpha(0f).setDuration(animDuration).withEndAction { binding.matureWarningOverlay.visibility = View.GONE }.start()
        } else {
            binding.channelInfoOverlay.visibility = View.GONE
            binding.quickMenuOverlay.visibility = View.GONE
            binding.sidebarMenu.visibility = View.GONE
            binding.menuScrim.visibility = View.GONE
            binding.drawerPanel.visibility = View.GONE
            binding.loginPanel.visibility = View.GONE
            binding.qualityPopup.visibility = View.GONE
            binding.matureWarningOverlay.visibility = View.GONE
            binding.sidebarMenu.translationX = 0f
        }
        
        uptimeHandler.removeCallbacks(uptimeRunnable)
        currentState = MenuState.NONE
        sidebarContext = ""
        binding.focusSink.requestFocus()
    }
    
    private fun resetHideTimer() {
        hideHandler.removeCallbacks(hideRunnable)
        if (currentState == MenuState.INFO && prefs.infoDelay > 0) {
            hideHandler.postDelayed(hideRunnable, prefs.infoDelay * 1000L)
        }
    }

    private fun toggleQualityMenu() {
        if (currentState == MenuState.QUALITY) {
            hideAllOverlays()
            binding.btnQualityQuick.requestFocus()
            return
        }

        val qList = ivsPlayer?.qualities ?: return
        val currentQ = ivsPlayer?.quality
        val isAuto = ivsPlayer?.isAutoQualityMode == true
        
        val items = mutableListOf<SelectionItem>()
        items.add(SelectionItem("auto", getString(R.string.auto), isAuto))
        qList.toList().sortedByDescending { it.height }.forEach { q ->
            items.add(SelectionItem(q.name, q.name.uppercase(), !isAuto && currentQ?.name == q.name, q))
        }

        binding.qualityRecyclerView.apply {
            layoutManager = LinearLayoutManager(this@PlayerActivity)
            adapter = GenericSelectionAdapter(items, prefs.themeColor) { item ->
                if (item.id == "auto") ivsPlayer?.setAutoQualityMode(true)
                else (item.payload as? Quality)?.let { ivsPlayer?.setQuality(it) }
                hideAllOverlays()
                binding.btnQualityQuick.requestFocus()
            }
        }

        binding.qualityPopup.visibility = View.VISIBLE
        if (prefs.animationsEnabled) {
            binding.qualityPopup.alpha = 0f
            binding.qualityPopup.translationY = 20f
            binding.qualityPopup.animate().alpha(1f).translationY(0f).setDuration(200).start()
        } else {
            binding.qualityPopup.alpha = 1f
            binding.qualityPopup.translationY = 0f
        }

        currentState = MenuState.QUALITY
        
        binding.qualityRecyclerView.post {
            val lm = binding.qualityRecyclerView.layoutManager as? LinearLayoutManager
            lm?.scrollToPositionWithOffset(0, 0)
            binding.qualityRecyclerView.post {
                val vh = binding.qualityRecyclerView.findViewHolderForAdapterPosition(0)
                if (vh != null) {
                    vh.itemView.requestFocus()
                } else {
                    binding.qualityRecyclerView.postDelayed({
                        binding.qualityRecyclerView.findViewHolderForAdapterPosition(0)?.itemView?.requestFocus()
                    }, 50)
                }
            }
        }
    }

    private fun showSettingsSidebar() {
        val languageCount = prefs.streamLanguages.size
        val languageTitle = getString(R.string.stream_language).let {
            if (languageCount > 0) "$it  ·  $languageCount" else it
        }
        val items = listOfNotNull(
            SelectionItem("account", if (prefs.isLoggedIn) "${prefs.username ?: getString(R.string.guest)}  ·  ${getString(R.string.logout)}" else getString(R.string.login)),
            if (prefs.isLoggedIn) SelectionItem("my_channel", getString(R.string.my_channel)) else null,
            SelectionItem("stream_languages", languageTitle),
            SelectionItem("cat_general", getString(R.string.settings_category_general)),
            SelectionItem("cat_player", getString(R.string.settings_category_player)),
            SelectionItem("cat_appearance", getString(R.string.settings_category_appearance)),
            SelectionItem("about", getString(R.string.setting_about))
        )
        
        showSidebar(getString(R.string.settings), items, "settings", animate = true, initialFocusId = lastSettingsFocusId) { item ->
            lastSettingsFocusId = item.id
            when (item.id) {
                "account" -> if (prefs.isLoggedIn) confirmLogout() else showLoginPanel()
                "my_channel" -> playMyChannel()
                "stream_languages" -> { lastSubSettingsFocusId = null; showStreamLanguageSettings() }
                "cat_general" -> showGeneralSettings()
                "cat_player" -> showPlayerSettings()
                "cat_appearance" -> showAppearanceSettings()
                "about" -> { lastSubSettingsFocusId = null; showAboutSidebar() }
            }
        }
    }

    /** Stream languages as a settings page; the list reloads when the settings close. */
    private fun showStreamLanguageSettings() {
        val selected = prefs.streamLanguages
        val items = getStreamLanguages().map { (code, name) ->
            SelectionItem(id = code, title = name, isSelected = selected.contains(code), showCheckbox = true)
        }
        showSidebar(getString(R.string.stream_language), items, "settings_sub", initialFocusId = lastSubSettingsFocusId ?: items.firstOrNull()?.id) { item ->
            lastSubSettingsFocusId = item.id
            val current = prefs.streamLanguages.toMutableSet()
            if (!current.remove(item.id)) current.add(item.id)
            prefs.streamLanguages = current
            streamLanguagesChanged = true
            (binding.sidebarRecyclerView.adapter as? GenericSelectionAdapter)?.toggleItemSelection(item.id)
        }
    }

    private var streamLanguagesChanged = false

    private fun confirmLogout() {
        android.app.AlertDialog.Builder(this)
            .setTitle(getString(R.string.logout_confirm_title))
            .setMessage(getString(R.string.logout_confirm_message))
            .setPositiveButton(getString(R.string.yes)) { _, _ ->
                prefs.clearAuth()
                val cookieManager = android.webkit.CookieManager.getInstance()
                cookieManager.removeAllCookies(null)
                cookieManager.flush()
                updateDrawerUserInfo()
                Toast.makeText(this, getString(R.string.logged_out), Toast.LENGTH_SHORT).show()
                if (currentListMode == ListMode.FOLLOWING) {
                    currentListMode = ListMode.GLOBAL
                    prefs.lastListMode = ListMode.GLOBAL.name
                    streamLanguagesChanged = true
                }
                showSettingsSidebar()
            }
            .setNegativeButton(getString(R.string.no), null)
            .show()
    }

    /** Leaves the settings for the channel strip, reloading the list when its filters changed. */
    private fun closeSettings() {
        showChannelStrip()
        if (streamLanguagesChanged) {
            streamLanguagesChanged = false
            loadInitialChannels()
        }
    }

    private fun showGeneralSettings() {
        val items = mutableListOf(
            SelectionItem("lang", getString(R.string.setting_language)),
            SelectionItem("filter", getString(R.string.setting_filter)),
            SelectionItem("refresh", getString(R.string.setting_refresh_interval)),
            SelectionItem("auto_update", getString(R.string.setting_auto_update)),
            SelectionItem("analytics", getString(R.string.setting_analytics)),
            SelectionItem("switch_mobile", getString(R.string.switch_to_mobile_ui))
        )
        
        showSidebar(getString(R.string.settings_category_general), items, "settings_sub") { item ->
            when (item.id) {
                "lang" -> { lastSubSettingsFocusId = null; showLanguageSidebar() }
                "filter" -> { lastSubSettingsFocusId = null; showFilterSidebar() }
                "refresh" -> { lastSubSettingsFocusId = null; showRefreshIntervalSidebar() }
                "auto_update" -> { lastSubSettingsFocusId = null; showAutoUpdateSidebar() }
                "analytics" -> { lastSubSettingsFocusId = null; showAnalyticsSidebar() }
                "switch_mobile" -> {
                    prefs.uiMode = "mobile"
                    val intent = Intent(this, dev.xacnio.kciktv.mobile.MobilePlayerActivity::class.java)
                    startActivity(intent)
                    finish()
                }
            }
        }
    }

    private fun showPlayerSettings() {
        val items = mutableListOf(

            SelectionItem("catch_up", getString(R.string.setting_catch_up)),
            SelectionItem("mobile_quality", getString(R.string.setting_mobile_quality)),
            SelectionItem("zap", getString(R.string.setting_zap_delay))
        )
        
        if (!isTvDevice()) {
            items.add(SelectionItem("background", getString(R.string.setting_background_audio)))
            items.add(SelectionItem("auto_pip", getString(R.string.setting_auto_pip)))
        }
        
        showSidebar(getString(R.string.settings_category_player), items, "settings_sub") { item ->
            when (item.id) {

                "catch_up" -> { lastSubSettingsFocusId = null; showCatchUpSidebar() }
                "mobile_quality" -> { lastSubSettingsFocusId = null; showMobileQualitySidebar() }
                "zap" -> { lastSubSettingsFocusId = null; showZapDelaySidebar() }
                "background" -> { lastSubSettingsFocusId = null; showBackgroundAudioSidebar() }
                "auto_pip" -> { lastSubSettingsFocusId = null; showAutoPipSidebar() }
            }
        }
    }

    private fun showMobileQualitySidebar() {
        val current = prefs.mobileQualityLimit
        val items = listOf(
            SelectionItem("none", getString(R.string.quality_unlimited), isSelected = current == "none"),
            SelectionItem("1080", "1080p", isSelected = current == "1080"),
            SelectionItem("720", "720p", isSelected = current == "720"),
            SelectionItem("480", "480p", isSelected = current == "480"),
            SelectionItem("360", "360p", isSelected = current == "360")
        )
        
        showSidebar(getString(R.string.sidebar_title_mobile_quality), items, "settings_sub") { item ->
            prefs.mobileQualityLimit = item.id
            showMobileQualitySidebar()
        }
    }

    private fun showCatchUpSidebar() {
        val items = listOf(
            SelectionItem("off", getString(R.string.catch_up_off), isSelected = prefs.catchUpMode == "off"),
            SelectionItem("low", getString(R.string.catch_up_low), isSelected = prefs.catchUpMode == "low"),
            SelectionItem("high", getString(R.string.catch_up_high), isSelected = prefs.catchUpMode == "high")
        )
        
        showSidebar(getString(R.string.sidebar_title_catch_up), items, "settings_sub") { item ->
            prefs.catchUpMode = item.id
            if (item.id == "off") {
                ivsPlayer?.playbackRate = 1.0f
            }
            showCatchUpSidebar()
        }
    }

    private fun showBackgroundAudioSidebar() {
        val items = listOf(
            SelectionItem("on", getString(R.string.yes), isSelected = prefs.backgroundAudioEnabled),
            SelectionItem("off", getString(R.string.no), isSelected = !prefs.backgroundAudioEnabled)
        )
        
        showSidebar(getString(R.string.sidebar_title_background_audio), items, "settings_background") { item ->
            prefs.backgroundAudioEnabled = item.id == "on"
            (binding.sidebarRecyclerView.adapter as? GenericSelectionAdapter)?.updateSingleSelection(item.id)
        }
    }

    private fun showAutoPipSidebar() {
        val items = listOf(
            SelectionItem("on", getString(R.string.pip_automatic), isSelected = prefs.autoPipEnabled),
            SelectionItem("off", getString(R.string.pip_manual), isSelected = !prefs.autoPipEnabled)
        )
        
        showSidebar(getString(R.string.sidebar_title_auto_pip), items, "settings_auto_pip") { item ->
            prefs.autoPipEnabled = item.id == "on"
            (binding.sidebarRecyclerView.adapter as? GenericSelectionAdapter)?.updateSingleSelection(item.id)
        }
    }

    private fun showAnalyticsSidebar() {
        val items = listOf(
            SelectionItem("on", getString(R.string.on), isSelected = prefs.analyticsEnabled),
            SelectionItem("off", getString(R.string.off), isSelected = !prefs.analyticsEnabled)
        )

        showSidebar(getString(R.string.setting_analytics), items, "settings_sub") { item ->
            prefs.analyticsEnabled = item.id == "on"
            dev.xacnio.kciktv.shared.analytics.AnalyticsManager.getInstance(this).setAnalyticsEnabled(prefs.analyticsEnabled)
            (binding.sidebarRecyclerView.adapter as? GenericSelectionAdapter)?.updateSingleSelection(item.id)
        }
    }

    private fun showAutoUpdateSidebar() {
        val items = listOf(
            SelectionItem("on", getString(R.string.on), isSelected = prefs.autoUpdateEnabled),
            SelectionItem("off", getString(R.string.off), isSelected = !prefs.autoUpdateEnabled)
        )
        
        showSidebar(getString(R.string.sidebar_title_auto_update), items, "settings_sub") { item ->
            prefs.autoUpdateEnabled = item.id == "on"
            (binding.sidebarRecyclerView.adapter as? GenericSelectionAdapter)?.updateSingleSelection(item.id)
        }
    }



    private fun showAppearanceSettings() {
        val items = listOf(
            SelectionItem("theme", getString(R.string.setting_theme)),
            SelectionItem("trans", getString(R.string.setting_transparency)),
            SelectionItem("delay", getString(R.string.setting_info_delay)),
            SelectionItem("anim", getString(R.string.setting_animations), prefs.animationsEnabled, showCheckbox = true)
        )
        
        showSidebar(getString(R.string.settings_category_appearance), items, "settings_sub") { item ->
            when (item.id) {
                "theme" -> { lastSubSettingsFocusId = null; showThemeSidebar() }
                "trans" -> { lastSubSettingsFocusId = null; showTransparencySidebar() }
                "delay" -> { lastSubSettingsFocusId = null; showDelaySidebar() }
                "anim" -> {
                    prefs.animationsEnabled = !prefs.animationsEnabled
                    (binding.sidebarRecyclerView.adapter as? GenericSelectionAdapter)?.toggleItemSelection(item.id)
                }
            }
        }
    }

    private fun showAboutSidebar() {
        val version = BuildConfig.VERSION_NAME
        val items = listOf(
            SelectionItem("app_name", getString(R.string.app_name), false),
            SelectionItem("version", getString(R.string.app_version_label, version), false),
            SelectionItem("check_update", getString(R.string.check_update), false),
            SelectionItem("dev", getString(R.string.developer_name), false),
            SelectionItem("github", getString(R.string.about_github_label), false),
            SelectionItem("coffee", getString(R.string.about_coffee_label), false)
        )
        showSidebar(getString(R.string.setting_about), items, "settings_sub", animate = sidebarContext != "settings_sub", initialFocusId = lastSubSettingsFocusId) { item ->
            lastSubSettingsFocusId = item.id
            if (item.id == "github") {
                val url = getString(R.string.url_github)
                val intent = android.content.Intent(android.content.Intent.ACTION_VIEW, android.net.Uri.parse(url))
                startActivity(intent)
            } else if (item.id == "coffee") {
                val url = getString(R.string.url_coffee)
                val intent = android.content.Intent(android.content.Intent.ACTION_VIEW, android.net.Uri.parse(url))
                startActivity(intent)
            } else if (item.id == "version" || item.id == "check_update") {
                checkForUpdates(manual = true)
            }
        }
    }
    private fun showRefreshIntervalSidebar() {
        val options = listOf(
            -1 to getString(R.string.only_manual),
            1 to getString(R.string.x_minutes, 1),
            2 to getString(R.string.x_minutes, 2),
            5 to getString(R.string.x_minutes, 5),
            10 to getString(R.string.x_minutes, 10)
        )
        val items = options.map { (min, label) -> 
            SelectionItem(min.toString(), label, prefs.autoRefreshInterval == min, min) 
        }
        showSidebar(getString(R.string.sidebar_title_refresh), items, "settings_sub", animate = sidebarContext != "settings_sub", initialFocusId = lastSubSettingsFocusId ?: items.find { it.isSelected }?.id) { item ->
            lastSubSettingsFocusId = item.id
            prefs.autoRefreshInterval = item.payload as Int
            startRefreshTimer()
            (binding.sidebarRecyclerView.adapter as? GenericSelectionAdapter)?.updateSingleSelection(item.id)
        }
    }
    private fun showThemeSidebar(keepFocusId: String? = null) {
        if (sidebarContext != "settings_theme") {
            originalThemeColor = prefs.themeColor
        }
        
        val colors = listOf(
            getString(R.string.kciktv_cyan) to 0xFF00F2FF.toInt(),
            getString(R.string.premium_emerald) to 0xFF10B981.toInt(),
            getString(R.string.premium_sapphire) to 0xFF3B82F6.toInt(),
            getString(R.string.premium_ruby) to 0xFFEF4444.toInt(),
            getString(R.string.premium_gold) to 0xFFF59E0B.toInt(),
            getString(R.string.premium_violet) to 0xFF8B5CF6.toInt(),
            getString(R.string.premium_teal) to 0xFF14B8A6.toInt(),
            getString(R.string.premium_rose) to 0xFFF43F5E.toInt()
        )
        val items = colors.map { (name, color) -> SelectionItem(color.toString(), name, prefs.themeColor == color, color) }
        showSidebar(
            getString(R.string.sidebar_title_theme), 
            items, 
            "settings_theme", 
            animate = sidebarContext != "settings_theme", 
            initialFocusId = keepFocusId ?: lastSubSettingsFocusId ?: items.find { it.isSelected }?.id,
            onFocused = { item ->
                val newColor = item.payload as Int
                prefs.themeColor = newColor
                applySettings()
            }
        ) { item ->
            lastSubSettingsFocusId = item.id
            val finalColor = item.payload as Int
            prefs.themeColor = finalColor
            originalThemeColor = finalColor
            applySettings()
            (binding.sidebarRecyclerView.adapter as? GenericSelectionAdapter)?.updateSingleSelection(item.id)
        }
    }


    private fun showLanguageSidebar() {
        val items = mutableListOf(
            SelectionItem("system", getString(R.string.system_default), prefs.languageRaw == "system")
        )
        
        SupportedLanguages.getAll().forEach { lang ->
            items.add(SelectionItem(lang.code, lang.nativeName, prefs.languageRaw == lang.code))
        }
        
        showSidebar(getString(R.string.sidebar_title_language), items, "settings_sub", animate = sidebarContext != "settings_sub", initialFocusId = lastSubSettingsFocusId ?: items.find { it.isSelected }?.id) { item -> 
            lastSubSettingsFocusId = item.id
            setLanguage(item.id)
        }
    }
    private fun showDelaySidebar() {
        val delays = listOf(3, 5, 10, 20, 0)
        val items = delays.map { SelectionItem(it.toString(), if (it == 0) getString(R.string.only_manual) else getString(R.string.x_seconds, it), prefs.infoDelay == it, it) }
        showSidebar(getString(R.string.sidebar_title_delay), items, "settings_sub", animate = sidebarContext != "settings_sub", initialFocusId = lastSubSettingsFocusId ?: items.find { it.isSelected }?.id) { item -> 
            lastSubSettingsFocusId = item.id
            prefs.infoDelay = item.payload as Int
            (binding.sidebarRecyclerView.adapter as? GenericSelectionAdapter)?.updateSingleSelection(item.id)
        }
    }
    private fun showTransparencySidebar() {
        val levels = listOf(50, 60, 70, 80, 90, 100)
        val items = levels.map { SelectionItem(it.toString(), "%$it", prefs.infoTransparency == it, it) }
        showSidebar(getString(R.string.sidebar_title_transparency), items, "settings_sub", animate = sidebarContext != "settings_sub", initialFocusId = lastSubSettingsFocusId ?: items.find { it.isSelected }?.id) { item -> 
            lastSubSettingsFocusId = item.id
            prefs.infoTransparency = item.payload as Int
            applySettings()
            (binding.sidebarRecyclerView.adapter as? GenericSelectionAdapter)?.updateSingleSelection(item.id)
        }
    }
    private fun showZapDelaySidebar() {
        val current = prefs.zapDelay
        val items = listOf(
            SelectionItem("0", getString(R.string.instant_ms), current == 0),
            SelectionItem("300", getString(R.string.fast_ms), current == 300),
            SelectionItem("700", getString(R.string.normal_ms), current == 700),
            SelectionItem("1200", getString(R.string.slow_ms), current == 1200)
        )
        showSidebar(getString(R.string.sidebar_title_zap), items, "settings_sub", animate = sidebarContext != "settings_sub", initialFocusId = lastSubSettingsFocusId ?: items.find { it.isSelected }?.id) { item ->
            lastSubSettingsFocusId = item.id
            prefs.zapDelay = item.id.toInt()
            (binding.sidebarRecyclerView.adapter as? GenericSelectionAdapter)?.updateSingleSelection(item.id)
        }
    }

    private fun checkForUpdates(manual: Boolean = false) {
        if (manual) showError(getString(R.string.checking_updates))
        
        lifecycleScope.launch {
            if ((!prefs.autoUpdateEnabled || BuildConfig.DEBUG) && !manual) return@launch
            
            updateRepository.getLatestRelease().onSuccess { release ->
                if (release != null) {
                    val currentVersion = BuildConfig.VERSION_NAME
                    val newVersion = release.tagName.replace("v", "")
                    
                    if (newVersion != currentVersion) {
                        if (manual) hideError()
                        showUpdateDialog(release)
                    } else if (manual) {
                        showError(getString(R.string.up_to_date))
                        Handler(Looper.getMainLooper()).postDelayed({ hideError() }, 2000)
                    }
                }
            }.onFailure {
                if (manual) {
                    showError("Update check failed: ${it.message}")
                    Handler(Looper.getMainLooper()).postDelayed({ hideError() }, 2000)
                }
            }
        }
    }

    private fun showUpdateDialog(release: GithubRelease) {
        // MaterialButton in the shared layout needs a Material theme.
        val contextWrapper = android.view.ContextThemeWrapper(this, com.google.android.material.R.style.Theme_MaterialComponents_DayNight_NoActionBar)
        val dialogView = LayoutInflater.from(contextWrapper).inflate(R.layout.dialog_update, null)
        val titleText = dialogView.findViewById<TextView>(R.id.updateTitle)
        val versionText = dialogView.findViewById<TextView>(R.id.updateVersion)
        val changelogText = dialogView.findViewById<TextView>(R.id.updateChangelog)
        val btnUpdate = dialogView.findViewById<com.google.android.material.button.MaterialButton>(R.id.btnUpdateNow)
        val btnLater = dialogView.findViewById<com.google.android.material.button.MaterialButton>(R.id.btnUpdateLater)
        val progressSection = dialogView.findViewById<android.widget.LinearLayout>(R.id.progressSection)
        val progressBar = dialogView.findViewById<android.widget.ProgressBar>(R.id.updateProgressBar)
        val progressPercent = dialogView.findViewById<TextView>(R.id.progressPercent)
        
        val currentVersion = BuildConfig.VERSION_NAME
        val newVersion = release.tagName.replace("v", "")
        
        titleText.text = getString(R.string.update_available_title)
        versionText.text = getString(R.string.update_version_format, currentVersion, newVersion)
        
        val changelog = release.body.trim()
        if (changelog.isNotEmpty()) {
            val formattedChangelog = changelog
                .replace(Regex("^#+\\s*(.+)$", RegexOption.MULTILINE), "$1")
                .replace(Regex("^[-*]\\s*", RegexOption.MULTILINE), "• ")
                .replace(Regex("\\*\\*(.+?)\\*\\*"), "$1")
                .replace(Regex("\\*(.+?)\\*"), "$1")
                .trim()
            changelogText.text = formattedChangelog
        } else {
            changelogText.text = getString(R.string.update_available_msg, newVersion)
        }
        dev.xacnio.kciktv.mobile.util.DialogUtils.setupClickableLinks(changelogText)
        
        val dialog = android.app.AlertDialog.Builder(this, R.style.TransparentAlertDialog)
            .setView(dialogView)
            .setCancelable(true)
            .create()
        
        dialog.window?.setBackgroundDrawableResource(android.R.color.transparent)
            
        btnLater.setOnClickListener { dialog.dismiss() }
        
        var isDownloading = false
        
        btnUpdate.setOnClickListener {
            if (isDownloading) return@setOnClickListener
            isDownloading = true
            btnUpdate.isEnabled = false
            btnLater.isEnabled = false
            btnUpdate.alpha = 0.5f
            btnLater.alpha = 0.5f
            
            progressSection.visibility = View.VISIBLE
            progressBar.progress = 0
            progressPercent.text = "0%"
            
            val asset = release.assets.firstOrNull { it.name.endsWith(".apk") }
            if (asset != null) {
                downloadAndInstallApk(asset.downloadUrl) { progress ->
                    runOnUiThread {
                        if (progress >= 0) {
                            progressBar.progress = progress
                            progressPercent.text = "$progress%"
                        } else {
                            if (progress == -1) {
                                dialog.dismiss() 
                            }
                        }
                    }
                }
            } else {
                Toast.makeText(this, getString(R.string.apk_not_found), Toast.LENGTH_SHORT).show()
                dialog.dismiss()
            }
        }
        
        dialog.show()
        
        // Fixed width so it doesn't stretch on TV screens.
        val widthPx = (600 * resources.displayMetrics.density).toInt()
        dialog.window?.setLayout(widthPx, android.view.ViewGroup.LayoutParams.WRAP_CONTENT)
        
        btnUpdate.requestFocus()
    }

    private fun downloadAndInstallApk(url: String, onProgress: (Int) -> Unit) {
        lifecycleScope.launch(Dispatchers.IO) {
            try {
                val client = OkHttpClient()
                val request = Request.Builder().url(url).build()
                val response = client.newCall(request).execute()
                
                if (response.isSuccessful && response.body != null) {
                    val body = response.body!!
                    val contentLength = body.contentLength()
                    val inputStream = body.byteStream()
                    val apkFile = File(File(cacheDir, "update").apply { mkdirs() }, "update.apk")
                    val outputStream = FileOutputStream(apkFile)
                    
                    val buffer = ByteArray(8 * 1024)
                    var bytesRead: Int
                    var totalBytesRead: Long = 0
                    
                    while (inputStream.read(buffer).also { bytesRead = it } != -1) {
                        outputStream.write(buffer, 0, bytesRead)
                        totalBytesRead += bytesRead
                        
                        if (contentLength > 0) {
                            val progress = (totalBytesRead * 100 / contentLength).toInt()
                            onProgress(progress)
                        }
                    }
                    
                    outputStream.flush()
                    outputStream.close()
                    inputStream.close()
                    
                    withContext(Dispatchers.Main) {
                        hideError()
                        onProgress(100)
                        installApk(apkFile)
                    }
                } else {
                    withContext(Dispatchers.Main) { 
                        showError(getString(R.string.download_failed))
                        onProgress(-1) 
                    }
                }
            } catch (e: Exception) {
                withContext(Dispatchers.Main) { 
                    showError(getString(R.string.download_failed) + ": ${e.message}")
                    onProgress(-1)
                }
            }
        }
    }

    private fun installApk(file: File) {
        val uri = FileProvider.getUriForFile(this, "${packageName}.fileprovider", file)
        val intent = Intent(Intent.ACTION_VIEW).apply {
            setDataAndType(uri, "application/vnd.android.package-archive")
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        startActivity(intent)
    }

    private fun applyLocale() {
        val lang = prefs.language
        Log.d("PlayerActivity", "Applying locale: $lang (Raw: ${prefs.languageRaw})")
        
        val locale = if (lang == "system") {
            if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.N) {
                android.content.res.Resources.getSystem().configuration.locales.get(0)
            } else {
                @Suppress("DEPRECATION")
                android.content.res.Resources.getSystem().configuration.locale
            }
        } else {
            java.util.Locale(lang)
        }
        
        java.util.Locale.setDefault(locale)
        
        val resources = resources
        val config = resources.configuration
        config.setLocale(locale)
        
        @Suppress("DEPRECATION")
        resources.updateConfiguration(config, resources.displayMetrics)
        @Suppress("DEPRECATION")
        applicationContext.resources.updateConfiguration(config, resources.displayMetrics)
    }

    private fun setLanguage(lang: String) {
        prefs.language = lang
        applyLocale()
        recreate()
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent?): Boolean {
        if (currentState == MenuState.DRAWER || currentState == MenuState.LOGIN || currentState == MenuState.QUALITY || currentState == MenuState.SEARCH || currentState == MenuState.MATURE_WARNING) {
            when (keyCode) {
                KeyEvent.KEYCODE_DPAD_LEFT -> {
                    if (currentState == MenuState.DRAWER || currentState == MenuState.QUALITY) return true
                    return super.onKeyDown(keyCode, event)
                }
                KeyEvent.KEYCODE_DPAD_RIGHT -> {
                    if (currentState == MenuState.DRAWER || currentState == MenuState.QUALITY || currentState == MenuState.SEARCH) {
                        if (currentState == MenuState.DRAWER) {
                            if (binding.sidebarMenu.visibility == View.VISIBLE) {
                                hideDrawer()
                            } else {
                                hideDrawer(immediate = true)
                                showChannelStrip()
                            }
                        }
                        return true
                    }
                    return super.onKeyDown(keyCode, event)
                }
                KeyEvent.KEYCODE_DPAD_UP, KeyEvent.KEYCODE_DPAD_DOWN -> {
                    val root = when (currentState) {
                        MenuState.DRAWER -> binding.drawerPanel
                        MenuState.LOGIN -> binding.loginPanel
                        MenuState.QUALITY -> binding.qualityPopup
                        MenuState.SEARCH -> binding.searchPanel
                        MenuState.MATURE_WARNING -> binding.matureWarningOverlay
                        else -> binding.root
                    }
                    val focused = root.findFocus()
                    if (focused != null) {
                        val direction = if (keyCode == KeyEvent.KEYCODE_DPAD_UP) View.FOCUS_UP else View.FOCUS_DOWN
                        val nextFocus = android.view.FocusFinder.getInstance().findNextFocus(
                            root, focused, direction
                        )
                        if (nextFocus != null) {
                            nextFocus.requestFocus()
                            return true
                        } else {
                            return true
                        }
                    }
                    return super.onKeyDown(keyCode, event)
                }
                KeyEvent.KEYCODE_DPAD_CENTER, KeyEvent.KEYCODE_ENTER -> {
                    super.onKeyDown(keyCode, event)
                }
                KeyEvent.KEYCODE_BACK, KeyEvent.KEYCODE_ESCAPE -> {
                    if (binding.drawerLanguageContent.visibility == View.VISIBLE) {
                        hideLanguageFilter()
                    }
                    else if (currentState == MenuState.DRAWER) hideDrawer()
                    else if (currentState == MenuState.LOGIN) hideLoginPanel()
                    else if (currentState == MenuState.SEARCH) hideSearchPanel()
                    else if (currentState == MenuState.MATURE_WARNING) hideAllOverlays()
                    else if (currentState == MenuState.QUALITY) {
                        if (prefs.animationsEnabled) {
                            binding.qualityPopup.animate().alpha(0f).translationY(20f).setDuration(200).withEndAction { 
                                binding.qualityPopup.visibility = View.GONE 
                            }.start()
                        } else {
                            binding.qualityPopup.visibility = View.GONE
                        }
                        currentState = MenuState.QUICK_MENU
                        binding.btnQualityQuick.requestFocus()
                    }
                    return true
                }
                KeyEvent.KEYCODE_CHANNEL_UP, KeyEvent.KEYCODE_CHANNEL_DOWN,
                KeyEvent.KEYCODE_PAGE_UP, KeyEvent.KEYCODE_PAGE_DOWN -> return true
            }
        }

        if (currentState == MenuState.STRIP && handleChannelStripKey(keyCode)) return true

        if (currentState == MenuState.SIDEBAR) {
            val layoutManager = binding.sidebarRecyclerView.layoutManager as? LinearLayoutManager
            val focusView = binding.sidebarRecyclerView.focusedChild
            if (focusView != null && layoutManager != null) {
                val position = layoutManager.getPosition(focusView)
                val totalCount = binding.sidebarRecyclerView.adapter?.itemCount ?: 0
                val repeatCount = event?.repeatCount ?: 0
                
                when (keyCode) {
                    KeyEvent.KEYCODE_DPAD_LEFT -> {
                        if (!isChannelMenu)
                            return true
                    }
                    KeyEvent.KEYCODE_DPAD_UP -> {
                        if (position == 0) {
                            // Wrap around only on the first press, not while held.
                            if (repeatCount == 0) {
                                binding.sidebarRecyclerView.scrollToPosition(totalCount - 1)
                                binding.sidebarRecyclerView.post { 
                                    val vh = binding.sidebarRecyclerView.findViewHolderForAdapterPosition(totalCount - 1)
                                    if (vh != null) {
                                        vh.itemView.requestFocus()
                                    } else {
                                        binding.sidebarRecyclerView.postDelayed({
                                            binding.sidebarRecyclerView.findViewHolderForAdapterPosition(totalCount - 1)?.itemView?.requestFocus()
                                        }, 50)
                                    }
                                }
                            }
                            return true
                        } else {
                            val newPos = position - 1
                            binding.sidebarRecyclerView.scrollToPosition(newPos)
                            binding.sidebarRecyclerView.post { 
                                val vh = binding.sidebarRecyclerView.findViewHolderForAdapterPosition(newPos)
                                if (vh != null) {
                                    vh.itemView.requestFocus()
                                } else {
                                    binding.sidebarRecyclerView.postDelayed({
                                        binding.sidebarRecyclerView.findViewHolderForAdapterPosition(newPos)?.itemView?.requestFocus()
                                    }, 50)
                                }
                            }
                            return true
                        }
                    }
                    KeyEvent.KEYCODE_DPAD_DOWN -> {
                        if (position == totalCount - 1) {
                            // Wrap around only on the first press, not while held.
                            if (repeatCount == 0) {
                                binding.sidebarRecyclerView.scrollToPosition(0)
                                binding.sidebarRecyclerView.post { 
                                    val vh = binding.sidebarRecyclerView.findViewHolderForAdapterPosition(0)
                                    if (vh != null) {
                                        vh.itemView.requestFocus()
                                    } else {
                                        binding.sidebarRecyclerView.postDelayed({
                                            binding.sidebarRecyclerView.findViewHolderForAdapterPosition(0)?.itemView?.requestFocus()
                                        }, 50)
                                    }
                                }
                            }
                            return true
                        } else {
                            val newPos = position + 1
                            binding.sidebarRecyclerView.scrollToPosition(newPos)
                            binding.sidebarRecyclerView.post { 
                                val vh = binding.sidebarRecyclerView.findViewHolderForAdapterPosition(newPos)
                                if (vh != null) {
                                    vh.itemView.requestFocus()
                                } else {
                                    binding.sidebarRecyclerView.postDelayed({
                                        binding.sidebarRecyclerView.findViewHolderForAdapterPosition(newPos)?.itemView?.requestFocus()
                                    }, 50)
                                }
                            }
                            return true
                        }
                    }
                }
            }
            if (keyCode == KeyEvent.KEYCODE_DPAD_LEFT) {
                if (sidebarContext == "channels") {
                    showDrawer()
                }
                return true
            }
        }
        when (keyCode) {
            KeyEvent.KEYCODE_DPAD_UP -> {
                if (currentState == MenuState.INFO) {
                    nextChannel()
                    return true
                }
                if (currentState == MenuState.NONE) {
                    nextChannel()
                    return true
                }
                if (currentState == MenuState.QUICK_MENU) {
                    return true
                }
            }
            KeyEvent.KEYCODE_DPAD_DOWN -> {
                if (currentState == MenuState.INFO) {
                    previousChannel()
                    return true
                }
                if (currentState == MenuState.NONE) {
                    previousChannel()
                    return true
                }
                if (currentState == MenuState.QUICK_MENU) {
                    return true
                }
            }
            KeyEvent.KEYCODE_DPAD_RIGHT -> {
                if (currentState == MenuState.NONE || currentState == MenuState.INFO) {
                    if (!isChatVisible) showChat() else hideChat()
                    return true
                }
                if (currentState == MenuState.QUICK_MENU) {
                    val focused = currentFocus
                    val isPipVisible = binding.btnPipQuick.visibility == View.VISIBLE
                    val lastButton = if (isPipVisible) binding.btnPipQuick else binding.btnStatsQuick
                    if (focused == lastButton) {
                        return true
                    }
                }
            }
            KeyEvent.KEYCODE_DPAD_LEFT -> {
                if (currentState == MenuState.NONE || currentState == MenuState.INFO) {
                    showChannelStrip()
                    return true
                }
                if (currentState == MenuState.QUICK_MENU) {
                    val focused = currentFocus
                    // Profile is always the first button
                    if (focused == binding.btnProfileQuick) {
                        return true
                    }
                }
            }
            KeyEvent.KEYCODE_DPAD_CENTER, KeyEvent.KEYCODE_ENTER -> {
                if (currentState == MenuState.NONE) {
                    // An offline channel has nothing to show; OK opens its profile with past broadcasts
                    val channel = allChannels.getOrNull(currentChannelIndex)
                    if (channel != null && !channel.isLive) openChannelProfile(channel) else showInfoOverlay()
                    return true
                } else if (currentState == MenuState.INFO) {
                    showQuickMenu()
                    return true
                } else {
                    // Click the focused item (for touch).
                    val focused = currentFocus
                    if (focused != null && focused.isFocusable) {
                        focused.performClick()
                        return true
                    }
                }
            }
            KeyEvent.KEYCODE_CHANNEL_UP, KeyEvent.KEYCODE_PAGE_UP, KeyEvent.KEYCODE_MEDIA_NEXT -> {
                nextChannel()
                return true
            }
            KeyEvent.KEYCODE_CHANNEL_DOWN, KeyEvent.KEYCODE_PAGE_DOWN, KeyEvent.KEYCODE_MEDIA_PREVIOUS -> {
                previousChannel()
                return true
            }
            in KeyEvent.KEYCODE_0..KeyEvent.KEYCODE_9 -> {
                val digit = keyCode - KeyEvent.KEYCODE_0
                handleChannelNumberInput(digit)
                return true
            }
            KeyEvent.KEYCODE_NUMPAD_0, KeyEvent.KEYCODE_NUMPAD_1, KeyEvent.KEYCODE_NUMPAD_2,
            KeyEvent.KEYCODE_NUMPAD_3, KeyEvent.KEYCODE_NUMPAD_4, KeyEvent.KEYCODE_NUMPAD_5,
            KeyEvent.KEYCODE_NUMPAD_6, KeyEvent.KEYCODE_NUMPAD_7, KeyEvent.KEYCODE_NUMPAD_8,
            KeyEvent.KEYCODE_NUMPAD_9 -> {
                val digit = keyCode - KeyEvent.KEYCODE_NUMPAD_0
                handleChannelNumberInput(digit)
                return true
            }

            KeyEvent.KEYCODE_INFO, KeyEvent.KEYCODE_GUIDE, KeyEvent.KEYCODE_MENU, KeyEvent.KEYCODE_PROG_RED -> {
                if (currentState == MenuState.INFO) hideAllOverlays() else showInfoOverlay()
                return true
            }
            KeyEvent.KEYCODE_BACK, KeyEvent.KEYCODE_ESCAPE -> {
                if (isChatVisible) {
                    hideChat()
                    return true
                }
                when (currentState) {
                    MenuState.SIDEBAR -> { 
                        if (sidebarContext == "settings_sub" || sidebarContext == "settings_theme" || 
                            sidebarContext == "settings_engine" || sidebarContext == "settings_background" || 
                            sidebarContext == "settings_auto_pip") {
                            
                            if (sidebarContext == "settings_theme") {
                                prefs.themeColor = originalThemeColor
                                applySettings()
                                showAppearanceSettings()
                            } else if (sidebarContext == "settings_engine" || sidebarContext == "settings_background" || 
                                     sidebarContext == "settings_auto_pip") {
                                showPlayerSettings()
                            } else {
                                showSettingsSidebar()
                            }
                        } else if (sidebarContext == "settings") {
                            closeSettings()
                        } else {
                            hideAllOverlays()
                        }
                        return true 
                    }
                    MenuState.QUICK_MENU -> { hideAllOverlays(); return true }
                    MenuState.INFO -> { hideAllOverlays(); return true }
                    MenuState.NONE -> {
                        if (backPressedTime + 2000 > System.currentTimeMillis()) finishAffinity()
                        else { 
                            Toast.makeText(this, getString(R.string.press_again_to_exit), Toast.LENGTH_SHORT).show()
                            backPressedTime = System.currentTimeMillis() 
                        }
                        return true
                    }
                    MenuState.LOGIN -> {
                        hideLoginPanel()
                        return true
                    }
                    MenuState.SEARCH -> {
                        showChannelSidebar(requestFocus = false)
                        showDrawer()
                        return true
                    }
                    MenuState.QUALITY -> {
                        showDrawer()
                        return true
                    }
                    else -> { hideAllOverlays(); return true }
                }
            }
        }
        return super.onKeyDown(keyCode, event)
    }

    override fun onGenericMotionEvent(event: android.view.MotionEvent): Boolean {
        // Mouse right click acts as BACK.
        if (event.action == android.view.MotionEvent.ACTION_BUTTON_PRESS &&
            event.buttonState == android.view.MotionEvent.BUTTON_SECONDARY) {
            return onKeyDown(KeyEvent.KEYCODE_BACK, null)
        }
        return super.onGenericMotionEvent(event)
    }

    private fun nextChannel() { 
        if (currentListMode == ListMode.SEARCH) return
        currentChannelIndex = (currentChannelIndex + 1) % allChannels.size; 
        playCurrentChannel(useZapDelay = true) 
    }
    private fun previousChannel() { 
        if (currentListMode == ListMode.SEARCH) return
        currentChannelIndex = if (currentChannelIndex > 0) currentChannelIndex - 1 else allChannels.size - 1; 
        playCurrentChannel(useZapDelay = true) 
    }
    private fun refreshActiveChannelDetails() {
        if (allChannels.isEmpty() || currentChannelIndex >= allChannels.size) return
        val activeChannel = allChannels[currentChannelIndex]
        lifecycleScope.launch {
            repository.getLiveStreamDetails(activeChannel.slug).onSuccess { details: LivestreamResponse ->
                // The list may have been cleared during the request.
                if (allChannels.isEmpty() || currentChannelIndex >= allChannels.size) return@onSuccess
                
                val viewers = details.viewers ?: activeChannel.viewerCount
                binding.viewerCount.text = formatViewerCount(viewers)
                binding.streamTitle.text = details.sessionTitle ?: activeChannel.title
                
                val newStartTime = details.createdAt?.let { parseIsoDate(it) } ?: activeChannel.startTimeMillis
                val updatedChannel = activeChannel.copy(
                    viewerCount = viewers,
                    title = details.sessionTitle ?: activeChannel.title,
                    startTimeMillis = newStartTime
                )
                allChannels[currentChannelIndex] = updatedChannel
                
                binding.viewerCount.text = formatViewerCount(viewers)
                binding.streamTitle.text = updatedChannel.title
                
                details.createdAt?.let { dateStr ->
                    streamCreatedAtMillis = parseIsoDate(dateStr)
                }

                binding.streamTitle.isSelected = true
            }
        }
    }

    private fun refreshGlobalList() {
        if (allChannels.isEmpty()) return
        
        val currentSlug = allChannels.getOrNull(currentChannelIndex)?.slug
        
        val languages = prefs.streamLanguages.toList().takeIf { it.isNotEmpty() }
        lifecycleScope.launch {
            val result = if (currentListMode == ListMode.FOLLOWING && prefs.authToken != null) {
                repository.getFollowingLiveStreams(prefs.authToken!!)
            } else {
                repository.getFilteredLiveStreams(languages, null, prefs.globalSortMode)
            }

            result.onSuccess { data: dev.xacnio.kciktv.shared.data.repository.ChannelListData ->
                val filtered = data.channels.filter { !prefs.isCategoryBlocked(it.categoryName) }
                if (filtered.isNotEmpty()) {
                    val newIndex = if (currentSlug != null) {
                        filtered.indexOfFirst { it.slug == currentSlug }
                    } else -1
                    
                    // Watched channel isn't on the first page but more pages are loaded: keep the list.
                    if (newIndex == -1 && allChannels.size > filtered.size) {
                        Log.d("PlayerActivity", "Active channel not in first page, skipping global list reset to preserve position.")
                        return@onSuccess
                    }

                    allChannels.clear()
                    allChannels.addAll(filtered)
                    
                    if (newIndex != -1) {
                        currentChannelIndex = newIndex
                        val currentChannel = allChannels[currentChannelIndex]
                        
                        binding.viewerCount.text = formatViewerCount(currentChannel.viewerCount)
                        binding.streamTitle.text = currentChannel.title
                        binding.categoryName.text = currentChannel.categoryName ?: getString(R.string.live_stream)
                        binding.channelNumber.text = String.format("%02d", currentChannelIndex + 1)
                    } else {
                        val safeIndex = allChannels.indexOfFirst { !it.isMature }
                        currentChannelIndex = if (safeIndex != -1) safeIndex else 0
                        
                        if (allChannels.isNotEmpty()) {
                            playCurrentChannel()
                        }
                    }
                    
                    channelSidebarAdapter?.replaceChannels(allChannels, currentChannelIndex, nextCursor != null)
                    syncChannelStrip()

                    // Sidebar open (e.g. list mode just switched): focus the current channel.
                    if (binding.sidebarMenu.visibility == View.VISIBLE && allChannels.isNotEmpty()) {
                        binding.sidebarRecyclerView.post {
                            val lm = binding.sidebarRecyclerView.layoutManager as? androidx.recyclerview.widget.LinearLayoutManager
                            lm?.scrollToPositionWithOffset(currentChannelIndex, 200)
                            
                            binding.sidebarRecyclerView.post {
                                val vh = binding.sidebarRecyclerView.findViewHolderForAdapterPosition(currentChannelIndex)
                                if (vh != null) {
                                    vh.itemView.requestFocus()
                                } else {
                                    // Retry if viewholder not ready
                                    binding.sidebarRecyclerView.postDelayed({
                                        binding.sidebarRecyclerView.findViewHolderForAdapterPosition(currentChannelIndex)?.itemView?.requestFocus()
                                    }, 100)
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    private fun startRefreshTimer() {
        refreshHandler.removeCallbacks(activeChannelRefreshRunnable)
        refreshHandler.removeCallbacks(globalListRefreshRunnable)
        
        refreshHandler.postDelayed(activeChannelRefreshRunnable, 30000L)
        
        if (prefs.autoRefreshInterval != -1) {
            val interval = prefs.autoRefreshInterval * 60000L
            refreshHandler.postDelayed(globalListRefreshRunnable, interval)
        }
    }

    private val channelProfileLauncher =
        registerForActivityResult(androidx.activity.result.contract.ActivityResultContracts.StartActivityForResult()) { result ->
            if (result.resultCode != TvChannelProfileActivity.RESULT_WATCH_LIVE) return@registerForActivityResult
            val slug = result.data?.getStringExtra(TvChannelProfileActivity.EXTRA_SLUG) ?: return@registerForActivityResult
            val index = allChannels.indexOfFirst { it.slug.equals(slug, ignoreCase = true) }
            if (index < 0) return@registerForActivityResult
            val channel = allChannels[index]
            // Already watching it: onResume restarts playback.
            if (index == currentChannelIndex && channel.isLive) return@registerForActivityResult
            // The profile saw it live; the list entry may be stale. The stream URL is fetched by slug.
            if (!channel.isLive) allChannels[index] = channel.copy(isLive = true)
            currentChannelIndex = index
            playCurrentChannel()
        }

    /** Back from rewinding: catch up with the live edge again. */
    private val rewindLauncher =
        registerForActivityResult(androidx.activity.result.contract.ActivityResultContracts.StartActivityForResult()) {
            if (allChannels.getOrNull(currentChannelIndex)?.isLive == true) playCurrentChannel()
        }

    /** Plays the ongoing broadcast from its DVR archive in the TV VOD player. */
    private fun openRewind(channel: ChannelItem) {
        hideAllOverlays()
        rewindLauncher.launch(
            TvVodPlayerActivity.dvrIntent(
                this, channel.slug, channel.username, channel.title, channel.getEffectiveProfilePicUrl()
            )
        )
    }

    /** Opens the channel profile (header, follow, past broadcasts) on top of the player. */
    private fun openChannelProfile(channel: ChannelItem) {
        hideAllOverlays()
        channelProfileLauncher.launch(
            TvChannelProfileActivity.intent(this, channel.slug, channel.username, channel.getEffectiveProfilePicUrl())
        )
    }

    private fun offlineMessage(): String =
        getString(R.string.stream_offline) + "\n" + getString(R.string.tv_offline_profile_hint)

    private fun showError(msg: String) {
        binding.errorPanel.visibility = View.VISIBLE
        binding.errorText.text = msg
    }
    
    private fun hideError() {
        binding.errorPanel.visibility = View.GONE
    }
    
    private fun scheduleRetry() {
        retryHandler.removeCallbacksAndMessages(null)
        
        if (retryCount >= maxRetryCount) {
            showError(getString(R.string.connection_failed))
            markCurrentChannelOffline()
            return
        }
        
        retryCount++
        showError(getString(R.string.stream_error_retrying, retryCount, maxRetryCount))
        
        retryHandler.postDelayed({
            retryCurrentChannel()
        }, retryDelayMs)
    }
    
    private fun resetRetryCount() {
        retryCount = 0
        retryHandler.removeCallbacksAndMessages(null)
    }
    
    private fun retryCurrentChannel() {
        if (allChannels.isEmpty()) return
        val channel = allChannels[currentChannelIndex]
        
        lifecycleScope.launch {
            // Full channel details, also needed for the offline banner.
            repository.getChannelDetails(channel.slug).onSuccess { fullDetails ->
                val isLive = fullDetails.livestream != null
                
                if (isLive) {
                    playCurrentChannel(useZapDelay = false, showInfo = false, keepBanner = true, isRetry = true)
                } else {
                    resetRetryCount()
                    markCurrentChannelWithOfflineBanner(fullDetails)
                }
            }.onFailure {
                resetRetryCount()
                markCurrentChannelOffline()
            }
        }
    }

    private fun markCurrentChannelWithOfflineBanner(details: dev.xacnio.kciktv.shared.data.model.ChannelDetailResponse) {
        if (allChannels.isEmpty()) return
        val currentIndex = currentChannelIndex
        val channel = allChannels[currentIndex]
        
        // Keep the current banner when the API has none.
        val offlineBanner = details.offlineBannerImage?.src ?: details.offlineBannerImage?.url ?: channel.offlineBannerUrl
        
        val offlineChannel = channel.copy(
            isLive = false,
            viewerCount = 0,
            title = details.livestream?.sessionTitle ?: getString(R.string.stream_offline),
            categoryName = details.livestream?.categories?.firstOrNull()?.name,
            offlineBannerUrl = offlineBanner
        )
        allChannels[currentIndex] = offlineChannel
        updateChannelUIForOffline(offlineChannel)
        
        ivsPlayer?.pause()
        binding.playerView.visibility = View.GONE
        channelSidebarAdapter?.notifyItemChanged(currentIndex)
        showError(offlineMessage())
    }
    
    private fun markCurrentChannelOffline() {
        if (allChannels.isEmpty()) return
        
        val channel = allChannels[currentChannelIndex]
        
        val offlineChannel = channel.copy(
            isLive = false,
            viewerCount = 0,
            title = "",
            categoryName = null
        )
        allChannels[currentChannelIndex] = offlineChannel
        
        updateChannelUIForOffline(offlineChannel)
        
        ivsPlayer?.pause()
        binding.playerView.visibility = View.GONE
        
        channelSidebarAdapter?.notifyItemChanged(currentChannelIndex)
        
        showError(offlineMessage())
    }
    private fun updateChannelUIForOffline(channel: ChannelItem) {
        binding.channelName.text = channel.username
        binding.streamTitle.text = getString(R.string.stream_offline)
        binding.streamTitle.isSelected = false
        binding.channelNumber.text = String.format("%02d", currentChannelIndex + 1)
        
        binding.liveLabel.visibility = View.GONE
        binding.viewerCount.visibility = View.GONE
        binding.viewerIcon.visibility = View.GONE
        binding.categoryName.visibility = View.GONE
        binding.qualityBadge.visibility = View.GONE
        binding.fpsBadge.visibility = View.GONE
        binding.tagContainer.visibility = View.GONE
        
        binding.sidebarLoadingBar.visibility = View.GONE
        binding.loadingThumbnailView.visibility = View.GONE 
        
        Glide.with(this).load(channel.getEffectiveProfilePicUrl()).circleCrop().into(binding.profileImage)
        
        binding.playerView.visibility = View.GONE
        binding.offlineBannerView.visibility = View.VISIBLE
        
        val bannerUrl = channel.getEffectiveOfflineBannerUrl()
        val defaultThumb = Constants.Urls.DEFAULT_LIVESTREAM_THUMBNAIL
        val currentBannerUrl = binding.offlineBannerView.tag as? String
        
        if (currentBannerUrl != bannerUrl) {
            binding.offlineBannerView.tag = bannerUrl
            Glide.with(this)
                .load(bannerUrl)
                .centerCrop()
                .placeholder(binding.offlineBannerView.drawable ?: ColorDrawable(Color.BLACK))
                .error(Glide.with(this).load(defaultThumb).centerCrop())
                .into(binding.offlineBannerView)
        }
    }
    private fun Int.toPx(): Float = this * resources.displayMetrics.density
    
    private fun handleChannelNumberInput(digit: Int) {
        channelInputBuffer.append(digit)
        updateChannelInputOverlay()
        
        channelInputHandler.removeCallbacks(channelInputRunnable)
        
        // 1.5 s after the last digit; no digit limit.
        channelInputHandler.postDelayed(channelInputRunnable, 1500)
    }
    
    private fun updateChannelInputOverlay() {
        binding.channelInputOverlay.visibility = View.VISIBLE
        binding.channelInputText.text = channelInputBuffer.toString()
        
        if (prefs.animationsEnabled) {
            binding.channelInputOverlay.alpha = 0f
            binding.channelInputOverlay.scaleX = 1.2f
            binding.channelInputOverlay.scaleY = 1.2f
            binding.channelInputOverlay.animate()
                .alpha(1f)
                .scaleX(1f)
                .scaleY(1f)
                .setDuration(150)
                .start()
        } else {
            binding.channelInputOverlay.alpha = 1f
        }
    }
    
    private fun processChannelInput() {
        channelInputHandler.removeCallbacks(channelInputRunnable)
        
        val input = channelInputBuffer.toString()
        channelInputBuffer.clear()
        
        val targetChannel = input.toIntOrNull()
        if (targetChannel != null && targetChannel in 1..allChannels.size) {
            currentChannelIndex = targetChannel - 1
            playCurrentChannel()
        } else {
            Toast.makeText(this, getString(R.string.channel_not_found, input), Toast.LENGTH_SHORT).show()
        }
        
        hideChannelInputOverlay()
    }
    
    private fun hideChannelInputOverlay() {
        if (prefs.animationsEnabled) {
            binding.channelInputOverlay.animate()
                .alpha(0f)
                .setDuration(200)
                .withEndAction { binding.channelInputOverlay.visibility = View.GONE }
                .start()
        } else {
            binding.channelInputOverlay.visibility = View.GONE
        }
    }
    
    private fun toggleChat() {
        hideAllOverlays()
        if (isChatVisible) {
            hideChat()
        } else {
            showChat()
        }
    }
    
    private fun showChat() {
        if (allChannels.isEmpty()) return
        
        isChatVisible = true
        val channel = allChannels[currentChannelIndex]
        
        binding.chatPanel.visibility = View.VISIBLE
        
        val chatWidthPx = (300f * resources.displayMetrics.density).toInt()
        
        if (prefs.animationsEnabled) {
            binding.chatPanel.translationX = chatWidthPx.toFloat()
            binding.chatPanel.animate()
                .translationX(0f)
                .setDuration(300)
                .setInterpolator(AccelerateDecelerateInterpolator())
                .start()
            
            val marginAnimator = ValueAnimator.ofInt(0, chatWidthPx)
            marginAnimator.duration = 300
            marginAnimator.interpolator = AccelerateDecelerateInterpolator()
            marginAnimator.addUpdateListener { animation ->
                val animatedValue = animation.animatedValue as Int
                val lp = binding.playerContainer.layoutParams as FrameLayout.LayoutParams
                lp.marginEnd = animatedValue
                binding.playerContainer.layoutParams = lp
            }
            marginAnimator.start()
        } else {
            binding.chatPanel.translationX = 0f
            val lp = binding.playerContainer.layoutParams as FrameLayout.LayoutParams
            lp.marginEnd = chatWidthPx
            binding.playerContainer.layoutParams = lp
        }
        
        // Subscribes to chat now that isChatVisible is true.
        connectToChat(channel.slug)
    }
    
    private fun hideChat() {
        isChatVisible = false
        
        // Unsubscribe from chat to save data; the connection stays for channel events.
        chatWebSocket?.unsubscribeFromChat()
        chatAdapter?.clearMessages()
        
        val chatWidthPx = (300f * resources.displayMetrics.density).toInt()
        val currentMargin = (binding.playerContainer.layoutParams as FrameLayout.LayoutParams).marginEnd
        
        if (prefs.animationsEnabled) {
            binding.chatPanel.animate()
                .translationX(chatWidthPx.toFloat())
                .setDuration(250)
                .setInterpolator(AccelerateDecelerateInterpolator())
                .withEndAction {
                    binding.chatPanel.visibility = View.GONE
                    chatAdapter?.clearMessages()
                }
                .start()
            
            val marginAnimator = ValueAnimator.ofInt(currentMargin, 0)
            marginAnimator.duration = 250
            marginAnimator.interpolator = AccelerateDecelerateInterpolator()
            marginAnimator.addUpdateListener { animation ->
                val animatedValue = animation.animatedValue as Int
                val lp = binding.playerContainer.layoutParams as FrameLayout.LayoutParams
                lp.marginEnd = animatedValue
                binding.playerContainer.layoutParams = lp
            }
            marginAnimator.start()
        } else {
            binding.chatPanel.visibility = View.GONE
            binding.chatPanel.translationX = chatWidthPx.toFloat()
            chatAdapter?.clearMessages()
            val lp = binding.playerContainer.layoutParams as FrameLayout.LayoutParams
            lp.marginEnd = 0
            binding.playerContainer.layoutParams = lp
        }
    }
    
    private fun connectToChat(slug: String) {
        binding.chatChannelName.text = allChannels.firstOrNull { it.slug == slug }?.username ?: slug
        val slugChanged = lastSubscribedSlug != slug
        val chatMessagesEmpty = chatAdapter?.currentList?.isEmpty() != false
        Log.d("PlayerActivity", "connectToChat - slug: $slug, changed: $slugChanged, chatVisible: $isChatVisible, messagesEmpty: $chatMessagesEmpty, lastSlug: $lastSubscribedSlug")
        
        chatConnectJob?.cancel()
        
        if (slugChanged) {
            Log.d("PlayerActivity", "Slug changed - disconnecting WebSocket and clearing messages")
            mockChatSource?.stop()
            mockChatSource = null
            chatWebSocket?.disconnect()
            if (isChatVisible) {
                chatHandler.post {
                    chatAdapter?.clearMessages()
                }
            }
        }

        // Set before the API call to avoid races.
        lastSubscribedSlug = slug

        chatWebSocket?.connect()
        
        chatConnectJob = lifecycleScope.launch {
            repository.getChatInfo(slug).onSuccess { chatInfo ->
                Log.d("PlayerActivity", "getChatInfo success - chatroomId: ${chatInfo.chatroomId}, channelId: ${chatInfo.channelId}")
                
                chatInfo.startTimeMillis?.let {
                    streamCreatedAtMillis = it
                    chatHandler.post {
                        updateUptimeDisplay()
                    }
                }

                chatWebSocket?.subscribeToChannelEvents(chatInfo.channelId)

                if (dev.xacnio.kciktv.shared.data.mock.MockConfig.enabled && isChatVisible && mockChatSource == null) {
                    mockChatSource = dev.xacnio.kciktv.shared.data.mock.MockChatSource(chatInfo.chatroomId) { message ->
                        chatHandler.post { addChatMessage(message) }
                    }
                    mockChatSource?.start(lifecycleScope)
                }

                if (isChatVisible) {
                    chatHandler.post {
                        chatAdapter?.setSubscriberBadges(chatInfo.subscriberBadges)
                    }

                    chatWebSocket?.subscribeToChat(chatInfo.chatroomId)
                    
                    // History only for a new channel or a chat that was just opened.
                    val shouldFetchHistory = slugChanged || chatMessagesEmpty
                    Log.d("PlayerActivity", "shouldFetchHistory: $shouldFetchHistory (slugChanged: $slugChanged, messagesEmpty: $chatMessagesEmpty)")
                    
                    if (shouldFetchHistory) {
                        repository.getChatHistory(chatInfo.channelId).onSuccess { historyResult ->
                            // The user may have switched channels meanwhile.
                            if (lastSubscribedSlug == slug) {
                                val historyMessages = historyResult.messages
                                chatHandler.post {
                                    if (historyMessages.isNotEmpty()) {
                                        Log.d("PlayerActivity", "Merging ${historyMessages.size} history messages for $slug")
                                        chatAdapter?.addMessages(historyMessages)
                                        binding.chatRecyclerView.postDelayed({
                                            binding.chatRecyclerView.scrollToPosition(chatAdapter?.itemCount?.minus(1) ?: 0)
                                        }, 100)
                                    }
                                }
                            } else {
                                Log.d("PlayerActivity", "Discarding history for $slug - user switched to $lastSubscribedSlug")
                            }
                        }.onFailure { error ->
                            Log.e("PlayerActivity", "Chat history failed: ${error.message}")
                        }
                    }
                } else {
                    Log.d("PlayerActivity", "Chat not visible - not subscribing to chat")
                }
                
                chatHandler.post {
                    updateChatConnectionIndicator()
                }
            }.onFailure { error ->
                Log.e("PlayerActivity", "getChatInfo failed: ${error.message}")
                chatHandler.post {
                    updateChatConnectionIndicator()
                }
            }
        }
    }
    
    private fun addChatMessage(message: ChatMessage) {
        chatAdapter?.addMessages(listOf(message))
        chatHandler.postDelayed({
            binding.chatRecyclerView.scrollToPosition(chatAdapter?.itemCount?.minus(1) ?: 0)
        }, 50)
    }
    
    private fun updateChatConnectionIndicator() {
    }
    
    private fun reconnectChatIfNeeded() {
        if (allChannels.isNotEmpty()) {
            val channel = allChannels[currentChannelIndex]
            connectToChat(channel.slug)
        }
    }
    
    override fun onResume() { 
        super.onResume()
        setPowerSavingPlayback(false)
        // PiP resume is handled in onPictureInPictureModeChanged.
        if (isPipMode) {
            return
        }
        ivsPlayer?.play()
        startRefreshTimer()
        if (isChatVisible && allChannels.isNotEmpty()) {
            val channel = allChannels[currentChannelIndex]
            connectToChat(channel.slug)
        }
    }
    override fun onDestroy() { 
        super.onDestroy()
        try {
            unregisterReceiver(pipReceiver)
            unregisterReceiver(screenStateReceiver)
            unregisterReceiver(stopPlaybackReceiver)
        } catch (e: Exception) {}
        mediaSession?.release()
        mediaSession = null
        hideHandler.removeCallbacks(hideRunnable)
        channelInputHandler.removeCallbacks(channelInputRunnable)
        powerSavingHandler.removeCallbacksAndMessages(null)
        retryHandler.removeCallbacksAndMessages(null)
        chatHandler.removeCallbacksAndMessages(null)
        mockChatSource?.stop()
        mockChatSource = null
        chatWebSocket?.disconnect()
        chatWebSocket = null
        ivsPlayer?.release()
        ivsPlayer = null

    }

    private fun formatStreamTime(seconds: Long): String {
        val h = seconds / 3600
        val m = (seconds % 3600) / 60
        val s = seconds % 60
        return String.format("%02d:%02d:%02d", h, m, s)
    }

    private fun parseIsoDate(dateStr: String): Long? {
        return try {
            // e.g. 2026-01-08T20:06:13.629Z
            val sdf = SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss", Locale.US)
            sdf.timeZone = TimeZone.getTimeZone("UTC")
            sdf.parse(dateStr)?.time
        } catch (e: Exception) {
            null
        }
    }

    private fun updateUptimeDisplay() {
        val start = streamCreatedAtMillis ?: return
        val now = System.currentTimeMillis()
        val diffSeconds = (now - start) / 1000
        
        if (diffSeconds >= -60) {
            val displaySeconds = if (diffSeconds < 0) 0L else diffSeconds
            binding.streamTimeBadge.text = formatStreamTime(displaySeconds)
            binding.streamTimeBadge.visibility = View.VISIBLE
        }
    }

    private fun startStabilityWatchdog() {
        stabilityHandler.removeCallbacks(stabilityRunnable)
        zeroBitrateCount = 0
        stabilityHandler.postDelayed(stabilityRunnable, 5000L)
    }

    private fun stopStabilityWatchdog() {
        stabilityHandler.removeCallbacks(stabilityRunnable)
        zeroBitrateCount = 0
    }

    private fun getStreamLanguages(): List<Pair<String, String>> {
        val codes = resources.getStringArray(R.array.stream_language_codes)
        val names = resources.getStringArray(R.array.stream_language_names)
        return codes.zip(names)
    }

    private fun handleLanguageToggle(code: String) {
        val current = prefs.streamLanguages.toMutableSet()
        if (current.contains(code)) {
            current.remove(code)
        } else {
            current.add(code)
        }
        prefs.streamLanguages = current
        showLanguageFilterSidebar()
        updateLanguageFilterButtonText()
        if (currentListMode == ListMode.GLOBAL || prefs.globalSortMode == "featured") {
            loadInitialChannels()
        }
    }

    private fun showLanguageFilterSidebar() {
        // Stays in MenuState.DRAWER; only the sub-view changes.
        sidebarContext = "LANGUAGE_FILTER"
        
        val selectedCodes = prefs.streamLanguages
        val items = getStreamLanguages().map { (code, name) ->
            SelectionItem(
                id = code,
                title = name,
                isSelected = selectedCodes.contains(code),
                showCheckbox = true
            )
        }

        binding.drawerLanguageRecyclerView.apply {
            layoutManager = LinearLayoutManager(this@PlayerActivity)
            adapter = GenericSelectionAdapter(items, prefs.themeColor) { item ->
                handleLanguageToggle(item.id)
            }
        }

        binding.drawerMainContent.visibility = View.GONE
        binding.drawerLanguageContent.visibility = View.VISIBLE
        
        binding.drawerLanguageRecyclerView.post {
            binding.drawerLanguageRecyclerView.requestFocus()
        }
    }

    private fun hideLanguageFilter() {
        binding.drawerLanguageContent.visibility = View.GONE
        binding.drawerMainContent.visibility = View.VISIBLE
        sidebarContext = ""
        binding.btnDrawerLanguageFilter.requestFocus()
    }

    private fun updateLanguageFilterButtonText() {
        val count = prefs.streamLanguages.size
        val baseText = getString(R.string.stream_language)
        binding.txtDrawerLanguageFilter.text = if (count > 0) {
            getString(R.string.language_selected_format, baseText, count)
        } else {
            baseText
        }
    }

    private fun showSearchPanel() {
        hideAllOverlays()
        binding.searchPanel.visibility = View.VISIBLE
        binding.searchPanel.alpha = 0f
        binding.searchPanel.animate().alpha(1f).setDuration(300).start()
        binding.searchEditText.requestFocus()
        currentState = MenuState.SEARCH
    }

    private fun hideSearchPanel() {
        binding.searchPanel.animate().alpha(0f).setDuration(300).withEndAction { 
            binding.searchPanel.visibility = View.GONE 
        }.start()
        currentState = MenuState.NONE
        val imm = getSystemService(INPUT_METHOD_SERVICE) as android.view.inputmethod.InputMethodManager
        imm.hideSoftInputFromWindow(binding.searchEditText.windowToken, 0)
    }

    private fun performSearch(slug: String) {
        if (slug.isBlank()) return
        
        binding.searchLoading.visibility = View.VISIBLE
        binding.searchErrorText.visibility = View.GONE
        
        lifecycleScope.launch {
            repository.getChannelDetails(slug.trim().lowercase()).onSuccess { detail ->
                val channelItem = ChannelItem(
                    id = detail.id?.toString() ?: "0",
                    slug = detail.slug ?: slug,
                    username = detail.user?.username ?: slug,
                    title = detail.livestream?.sessionTitle,
                    viewerCount = detail.livestream?.viewerCount ?: 0,
                    thumbnailUrl = detail.livestream?.thumbnail?.src,
                    profilePicUrl = detail.user?.profilePic,
                    playbackUrl = detail.playbackUrl,
                    categoryName = detail.livestream?.categories?.firstOrNull()?.name,
                    categorySlug = detail.livestream?.categories?.firstOrNull()?.slug,
                    language = "tr",
                    isLive = detail.livestream != null,
                    startTimeMillis = detail.livestream?.createdAt?.let { parseIsoDate(it) }
                )
                
                currentListMode = ListMode.SEARCH
                allChannels.clear()
                allChannels.add(channelItem)
                currentChannelIndex = 0
                channelSidebarAdapter?.replaceChannels(allChannels, 0, false)
                syncChannelStrip()
                
                binding.searchLoading.visibility = View.GONE
                hideSearchPanel()
                hideDrawer(immediate = true)
                playCurrentChannel(showInfo = true)
                // Offline result: go straight to the profile with its past broadcasts
                if (!channelItem.isLive) openChannelProfile(channelItem)

            }.onFailure {
                binding.searchLoading.visibility = View.GONE
                binding.searchErrorText.text = getString(R.string.search_no_result)
                binding.searchErrorText.visibility = View.VISIBLE
            }
        }
    }

    private fun playMyChannel() {
        val myUsername = prefs.username
        if (myUsername != null) {
            performSearch(myUsername)
        } else {
            Toast.makeText(this, getString(R.string.not_logged_in), Toast.LENGTH_SHORT).show()
        }
    }

    private fun startTagMarquee() {
        tagScrollAnimator?.cancel()
        binding.tagScrollView.scrollTo(0, 0)
        
        binding.tagScrollView.post {
            val contentWidth = binding.tagContainer.width
            val viewWidth = binding.tagScrollView.width
            
            if (contentWidth > viewWidth) {
                val scrollRange = contentWidth - viewWidth
                tagScrollAnimator = ValueAnimator.ofInt(0, scrollRange).apply {
                    duration = (scrollRange * 35L).coerceAtLeast(3000L)
                    startDelay = 2000L
                    interpolator = android.view.animation.LinearInterpolator()
                    
                    addUpdateListener { animator ->
                        binding.tagScrollView.scrollTo(animator.animatedValue as Int, 0)
                    }
                    
                    addListener(object : android.animation.AnimatorListenerAdapter() {
                        private var isCancelled = false
                        override fun onAnimationCancel(animation: android.animation.Animator) {
                            isCancelled = true
                        }
                        
                        override fun onAnimationEnd(animation: android.animation.Animator) {
                            if (!isCancelled) {
                                binding.tagScrollView.postDelayed({
                                    if (!isCancelled && currentState == MenuState.INFO) {
                                        startTagMarquee()
                                    }
                                }, 2000L)
                            }
                        }
                    })
                    
                    start()
                }
            }
        }
    }

    override fun onPause() {
        super.onPause()
        
        // Entering PiP: the player keeps going.
        if (isPipMode) {
            Log.d("PlayerActivity", "onPause: In PIP mode, doing nothing")
            return
        }
        
        if (isFinishing) {
            ivsPlayer?.pause()

            refreshHandler.removeCallbacks(activeChannelRefreshRunnable)
            refreshHandler.removeCallbacks(globalListRefreshRunnable)
            retryHandler.removeCallbacksAndMessages(null)
            chatHandler.removeCallbacksAndMessages(null)
            stopRecoveryPolling()
            mockChatSource?.stop()
            mockChatSource = null
            chatWebSocket?.disconnect()
            return
        }

        Log.d("PlayerActivity", "onPause: Background mode active, audio continues")
    }

    override fun onStop() {
        super.onStop()
        
        // TV has no background audio; always stop.
        if (isTvDevice()) {
            Log.d("PlayerActivity", "onStop: TV device - stopping playback")
            ivsPlayer?.pause()

            isBackgroundAudioEnabled = false
            stopService(Intent(this, PlaybackService::class.java))
            val notificationManager = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
            notificationManager.cancel(NOTIFICATION_ID)
            return
        }
        
        if (!isBackgroundAudioEnabled && !isPipMode) {
             ivsPlayer?.pause()

        }
    }

    private fun startRecoveryPolling() {
        stopRecoveryPolling()
        recoveryAttempts = 0
        Log.d("PlayerActivity", "Starting quick recovery polling for 1 minute...")
        recoveryHandler.postDelayed(recoveryRunnable, 5000L)
    }

    private fun stopRecoveryPolling() {
        recoveryHandler.removeCallbacks(recoveryRunnable)
    }
    private fun isMobileDataActive(): Boolean {
        return try {
            val cm = getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager
            val activeNetwork = cm.activeNetwork ?: return false
            val caps = cm.getNetworkCapabilities(activeNetwork) ?: return false
            caps.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR)
        } catch (e: Exception) {
            false
        }
    }
    
    private fun checkAndApplyTrafficLimits(isMobile: Boolean) {
        val limitStr = prefs.mobileQualityLimit
        
        if (!isMobile || limitStr == "none") {
            if (ivsPlayer?.isAutoQualityMode == false) {
                 Log.d("PlayerActivity", "Network Changed to WiFi/Unlimited: Enabling Auto Quality")
                 ivsPlayer?.setAutoQualityMode(true)
            }
            return
        }

        val limit = limitStr.toIntOrNull() ?: 1080
        
        ivsPlayer?.let { player ->
             val qualities = player.qualities
             if (!qualities.isNullOrEmpty()) {
                 val best = qualities.filter { it.height <= limit }.maxByOrNull { it.height }
                 if (best != null) {
                            // Only when different, to avoid rebuffering loops.
                       if (player.isAutoQualityMode || player.quality.name != best.name) {
                          Log.d("PlayerActivity", "Network Mobile: Limiting to ${best.name} (Limit: $limit)")
                          player.setAutoQualityMode(false)
                          player.setQuality(best)
                      }
                 }
             }
        }
    }
}
