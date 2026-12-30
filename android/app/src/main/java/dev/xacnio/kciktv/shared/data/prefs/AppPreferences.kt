package dev.xacnio.kciktv.shared.data.prefs

import android.content.Context
import android.content.SharedPreferences
import com.google.gson.Gson
import com.google.gson.reflect.TypeToken
import dev.xacnio.kciktv.shared.util.CryptoManager
import dev.xacnio.kciktv.shared.data.prefs.AppPreferences
import dev.xacnio.kciktv.R

class AppPreferences(private val context: Context) {
    private val prefs: SharedPreferences = context.getSharedPreferences("kick_tv_prefs", Context.MODE_PRIVATE)
    private val cryptoManager = CryptoManager()

    // Process-wide (not per-instance) so a write from one activity invalidates every other's cached values,
    // ABSENT sentinel included. Decrypts are costly and the chat loop reads prefs.username every ~200ms.
    private companion object {
        private val decryptCache = java.util.concurrent.ConcurrentHashMap<String, String>()
        private const val ABSENT = "__kick_tv_absent__"
        /** Whether the Rust core has been given the stored session token in this process. */
        @Volatile private var coreTokenSynced = false
    }

    private fun putStringSafe(key: String, value: String?) {
        if (value == null) {
            prefs.edit().remove(key).apply()
            decryptCache[key] = ABSENT
            return
        }
        val encrypted = cryptoManager.encrypt(value)
        prefs.edit().putString(key, encrypted).apply()
        decryptCache[key] = value
    }

    // Plain-text values from old versions are migrated to encrypted on read.
    private fun getStringSafe(key: String, defValue: String?): String? {
        decryptCache[key]?.let { cached ->
            return if (cached === ABSENT) defValue else cached
        }

        val storedValue = prefs.getString(key, null)
        if (storedValue == null) {
            decryptCache[key] = ABSENT
            return defValue
        }

        val resolved = if (storedValue.contains("|||")) {
            cryptoManager.decrypt(storedValue)
        } else {
            putStringSafe(key, storedValue)
            storedValue
        }

        return if (resolved != null) {
            decryptCache[key] = resolved
            resolved
        } else {
            decryptCache[key] = ABSENT
            defValue
        }
    }

    var infoDelay: Int
        get() = prefs.getInt("info_delay", 5)
        set(value) = prefs.edit().putInt("info_delay", value).apply()

    var isFeedContentFullscreen: Boolean
        get() = prefs.getBoolean("feed_content_fullscreen", false)
        set(value) = prefs.edit().putBoolean("feed_content_fullscreen", value).apply()

    var isClipContentFullscreen: Boolean
        get() = prefs.getBoolean("clip_content_fullscreen", false)
        set(value) = prefs.edit().putBoolean("clip_content_fullscreen", value).apply()

    var infoTransparency: Int
        get() = prefs.getInt("info_transparency", 60)
        set(value) = prefs.edit().putInt("info_transparency", value).apply()

    var updateChannel: String
        get() {
            val saved = prefs.getString("update_channel", null)
            if (saved != null) return saved
            
            // Derived from the version name.
            return try {
                val pInfo = context.packageManager.getPackageInfo(context.packageName, 0)
                if (pInfo.versionName.contains("beta", ignoreCase = true)) "beta" else "stable"
            } catch (e: Exception) {
                "stable"
            }
        }
        set(value) = prefs.edit().putString("update_channel", value).apply()

    var language: String
        get() = prefs.getString("language", "system") ?: "system"
        set(value) = prefs.edit().putString("language", value).apply()

    val languageRaw: String
        get() = language

    var themeColor: Int
        get() = androidx.core.content.ContextCompat.getColor(context, dev.xacnio.kciktv.R.color.theme_primary)
        set(@Suppress("UNUSED_PARAMETER") value) { /* No-op, theme is locked */ }

    var blockedCategories: Set<String>
        get() = prefs.getStringSet("blocked_categories", setOf("Pools, Hot Tubs & Beaches")) ?: setOf("Pools, Hot Tubs & Beaches")
        set(value) = prefs.edit().putStringSet("blocked_categories", value).apply()

    var streamLanguages: Set<String>
        get() {
            if (!prefs.contains("stream_languages")) {
                val systemLang = java.util.Locale.getDefault().language
                return setOf(systemLang)
            }
            return prefs.getStringSet("stream_languages", emptySet()) ?: emptySet()
        }
        set(value) = prefs.edit().putStringSet("stream_languages", value).apply()

    fun isCategoryBlocked(categoryName: String?): Boolean {
        if (categoryName == null) return false
        return blockedCategories.contains(categoryName)
    }

    fun toggleCategoryBlock(categoryName: String) {
        val current = blockedCategories.toMutableSet()
        if (current.contains(categoryName)) {
            current.remove(categoryName)
        } else {
            current.add(categoryName)
        }
        blockedCategories = current
    }

    fun addBlockedCategory(categoryName: String) {
        val current = blockedCategories.toMutableSet()
        current.add(categoryName)
        blockedCategories = current
    }

