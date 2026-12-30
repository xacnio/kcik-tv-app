package dev.xacnio.kciktv.mobile.ui.player

import android.app.PendingIntent
import android.content.Intent
import android.os.Build
import android.util.Log
import androidx.annotation.RequiresApi
import com.amazonaws.ivs.player.Player
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.R

class PipManager(private val activity: MobilePlayerActivity) {

    private val prefs get() = activity.prefs
    private val ivsPlayer get() = activity.ivsPlayer

    companion object {
        private const val TAG = "PipManager"
    }

    fun handleUserLeaveHint() {
        // Audio-only has no video, so a PiP window would be an empty box; go straight to background
        // audio like the PiP "Audio Only" action.
        if (activity.playerManager.isAudioOnlyActive) {
            activity.isExplicitAudioSwitch = true
            activity.isBackgroundAudioEnabled = true
            activity.showNotification(true)
            activity.moveTaskToBack(true)
            activity.updateMediaSessionState(true)
            return
        }

        // Leave mini-player first to avoid PiP UI glitches.
        if (activity.miniPlayerManager.isMiniPlayerMode) {
            activity.pipStateManager.setWasMiniPlayerModeBeforePip(true)
            activity.exitMiniPlayerMode()
        }

        // Auto-PiP on Home: allowed while playing or buffering, blocked only when definitively offline.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O && prefs.autoPipEnabled) {
            if (activity.isStreamActiveOrOpening) {
                enterPipMode()
            }
        }
    }

    /** Returns true if PiP was entered. */
    fun enterPipMode(): Boolean {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            try {
                // Ensure UI is prepared BEFORE entering PiP so the system snapshot is clean.
                activity.pipStateManager.onPictureInPictureModeChanged(true)

                val params = getPipParams()
                val entered = activity.enterPictureInPictureMode(params)

                if (!entered) {
                    // Rejected by the system: roll back so the UI isn't stuck in the hidden PiP layout.
                    Log.w(TAG, "enterPictureInPictureMode returned false — rolling back PiP state")
                    activity.pipStateManager.onPictureInPictureModeChanged(false)
                    return false
                }

                activity.analytics.logPipModeEntered()
                return true
            } catch (e: Exception) {
                Log.e(TAG, "Failed to enter PIP mode: ${e.message}")
                try { activity.pipStateManager.onPictureInPictureModeChanged(false) } catch (_: Exception) {}
            }
        }
        return false
    }

    fun updatePiPUi(overrideIsPlaying: Boolean? = null) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            try {
                activity.setPictureInPictureParams(getPipParams(overrideIsPlaying))
            } catch (e: Exception) {
            }
        }
    }

    @RequiresApi(Build.VERSION_CODES.O)
    fun getPipParams(overrideIsPlaying: Boolean? = null): android.app.PictureInPictureParams {
        var quality = ivsPlayer?.quality
        val width = quality?.width ?: 0
        val height = quality?.height ?: 0
        
        val aspectRatio = if (width > 0 && height > 0) {
             val ratio = width.toFloat() / height.toFloat()
             // Clamp aspect ratio between 1/2.39 and 2.39/1 (Android Limits)
             val minRatio = 1 / 2.39f
             val maxRatio = 2.39f
             
             if (ratio < minRatio) {
                 android.util.Rational(100, 239)
             } else if (ratio > maxRatio) {
                 android.util.Rational(239, 100)
             } else {
                 android.util.Rational(width, height)
             }
        } else {
             android.util.Rational(16, 9)
        }
        val actions = mutableListOf<android.app.RemoteAction>()

        val muteIntent = Intent(activity.PIP_CONTROL_ACTION).apply {
            setPackage(activity.packageName)
            putExtra(activity.EXTRA_CONTROL_TYPE, activity.CONTROL_TYPE_MUTE)
        }
        val mutePendingIntent = PendingIntent.getBroadcast(
            activity,
            activity.CONTROL_TYPE_MUTE,
            muteIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )

        val isMuted = ivsPlayer?.volume == 0f
        val muteIconRes = if (isMuted) R.drawable.ic_volume_off else R.drawable.ic_volume

        actions.add(
            android.app.RemoteAction(
                android.graphics.drawable.Icon.createWithResource(activity, muteIconRes),
                if (isMuted) activity.getString(R.string.pip_action_unmute) else activity.getString(R.string.pip_action_mute),
                if (isMuted) activity.getString(R.string.pip_action_unmute) else activity.getString(R.string.pip_action_mute),
                mutePendingIntent
            )
        )

        val isPlaying = overrideIsPlaying ?: (ivsPlayer?.state == Player.State.PLAYING)
        val iconRes = if (isPlaying) android.R.drawable.ic_media_pause else android.R.drawable.ic_media_play
        val title = if (isPlaying) activity.getString(R.string.pause) else activity.getString(R.string.play)

        val intent = Intent(activity.PIP_CONTROL_ACTION).apply {
            setPackage(activity.packageName)
            putExtra(activity.EXTRA_CONTROL_TYPE, activity.CONTROL_TYPE_PLAY_PAUSE)
        }
        val pendingIntent = PendingIntent.getBroadcast(
            activity,
            activity.CONTROL_TYPE_PLAY_PAUSE,
            intent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )

        actions.add(
            android.app.RemoteAction(
                android.graphics.drawable.Icon.createWithResource(activity, iconRes),
                title,
                title,
                pendingIntent
            )
        )

        val audioIntent = Intent(activity.PIP_CONTROL_ACTION).apply {
            setPackage(activity.packageName)
            putExtra(activity.EXTRA_CONTROL_TYPE, activity.CONTROL_TYPE_AUDIO_ONLY)
        }
        val audioPendingIntent = PendingIntent.getBroadcast(
            activity,
            activity.CONTROL_TYPE_AUDIO_ONLY,
            audioIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )

        actions.add(
            android.app.RemoteAction(
                android.graphics.drawable.Icon.createWithResource(activity, R.drawable.ic_pip_headset),
                activity.getString(R.string.pip_action_audio_only),
                activity.getString(R.string.pip_action_audio_only_desc),
                audioPendingIntent
            )
        )

        val builder = android.app.PictureInPictureParams.Builder()
            .setAspectRatio(aspectRatio)
            .setActions(actions)
        
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S && prefs.autoPipEnabled) {
            val autoEnter = !activity.playerManager.isAudioOnlyActive && (overrideIsPlaying ?: activity.isStreamActiveOrOpening)
            android.util.Log.d("PipManager", "getPipParams: setAutoEnterEnabled($autoEnter)")
            builder.setAutoEnterEnabled(autoEnter)
        }
        
        return builder.build()
    }
}
