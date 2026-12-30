package dev.xacnio.kciktv.mobile.ui.player

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.os.Build
import android.view.View
import android.widget.Toast
import androidx.core.content.ContextCompat
import com.amazonaws.ivs.player.Player
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.shared.PlaybackService
import dev.xacnio.kciktv.shared.ui.utils.EmoteManager

class MobilePlayerBroadcastManager(private val activity: MobilePlayerActivity) {

    private val pipReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) {
            if (intent == null || intent.action != activity.PIP_CONTROL_ACTION) return

            when (intent.getIntExtra(activity.EXTRA_CONTROL_TYPE, 0)) {
                activity.CONTROL_TYPE_PLAY_PAUSE -> {
                    // Don't resume over the error/offline overlay.
                    if (activity.binding.errorOverlay.visibility != View.VISIBLE) {
                        val willPlay = activity.ivsPlayer?.state != Player.State.PLAYING

                        if (willPlay) {
                            activity.ivsPlayer?.seekTo(activity.ivsPlayer?.duration ?: 0L)
                            activity.ivsPlayer?.play()
                        } else {
                            activity.ivsPlayer?.pause()
                        }
                        activity.updatePiPUi(willPlay)
                        activity.updateMediaSessionState(willPlay)

                        // Refresh the notification if the command came from it.
                        val fromNotification = intent.getBooleanExtra("from_notification", false)

                        if (activity.isBackgroundAudioEnabled || fromNotification) {
                            activity.showNotification(willPlay)
                        }
                    }
                }
                activity.CONTROL_TYPE_LIVE -> {
                    activity.ivsPlayer?.seekTo(activity.ivsPlayer?.duration ?: 0L)
                    activity.ivsPlayer?.play()
                    activity.updateMediaSessionState()
                }
                activity.CONTROL_TYPE_AUDIO_ONLY -> {
                    activity.isExplicitAudioSwitch = true // Prevent stopping when exiting PiP via this action
                    activity.isBackgroundAudioEnabled = true
                    activity.showNotification(true) // Foreground service must start before going to background.
                    activity.moveTaskToBack(true)
                    Toast.makeText(activity, activity.getString(R.string.background_audio_active), Toast.LENGTH_SHORT).show()
                    activity.updateMediaSessionState(true)

                    // 360p cap for audio-only to save data in the background.
                    activity.setForcedQualityLimit("360p")
                }
                activity.CONTROL_TYPE_MUTE -> {
                    activity.playerControlsManager.toggleMute()
                }
            }
        }
    }

    private val stopPlaybackReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) {
            if (intent?.action == PlaybackService.ACTION_STOP_PLAYBACK) {
                activity.ivsPlayer?.pause()

                activity.isBackgroundAudioEnabled = false
                // Keep currentChannel so playback can resume when the app is reopened.

                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.N && activity.isInPictureInPictureMode) {
                    activity.moveTaskToBack(true) 
                }

                activity.hideNotification()
            }
        }
    }

    // Glide is bound to the application context and never pauses, so emote animations keep
    // decoding while the screen is off during background audio. Pause them on screen-off.
    private val screenReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) {
            when (intent?.action) {
                Intent.ACTION_SCREEN_OFF -> {
                    val isPlaying = activity.ivsPlayer?.state == Player.State.PLAYING
                    val audioMode = activity.isBackgroundAudioEnabled ||
                        activity.prefs.backgroundAudioEnabled
                    if (isPlaying && audioMode) {
                        EmoteManager.pauseAllAnimations()
                    }
                }
                Intent.ACTION_SCREEN_ON -> {
                    EmoteManager.resumeAllAnimations()
                }
            }
        }
    }

    fun registerReceivers() {
        // The static paused flag survives an activity killed while the screen was off.
        EmoteManager.resumeAllAnimations()

        // Our own PendingIntents (PiP / notification actions, package-pinned) still arrive; other apps can't send these
        val pipFilter = IntentFilter(activity.PIP_CONTROL_ACTION)
        ContextCompat.registerReceiver(
            activity, pipReceiver, pipFilter, ContextCompat.RECEIVER_NOT_EXPORTED
        )

        val stopFilter = IntentFilter(PlaybackService.ACTION_STOP_PLAYBACK)
        ContextCompat.registerReceiver(
            activity, stopPlaybackReceiver, stopFilter, ContextCompat.RECEIVER_NOT_EXPORTED
        )

        // SCREEN_ON/OFF are protected broadcasts: runtime registration only, sent by the system,
        // so NOT_EXPORTED.
        val screenFilter = IntentFilter().apply {
            addAction(Intent.ACTION_SCREEN_OFF)
            addAction(Intent.ACTION_SCREEN_ON)
        }
        ContextCompat.registerReceiver(
            activity, screenReceiver, screenFilter, ContextCompat.RECEIVER_NOT_EXPORTED
        )
    }

    fun unregisterReceivers() {
        try {
            activity.unregisterReceiver(pipReceiver)
            activity.unregisterReceiver(stopPlaybackReceiver)
            activity.unregisterReceiver(screenReceiver)
        } catch (e: Exception) {
            // Ignore if not registered
        }
    }
}