    fun removeBlockedCategory(categoryName: String) {
        val current = blockedCategories.toMutableSet()
        current.remove(categoryName)
        blockedCategories = current
    }

    var appFont: String
        get() = prefs.getString("app_font", "default") ?: "default"
        set(value) = prefs.edit().putString("app_font", value).apply()

    /** Liquid glass (blurred bars and sheets, Android 12+). */
    var glassEffectsEnabled: Boolean
        get() = prefs.getBoolean("glass_effects", true)
        set(value) = prefs.edit().putBoolean("glass_effects", value).apply()

    var animationsEnabled: Boolean
        get() = prefs.getBoolean("animations_enabled", true)
        set(value) = prefs.edit().putBoolean("animations_enabled", value).apply()

    var autoRefreshInterval: Int
        get() = prefs.getInt("auto_refresh_interval", 5)
        set(value) = prefs.edit().putInt("auto_refresh_interval", value).apply()

    var lastListMode: String
        get() = prefs.getString("last_list_mode", "GLOBAL") ?: "GLOBAL"
        set(value) = prefs.edit().putString("last_list_mode", value).apply()

    var zapDelay: Int
        get() = prefs.getInt("zap_delay", 700)
        set(value) = prefs.edit().putInt("zap_delay", value).apply()

    var blerpEnabled: Boolean
        get() = prefs.getBoolean("blerp_enabled", false)
        set(value) = prefs.edit().putBoolean("blerp_enabled", value).apply()

    var globalSortMode: String
        get() = prefs.getString("global_sort_mode", "viewer_count_desc") ?: "viewer_count_desc"
        set(value) = prefs.edit().putString("global_sort_mode", value).apply()
    
    var playerEngine: String
        get() = prefs.getString("player_engine", "amazon_ivs") ?: "amazon_ivs"
        set(value) = prefs.edit().putString("player_engine", value).apply()

    var mobileQualityLimit: String
        get() = prefs.getString("mobile_quality_limit", "none") ?: "none"
        set(value) = prefs.edit().putString("mobile_quality_limit", value).apply()

    var qualityLimit: Int
        get() = prefs.getInt("quality_limit", -1)
        set(value) = prefs.edit().putInt("quality_limit", value).apply()

    var dynamicQualityEnabled: Boolean
        get() = prefs.getBoolean("dynamic_quality_enabled", true)
        set(value) = prefs.edit().putBoolean("dynamic_quality_enabled", value).apply()

    var mobileLayoutMode: String
        get() = prefs.getString("mobile_layout_mode", "list") ?: "list"
        set(value) = prefs.edit().putString("mobile_layout_mode", value).apply()

    var uiMode: String
        get() = prefs.getString("ui_mode", "auto") ?: "auto"
        set(value) = prefs.edit().putString("ui_mode", value).apply()

    var catchUpMode: String
        get() = prefs.getString("catch_up_mode", "low") ?: "low"
        set(value) = prefs.edit().putString("catch_up_mode", value).apply()

    var backgroundAudioEnabled: Boolean
        get() = prefs.getBoolean("background_audio_enabled", true)
        set(value) = prefs.edit().putBoolean("background_audio_enabled", value).apply()

    // Noise Reduction (RNNoise) preset: 0=Off, 1=Low, 2=Medium, 3=High, 4=Voice Focus
    var noiseReductionLevel: Int
        get() = prefs.getInt("noise_reduction_level", 0)
        set(value) = prefs.edit().putInt("noise_reduction_level", value.coerceIn(0, 4)).apply()
        
    // Gains in dB.
    var eqBassGain: Float
        get() = prefs.getFloat("eq_bass_gain", 0f)
        set(value) = prefs.edit().putFloat("eq_bass_gain", value).apply()
        
    var eqLowMidGain: Float
        get() = prefs.getFloat("eq_low_mid_gain", 0f)
        set(value) = prefs.edit().putFloat("eq_low_mid_gain", value).apply()
        
    var eqMidGain: Float
        get() = prefs.getFloat("eq_mid_gain", 0f)
        set(value) = prefs.edit().putFloat("eq_mid_gain", value).apply()
        
    var eqHighMidGain: Float
        get() = prefs.getFloat("eq_high_mid_gain", 0f)
        set(value) = prefs.edit().putFloat("eq_high_mid_gain", value).apply()
        
    var eqTrebleGain: Float
        get() = prefs.getFloat("eq_treble_gain", 0f)
        set(value) = prefs.edit().putFloat("eq_treble_gain", value).apply()
        
    var eqPreAmpGain: Float
        get() = prefs.getFloat("eq_pre_amp_gain", 0f)
        set(value) = prefs.edit().putFloat("eq_pre_amp_gain", value).apply()

    var isVirtualizerEnabled: Boolean
        get() = prefs.getBoolean("is_virtualizer_enabled", false)
        set(value) = prefs.edit().putBoolean("is_virtualizer_enabled", value).apply()

