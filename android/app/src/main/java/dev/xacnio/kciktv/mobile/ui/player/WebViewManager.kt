package dev.xacnio.kciktv.mobile.ui.player

import android.annotation.SuppressLint
import android.util.Log
import android.view.View
import android.widget.Toast
import androidx.lifecycle.lifecycleScope
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.shared.data.prefs.AppPreferences
import kotlinx.coroutines.launch
import okhttp3.MediaType.Companion.toMediaTypeOrNull
import okhttp3.RequestBody.Companion.toRequestBody

/** Runs authenticated Kick calls through a hidden WebView loaded once, where KPSDK signs fetch() and an
 *  injected window.AppBridge exposes follow, chat history, viewer token and clip calls. */
class WebViewManager(
    private val activity: MobilePlayerActivity,
    private val prefs: AppPreferences
) {

    private companion object {
        const val TAG = "WebViewManager"
        const val USER_AGENT = "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Mobile Safari/537.36 OPR/94.0.0.0"
        const val CLIENT_TOKEN = "e1393935a959b4020a4491574f6490129f678acdaa92760471263db43487f823"
        // KPSDK only hooks fetch() for /api/v2/* on a real page; GET /mobile/token gave a stub page where
        // requests went out with x-kpsdk-ct=null and got 429. LoginActivity uses the homepage too.
        const val KICK_TOKEN_URL = "https://kick.com/"
        const val KPSDK_POLL_INTERVAL_MS = 100L
        const val KPSDK_MAX_WAIT_MS = 5000L
        const val KPSDK_MIN_WAIT_MS = 300L
        const val DEEP_SUSPEND_DELAY_MS = 2 * 60 * 1000L
    }

    private var historyCallback: ((Result<String>) -> Unit)? = null
    private var viewerTokenCallback: ((String) -> Unit)? = null
    private var followResultCallback: ((String) -> Unit)? = null
    private var clipCreateCallback: ((Result<String>) -> Unit)? = null
    private var clipFinalizeCallback: ((Result<String>) -> Unit)? = null

    // Requests the Rust core resends after a Kasada challenge (see [relayForCore]), by id.
    private val relayWaiting = java.util.concurrent.ConcurrentHashMap<Long, kotlinx.coroutines.CompletableDeferred<String?>>()
    private val relayIds = java.util.concurrent.atomic.AtomicLong()

    private val cookieManager: android.webkit.CookieManager by lazy {
        android.webkit.CookieManager.getInstance()
    }

    @Volatile
    private var isAuthWebViewReady = false
    private var isBridgeInjected = false
    private var isAuthWebViewSuspended = false

    // Deep suspend = about:blank loaded.
    private var isDeepSuspended = false

    private val deepSuspendHandler = android.os.Handler(android.os.Looper.getMainLooper())
    private val deepSuspendRunnable = Runnable { deepSuspendAuthWebView() }

    /** Light suspend now (onPause stops JS/layout/rendering), deep suspend after 2 min (about:blank, ~50MB freed). */
    private fun suspendAuthWebView() {
        if (isAuthWebViewSuspended && !isDeepSuspended) {
            // Already light-suspended; deep suspend is already scheduled.
            return
        }
        if (isDeepSuspended) return
        try {
            activity.binding.authWebView.onPause()
            isAuthWebViewSuspended = true
            Log.d(TAG, "authWebView light-suspended (onPause)")
            deepSuspendHandler.removeCallbacks(deepSuspendRunnable)
            deepSuspendHandler.postDelayed(deepSuspendRunnable, DEEP_SUSPEND_DELAY_MS)
        } catch (e: Exception) {
            Log.w(TAG, "Failed to suspend authWebView", e)
        }
    }

    /**
     * KPSDK fingerprints the page once at load; after login or logout it keeps signing with the old
     * fingerprint and kick.com answers 429. Call on every login state change to force a fresh page.
     */
    fun resetForAuthStateChange() {
        deepSuspendHandler.removeCallbacks(deepSuspendRunnable)
        try {
            val webView = activity.binding.authWebView
            // Resume first so loadUrl progresses if light-suspended.
            if (isAuthWebViewSuspended && !isDeepSuspended) {
                try { webView.onResume() } catch (_: Exception) {}
            }
            webView.loadUrl("about:blank")
            isDeepSuspended = true
            isAuthWebViewSuspended = true
            isBridgeInjected = false
            isAuthWebViewReady = false
            Log.d(TAG, "authWebView reset for auth state change — KPSDK will re-init on next use")
        } catch (e: Exception) {
            Log.w(TAG, "Failed to reset authWebView for auth change", e)
        }
    }

    /** Loads about:blank to free DOM, JS heap and GPU textures (~50MB); KPSDK and the bridge re-init on next use. */
    private fun deepSuspendAuthWebView() {
        if (isDeepSuspended) return
        try {
            val webView = activity.binding.authWebView
            webView.loadUrl("about:blank")
            isDeepSuspended = true
            isBridgeInjected = false
            isAuthWebViewReady = false
            Log.d(TAG, "authWebView deep-suspended (about:blank) — ~50MB freed")
        } catch (e: Exception) {
            Log.w(TAG, "Failed to deep suspend authWebView", e)
        }
    }

    /** Runs [onReady] once the WebView is resumed with KPSDK and the bridge, reloading it if deep-suspended. */
    private fun ensureAuthWebViewReady(onReady: () -> Unit) {
        deepSuspendHandler.removeCallbacks(deepSuspendRunnable)

        if (isDeepSuspended) {
            Log.d(TAG, "Waking from deep suspend — reloading WebView")
            isDeepSuspended = false
            isAuthWebViewSuspended = false
            isAuthWebViewReady = false
            isBridgeInjected = false

            val webView = activity.binding.authWebView
            webView.onResume()
            restoreSavedCookies()

            var pageFinishedHandled = false
            webView.webViewClient = object : android.webkit.WebViewClient() {
                override fun shouldInterceptRequest(
                    view: android.webkit.WebView?,
                    request: android.webkit.WebResourceRequest?
                ): android.webkit.WebResourceResponse? = interceptFollowRequest(request)

                override fun onPageFinished(view: android.webkit.WebView?, url: String?) {
                    super.onPageFinished(view, url)
                    if (pageFinishedHandled) return
                    pageFinishedHandled = true
                    Log.d(TAG, "WebView reloaded after deep suspend: $url")

                    pollKpsdkAndExecute(view) {
                        try {
                            view?.evaluateJavascript(bridgeScript, null)
                            isBridgeInjected = true
                            isAuthWebViewReady = true
                            Log.d(TAG, "AppBridge re-injected after deep suspend")
                        } catch (e: Exception) {
                            Log.e(TAG, "Failed to re-inject bridge", e)
                            isAuthWebViewReady = true
                        }
                        cookieManager.flush()
                        onReady()
                    }
                }
            }
            webView.loadUrl(KICK_TOKEN_URL)
            return
        }

        val webView = activity.binding.authWebView
        if (webView.visibility != View.VISIBLE) {
            webView.visibility = View.VISIBLE
            webView.alpha = 0.01f
        }

        if (isAuthWebViewSuspended) {
            try {
                webView.onResume()
                restoreSavedCookies()
                isAuthWebViewSuspended = false
                Log.d(TAG, "authWebView resumed from light suspend")
                
                // Give the JS engine a moment to wake before evaluateJavascript.
                webView.postDelayed({ onReady() }, 200)
                return
            } catch (e: Exception) {
                Log.w(TAG, "Failed to resume authWebView", e)
            }
        }

        onReady()
    }

    /** Injected after KPSDK loads; its fetch() calls get the anti-bot headers (x-kpsdk-*) from KPSDK. */
    private val bridgeScript = """
        window.AppBridge = {
            followChannel: function(slug, method, token) {
                var headers = {
                    'Content-Type': 'application/json',
                    'Authorization': 'Bearer ' + token,
                    'Accept': 'application/json'
                };
                var cookies = document.cookie.split(';');
                for (var i = 0; i < cookies.length; i++) {
                    var c = cookies[i].trim();
                    if (c.startsWith('XSRF-TOKEN=')) {
                        headers['X-XSRF-TOKEN'] = decodeURIComponent(c.substring(11));
                        break;
                    }
                }
                fetch('https://kick.com/api/v2/channels/' + slug + '/follow', {
                    method: method,
                    headers: headers,
                    credentials: 'include',
                    body: method === 'POST' ? '{}' : null
                })
                .then(function(r) {
                    return r.text().then(function(t) {
                        return { ok: r.ok, code: r.status, body: t };
                    });
                })
                .then(function(res) { AndroidBridge.onFollowResult(JSON.stringify(res)); })
                .catch(function(e) { AndroidBridge.onFollowResult(JSON.stringify({ok: false, code: 0, body: e.toString()})); });
            },

            fetchToken: function(authToken, clientToken, requestId) {
                fetch('https://websockets.kick.com/viewer/v1/token', {
                    method: 'GET',
                    headers: {
                        'Authorization': 'Bearer ' + authToken,
                        'Accept': 'application/json',
                        'Origin': 'https://kick.com',
                        'Referer': 'https://kick.com/',
                        'x-client-token': clientToken,
                        'x-request-id': requestId
                    }
                })
                .then(function(r) { return r.json(); })
                .then(function(d) { AndroidToken.processToken(JSON.stringify(d)); })
                .catch(function(e) { AndroidToken.processToken(JSON.stringify({error: e.toString()})); });
            },

            fetchHistory: function(url, token) {
                fetch(url, {
                    method: 'GET',
                    headers: {
                        'Authorization': 'Bearer ' + token,
                        'Accept': 'application/json',
                        'X-Requested-With': 'XMLHttpRequest',
                        'Cache-Control': 'no-cache'
                    }
                })
                .then(function(r) {
                    if (!r.ok) throw new Error(r.status);
                    return r.text();
                })
                .then(function(t) { Android.onHistorySuccess(t); })
                .catch(function(e) { Android.onHistoryError(e.toString()); });
            },

            createClip: function(url, body, token) {
                var headers = {
                    'Content-Type': 'application/json',
                    'Authorization': 'Bearer ' + token,
                    'Accept': 'application/json'
                };
                var cookies = document.cookie.split(';');
                for (var i = 0; i < cookies.length; i++) {
                    var c = cookies[i].trim();
                    if (c.startsWith('XSRF-TOKEN=')) {
                        headers['X-XSRF-TOKEN'] = decodeURIComponent(c.substring(11));
                        break;
                    }
                }
                if (url.indexOf('web.kick.com') !== -1) headers['x-app-platform'] = 'web';
                fetch(url, {
                    method: 'POST',
                    headers: headers,
                    body: body
                })
                .then(function(r) {
                    return r.text().then(function(t) {
                        return { ok: r.ok, code: r.status, body: t };
                    });
                })
                .then(function(res) { AndroidBridge.onClipCreateResult(JSON.stringify(res)); })
                .catch(function(e) { AndroidBridge.onClipCreateResult(JSON.stringify({ok: false, code: 0, body: e.toString()})); });
            },

            relay: function(id, method, url, headersJson, body) {
                var headers = {};
                var given = JSON.parse(headersJson || '{}');
                // What the browser sets itself (or refuses to have set) stays its own.
                var own = ['host', 'content-length', 'user-agent', 'cookie', 'accept-encoding', 'connection', 'origin', 'referer'];
                for (var name in given) {
                    if (own.indexOf(name.toLowerCase()) === -1) headers[name] = given[name];
                }
                var cookies = document.cookie.split(';');
                for (var i = 0; i < cookies.length; i++) {
                    var c = cookies[i].trim();
                    if (c.startsWith('XSRF-TOKEN=')) {
                        headers['X-XSRF-TOKEN'] = decodeURIComponent(c.substring(11));
                        break;
                    }
                }
                var init = { method: method, headers: headers };
                if (body !== null && body !== undefined && method !== 'GET' && method !== 'HEAD') init.body = body;
                fetch(url, init)
                .then(function(r) {
                    var out = {};
                    r.headers.forEach(function(value, name) { out[name] = value; });
                    return r.text().then(function(t) { return { status: r.status, headers: out, body: t }; });
                })
                .then(function(res) { AndroidBridge.onRelayResult(String(id), JSON.stringify(res)); })
                .catch(function(e) { AndroidBridge.onRelayResult(String(id), JSON.stringify({ status: 0, error: e.toString() })); });
            },

            finalizeClip: function(url, body, token) {
                var headers = {
                    'Content-Type': 'application/json',
                    'Authorization': 'Bearer ' + token,
                    'Accept': 'application/json'
                };
                var cookies = document.cookie.split(';');
                for (var i = 0; i < cookies.length; i++) {
                    var c = cookies[i].trim();
                    if (c.startsWith('XSRF-TOKEN=')) {
                        headers['X-XSRF-TOKEN'] = decodeURIComponent(c.substring(11));
                        break;
                    }
                }
                if (url.indexOf('web.kick.com') !== -1) headers['x-app-platform'] = 'web';
                fetch(url, {
                    method: 'POST',
                    headers: headers,
                    body: body
                })
                .then(function(r) {
                    return r.text().then(function(t) {
                        return { ok: r.ok, code: r.status, body: t };
                    });
                })
                .then(function(res) { AndroidBridge.onClipFinalizeResult(JSON.stringify(res)); })
                .catch(function(e) { AndroidBridge.onClipFinalizeResult(JSON.stringify({ok: false, code: 0, body: e.toString()})); });
            }
        };
        console.log('[AppBridge] Bridge injected successfully');
    """.trimIndent()

    @SuppressLint("SetJavaScriptEnabled")
    fun setupWebView() {
        val webView = activity.binding.authWebView
        webView.settings.javaScriptEnabled = true
        webView.settings.domStorageEnabled = true
        webView.settings.databaseEnabled = true
        webView.settings.allowFileAccess = false
        webView.settings.allowContentAccess = false
        webView.settings.userAgentString = USER_AGENT

        cookieManager.setAcceptCookie(true)
        cookieManager.setAcceptThirdPartyCookies(webView, true)

        restoreSavedCookies()

        // JS interfaces must be registered before loadUrl; they take effect after page load.
        webView.addJavascriptInterface(WebAppInterface(), "Android")
        webView.addJavascriptInterface(object {
            @android.webkit.JavascriptInterface
            fun processToken(json: String) {
                viewerTokenCallback?.invoke(json)
            }
        }, "AndroidToken")
        webView.addJavascriptInterface(object {
            @android.webkit.JavascriptInterface
            fun onFollowResult(json: String) {
                followResultCallback?.invoke(json)
            }
            @android.webkit.JavascriptInterface
            fun onClipCreateResult(json: String) {
                clipCreateCallback?.invoke(Result.success(json))
            }
            @android.webkit.JavascriptInterface
            fun onClipFinalizeResult(json: String) {
                clipFinalizeCallback?.invoke(Result.success(json))
            }
            @android.webkit.JavascriptInterface
            fun onRelayResult(id: String, json: String) {
                relayWaiting.remove(id.toLongOrNull())?.complete(json)
            }
        }, "AndroidBridge")

        // Core requests challenged by Kasada are resent through this page (as the desktop app does with its
        // hidden browser), so every core call gets past Kasada.
        val manager = java.lang.ref.WeakReference(this)
        uniffi.kciktv_mobile.setKasadaRelay(object : uniffi.kciktv_mobile.KasadaRelay {
            override suspend fun relay(
                method: String,
                url: String,
                headers: List<uniffi.kciktv_core.Header>,
                body: String?
            ): uniffi.kciktv_core.HttpReply? = manager.get()?.relayForCore(method, url, headers, body)
        })

        var pageFinishedHandled = false
        webView.webViewClient = object : android.webkit.WebViewClient() {
            override fun shouldInterceptRequest(
                view: android.webkit.WebView?,
                request: android.webkit.WebResourceRequest?
            ): android.webkit.WebResourceResponse? = interceptFollowRequest(request)

            override fun onPageFinished(view: android.webkit.WebView?, url: String?) {
                super.onPageFinished(view, url)
                if (pageFinishedHandled) return
                pageFinishedHandled = true
                Log.d(TAG, "WebView loaded: $url")

                pollKpsdkAndExecute(view) {
                    try {
                        view?.evaluateJavascript(bridgeScript, null)
                        isBridgeInjected = true
                        isAuthWebViewReady = true
                        Log.d(TAG, "AppBridge injected - WebView fully ready")
                    } catch (e: Exception) {
                        Log.e(TAG, "Failed to inject bridge", e)
                        // Still ready: the inline-script fallbacks don't need the bridge.
                        isAuthWebViewReady = true
                    }
                    cookieManager.flush()
                    suspendAuthWebView()
                }
            }
        }
        webView.loadUrl(KICK_TOKEN_URL)
    }

    /**
     * Re-sends the bridge's follow/unfollow fetch via OkHttp with the KPSDK headers from the WebView request,
     * as LoginActivity does; letting the WebView fetch reach kick.com returned 429. Null for anything else.
     */
    private fun interceptFollowRequest(
        request: android.webkit.WebResourceRequest?
    ): android.webkit.WebResourceResponse? {
        if (request == null) return null
        val url = request.url.toString()
        val method = request.method.uppercase()

        val isFollowEndpoint = url.contains("/api/v2/channels/") && url.endsWith("/follow")
        if (!isFollowEndpoint) return null
        if (method != "POST" && method != "DELETE") return null

        Log.d(TAG, "🎯 Intercepting follow: $method $url")

        val headers = request.requestHeaders ?: emptyMap()
        fun h(name: String): String? = headers.entries
            .firstOrNull { it.key.equals(name, ignoreCase = true) }?.value

        val kpsdkCd = h("x-kpsdk-cd")
        val kpsdkCt = h("x-kpsdk-ct")
        val kpsdkH = h("x-kpsdk-h")
        val kpsdkV = h("x-kpsdk-v")
        val xsrf = h("x-xsrf-token")
        val auth = h("authorization")
        val referer = h("referer")
        val contentType = h("content-type") ?: "application/json"
        val cookieStr = cookieManager.getCookie("https://kick.com")

        Log.d(TAG, "  KPSDK ct=${kpsdkCt?.take(20)}… cd=${kpsdkCd?.take(20)}… xsrf=${xsrf?.take(10)}…")

        return try {
            val client = okhttp3.OkHttpClient.Builder()
                .connectionSpecs(listOf(okhttp3.ConnectionSpec.RESTRICTED_TLS, okhttp3.ConnectionSpec.CLEARTEXT))
                .protocols(listOf(okhttp3.Protocol.HTTP_2, okhttp3.Protocol.HTTP_1_1))
                .followRedirects(true)
                .followSslRedirects(true)
                .cookieJar(okhttp3.CookieJar.NO_COOKIES)
                .connectTimeout(15, java.util.concurrent.TimeUnit.SECONDS)
                .readTimeout(15, java.util.concurrent.TimeUnit.SECONDS)
                .build()

            val rb = okhttp3.Request.Builder().url(url)
            when (method) {
                "POST" -> rb.post("{}".toRequestBody(contentType.toMediaTypeOrNull()))
                "DELETE" -> rb.delete()
            }

            rb.header("Content-Type", contentType)
            rb.header("Accept", "application/json")
            rb.header("Origin", "https://kick.com")
            rb.header("User-Agent", USER_AGENT)
            rb.header("Sec-Fetch-Site", "same-origin")
            rb.header("Sec-Fetch-Mode", "cors")
            rb.header("Sec-Fetch-Dest", "empty")
            rb.header("Sec-Ch-Ua", "\"Chromium\";v=\"132\", \"Android WebView\";v=\"132\", \"Not-A.Brand\";v=\"24\"")
            rb.header("Sec-Ch-Ua-Mobile", "?1")
            rb.header("Sec-Ch-Ua-Platform", "\"Android\"")
            rb.header("Accept-Encoding", "gzip, deflate")
            rb.header("Accept-Language", "en-US,en;q=0.9")
            rb.header("Referer", referer ?: "https://kick.com/")

            kpsdkCd?.let { rb.header("x-kpsdk-cd", it) }
            kpsdkCt?.let { rb.header("x-kpsdk-ct", it) }
            kpsdkH?.let { rb.header("x-kpsdk-h", it) }
            kpsdkV?.let { rb.header("x-kpsdk-v", it) }
            xsrf?.let { rb.header("X-XSRF-TOKEN", it) }
            auth?.let { rb.header("Authorization", it) }
            cookieStr?.let { rb.header("Cookie", it) }

            val response = client.newCall(rb.build()).execute()
            var bodyBytes = response.body?.bytes() ?: ByteArray(0)

            // Accept-Encoding is set manually, so OkHttp doesn't decompress; decode for the WebView.
            if (response.header("Content-Encoding")?.equals("gzip", ignoreCase = true) == true) {
                try {
                    bodyBytes = java.util.zip.GZIPInputStream(java.io.ByteArrayInputStream(bodyBytes))
                        .use { it.readBytes() }
                } catch (e: Exception) {
                    Log.w(TAG, "Failed to decode gzip follow response", e)
                }
            }

            Log.d(TAG, "Follow intercept response: ${response.code} (${bodyBytes.size}B)")

            android.webkit.WebResourceResponse(
                "application/json",
                "UTF-8",
                response.code,
                response.message.ifEmpty { "OK" },
                mapOf(
                    "Content-Type" to "application/json",
                    "Access-Control-Allow-Origin" to "*",
                    "Access-Control-Allow-Credentials" to "true"
                ),
                java.io.ByteArrayInputStream(bodyBytes)
            )
        } catch (e: Exception) {
            Log.e(TAG, "Follow intercept failed — falling back to WebView fetch", e)
            null
        }
    }

    /**
     * Restores saved cookies. Two formats: a getCookie() snapshot (`name=value; ...`), or legacy
     * `<Set-Cookie>|:|<Set-Cookie>` where each segment is a full Set-Cookie value with attributes.
     */
    fun restoreSavedCookies() {
        val savedCookies = prefs.savedCookies ?: return

        if (savedCookies.contains("|:|")) {
            // Legacy format: each group is a whole Set-Cookie header.
            val cookieGroups = savedCookies.split("|:|")
            for (cookieGroup in cookieGroups) {
                if (cookieGroup.isNotBlank()) {
                    cookieManager.setCookie("https://kick.com", cookieGroup.trim())
                }
            }
            Log.d(TAG, "Restored ${cookieGroups.size} legacy cookie groups from preferences")
        } else {
            // getCookie() snapshot.
            val pairs = savedCookies.split(";")
            var count = 0
            for (pair in pairs) {
                val trimmed = pair.trim()
                if (trimmed.contains("=")) {
                    cookieManager.setCookie(
                        "https://kick.com",
                        "$trimmed; Domain=.kick.com; Path=/; Secure"
                    )
                    count++
                }
            }
            Log.d(TAG, "Restored $count cookies from snapshot")
        }
        cookieManager.flush()
    }

    /** Clears WebView cookie storage so session cookies aren't left unencrypted. */
    fun clearWebViewCookies() {
        cookieManager.removeAllCookies(null)
        cookieManager.flush()
        Log.d(TAG, "🧹 WebView Cookies Cleared for Security")
    }

    inner class WebAppInterface {
        @android.webkit.JavascriptInterface
        fun onFollowSuccess(isFollow: Boolean) {
            activity.runOnUiThread {
                activity.currentIsFollowing = isFollow
                activity.updateFollowButtonState()
                val msg = if (isFollow) activity.getString(R.string.followed) else activity.getString(R.string.unfollowed)
                Toast.makeText(activity, msg, Toast.LENGTH_SHORT).show()
            }
        }

        @android.webkit.JavascriptInterface
        fun onFollowError(error: String) {
            Log.e(TAG, "WebView Follow Error: $error")
            activity.runOnUiThread {
                Toast.makeText(activity, activity.getString(R.string.error_format, error), Toast.LENGTH_SHORT).show()
            }
        }

        @android.webkit.JavascriptInterface
        fun onHistorySuccess(json: String) {
            historyCallback?.invoke(Result.success(json))
            historyCallback = null
            activity.runOnUiThread {
                suspendAuthWebView()
            }
        }

        @android.webkit.JavascriptInterface
        fun onHistoryError(error: String) {
            historyCallback?.invoke(Result.failure(Exception(error)))
            historyCallback = null
            activity.runOnUiThread {
                suspendAuthWebView()
            }
        }
    }

    // History

    @OptIn(kotlinx.coroutines.ExperimentalCoroutinesApi::class)
    suspend fun fetchHistoryViaWebView(channelId: Long, userId: Long, cursor: String?): Result<dev.xacnio.kciktv.shared.data.model.ChatHistoryResponse> = kotlinx.coroutines.suspendCancellableCoroutine { continuation ->
        val safeCursor = cursor ?: ""
        val url = "https://kick.com/api/v2/channels/$channelId/users/$userId/messages?cursor=$safeCursor"
        val token = prefs.authToken ?: ""

        Log.d(TAG, "Starting WebView fetch for history: $url")

        historyCallback = { result ->
            if (continuation.isActive) {
                result.onSuccess { json ->
                    try {
                        val response = com.google.gson.Gson().fromJson(json, dev.xacnio.kciktv.shared.data.model.ChatHistoryResponse::class.java)
                        continuation.resume(Result.success(response)) { _, _, _ -> }
                    } catch (e: Exception) {
                        Log.e(TAG, "JSON Parse Error on WebView history", e)
                        continuation.resume(Result.failure(e)) { _, _, _ -> }
                    }
                }.onFailure { err ->
                    continuation.resume(Result.failure(err)) { _, _, _ -> }
                }
            }
        }

        activity.runOnUiThread {
            if (activity.isFinishing || activity.isDestroyed) return@runOnUiThread
            ensureAuthWebViewReady {
                restoreSavedCookies()
                try {
                    // Inline script fallback when the bridge isn't injected.
                    if (isBridgeInjected) {
                        val escapedUrl = url.replace("'", "\\'")
                        activity.binding.authWebView.evaluateJavascript(
                            "window.AppBridge.fetchHistory('$escapedUrl', '$token');", null
                        )
                    } else {
                        val script = """
                            fetch('$url', {
                                method: 'GET',
                                headers: {
                                    'Authorization': 'Bearer $token',
                                    'Accept': 'application/json',
                                    'X-Requested-With': 'XMLHttpRequest',
                                    'Cache-Control': 'no-cache'
                                }
                            }).then(response => {
                                if (!response.ok) throw new Error(response.status);
                                return response.text();
                            }).then(text => {
                                Android.onHistorySuccess(text);
                            }).catch(err => {
                                Android.onHistoryError(err.toString());
                            });
                        """
                        activity.binding.authWebView.evaluateJavascript(script, null)
                    }
                } catch (t: Throwable) {
                    Log.e(TAG, "Failed to execute history fetch script", t)
                    suspendAuthWebView()
                }
            }
        }
    }

    // Follow

    @SuppressLint("SetJavaScriptEnabled")
    fun performFollowViaWebView(
        slug: String, 
        token: String, 
        isFollow: Boolean,
        onSuccess: ((Boolean) -> Unit)? = null, 
        onError: ((String) -> Unit)? = null
    ) {
        activity.runOnUiThread {
            ensureAuthWebViewReady {
                // KPSDK needs the full session cookie set.
                restoreSavedCookies()
                
                val cookieStr = "session_token=$token; Domain=.kick.com; Path=/; Secure"
                cookieManager.setCookie("https://kick.com", cookieStr)
                cookieManager.flush()

                val method = if (isFollow) "POST" else "DELETE"

                followResultCallback = { json ->
                    activity.runOnUiThread {
                        followResultCallback = null
                        handleFollowResult(json, isFollow, slug, token, onSuccess, onError)
                    }
                }

                try {
                    if (isBridgeInjected) {
                        Log.d(TAG, "Follow via AppBridge: $method /channels/$slug/follow")
                        activity.binding.authWebView.evaluateJavascript(
                            "window.AppBridge.followChannel('$slug', '$method', '$token');", null
                        )
                    } else {
                        // Bridge not ready yet (rare): inline script.
                        Log.d(TAG, "Follow via inline script (bridge not ready): $method")
                        val script = """
                            (function() {
                                var headers = {
                                    'Content-Type': 'application/json',
                                    'Authorization': 'Bearer $token',
                                    'Accept': 'application/json'
                                };
                                var cookies = document.cookie.split(';');
                                for (var i = 0; i < cookies.length; i++) {
                                    var c = cookies[i].trim();
                                    if (c.startsWith('XSRF-TOKEN=')) {
                                        headers['X-XSRF-TOKEN'] = decodeURIComponent(c.substring(11));
                                        break;
                                    }
                                }
                                fetch('https://kick.com/api/v2/channels/$slug/follow', {
                                    method: '$method',
                                    headers: headers,
                                    credentials: 'include',
                                    body: '$method' === 'POST' ? '{}' : null
                                })
                                .then(function(r) { return r.text().then(function(t) { return {ok: r.ok, code: r.status, body: t}; }); })
                                .then(function(res) { AndroidBridge.onFollowResult(JSON.stringify(res)); })
                                .catch(function(e) { AndroidBridge.onFollowResult(JSON.stringify({ok: false, code: 0, body: e.toString()})); });
                            })();
                        """.trimIndent()
                        activity.binding.authWebView.evaluateJavascript(script, null)
                    }
                } catch (t: Throwable) {
                    Log.e(TAG, "Failed to execute follow via bridge", t)
                    val isCustomCallback = onSuccess != null || onError != null
                    if (isCustomCallback) {
                        onError?.invoke(t.message ?: "Unknown Error")
                    } else {
                        Toast.makeText(activity, activity.getString(R.string.error_format, t.message), Toast.LENGTH_SHORT).show()
                    }
                    suspendAuthWebView()
                }
            }
        }
    }

    private fun handleFollowResult(
        json: String, isFollow: Boolean, slug: String, token: String,
        onSuccess: ((Boolean) -> Unit)?, onError: ((String) -> Unit)?
    ) {
        try {
            val result = org.json.JSONObject(json)
            val success = result.optBoolean("ok", false)
            val code = result.optInt("code", 0)
            val body = result.optString("body", "")

            Log.d(TAG, "Follow result: ok=$success, code=$code, body=$body")

            val isCustomCallback = onSuccess != null || onError != null

            if (success) {
                activity.currentIsFollowing = isFollow
                activity.chatStateManager.isFollowingCurrentChannel = isFollow
                activity.followingManager.onFollowChanged(slug, isFollow)

                if (isCustomCallback) {
                    onSuccess?.invoke(isFollow)
                    activity.channelProfileManager.updateChannelProfileFollowButton(activity.currentIsFollowing)
                } else {
                    activity.updateFollowButtonState()
                    Toast.makeText(activity, if (isFollow) activity.getString(R.string.followed) else activity.getString(R.string.unfollowed), Toast.LENGTH_SHORT).show()
                    activity.channelProfileManager.updateChannelProfileFollowButton(activity.currentIsFollowing)
                }

                suspendAuthWebView()

                // Refetch user info for the real followingSince.
                activity.lifecycleScope.launch {
                    activity.repository.getChannelUserMe(slug, token).onSuccess { me ->
                        activity.chatStateManager.isFollowingCurrentChannel = me.isFollowing == true
                        activity.chatStateManager.followingSince = me.followingSince
                        if (!isCustomCallback) {
                            activity.runOnUiThread {
                                activity.updateChatroomHint(activity.currentChatroom)
                            }
                        }
                    }.onFailure {
                        if (!isFollow) activity.chatStateManager.followingSince = null
                        if (!isCustomCallback) {
                            activity.runOnUiThread {
                                activity.updateChatroomHint(activity.currentChatroom)
                            }
                        }
                    }
                }
            } else {
                if (isCustomCallback) {
                    onError?.invoke("API Error: $code")
                } else {
                    val msg = if (code == 429) {
                        activity.getString(R.string.follow_rate_limited)
                    } else {
                        activity.getString(R.string.operation_failed_code, code)
                    }
                    Toast.makeText(activity, msg, Toast.LENGTH_SHORT).show()
                    activity.channelProfileManager.updateChannelProfileFollowButton(activity.currentIsFollowing)
                }
                suspendAuthWebView()
            }
        } catch (e: Exception) {
            Log.e(TAG, "Error handling follow result", e)
            val isCustomCallback = onSuccess != null || onError != null
            if (!isCustomCallback) {
                Toast.makeText(activity, activity.getString(R.string.error_format, e.message), Toast.LENGTH_SHORT).show()
                activity.channelProfileManager.updateChannelProfileFollowButton(activity.currentIsFollowing)
            } else {
                onError?.invoke(e.message ?: "Unknown Error")
            }
            suspendAuthWebView()
        }
    }

    // KPSDK polling

    /** Waits for the _kpsdk object before injecting the bridge; only used during setupWebView(). */
    private fun pollKpsdkAndExecute(view: android.webkit.WebView?, onReady: () -> Unit) {
        val startTime = System.currentTimeMillis()
        val handler = android.os.Handler(android.os.Looper.getMainLooper())
        
        fun isWebViewValid(): Boolean {
            if (view == null) return false
            if (view.parent == null) return false
            return true
        }
        
        fun poll() {
            if (activity.isFinishing || activity.isDestroyed) return
            
            if (!isWebViewValid()) {
                Log.d(TAG, "KPSDK poll stopped: WebView no longer valid")
                return
            }
            
            val elapsed = System.currentTimeMillis() - startTime
            
            if (elapsed >= KPSDK_MAX_WAIT_MS) {
                Log.d(TAG, "KPSDK poll timeout after ${elapsed}ms, executing anyway")
                onReady()
                return
            }
            
            try {
                // Wait for the SDK object itself: a kpsdk <script> tag exists before KPSDK hooks fetch(),
                // and requests sent then go out with x-kpsdk-ct=null and get 429.
                view?.evaluateJavascript(
                    "(typeof window.KPSDK !== 'undefined' || typeof window._kpsdk !== 'undefined').toString()"
                ) { result ->
                    if (!isWebViewValid() || activity.isFinishing || activity.isDestroyed) return@evaluateJavascript
                    
                    val isReady = result?.trim('"') == "true"
                    if (isReady && elapsed >= KPSDK_MIN_WAIT_MS) {
                        Log.d(TAG, "KPSDK detected ready after ${elapsed}ms")
                        onReady()
                    } else {
                        handler.postDelayed({ poll() }, KPSDK_POLL_INTERVAL_MS)
                    }
                }
            } catch (t: Throwable) {
                Log.w(TAG, "KPSDK poll error: WebView likely destroyed", t)
            }
        }
        
        handler.postDelayed({ poll() }, KPSDK_MIN_WAIT_MS)
    }

    // Viewer token

    @SuppressLint("SetJavaScriptEnabled")
    fun startViewerWebSocket(channelId: String, @Suppress("UNUSED_PARAMETER") channelSlug: String, livestreamId: String?) {
        activity.binding.viewerConnectionContainer.visibility = View.VISIBLE
        activity.binding.viewerConnectionProgress.visibility = View.VISIBLE

        fetchViewerTokenInternal { token ->
            if (token != null) {
                activity.overlayManager.connectViewerWebSocket(token, channelId, livestreamId)
            } else {
                Log.e(TAG, "Failed to fetch viewer token for WebSocket")
                activity.runOnUiThread {
                    activity.binding.viewerConnectionContainer.visibility = View.GONE
                    activity.binding.viewerConnectionProgress.visibility = View.GONE
                }
            }
        }
    }

    /** Used by OverlayManager to reconnect the viewer WebSocket. */
    @SuppressLint("SetJavaScriptEnabled")
    fun fetchViewerToken(@Suppress("UNUSED_PARAMETER") channelId: String, callback: (String?) -> Unit) {
        fetchViewerTokenInternal(callback)
    }

    @SuppressLint("SetJavaScriptEnabled")
    private fun fetchViewerTokenInternal(callback: (String?) -> Unit) {
        activity.runOnUiThread {
            try {
                if (activity.isFinishing || activity.isDestroyed) {
                    callback(null)
                    return@runOnUiThread
                }

                ensureAuthWebViewReady {
                    restoreSavedCookies()
                    Log.d(TAG, "Fetching viewer token via bridge")
                    
                    viewerTokenCallback = { json ->
                        activity.runOnUiThread {
                            viewerTokenCallback = null
                            val token = parseTokenFromJson(json)
                            callback(token)
                            suspendAuthWebView()
                        }
                    }

                    val authToken = prefs.authToken ?: ""
                    val chars = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz"
                    val randomStr = (1..6).map { chars.random() }.joinToString("")
                    val requestId = "${System.currentTimeMillis()}.$randomStr"

                    if (isBridgeInjected) {
                        activity.binding.authWebView.evaluateJavascript(
                            "window.AppBridge.fetchToken('$authToken', '$CLIENT_TOKEN', '$requestId');", null
                        )
                    } else {
                        executeViewerTokenScript(activity.binding.authWebView)
                    }
                }

            } catch (e: Exception) {
                Log.e(TAG, "Error fetching viewer token", e)
                callback(null)
            }
        }
    }

    /** Inline-script fallback when the bridge isn't available. */
    private fun executeViewerTokenScript(view: android.webkit.WebView?) {
        val authToken = prefs.authToken ?: ""
        val chars = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz"
        val randomStr = (1..6).map { chars.random() }.joinToString("")
        val requestId = "${System.currentTimeMillis()}.$randomStr"

        val script = """
            fetch('https://websockets.kick.com/viewer/v1/token', {
                method: 'GET',
                headers: {
                    'Authorization': 'Bearer $authToken',
                    'Accept': 'application/json',
                    'Origin': 'https://kick.com',
                    'Referer': 'https://kick.com/',
                    'x-client-token': '$CLIENT_TOKEN',
                    'x-request-id': '$requestId'
                }
            })
              .then(response => response.json())
              .then(data => {
                  AndroidToken.processToken(JSON.stringify(data));
              })
              .catch(err => {
                  AndroidToken.processToken(JSON.stringify({error: err.toString()}));
              });
        """.trimIndent()

        try {
            view?.evaluateJavascript(script, null)
        } catch (t: Throwable) {
            Log.e(TAG, "Failed to inject token script: WebView destroyed or invalid", t)
        }
    }

    private fun parseTokenFromJson(json: String): String? {
        Log.d(TAG, "Token response received via JS (${json.length} chars)")
        return try {
            val obj = org.json.JSONObject(json)
            val token = if (obj.has("data") && !obj.isNull("data") && obj.getJSONObject("data").has("token")) {
                obj.getJSONObject("data").getString("token")
            } else {
                obj.optString("token")
            }
            if (token.isNotEmpty()) {
                Log.d(TAG, "Viewer token obtained successfully")
                token
            } else {
                Log.e(TAG, "No token in JS response (${json.length} chars)")
                null
            }
        } catch (e: Exception) {
            Log.e(TAG, "Error parsing token from JS", e)
            null
        }
    }

    // Clips

    @SuppressLint("SetJavaScriptEnabled")
    fun createClip(url: String, body: String, token: String, callback: (Result<String>) -> Unit) {
        activity.runOnUiThread {
            ensureAuthWebViewReady {
                restoreSavedCookies()
                clipCreateCallback = { result ->
                    activity.runOnUiThread {
                        clipCreateCallback = null
                        callback(result)
                        suspendAuthWebView()
                    }
                }

                try {
                    val escapedBody = body.replace("\\", "\\\\").replace("'", "\\'").replace("\n", "\\n")
                    if (isBridgeInjected) {
                        Log.d(TAG, "createClip via AppBridge: $url")
                        activity.binding.authWebView.evaluateJavascript(
                            "window.AppBridge.createClip('$url', '$escapedBody', '$token');", null
                        )
                    } else {
                        Log.d(TAG, "createClip via inline script")
                        val script = """
                            (function() {
                                var headers = {
                                    'Content-Type': 'application/json',
                                    'Authorization': 'Bearer $token',
                                    'Accept': 'application/json'
                                };
                                var cookies = document.cookie.split(';');
                                for (var i = 0; i < cookies.length; i++) {
                                    var c = cookies[i].trim();
                                    if (c.startsWith('XSRF-TOKEN=')) {
                                        headers['X-XSRF-TOKEN'] = decodeURIComponent(c.substring(11));
                                        break;
                                    }
                                }
                                fetch('$url', {
                                    method: 'POST',
                                    headers: headers,
                                    body: '$escapedBody'
                                })
                                .then(function(r) { return r.text().then(function(t) { return {ok: r.ok, code: r.status, body: t}; }); })
                                .then(function(res) { AndroidBridge.onClipCreateResult(JSON.stringify(res)); })
                                .catch(function(e) { AndroidBridge.onClipCreateResult(JSON.stringify({ok: false, code: 0, body: e.toString()})); });
                            })();
                        """.trimIndent()
                        activity.binding.authWebView.evaluateJavascript(script, null)
                    }
                } catch (t: Throwable) {
                    Log.e(TAG, "Failed to execute createClip via bridge", t)
                    callback(Result.failure(t))
                    suspendAuthWebView()
                }
            }
        }
    }

    /**
     * Resends a Kasada-challenged core request via this page's fetch (Kasada's script signs it). Null if it
     * couldn't be sent or got no answer within 30 s. Never log the headers: they carry the session token.
     */
    private suspend fun relayForCore(
        method: String,
        url: String,
        headers: List<uniffi.kciktv_core.Header>,
        body: String?
    ): uniffi.kciktv_core.HttpReply? {
        if (activity.isFinishing || activity.isDestroyed) return null
        val id = relayIds.incrementAndGet()
        val answer = kotlinx.coroutines.CompletableDeferred<String?>()
        relayWaiting[id] = answer
        val headersJson = org.json.JSONObject().apply { headers.forEach { put(it.name, it.value) } }.toString()
        activity.runOnUiThread {
            ensureAuthWebViewReady {
                restoreSavedCookies()
                if (!isBridgeInjected) {
                    relayWaiting.remove(id)?.complete(null)
                    return@ensureAuthWebViewReady
                }
                Log.d(TAG, "Relaying a Kasada-challenged $method through the WebView")
                val q = { v: String? -> if (v == null) "null" else org.json.JSONObject.quote(v) }
                activity.binding.authWebView.evaluateJavascript(
                    "window.AppBridge.relay($id, ${q(method)}, ${q(url)}, ${q(headersJson)}, ${q(body)});", null
                )
            }
        }
        val json = kotlinx.coroutines.withTimeoutOrNull(30_000) { answer.await() }
        relayWaiting.remove(id)
        activity.runOnUiThread { suspendAuthWebView() }
        json ?: return null
        return try {
            val o = org.json.JSONObject(json)
            val status = o.optInt("status", 0)
            if (status <= 0) return null
            val replyHeaders = o.optJSONObject("headers")?.let { h ->
                h.keys().asSequence().map { uniffi.kciktv_core.Header(it, h.optString(it)) }.toList()
            }.orEmpty()
            uniffi.kciktv_core.HttpReply(status.toUShort(), replyHeaders, o.optString("body"))
        } catch (e: Exception) {
            Log.w(TAG, "Relay answer unreadable: ${e.message}")
            null
        }
    }

    @SuppressLint("SetJavaScriptEnabled")
    fun finalizeClip(url: String, body: String, token: String, callback: (Result<String>) -> Unit) {
        activity.runOnUiThread {
            ensureAuthWebViewReady {
                restoreSavedCookies()
                clipFinalizeCallback = { result ->
                    activity.runOnUiThread {
                        clipFinalizeCallback = null
                        callback(result)
                        suspendAuthWebView()
                    }
                }

                try {
                    val escapedBody = body.replace("\\", "\\\\").replace("'", "\\'").replace("\n", "\\n")
                    if (isBridgeInjected) {
                        Log.d(TAG, "finalizeClip via AppBridge: $url")
                        activity.binding.authWebView.evaluateJavascript(
                            "window.AppBridge.finalizeClip('$url', '$escapedBody', '$token');", null
                        )
                    } else {
                        Log.d(TAG, "finalizeClip via inline script")
                        val script = """
                            (function() {
                                var headers = {
                                    'Content-Type': 'application/json',
                                    'Authorization': 'Bearer $token',
                                    'Accept': 'application/json'
                                };
                                var cookies = document.cookie.split(';');
                                for (var i = 0; i < cookies.length; i++) {
                                    var c = cookies[i].trim();
                                    if (c.startsWith('XSRF-TOKEN=')) {
                                        headers['X-XSRF-TOKEN'] = decodeURIComponent(c.substring(11));
                                        break;
                                    }
                                }
                                fetch('$url', {
                                    method: 'POST',
                                    headers: headers,
                                    body: '$escapedBody'
                                })
                                .then(function(r) { return r.text().then(function(t) { return {ok: r.ok, code: r.status, body: t}; }); })
                                .then(function(res) { AndroidBridge.onClipFinalizeResult(JSON.stringify(res)); })
                                .catch(function(e) { AndroidBridge.onClipFinalizeResult(JSON.stringify({ok: false, code: 0, body: e.toString()})); });
                            })();
                        """.trimIndent()
                        activity.binding.authWebView.evaluateJavascript(script, null)
                    }
                } catch (t: Throwable) {
                    Log.e(TAG, "Failed to execute finalizeClip via bridge", t)
                    callback(Result.failure(t))
                    suspendAuthWebView()
                }
            }
        }
    }
}
