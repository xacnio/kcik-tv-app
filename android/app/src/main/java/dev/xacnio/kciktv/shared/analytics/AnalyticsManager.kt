package dev.xacnio.kciktv.shared.analytics

import android.content.Context
import android.os.Bundle
import android.util.Log
import com.google.firebase.analytics.FirebaseAnalytics
import com.google.firebase.analytics.ktx.analytics
import com.google.firebase.ktx.Firebase

/** Firebase usage stats: no account, channel or message data, no advertising ID; off in Settings (mobile: App, TV: General). */
class AnalyticsManager private constructor(private val context: Context) {
    
    private var firebaseAnalytics: FirebaseAnalytics? = null
    private var isEnabled = true
    
    companion object {
        private const val TAG = "AnalyticsManager"
        
        @Volatile
        private var INSTANCE: AnalyticsManager? = null
        
        fun getInstance(context: Context): AnalyticsManager {
            return INSTANCE ?: synchronized(this) {
                INSTANCE ?: AnalyticsManager(context.applicationContext).also { INSTANCE = it }
            }
        }
    }
    
    /** Call from Application.onCreate() or MainActivity.onCreate(). */
    fun initialize() {
        try {
            firebaseAnalytics = Firebase.analytics
            
            firebaseAnalytics?.setAnalyticsCollectionEnabled(isEnabled)
            
            // Personalized ads are disabled via meta-data in AndroidManifest.xml.
            
            firebaseAnalytics?.setSessionTimeoutDuration(1800000) // 30 minutes
            
            Log.d(TAG, "Firebase Analytics initialized (Privacy Mode)")
        } catch (e: Exception) {
            Log.e(TAG, "Failed to initialize Firebase Analytics", e)
        }
    }
    
    fun setAnalyticsEnabled(enabled: Boolean) {
        isEnabled = enabled
        firebaseAnalytics?.setAnalyticsCollectionEnabled(enabled)
        Log.d(TAG, "Analytics collection ${if (enabled) "enabled" else "disabled"}")
    }
    
    fun logAppOpen() {
        if (!isEnabled) return
        firebaseAnalytics?.logEvent(FirebaseAnalytics.Event.APP_OPEN, null)
    }
    
    fun logScreenView(screenName: String) {
        if (!isEnabled) return
        firebaseAnalytics?.logEvent(FirebaseAnalytics.Event.SCREEN_VIEW, Bundle().apply {
            putString(FirebaseAnalytics.Param.SCREEN_NAME, screenName)
        })
    }
    
    fun logFeatureUsed(featureName: String) {
        if (!isEnabled) return
        firebaseAnalytics?.logEvent("feature_used", Bundle().apply {
            putString("feature_name", featureName)
        })
    }
    
    /** Doesn't record which channel. */
    fun logChannelView() {
        if (!isEnabled) return
        firebaseAnalytics?.logEvent("channel_view", null)
    }
    
    fun logVodView() {
        if (!isEnabled) return
        firebaseAnalytics?.logEvent("vod_view", null)
    }
    
    fun logClipView() {
        if (!isEnabled) return
        firebaseAnalytics?.logEvent("clip_view", null)
    }
    
    fun logChatMessageSent() {
        if (!isEnabled) return
        firebaseAnalytics?.logEvent("chat_message_sent", null)
    }
    
    fun logPipModeEntered() {
        if (!isEnabled) return
        firebaseAnalytics?.logEvent("pip_mode_entered", null)
    }
    
    fun logMiniPlayerUsed() {
        if (!isEnabled) return
        firebaseAnalytics?.logEvent("mini_player_used", null)
    }
    
    fun logSearchPerformed() {
        if (!isEnabled) return
        firebaseAnalytics?.logEvent(FirebaseAnalytics.Event.SEARCH, null)
    }
    
    fun logError(errorType: String) {
        if (!isEnabled) return
        firebaseAnalytics?.logEvent("app_error", Bundle().apply {
            putString("error_type", errorType)
        })
    }
}