    var virtualizerStrength: Int
        get() = prefs.getInt("virtualizer_strength", 1000)
        set(value) = prefs.edit().putInt("virtualizer_strength", value).apply()

    var reverbPreset: Int
        get() = prefs.getInt("reverb_preset", 0) // 0 = None
        set(value) = prefs.edit().putInt("reverb_preset", value).apply()

    var autoPipEnabled: Boolean
        get() = prefs.getBoolean("auto_pip_enabled", true)
        set(value) = prefs.edit().putBoolean("auto_pip_enabled", value).apply()

    var autoUpdateEnabled: Boolean
        get() = prefs.getBoolean("auto_update_enabled", true)
        set(value) = prefs.edit().putBoolean("auto_update_enabled", value).apply()

    var chatShowTimestamps: Boolean
        get() = prefs.getBoolean("chat_show_timestamps", false)
        set(value) = prefs.edit().putBoolean("chat_show_timestamps", value).apply()

    var chatShowSeconds: Boolean
        get() = prefs.getBoolean("chat_show_seconds", false)
        set(value) = prefs.edit().putBoolean("chat_show_seconds", value).apply()

    // Last daily reward whose reveal animation played, so reopening it the same day skips the animation.
    var lastAnimatedDailyRewardId: String?
        get() = prefs.getString("last_animated_daily_reward_id", null)
        set(value) = prefs.edit().putString("last_animated_daily_reward_id", value).apply()

    /** Splash animation; Home's data is fetched while it plays. */
    var splashEnabled: Boolean
        get() = prefs.getBoolean("splash_enabled", true)
        set(value) = prefs.edit().putBoolean("splash_enabled", value).apply()

    var chatTextSize: Float
        get() = prefs.getFloat("chat_text_size", 14f)
        set(value) = prefs.edit().putFloat("chat_text_size", value).apply()

    var chatEmoteSize: Float
        get() = prefs.getFloat("chat_emote_size", 1.8f)
        set(value) = prefs.edit().putFloat("chat_emote_size", value).apply()

    var chatMessageAnimation: String
        get() = prefs.getString("chat_message_animation", "none") ?: "none"
        set(value) = prefs.edit().putString("chat_message_animation", value).apply()
    
    data class StoredAccount(
        val userId: Long,
        val username: String,
        val profilePic: String?,
        val slug: String?,
        val chatColor: String?,
        val authToken: String,
        val cookies: String?,
        val xsrfToken: String?,
        val userJson: String?,
        val blerpCookies: String?,
        val addedAt: Long = System.currentTimeMillis()
    )

    var activeAccountId: Long
        get() = prefs.getLong("active_account_id", 0L)
        set(value) = prefs.edit().putLong("active_account_id", value).apply()

    private fun getAccountsRaw(): String? = getStringSafe("accounts_json", null)
    private fun putAccountsRaw(json: String?) = putStringSafe("accounts_json", json)

    fun getAccounts(): List<StoredAccount> {
        val raw = getAccountsRaw()
        val list: List<StoredAccount> = if (raw != null) {
            try {
                val type = object : TypeToken<List<StoredAccount>>() {}.type
                gson.fromJson(raw, type) ?: emptyList()
            } catch (e: Exception) { emptyList() }
        } else emptyList()

        // Seed the list from the active auth for users from before multi-account.
        if (list.isEmpty()) {
            val token = getStringSafe("auth_token", null) ?: return emptyList()
            val acc = StoredAccount(
                userId = prefs.getLong("logged_in_user_id", 0L),
                username = getStringSafe("logged_in_username", null) ?: return emptyList(),
                profilePic = getStringSafe("logged_in_profile_pic", null),
                slug = getStringSafe("logged_in_slug", null),
                chatColor = getStringSafe("logged_in_chat_color", null),
                authToken = token,
                cookies = getStringSafe("saved_cookies", null),
                xsrfToken = getStringSafe("xsrf_token", null),
                userJson = getStringSafe("user_json", null),
                blerpCookies = getStringSafe("saved_blerp_cookies", null)
            )
            val migrated = listOf(acc)
            putAccountsRaw(gson.toJson(migrated))
            prefs.edit().putLong("active_account_id", acc.userId).apply()
            return migrated
        }
        return list
    }

    fun commitActiveAccountToList() {
        val token = getStringSafe("auth_token", null) ?: return
        val acc = StoredAccount(
            userId = prefs.getLong("logged_in_user_id", 0L),
            username = getStringSafe("logged_in_username", null) ?: return,
            profilePic = getStringSafe("logged_in_profile_pic", null),
            slug = getStringSafe("logged_in_slug", null),
            chatColor = getStringSafe("logged_in_chat_color", null),
            authToken = token,
            cookies = getStringSafe("saved_cookies", null),
            xsrfToken = getStringSafe("xsrf_token", null),
            userJson = getStringSafe("user_json", null),
            blerpCookies = getStringSafe("saved_blerp_cookies", null)
        )
        val current = try {
            val raw = getAccountsRaw()
            if (raw != null) {
                val type = object : TypeToken<List<StoredAccount>>() {}.type
                (gson.fromJson<List<StoredAccount>>(raw, type) ?: emptyList()).toMutableList()
            } else mutableListOf()
        } catch (e: Exception) { mutableListOf() }

        val idx = current.indexOfFirst { it.userId == acc.userId }
        if (idx >= 0) current[idx] = acc else current.add(0, acc)
        putAccountsRaw(gson.toJson(current))
        prefs.edit().putLong("active_account_id", acc.userId).apply()
    }

