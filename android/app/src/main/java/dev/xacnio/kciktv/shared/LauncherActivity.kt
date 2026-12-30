package dev.xacnio.kciktv.shared

import android.app.UiModeManager
import android.content.Context
import android.content.Intent
import android.content.res.Configuration
import android.util.Log
import android.os.Bundle
import androidx.fragment.app.FragmentActivity
import android.view.View
import androidx.core.splashscreen.SplashScreen.Companion.installSplashScreen
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.tv.PlayerActivity
import androidx.lifecycle.lifecycleScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.shared.data.prefs.AppPreferences
import dev.xacnio.kciktv.shared.data.repository.ChannelRepository
import dev.xacnio.kciktv.shared.data.util.PreloadCache
import dev.xacnio.kciktv.shared.data.api.RetrofitClient
import kotlinx.coroutines.async
/** Routes to PlayerActivity on TV and MobilePlayerActivity on phones/tablets. */
class LauncherActivity : FragmentActivity() {
    @Suppress("DEPRECATION")
    override fun onCreate(savedInstanceState: Bundle?) {
        // Already running (e.g. back from PiP): act as a transparent trampoline, avoiding a black screen.
        if (!isTaskRoot 
            && intent.hasCategory(Intent.CATEGORY_LAUNCHER) 
            && intent.action == Intent.ACTION_MAIN
        ) {
            // The manifest theme is already transparent.
            super.onCreate(savedInstanceState)

            val prefs = AppPreferences(this)
            dev.xacnio.kciktv.shared.data.api.RetrofitClient.refreshProxy(prefs)
            val uiMode = prefs.uiMode
            val targetActivity = when (uiMode) {
                "tv" -> PlayerActivity::class.java
                "mobile" -> MobilePlayerActivity::class.java
                else -> if (isTvDevice()) PlayerActivity::class.java else MobilePlayerActivity::class.java
            }
            
            val newIntent = Intent(this, targetActivity)
            newIntent.addFlags(Intent.FLAG_ACTIVITY_REORDER_TO_FRONT or Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_NO_ANIMATION)
            
            startActivity(newIntent)
            overridePendingTransition(0, 0)
            finish()
            overridePendingTransition(0, 0)
            return
        }

        setTheme(R.style.Theme_KCIKTV_Splash)
        val splashScreen = installSplashScreen()
        super.onCreate(savedInstanceState)
        
        androidx.core.view.WindowCompat.setDecorFitsSystemWindows(window, false)
        window.statusBarColor = android.graphics.Color.TRANSPARENT
        window.navigationBarColor = android.graphics.Color.TRANSPARENT

        setContentView(R.layout.activity_launcher)
        applyAnalyticsChoice()
        
        splashScreen.setOnExitAnimationListener { it.remove() }

        val k1 = findViewById<View>(R.id.textK1)
        val c = findViewById<View>(R.id.textC)
        val i = findViewById<View>(R.id.textI)
        val k2 = findViewById<View>(R.id.textK2)

        lifecycleScope.launch {
            val prefs = AppPreferences(this@LauncherActivity)
            dev.xacnio.kciktv.shared.data.api.RetrofitClient.refreshProxy(prefs)
            val repository = ChannelRepository()

            // Propagate mock mode before any network call is made.
            if (dev.xacnio.kciktv.BuildConfig.DEBUG) {
                dev.xacnio.kciktv.shared.data.mock.MockConfig.enabled = prefs.mockModeEnabled
                val mockToken = "mock_bearer_token"
                if (prefs.mockModeEnabled && !prefs.isLoggedIn) {
                    prefs.saveAuth(
                        token = mockToken,
                        user = "MockUser",
                        pic = dev.xacnio.kciktv.shared.data.mock.MockImageUrls.avatar(42),
                        id = 99999L,
                        slug = "mockuser",
                        color = "#FF4500"
                    )
                } else if (!prefs.mockModeEnabled && prefs.authToken == mockToken) {
                    prefs.clearAuth()
                }
            }

            // EmoteManager.EmoteEntry init runs on bg threads and can't reach prefs.
            dev.xacnio.kciktv.shared.ui.utils.EmoteManager.lowBatteryMode =
                prefs.lowBatteryModeEnabled
            dev.xacnio.kciktv.shared.ui.utils.EmoteManager.shimmerDisabled =
                prefs.lowBatteryModeEnabled && prefs.batterySaverDisableShimmer
            dev.xacnio.kciktv.shared.ui.utils.EmoteManager.applyBatterySettings(
                masterEnabled = prefs.lowBatteryModeEnabled,
                chatEmotes = prefs.chatEmotesAnimated,
                badges = prefs.subscriberBadgesAnimated,
                quickPanel = prefs.quickPanelEmotesAnimated,
                chatEmoteFps = prefs.chatEmoteFps
            )
            
            // Splash off: no letters, no waiting for data (Home fetches its own).
            if (!prefs.splashEnabled) {
                performFinalTransition()
                return@launch
            }

            val authJob = async {
                if (dev.xacnio.kciktv.shared.data.mock.MockConfig.enabled && prefs.isLoggedIn) {
                    // Skip token validation in mock mode — fake token must not be sent to the real API
                    PreloadCache.isAuthValid = true
                    PreloadCache.followingStreams = emptyList()
                } else if (prefs.isLoggedIn) {
                    Log.d("Preload", "Launcher - Starting Auth & Following Check")
                    try {
                        val response = RetrofitClient.authService.getUser("Bearer ${prefs.authToken}")
                        if (response.isSuccessful && response.body() != null) {
                            Log.d("Preload", "Launcher - Auth Valid: ${response.body()?.username}")
                            PreloadCache.isAuthValid = true

                            try {
                                val followingResponse = repository.getFollowingLiveStreams(prefs.authToken!!)
                                PreloadCache.followingStreams = followingResponse.getOrNull()?.channels ?: emptyList()
                                Log.d("Preload", "Launcher - Following Count: ${PreloadCache.followingStreams?.size}")
                            } catch (e: Exception) {
                                Log.e("Preload", "Launcher - Following pre-fetch failed", e)
                                PreloadCache.followingStreams = emptyList()
                            }
                        } else {
                            Log.w("Preload", "Launcher - Auth invalid (Code: ${response.code()}), clearing prefs")
                            prefs.clearAuth()
                            PreloadCache.isAuthValid = false
                            PreloadCache.followingStreams = emptyList()
                        }
                    } catch (e: Exception) {
                        Log.e("Preload", "Launcher - Auth check failed", e)
                        PreloadCache.isAuthValid = false
                        PreloadCache.followingStreams = emptyList()
                    }
                } else {
                    Log.d("Preload", "Launcher - User not logged in, skipping following pre-fetch")
                    PreloadCache.isAuthValid = false
                    PreloadCache.followingStreams = emptyList()
                }
            }

            val dataJob = async {
                try {
                    val catTask = async { repository.getTopCategories() }
                    val featuredTask = async {
                        val langs = prefs.streamLanguages.toList()
                        repository.getFilteredLiveStreams(
                            languages = if (langs.isNotEmpty()) langs else null, 
                            sort = "featured"
                        )
                    }
                    
                    val catResult = catTask.await()
                    PreloadCache.categories = catResult.getOrNull()
                    
                    val featuredResult = featuredTask.await()
                    PreloadCache.featuredStreams = featuredResult.getOrNull()
                } catch (e: Exception) {
                    Log.e("Launcher", "Pre-fetch failed", e)
                }
            }

            delay(100)
            animateLetter(k1, isReversed = true)
            delay(120)
            animateLetter(c)
            delay(120)
            animateLetter(i)
            delay(120)
            animateLetter(k2)
            
            // Cap so a slow network can't hang the splash.
            kotlinx.coroutines.withTimeoutOrNull(4000) {
                authJob.await()
                dataJob.await()
            }
            
            Log.d("Preload", "Launcher - Data Ready: Categories=${PreloadCache.categories != null}, Streams=${PreloadCache.featuredStreams != null}, Following=${PreloadCache.followingStreams != null}")
            
            delay(100) 
            performFinalTransition()
        }
    }

