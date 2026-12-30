package dev.xacnio.kciktv.mobile.ui.auth

import android.content.Intent
import android.util.Log
import android.view.View
import android.webkit.CookieManager
import android.widget.Toast
import androidx.appcompat.app.AlertDialog
import androidx.lifecycle.LifecycleCoroutineScope
import com.bumptech.glide.Glide
import dev.xacnio.kciktv.mobile.LoginActivity
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.shared.data.api.RetrofitClient
import dev.xacnio.kciktv.shared.data.prefs.AppPreferences
import dev.xacnio.kciktv.databinding.ActivityMobilePlayerBinding
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody
import okhttp3.RequestBody.Companion.toRequestBody
import java.net.URLDecoder
import dev.xacnio.kciktv.mobile.ui.chat.ChatStateManager
import dev.xacnio.kciktv.shared.data.prefs.AppPreferences.StoredAccount
import dev.xacnio.kciktv.shared.data.util.PreloadCache

class AuthManager(
    private val activity: MobilePlayerActivity,
    private val binding: ActivityMobilePlayerBinding,
    private val prefs: AppPreferences,
    private val lifecycleScope: LifecycleCoroutineScope
) {
    private companion object {
        const val TAG = "AuthManager"
    }

    fun handleLoginClick() {
        activity.startActivity(Intent(activity, LoginActivity::class.java))
    }

    fun switchActiveAccount(userId: Long) {
        prefs.commitActiveAccountToList()
        val target = prefs.getAccounts().find { it.userId == userId } ?: return
        if (prefs.activeAccountId == userId) return

        prefs.applyAccount(target)

        val cookieManager = CookieManager.getInstance()
        cookieManager.removeAllCookies(null)
        cookieManager.flush()

        if (activity.isWebViewManagerReady) {
            activity.webViewManager.resetForAuthStateChange()
        }

        // Clear the old account's sender and mod status so messages sent during the rebind use the new account.
        activity.chatStateManager.currentUserSender = null
        activity.chatUiManager.chatAdapter.setCurrentUser(prefs.username ?: "")
        activity.isModeratorOrOwner = false
        activity.isChannelOwner = false

        activity.cachedUserLevel = null
        activity.updateUserHeaderState()
        activity.softRebindForAccountSwitch()
        // Sync so onResume (e.g. after PiP) doesn't mistake this for an external login change and rebind.
        activity.syncKnownAuthState()
        // Fetch immediately so points update without waiting for getChatInfo to complete first
        activity.fetchLoyaltyPoints()

        PreloadCache.followingStreams = null
        PreloadCache.followingStreamsForTab = null
        activity.homeDataLoaded = false
        activity.followingDataLoaded = false

        val isFollowingVisible = activity.binding.followingScreenContainer.root.visibility == android.view.View.VISIBLE
        val isHomeVisible = activity.binding.homeScreenContainer.root.visibility == android.view.View.VISIBLE
        if (isFollowingVisible) {
            activity.followingManager.refreshForAccountSwitch()
        }
        if (isHomeVisible) {
            activity.homeScreenManager.loadHomeScreenData()
        }

        Toast.makeText(activity, activity.getString(R.string.account_switched, target.username), Toast.LENGTH_SHORT).show()
    }

    fun showLogoutConfirmDialog() {
        AlertDialog.Builder(activity)
            .setTitle(R.string.logout_confirm_title)
            .setMessage(R.string.logout_confirm_message)
            .setPositiveButton(R.string.yes) { _, _ ->
                performServerSideLogout()
            }
            .setNegativeButton(R.string.cancel, null)
            .show()
    }

    private fun performServerSideLogout() {
        val cookieManager = CookieManager.getInstance()
        val initialCookies = cookieManager.getCookie("https://kick.com") ?: ""
        
        Toast.makeText(activity, activity.getString(R.string.logging_out_secure), Toast.LENGTH_SHORT).show()
        
        lifecycleScope.launch(Dispatchers.IO) {
            try {
                val client = OkHttpClient.Builder()
                    .followRedirects(true)
                    .followSslRedirects(true)
                    .build()
                
                val sanctumReq = Request.Builder()
                    .url("https://kick.com/sanctum/csrf-cookie")
                    .header("User-Agent", "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Mobile Safari/537.36")
                    .header("Accept", "application/json")
                    .header("Cookie", initialCookies)
                    .build()
                    
                val sanctumRes = client.newCall(sanctumReq).execute()
                val setCookies = sanctumRes.headers("Set-Cookie")
                sanctumRes.close()
                
                var currentCookies = initialCookies
                for (sc in setCookies) {
                    val raw = sc.substringBefore(";")
                    if (currentCookies.isNotEmpty()) currentCookies += "; "
                    currentCookies += raw
                }
                
                var xsrfToken = ""
                val parts = currentCookies.split(";")
                for (part in parts) {
                    val trimmed = part.trim()
                    if (trimmed.startsWith("XSRF-TOKEN=")) {
                        val encoded = trimmed.substring("XSRF-TOKEN=".length)
                        xsrfToken = URLDecoder.decode(encoded, "UTF-8")
                        break
                    }
                }
                
                if (xsrfToken.isNotEmpty()) {
                    val logoutReq = Request.Builder()
                        .url("https://kick.com/logout")
                        .post(ByteArray(0).toRequestBody(null))
                        .header("User-Agent", "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Mobile Safari/537.36")
                        .header("Accept", "application/json")
                        .header("Cookie", currentCookies)
                        .header("X-XSRF-TOKEN", xsrfToken)
                        .header("Referer", "https://kick.com/")
                        .build()
                        
                    val logoutRes = client.newCall(logoutReq).execute()
                    logoutRes.close()
                }
                
            } catch (e: Exception) {
                Log.e(TAG, "Logout failed", e)
            } finally {
                withContext(Dispatchers.Main) {
                    val loggedOutUserId = prefs.userId
                    prefs.clearAuth()
                    prefs.removeAccount(loggedOutUserId)
                    cookieManager.removeAllCookies(null)
                    cookieManager.flush()

                    // The auth WebView's KPSDK was fingerprinted while logged in; without a reset anonymous bridge calls get 429.
                    activity.webViewManager.resetForAuthStateChange()

                    val remaining = prefs.getAccounts()
                    if (remaining.isNotEmpty()) {
                        val next = remaining.first()
                        prefs.applyAccount(next)
                        activity.webViewManager.resetForAuthStateChange()
                        activity.cachedUserLevel = null
                        Toast.makeText(activity, activity.getString(R.string.account_switched, next.username), Toast.LENGTH_SHORT).show()
                    } else {
                        Toast.makeText(activity, R.string.logged_out, Toast.LENGTH_SHORT).show()
                    }

                    activity.updateChatLoginState()
                    activity.updateUserHeaderState()
                    activity.rebindCurrentChannelSession()
                    // Just rebound; sync so the next onResume doesn't rebind a second time.
                    activity.syncKnownAuthState()
                }
            }
        }
    }

    /** Local sign-out on 401, only if [deadAuthHeader] is still the active token; 401s from other endpoints than the session check are verified first. */
    fun handleUnauthorized(deadAuthHeader: String?, url: okhttp3.HttpUrl) {
        val token = prefs.authToken
        if (token.isNullOrEmpty()) return
        if (deadAuthHeader != null && deadAuthHeader != "Bearer $token") return

        if (!RetrofitClient.isSessionCheck(url)) {
            Log.w(TAG, "401 from ${url.host}${url.encodedPath}, verifying session")
            lifecycleScope.launch(Dispatchers.IO) {
                try {
                    RetrofitClient.authService.getUser("Bearer $token")
                } catch (e: Exception) {
                    Log.w(TAG, "Session check failed: ${e.message}")
                }
            }
            return
        }

        val deadUserId = prefs.userId
        val cookieManager = CookieManager.getInstance()

        prefs.clearAuth()
        prefs.removeAccount(deadUserId)
        cookieManager.removeAllCookies(null)
        cookieManager.flush()
        if (activity.isWebViewManagerReady) {
            activity.webViewManager.resetForAuthStateChange()
        }
        activity.cachedUserLevel = null

        val remaining = prefs.getAccounts()
        if (remaining.isNotEmpty()) {
            val next = remaining.first()
            prefs.applyAccount(next)
            if (activity.isWebViewManagerReady) {
                activity.webViewManager.resetForAuthStateChange()
            }
            Toast.makeText(
                activity,
                "${activity.getString(R.string.session_expired)} · ${activity.getString(R.string.account_switched, next.username)}",
                Toast.LENGTH_LONG
            ).show()
        } else {
            Toast.makeText(
                activity,
                "${activity.getString(R.string.session_expired)} · ${activity.getString(R.string.logged_out)}",
                Toast.LENGTH_LONG
            ).show()
        }

        activity.updateChatLoginState()
        activity.updateUserHeaderState()
        activity.rebindCurrentChannelSession()
        // Mark handled so onResume's account-change check doesn't rebind a second time.
        activity.syncKnownAuthState()
    }

    fun updateUserHeaderState() {
        if (prefs.isLoggedIn) {
            binding.mobileProfilePic.visibility = View.VISIBLE
            binding.mobileDailyRewardBtn.visibility = View.VISIBLE
            binding.mobileLoginBtn.visibility = View.GONE
            binding.mobileSettingsBtn.visibility = View.GONE
            
            val effectivePic = if (prefs.profilePic.isNullOrEmpty()) {
                uniffi.kciktv_mobile.defaultAvatarUrl(prefs.username ?: "Guest")
            } else {
                prefs.profilePic
            }

            Glide.with(activity)
                .load(effectivePic)
                .placeholder(R.drawable.default_avatar)
                .error(R.drawable.default_avatar)
                .circleCrop()
                .into(binding.mobileProfilePic)
        } else {
            binding.mobileProfilePic.visibility = View.GONE
            binding.mobileDailyRewardBtn.visibility = View.GONE
            binding.mobileLoginBtn.visibility = View.VISIBLE
            binding.mobileSettingsBtn.visibility = View.VISIBLE
        }
    }

    fun updateChatLoginState() {
        activity.isBannedFromCurrentChannel = activity.chatStateManager.isBannedFromCurrentChannel
        activity.isPermanentBan = activity.chatStateManager.isPermanentBan
        activity.timeoutExpirationMillis = activity.chatStateManager.timeoutExpirationMillis
        
        activity.chatUiManager.chatAdapter.isLoggedIn = prefs.isLoggedIn
        
        if (prefs.isLoggedIn) {
            if (activity.isBannedFromCurrentChannel) {
                binding.chatLoginOverlay.visibility = View.GONE
                binding.chatBannedOverlay.visibility = View.VISIBLE
                binding.chatInputContainer.visibility = View.GONE
                
                if (activity.isPermanentBan) {
                    binding.chatBannedText.text = activity.getString(R.string.chat_banned_overlay)
                } else {
                    binding.chatBannedText.text = activity.getString(R.string.chat_timed_out_overlay)
                    activity.chatInputStateManager.startTimeoutCountdown()
                }

                if (binding.emotePanelContainer.visibility == View.VISIBLE) {
                    binding.emotePanelContainer.visibility = View.GONE
                }
            } else {
                activity.chatInputStateManager.stopTimeoutCountdown()
                binding.chatBannedOverlay.visibility = View.GONE
                binding.chatLoginOverlay.visibility = View.GONE
                binding.chatInputContainer.visibility = View.VISIBLE
                // Only when the bar has emotes; while loading it shows its shimmer instead.
                if ((binding.quickEmoteRecyclerView.adapter?.itemCount ?: 0) > 0 &&
                    binding.quickEmoteShimmer.root.visibility != View.VISIBLE) {
                    binding.quickEmoteRecyclerView.visibility = View.VISIBLE
                }
                binding.loyaltyPointsButton.visibility = View.VISIBLE
                binding.loyaltyStoreButton.visibility = if (activity.isSubscriptionEnabled) View.VISIBLE else View.GONE
                (binding.chatSettingsButton.layoutParams as? android.view.ViewGroup.MarginLayoutParams)?.apply {
                    marginStart = (8 * activity.resources.displayMetrics.density).toInt()
                    binding.chatSettingsButton.layoutParams = this
                }
                
                activity.chatInputStateManager.updateInputState()
                activity.chatUiManager.updateChatModeIndicators()
                
                activity.chatInputStateManager.startSlowModeCountdown()
            }
        } else {
            activity.chatInputStateManager.stopAllCountdowns()
            binding.chatLoginOverlay.visibility = View.VISIBLE
            binding.chatBannedOverlay.visibility = View.GONE
            binding.quickEmoteRecyclerView.visibility = View.GONE
            binding.loyaltyPointsButton.visibility = View.GONE
            binding.loyaltyStoreButton.visibility = View.GONE
            (binding.chatSettingsButton.layoutParams as? android.view.ViewGroup.MarginLayoutParams)?.apply {
                marginStart = (8 * activity.resources.displayMetrics.density).toInt()
                binding.chatSettingsButton.layoutParams = this
            }
            // Keep container visible so settings button is shown
            binding.chatInputContainer.visibility = View.VISIBLE
            
            if (binding.emotePanelContainer.visibility == View.VISIBLE) {
                binding.emotePanelContainer.visibility = View.GONE
            }
        }
    }
}