    fun applyAccount(acc: StoredAccount) {
        saveAuth(acc.authToken, acc.username, acc.profilePic, acc.userId, acc.slug, acc.chatColor)
        putStringSafe("saved_cookies", acc.cookies)
        putStringSafe("xsrf_token", acc.xsrfToken)
        putStringSafe("user_json", acc.userJson)
        putStringSafe("saved_blerp_cookies", acc.blerpCookies)
        prefs.edit().putLong("active_account_id", acc.userId).apply()
    }

    fun removeAccount(userId: Long) {
        val current = getAccounts().toMutableList()
        current.removeAll { it.userId == userId }
        putAccountsRaw(if (current.isEmpty()) null else gson.toJson(current))
    }

    var authToken: String?
        get() = getStringSafe("auth_token", null).also {
            if (!coreTokenSynced) {
                coreTokenSynced = true
                dev.xacnio.kciktv.shared.data.api.RustCore.setToken(it)
            }
        }
        set(value) {
            putStringSafe("auth_token", value)
            coreTokenSynced = true
            dev.xacnio.kciktv.shared.data.api.RustCore.setToken(value)
        }
    
    var username: String?
        get() = getStringSafe("logged_in_username", null)
        set(value) = putStringSafe("logged_in_username", value)
    
    var profilePic: String?
        get() = getStringSafe("logged_in_profile_pic", null)
        set(value) = putStringSafe("logged_in_profile_pic", value)

    var userId: Long
        get() = prefs.getLong("logged_in_user_id", 0L)
        set(value) = prefs.edit().putLong("logged_in_user_id", value).apply()
    
    val isLoggedIn: Boolean
        get() = authToken != null
    
    var userSlug: String?
        get() = getStringSafe("logged_in_slug", null)
        set(value) = putStringSafe("logged_in_slug", value)

    var chatColor: String?
        get() = getStringSafe("logged_in_chat_color", null)
        set(value) = putStringSafe("logged_in_chat_color", value)

    fun saveAuth(token: String, user: String, pic: String?, id: Long? = null, slug: String? = null, color: String? = null) {
        putStringSafe("auth_token", token)
        putStringSafe("logged_in_username", user)
        putStringSafe("logged_in_profile_pic", pic)
        prefs.edit().putLong("logged_in_user_id", id ?: 0L).apply()
        putStringSafe("logged_in_slug", slug)
        putStringSafe("logged_in_chat_color", color)
        dev.xacnio.kciktv.shared.chats.ChatsHub.onSessionChanged()
        dev.xacnio.kciktv.shared.messenger.SecureMessaging.onSessionChanged(context)
    }
    
    fun clearAuth() {
        prefs.edit()
            .remove("auth_token")
            .remove("logged_in_username")
            .remove("logged_in_profile_pic")
            .remove("logged_in_user_id")
            .remove("logged_in_chat_color")
            .remove("saved_cookies")
            .remove("xsrf_token")
            .remove("user_json")
            .apply()
        // Invalidate decrypted cache entries that bypass putStringSafe.
        listOf(
            "auth_token", "logged_in_username", "logged_in_profile_pic",
            "logged_in_chat_color", "saved_cookies", "xsrf_token", "user_json",
            "logged_in_slug"
        ).forEach { decryptCache[it] = ABSENT }
        dev.xacnio.kciktv.shared.chats.ChatsHub.onSessionChanged()
        dev.xacnio.kciktv.shared.messenger.SecureMessaging.onSessionChanged(context)
    }
    
    var xsrfToken: String?
        get() = getStringSafe("xsrf_token", null)
        set(value) = putStringSafe("xsrf_token", value)

    var userJson: String?
        get() = getStringSafe("user_json", null)
        set(value) = putStringSafe("user_json", value)

    // Alias of savedCookies.
    var cookies: String?
        get() = savedCookies
        set(value) { savedCookies = value }
    
    /** CookieManager cookie strings joined by "|:|". */
    var savedCookies: String?
        get() = getStringSafe("saved_cookies", null)
        set(value) = putStringSafe("saved_cookies", value)
        
    var savedBlerpCookies: String?
        get() = getStringSafe("saved_blerp_cookies", null)
        set(value) = putStringSafe("saved_blerp_cookies", value)
    