    private fun animateLetter(view: View, isReversed: Boolean = false) {
        view.alpha = 0f
        view.scaleX = if (isReversed) -0.5f else 0.5f
        view.scaleY = 0.5f
        view.visibility = View.VISIBLE

        view.animate()
            .alpha(1f)
            .scaleX(if (isReversed) -1f else 1f)
            .scaleY(1f)
            .setDuration(350)
            .setInterpolator(android.view.animation.OvershootInterpolator())
            .start()
    }

    @Suppress("DEPRECATION")
    private suspend fun performFinalTransition() {
        val prefs = AppPreferences(this)
        val uiMode = prefs.uiMode
        val targetActivity = when (uiMode) {
            "tv" -> PlayerActivity::class.java
            "mobile" -> MobilePlayerActivity::class.java
            else -> if (isTvDevice()) PlayerActivity::class.java else MobilePlayerActivity::class.java
        }
        
        startActivity(Intent(this, targetActivity).apply {
            addFlags(Intent.FLAG_ACTIVITY_REORDER_TO_FRONT or Intent.FLAG_ACTIVITY_SINGLE_TOP)
        })
        
        overridePendingTransition(0, 0)
        finish()
        overridePendingTransition(0, 0)
    }

    /** Usage stats follow the user's choice on TV too, and say once that they are on. */
    private fun applyAnalyticsChoice() {
        val prefs = AppPreferences(this)
        val analytics = dev.xacnio.kciktv.shared.analytics.AnalyticsManager.getInstance(this)
        analytics.initialize()
        analytics.setAnalyticsEnabled(prefs.analyticsEnabled)
        // Builds without a Firebase config send nothing: nothing to tell.
        val configured = com.google.firebase.FirebaseApp.getApps(this).isNotEmpty()
        if (configured && prefs.analyticsEnabled && !prefs.analyticsNoticeShown) {
            prefs.analyticsNoticeShown = true
            android.widget.Toast.makeText(this, R.string.analytics_notice, android.widget.Toast.LENGTH_LONG).show()
        }
    }

    private fun isTvDevice(): Boolean {
        val uiModeManager = getSystemService(Context.UI_MODE_SERVICE) as UiModeManager
        return uiModeManager.currentModeType == Configuration.UI_MODE_TYPE_TELEVISION
    }
}