    fun getSessionTokenFromCookies(): String? {
        val cookies = savedCookies ?: return null
        val cookieList = cookies.split("|:|")
        for (cookie in cookieList) {
            if (cookie.contains("session_token=")) {
                val parts = cookie.split(";")
                for (part in parts) {
                    val trimmed = part.trim()
                    if (trimmed.startsWith("session_token=")) {
                        return trimmed.substring("session_token=".length)
                    }
                }
            }
        }
        return null
    }
    
    /** [domain] is unused; everything goes into [savedCookies]. */
    fun appendCookies(@Suppress("UNUSED_PARAMETER") domain: String, cookieString: String?) {
        if (cookieString.isNullOrEmpty()) return
        val current = savedCookies ?: ""
        val newCookies = if (current.isEmpty()) cookieString else "$current|:|$cookieString"
        savedCookies = newCookies
    }

    var lastKnownLiveChannelIds: Set<String>
        get() = prefs.getStringSet("last_known_live_channels", emptySet()) ?: emptySet()
        set(value) = prefs.edit().putStringSet("last_known_live_channels", value).apply()

    var modEmoteChannelSlugs: Set<String>
        get() = prefs.getStringSet("mod_emote_channels", emptySet()) ?: emptySet()
        set(value) = prefs.edit().putStringSet("mod_emote_channels", value).apply()

    var recentEmoteIds: String?
        get() = prefs.getString("recent_emote_ids", null)
        set(value) = prefs.edit().putString("recent_emote_ids", value).apply()

    var lastWatchedChannelSlug: String?
        get() = prefs.getString("last_watched_channel_slug", null)
        set(value) = prefs.edit().putString("last_watched_channel_slug", value).apply()

    // Comma-separated slugs, most recent first.
    private var recentWatchedSlugsRaw: String?
        get() = prefs.getString("recent_watched_slugs", null)
        set(value) = prefs.edit().putString("recent_watched_slugs", value).apply()

    fun getRecentWatchedSlugs(): List<String> =
        recentWatchedSlugsRaw?.split(",")?.filter { it.isNotBlank() } ?: emptyList()

    fun saveRecentWatchedSlug(slug: String) {
        val current = getRecentWatchedSlugs().toMutableList()
        current.remove(slug)
        current.add(0, slug)
        recentWatchedSlugsRaw = current.take(30).joinToString(",")
    }

    var highlightOwnMessages: Boolean
        get() = prefs.getBoolean("highlight_own_messages", true)
        set(value) = prefs.edit().putBoolean("highlight_own_messages", value).apply()

    var highlightMentions: Boolean
        get() = prefs.getBoolean("highlight_mentions", true)
        set(value) = prefs.edit().putBoolean("highlight_mentions", value).apply()

    var highlightMods: Boolean
        get() = prefs.getBoolean("highlight_mods", true)
        set(value) = prefs.edit().putBoolean("highlight_mods", value).apply()

    var highlightVips: Boolean
        get() = prefs.getBoolean("highlight_vips", true)
        set(value) = prefs.edit().putBoolean("highlight_vips", value).apply()

    var highlightOg: Boolean
        get() = prefs.getBoolean("highlight_og", true)
        set(value) = prefs.edit().putBoolean("highlight_og", value).apply()

    var chatUseNameColorForHighlight: Boolean
        get() = prefs.getBoolean("chat_use_name_color_for_highlight", false)
        set(value) = prefs.edit().putBoolean("chat_use_name_color_for_highlight", value).apply()

    var chatRandomizeNameColorOnSend: Boolean
        get() = prefs.getBoolean("chat_randomize_name_color_on_send", false)
        set(value) = prefs.edit().putBoolean("chat_randomize_name_color_on_send", value).apply()

    // Translucent fill in the highlight colour instead of just a border.
    var highlightFillBackground: Boolean
        get() = prefs.getBoolean("highlight_fill_background", false)
        set(value) = prefs.edit().putBoolean("highlight_fill_background", value).apply()

    var vibrateOnMentions: Boolean
        get() = prefs.getBoolean("vibrate_on_mentions", true)
        set(value) = prefs.edit().putBoolean("vibrate_on_mentions", value).apply()

    var soundOnMentions: Boolean
        get() = prefs.getBoolean("sound_on_mentions", false)
        set(value) = prefs.edit().putBoolean("sound_on_mentions", value).apply()

    // Only while not watching in the foreground (screen locked, PiP or background audio).
    var notifyOnMentions: Boolean
        get() = prefs.getBoolean("notify_on_mentions", false)
        set(value) = prefs.edit().putBoolean("notify_on_mentions", value).apply()

    // Also match the bare username (no @), fuzzily: word boundaries, underscore as space or nothing.
    var nickDetectionEnabled: Boolean
        get() = prefs.getBoolean("nick_detection_enabled", false)
        set(value) = prefs.edit().putBoolean("nick_detection_enabled", value).apply()

    var showPinnedGifts: Boolean
        get() = prefs.getBoolean("show_pinned_gifts", true)
        set(value) = prefs.edit().putBoolean("show_pinned_gifts", value).apply()

    /** The big transitions are skipped (phones that stutter on them). */
    var reduceAnimations: Boolean
        get() = prefs.getBoolean("reduce_animations", false)
        set(value) = prefs.edit().putBoolean("reduce_animations", value).apply()

    /** End-to-end encrypted messages turned on (this user's keys published on the relays). */
    var secureMessagingEnabled: Boolean
        get() = prefs.getBoolean("secure_messaging_enabled", false)
        set(value) = prefs.edit().putBoolean("secure_messaging_enabled", value).apply()

    /** Asked to prove the Kick account, the app writes a one-time line in the user's own channel chat (then deletes it). */
    var secureAutoKickProof: Boolean
        get() = prefs.getBoolean("secure_auto_kick_proof", true)
        set(value) = prefs.edit().putBoolean("secure_auto_kick_proof", value).apply()

    /** The key the encrypted messages' store is sealed under (Base64, itself kept encrypted). */
    var secureMessagingKey: String?
        get() = getStringSafe("secure_messaging_key", null)
        set(value) = putStringSafe("secure_messaging_key", value)

    /** UnifiedPush: the registration's secret token (every push event must carry it). */
    var securePushToken: String?
        get() = getStringSafe("secure_push_token", null)
        set(value) = putStringSafe("secure_push_token", value)

    /** UnifiedPush: the push app (package) registered with. */
    var securePushDistributor: String?
        get() = prefs.getString("secure_push_distributor", null)
        set(value) = prefs.edit().apply { if (value == null) remove("secure_push_distributor") else putString("secure_push_distributor", value) }.apply()

    /** The chat's input folds into a small button after a while untouched (the chat fills the room). */
    var chatAutoFoldInput: Boolean
        get() = prefs.getBoolean("chat_auto_fold_input", true)
        set(value) = prefs.edit().putBoolean("chat_auto_fold_input", value).apply()

    /** Chats and notifications keep running while the app is closed (a foreground service). */
    var backgroundChats: Boolean
        get() = prefs.getBoolean("background_chats", false)
        set(value) = prefs.edit().putBoolean("background_chats", value).apply()

    /** A followed channel with its bell on going live shows a notification. */
    var notifyGoLive: Boolean
        get() = prefs.getBoolean("notify_go_live", false)
        set(value) = prefs.edit().putBoolean("notify_go_live", value).apply()

    /** The channel's top gifters as small chips above the chat. */
    var showChatLeaderboard: Boolean
        get() = prefs.getBoolean("show_chat_leaderboard", true)
        set(value) = prefs.edit().putBoolean("show_chat_leaderboard", value).apply()

    var emoteComboEnabled: Boolean
        get() = prefs.getBoolean("emote_combo_enabled", false)
        set(value) = prefs.edit().putBoolean("emote_combo_enabled", value).apply()

    var floatingEmotesEnabled: Boolean
        get() = prefs.getBoolean("floating_emotes_enabled", false)
        set(value) = prefs.edit().putBoolean("floating_emotes_enabled", value).apply()

    var lowBatteryModeEnabled: Boolean
        get() = prefs.getBoolean("low_battery_mode_enabled", false)
        set(value) = prefs.edit().putBoolean("low_battery_mode_enabled", value).apply()

    var chatEmotesAnimated: Boolean
        get() = prefs.getBoolean("chat_emotes_animated", true)
        set(value) = prefs.edit().putBoolean("chat_emotes_animated", value).apply()

    // 15, 30 or 60 fps.
    var chatEmoteFps: Int
        get() = prefs.getInt("chat_emote_fps", 30)
        set(value) = prefs.edit().putInt("chat_emote_fps", value).apply()

    // A ChatterGrouping name.
    var activeChattersGrouping: String
        get() = prefs.getString("active_chatters_grouping", "ROLE") ?: "ROLE"
        set(value) = prefs.edit().putString("active_chatters_grouping", value).apply()

    // A ChatterSort name.
    var activeChattersSort: String
        get() = prefs.getString("active_chatters_sort", "MESSAGES") ?: "MESSAGES"
        set(value) = prefs.edit().putString("active_chatters_sort", value).apply()

    var activeChattersSortDescending: Boolean
        get() = prefs.getBoolean("active_chatters_sort_desc", true)
        set(value) = prefs.edit().putBoolean("active_chatters_sort_desc", value).apply()

    var subscriberBadgesAnimated: Boolean
        get() = prefs.getBoolean("subscriber_badges_animated", true)
        set(value) = prefs.edit().putBoolean("subscriber_badges_animated", value).apply()

    var quickPanelEmotesAnimated: Boolean
        get() = prefs.getBoolean("quick_panel_emotes_animated", true)
        set(value) = prefs.edit().putBoolean("quick_panel_emotes_animated", value).apply()

    // Battery-saver effects below only apply while lowBatteryModeEnabled is on.
    var batterySaverLimitQuality: Boolean
        get() = prefs.getBoolean("battery_saver_limit_quality", true)
        set(value) = prefs.edit().putBoolean("battery_saver_limit_quality", value).apply()

    var batterySaverSlowTimers: Boolean
        get() = prefs.getBoolean("battery_saver_slow_timers", true)
        set(value) = prefs.edit().putBoolean("battery_saver_slow_timers", value).apply()

    var batterySaverDisableShimmer: Boolean
        get() = prefs.getBoolean("battery_saver_disable_shimmer", true)
        set(value) = prefs.edit().putBoolean("battery_saver_disable_shimmer", value).apply()

    var batterySaverPauseChatInPip: Boolean
        get() = prefs.getBoolean("battery_saver_pause_chat_pip", true)
        set(value) = prefs.edit().putBoolean("battery_saver_pause_chat_pip", value).apply()

    var mockModeEnabled: Boolean
        get() = prefs.getBoolean("mock_mode_enabled", false)
        set(value) = prefs.edit().putBoolean("mock_mode_enabled", value).apply()

    var lastSeenWhatsNewVersion: String
        get() = prefs.getString("last_seen_whats_new_version", "") ?: ""
        set(value) = prefs.edit().putString("last_seen_whats_new_version", value).apply()

    var analyticsEnabled: Boolean
        get() = prefs.getBoolean("analytics_enabled", true)
        set(value) = prefs.edit().putBoolean("analytics_enabled", value).apply()

    /** The one-time "usage stats are on" notice was shown. */
    var analyticsNoticeShown: Boolean
        get() = prefs.getBoolean("analytics_notice_shown", false)
        set(value) = prefs.edit().putBoolean("analytics_notice_shown", value).apply()

    var chatRefreshRate: Long
        // ms
        get() = prefs.getLong("chat_refresh_rate", 1500L)
        set(value) = prefs.edit().putLong("chat_refresh_rate", value).apply()

    var recentCategoriesRaw: String?
        get() = prefs.getString("recent_categories", null)
        set(value) = prefs.edit().putString("recent_categories", value).apply()

    fun getRecentCategories(): List<String> {
        val raw = recentCategoriesRaw ?: return emptyList()
        return raw.split(",").filter { it.isNotBlank() }
    }

    fun addRecentCategory(categoryName: String) {
        val current = getRecentCategories().toMutableList()
        current.remove(categoryName)
        current.add(0, categoryName)
        
        val limited = if (current.size > 10) current.take(10) else current
        recentCategoriesRaw = limited.joinToString(",")
    }

    var searchHistoryRaw: String?
        get() = prefs.getString("search_history", null)
        set(value) = prefs.edit().putString("search_history", value).apply()

    fun getSearchHistory(): List<String> {
        val raw = searchHistoryRaw ?: return emptyList()
        return raw.split("|||").filter { it.isNotBlank() }
    }

    fun addSearchHistory(query: String) {
        if (query.isBlank()) return
        val current = getSearchHistory().toMutableList()
        current.remove(query)
        current.add(0, query)
        val limited = if (current.size > 15) current.take(15) else current
        searchHistoryRaw = limited.joinToString("|||")
    }

    fun clearSearchHistory() {
        searchHistoryRaw = null
    }

    private val gson = Gson()

    data class HistoryEntry(
        val type: String, // "query", "channel", "category"
        val query: String? = null,
        val channelItem: dev.xacnio.kciktv.shared.data.model.SearchResultItem.ChannelResult? = null,
        val categoryItem: dev.xacnio.kciktv.shared.data.model.SearchResultItem.CategoryResult? = null,
        val timestamp: Long = System.currentTimeMillis()
    )

    fun getSearchHistoryItems(): List<HistoryEntry> {
        val raw = searchHistoryRaw ?: return emptyList()
        return try {
            val type = object : TypeToken<List<HistoryEntry>>() {}.type
            gson.fromJson(raw, type)
        } catch (e: Exception) {
            emptyList()
        }
    }

    fun removeSearchHistoryEntry(entry: HistoryEntry) {
        val kept = getSearchHistoryItems().filterNot {
            it.type == entry.type && when (entry.type) {
                "query" -> it.query == entry.query
                "channel" -> it.channelItem?.slug == entry.channelItem?.slug
                "category" -> it.categoryItem?.slug == entry.categoryItem?.slug
                else -> it.timestamp == entry.timestamp
            }
        }
        searchHistoryRaw = gson.toJson(kept)
    }

    fun addSearchHistoryEntry(entry: HistoryEntry) {
        val current = getSearchHistoryItems().toMutableList()
        
        current.removeAll { 
            when (entry.type) {
                "query" -> it.type == "query" && it.query == entry.query
                "channel" -> it.type == "channel" && it.channelItem?.slug == entry.channelItem?.slug
                "category" -> it.type == "category" && it.categoryItem?.slug == entry.categoryItem?.slug
                else -> false
            }
        }
        
        current.add(0, entry)
        val limited = if (current.size > 20) current.take(20) else current
        searchHistoryRaw = gson.toJson(limited)
    }
    fun getChannelRecentEmoteIds(channelId: Long): String? {
        return prefs.getString("recent_emote_ids_$channelId", null)
    }

    fun setChannelRecentEmoteIds(channelId: Long, value: String) {
        prefs.edit().putString("recent_emote_ids_$channelId", value).apply()
    }

    fun getAcceptedRuleHash(slug: String): String? {
        return prefs.getString("chat_rules_accepted_$slug", null)
    }

    fun setAcceptedRuleHash(slug: String, hash: String) {
        prefs.edit().putString("chat_rules_accepted_$slug", hash).apply()
    }

    data class VodWatchState(
        val videoId: String,
        val videoTitle: String?,
        val thumbnailUrl: String?,
        val duration: Long,
        val watchedDuration: Long,
        val sourceUrl: String?,
        val channelName: String?,
        val channelSlug: String?,
        val profilePic: String?,
        val categoryName: String? = null,
        val categorySlug: String? = null,
        val channelId: String? = null,
        val lastWatchedTimestamp: Long = System.currentTimeMillis()
    )

    var vodWatchHistoryRaw: String?
        get() = prefs.getString("vod_watch_history", null)
        set(value) = prefs.edit().putString("vod_watch_history", value).apply()

    fun getVodWatchHistory(): List<VodWatchState> {
        val raw = vodWatchHistoryRaw ?: return emptyList()
        return try {
            val type = object : TypeToken<List<VodWatchState>>() {}.type
            gson.fromJson(raw, type)
        } catch (e: Exception) {
            emptyList()
        }
    }

    fun saveVodProgress(state: VodWatchState) {
        val current = getVodWatchHistory().toMutableList()
        
        current.removeAll { it.videoId == state.videoId }
        
        current.add(0, state)
        
        // Same cap as the core (and the desktop app).
        val keep = uniffi.kciktv_mobile.vodKeep().toInt()
        val limited = if (current.size > keep) current.take(keep) else current
        
        vodWatchHistoryRaw = gson.toJson(limited)
    }

    fun getVodProgress(videoId: String): VodWatchState? {
        return getVodWatchHistory().find { it.videoId == videoId }
    }

    fun clearVodWatchHistory() {
        prefs.edit().remove("vod_watch_history").apply()
    }

    fun removeVodProgress(videoId: String) {
        val current = getVodWatchHistory().toMutableList()
        val removed = current.removeAll { it.videoId == videoId }
        if (removed) {
            vodWatchHistoryRaw = gson.toJson(current)
        }
    }

    private val defaultTrustedDomains: Set<String>
        get() = dev.xacnio.kciktv.shared.util.Constants.Urls.TRUSTED_DOMAINS.toSet()

    var trustedDomains: Set<String>
        get() {
            val stored = prefs.getStringSet("trusted_domains", null)
            return stored ?: defaultTrustedDomains
        }
        set(value) = prefs.edit().putStringSet("trusted_domains", value).apply()

    fun addTrustedDomain(domain: String) {
        val current = trustedDomains.toMutableSet()
        current.add(domain.lowercase().trim())
        trustedDomains = current
    }

    fun removeTrustedDomain(domain: String) {
        val current = trustedDomains.toMutableSet()
        current.remove(domain.lowercase().trim())
        trustedDomains = current
    }

    fun resetTrustedDomains() {
        prefs.edit().remove("trusted_domains").apply()
    }

    // Proxy applies only to kick.com, web.kick.com and search.kick.com traffic.

    var proxyEnabled: Boolean
        get() = prefs.getBoolean("proxy_enabled", false)
        set(value) = prefs.edit().putBoolean("proxy_enabled", value).apply()

    /** "http" or "socks5" */
    var proxyType: String
        get() = prefs.getString("proxy_type", "socks5") ?: "socks5"
        set(value) = prefs.edit().putString("proxy_type", value).apply()

    /** "critical" (default) proxies only Kick's geo-blockable channel/video endpoints; "all" proxies every Kick API call. */
    var proxyScope: String
        get() = prefs.getString("proxy_scope", "critical") ?: "critical"
        set(value) = prefs.edit().putString("proxy_scope", value).apply()

    var proxyHost: String
        get() = prefs.getString("proxy_host", "") ?: ""
        set(value) = prefs.edit().putString("proxy_host", value).apply()

    var proxyPort: Int
        get() = prefs.getInt("proxy_port", 0)
        set(value) = prefs.edit().putInt("proxy_port", value).apply()

    var proxyUsername: String?
        get() = getStringSafe("proxy_username", null)
        set(value) = putStringSafe("proxy_username", value)

    var proxyPassword: String?
        get() = getStringSafe("proxy_password", null)
        set(value) = putStringSafe("proxy_password", value)

    /** The WireGuard `.conf` text, encrypted (it holds a private key). */
    var wireGuardConf: String?
        get() = getStringSafe("wireguard_conf", null)
        set(value) = putStringSafe("wireguard_conf", value)

    /** The `.conf`'s file name, for the settings row. */
    var wireGuardName: String?
        get() = prefs.getString("wireguard_name", null)
        set(value) = prefs.edit().putString("wireguard_name", value).apply()
}
