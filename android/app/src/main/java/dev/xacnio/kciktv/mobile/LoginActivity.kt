package dev.xacnio.kciktv.mobile

import android.annotation.SuppressLint
import android.os.Bundle
import android.util.Log
import android.view.View
import android.webkit.CookieManager
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.lifecycle.lifecycleScope
import androidx.webkit.WebSettingsCompat
import androidx.webkit.WebViewFeature
import dev.xacnio.kciktv.shared.data.prefs.AppPreferences
import dev.xacnio.kciktv.databinding.ActivityLoginBinding
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import dev.xacnio.kciktv.R

/** Native login form; a hidden WebView supplies the KPSDK headers and the login POST is replayed via OkHttp. */
class LoginActivity : ComponentActivity() {

    private lateinit var binding: ActivityLoginBinding
    private lateinit var prefs: AppPreferences
    
    companion object {
        private const val TAG = "LoginActivity"
        private const val KICK_URL = "https://kick.com"
        private const val LOGIN_ENDPOINT = "/mobile/login"
    }
    
    @Volatile
    private var capturedLoginBody: String? = null
    private var is2FaMode = false
    private var isLoginCompleted = false
    
    inner class LoginJsInterface {
        @android.webkit.JavascriptInterface
        fun onLoginBody(body: String) {
            Log.d(TAG, "📦 Login body captured from JS (${body.length} chars)")
            capturedLoginBody = body
        }

        @android.webkit.JavascriptInterface
        fun onKpsdkReady() {
            Log.d(TAG, "🟢 JS reports KPSDK is Ready!")
            runOnUiThread {
                if (!is2FaMode) {
                    binding.loginSubmitButton.isEnabled = true
                    binding.loginSubmitText.text = getString(R.string.login_button_label)
                    binding.loginLoadingSpinner.visibility = View.GONE
                }
            }
        }
    }

    override fun attachBaseContext(newBase: android.content.Context) {
        val prefs = AppPreferences(newBase)
        val savedLang = prefs.language
        val locale = if (savedLang == "system" || savedLang.isEmpty()) {
            if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.N) {
                android.content.res.Resources.getSystem().configuration.locales.get(0)
            } else {
                @Suppress("DEPRECATION")
                android.content.res.Resources.getSystem().configuration.locale
            }
        } else {
            java.util.Locale(savedLang)
        }
        java.util.Locale.setDefault(locale)
        val config = android.content.res.Configuration()
        config.setLocale(locale)
        super.attachBaseContext(newBase.createConfigurationContext(config))
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        
        binding = ActivityLoginBinding.inflate(layoutInflater)
        setContentView(binding.root)
        
        window.decorView.layoutDirection = View.LAYOUT_DIRECTION_LTR
        
        prefs = AppPreferences(this)
        
        val themeColor = prefs.themeColor
        binding.loginSubmitButton.backgroundTintList = android.content.res.ColorStateList.valueOf(themeColor)
        binding.btnSwitchToWebView.setTextColor(themeColor)
        try {
            binding.otpLogoP1.setTextColor(themeColor)
            binding.otpLogoP2.setTextColor(themeColor)
        } catch (e: Exception) {
        }
        
        val fields = listOf(binding.otp1, binding.otp2, binding.otp3, binding.otp4, binding.otp5, binding.otp6)
        fields.forEach { setCursorColor(it, themeColor) }
        
        setupWebViewLogin()
    }
    
    private fun setCursorColor(view: android.widget.EditText, color: Int) {
        try {
            var field = android.widget.TextView::class.java.getDeclaredField("mCursorDrawableRes")
            field.isAccessible = true
            val drawableResId = field.getInt(view)

            field = android.widget.TextView::class.java.getDeclaredField("mEditor")
            field.isAccessible = true
            val editor = field.get(view)

            val drawable = androidx.core.content.ContextCompat.getDrawable(view.context, drawableResId)
            drawable?.setTint(color)
            val drawables = arrayOf(drawable, drawable)

            field = editor.javaClass.getDeclaredField("mCursorDrawable")
            field.isAccessible = true
            field.set(editor, drawables)
        } catch (e: Exception) {
            // Reflection is blocked on API 29+; use the public setter there
             if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.Q) {
                 val drawable = view.textCursorDrawable
                 drawable?.setTint(color)
                 view.textCursorDrawable = drawable
             }
        }
    }

    @SuppressLint("SetJavaScriptEnabled")
    private fun setupWebViewLogin() {
        binding.loginBackButton.setOnClickListener {
            finish()
        }
        
        val webView = binding.loginWebView
        
        onBackPressedDispatcher.addCallback(this, object : androidx.activity.OnBackPressedCallback(true) {
            override fun handleOnBackPressed() {
                if (webView.canGoBack()) {
                    webView.goBack()
                } else {
                    isEnabled = false
                    onBackPressedDispatcher.onBackPressed()
                }
            }
        })
        
        val cookieManager = CookieManager.getInstance()
        
        cookieManager.removeAllCookies(null)
        cookieManager.flush()
        
        WebView.setWebContentsDebuggingEnabled(dev.xacnio.kciktv.BuildConfig.DEBUG)
        
        cookieManager.setAcceptCookie(true)
        cookieManager.setAcceptThirdPartyCookies(webView, true)

        with(webView.settings) {
            javaScriptEnabled = true
            domStorageEnabled = true
            databaseEnabled = true
            userAgentString = "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/132.0.6834.163 Mobile Safari/537.36"
            javaScriptCanOpenWindowsAutomatically = true
            setSupportMultipleWindows(false)
            loadWithOverviewMode = true
            useWideViewPort = true
            allowContentAccess = false
            allowFileAccess = false
            mixedContentMode = android.webkit.WebSettings.MIXED_CONTENT_COMPATIBILITY_MODE
            cacheMode = android.webkit.WebSettings.LOAD_DEFAULT
            mediaPlaybackRequiresUserGesture = true
            setSupportZoom(true)
            builtInZoomControls = true
            displayZoomControls = false
        }

        binding.loginEmailInput.visibility = View.VISIBLE
        binding.loginPasswordInput.visibility = View.VISIBLE
        binding.loginOtpContainer.visibility = View.GONE
        binding.loginSubmitButton.visibility = View.VISIBLE
        binding.loginErrorText.visibility = View.GONE
        binding.webViewContainer.visibility = View.INVISIBLE // Invisible (not GONE) to keep JS running
        
        // Don't send X-Requested-With to any origin
        try {
            if (WebViewFeature.isFeatureSupported(WebViewFeature.REQUESTED_WITH_HEADER_ALLOW_LIST)) {
                WebSettingsCompat.setRequestedWithHeaderOriginAllowList(webView.settings, emptySet())
            }
        } catch (e: Exception) {
        }
        
        webView.addJavascriptInterface(LoginJsInterface(), "KCIKTVLogin")
        
        setupNativeLoginFlow(webView)
        
        webView.webViewClient = object : WebViewClient() {
            
            // Replays the login POST through OkHttp with the KPSDK headers the WebView generated
            override fun shouldInterceptRequest(view: WebView?, request: WebResourceRequest?): android.webkit.WebResourceResponse? {
                if (request == null) return null
                
                val url = request.url.toString()
                val method = request.method.uppercase()
                
                // Host check: the request is replayed with Kick's login headers
                if (!dev.xacnio.kciktv.shared.util.UrlSafety.isKickUrl(url)) {
                    return null 
                }
                
                if (method == "POST" && !url.contains(LOGIN_ENDPOINT)) {
                    return null
                }
                
                if (method == "POST" && url.contains(LOGIN_ENDPOINT)) {
                    Log.d(TAG, "🎯 LOGIN REQUEST INTERCEPTED!")
                    Log.d(TAG, "URL: $url")
                    
                    val headers = request.requestHeaders ?: emptyMap()
                    
                    val kpsdkCd = headers["x-kpsdk-cd"] ?: headers["X-Kpsdk-Cd"]
                    val kpsdkCt = headers["x-kpsdk-ct"] ?: headers["X-Kpsdk-Ct"]
                    val kpsdkH = headers["x-kpsdk-h"] ?: headers["X-Kpsdk-H"]
                    val kpsdkV = headers["x-kpsdk-v"] ?: headers["X-Kpsdk-V"]
                    val xsrfToken = headers["x-xsrf-token"] ?: headers["X-Xsrf-Token"]
                    val referer = headers["referer"] ?: headers["Referer"]
                    val authorization = headers["authorization"] ?: headers["Authorization"]
                    val contentType = headers["content-type"] ?: headers["Content-Type"] ?: "application/json"
                    
                    Log.d(TAG, "KPSDK Headers captured:")
                    Log.d(TAG, "  x-kpsdk-cd: ${kpsdkCd?.take(50)}...")
                    Log.d(TAG, "  x-kpsdk-ct: $kpsdkCt")
                    Log.d(TAG, "  x-kpsdk-h: ${kpsdkH?.take(50)}...")
                    Log.d(TAG, "  x-kpsdk-v: $kpsdkV")
                    Log.d(TAG, "  x-xsrf-token present: ${xsrfToken != null}")
                    Log.d(TAG, "  referer: $referer")
                    Log.d(TAG, "  authorization present: ${authorization != null}")
                    
                    // Body is set by the native flow before it triggers the fetch
                    val body = capturedLoginBody ?: "{}" 
                    
                    Log.d(TAG, "📦 Using login body (${body.length} chars)")
                    
                    try {
                        val client = okhttp3.OkHttpClient.Builder()
                            .connectionSpecs(listOf(okhttp3.ConnectionSpec.RESTRICTED_TLS, okhttp3.ConnectionSpec.CLEARTEXT))
                            .protocols(listOf(okhttp3.Protocol.HTTP_2, okhttp3.Protocol.HTTP_1_1))
                            .followRedirects(true)
                            .followSslRedirects(true)
                            .cookieJar(okhttp3.CookieJar.NO_COOKIES)
                            .connectTimeout(30, java.util.concurrent.TimeUnit.SECONDS)
                            .readTimeout(30, java.util.concurrent.TimeUnit.SECONDS)
                            .build()
                        
                        val requestBuilder = Request.Builder()
                            .url(url)
                            .post(body.toRequestBody(contentType.toMediaType()))
                        
                        requestBuilder.header("sec-ch-ua", "\"Not A(Brand\";v=\"99\", \"Android WebView\";v=\"132\", \"Chromium\";v=\"132\"")
                        requestBuilder.header("sec-ch-ua-mobile", "?1")
                        requestBuilder.header("sec-ch-ua-platform", "\"Android\"")
                        requestBuilder.header("Upgrade-Insecure-Requests", "1")
                        
                        requestBuilder.header("Origin", "https://kick.com")
                        requestBuilder.header("Content-Type", contentType)
                        requestBuilder.header("User-Agent", "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/132.0.6834.163 Mobile Safari/537.36")
                        requestBuilder.header("Accept", "application/json, text/plain, */*")
                        
                        requestBuilder.header("Sec-Fetch-Site", "same-origin")
                        requestBuilder.header("Sec-Fetch-Mode", "cors")
                        requestBuilder.header("Sec-Fetch-Dest", "empty")
                        
                        referer?.let { requestBuilder.header("Referer", it) }
                        requestBuilder.header("Accept-Encoding", "gzip, deflate") 
                        requestBuilder.header("Accept-Language", "en-US,en;q=0.9")
                        
                        kpsdkCd?.let { requestBuilder.header("x-kpsdk-cd", it) }
                        kpsdkCt?.let { requestBuilder.header("x-kpsdk-ct", it) }
                        kpsdkH?.let { requestBuilder.header("x-kpsdk-h", it) }
                        kpsdkV?.let { requestBuilder.header("x-kpsdk-v", it) }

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
                                        extractedXsrf = java.net.URLDecoder.decode(value, "UTF-8")
                                    } else if (key == "kick_session") {
                                        extractedSession = java.net.URLDecoder.decode(value, "UTF-8")
                                    }
                                }
                            }
                        }

                        // Cookie values win over the intercepted headers
                        val finalXsrf = extractedXsrf ?: xsrfToken
                        if (!finalXsrf.isNullOrEmpty()) {
                            requestBuilder.header("X-XSRF-TOKEN", finalXsrf)
                        }

                        if (!extractedSession.isNullOrEmpty()) {
                            requestBuilder.header("Authorization", "Bearer $extractedSession")
                        } else {
                            authorization?.let { requestBuilder.header("Authorization", it) }
                        }
                        
                        cookieStr?.let { requestBuilder.header("Cookie", it) }

                        val builtRequest = requestBuilder.build()
                        
                        Log.d(TAG, "--- OkHttp Login Request Headers ---")
                        // Names only: Cookie and Authorization carry the session
                        builtRequest.headers.forEach {
                            Log.d(TAG, it.first)
                        }
                        
                        val response = client.newCall(builtRequest).execute()
                        
                        Log.d(TAG, "✅ OkHttp Login Response: ${response.code}")
                        
                        var responseBodyBytes = response.body?.bytes() ?: ByteArray(0)
                        
                        // Setting Accept-Encoding disables OkHttp's transparent gzip
                        val contentEncoding = response.header("Content-Encoding")
                        if (contentEncoding?.equals("gzip", ignoreCase = true) == true) {
                            try {
                                val gzipStream = java.util.zip.GZIPInputStream(java.io.ByteArrayInputStream(responseBodyBytes))
                                responseBodyBytes = gzipStream.readBytes()
                                gzipStream.close()
                                Log.d(TAG, "📂 Decompressed GZIP response")
                            } catch (e: Exception) {
                                Log.e(TAG, "Failed to decompress GZIP", e)
                            }
                        }
                        
                        val responseBodyString = String(responseBodyBytes)
                        Log.d(TAG, "Login Response Body: ${if (responseBodyString.length > 1000) responseBodyString.take(1000) + "..." else responseBodyString}")

                        if (response.code in 200..299) {
                            
                            if (responseBodyString.contains("\"2fa_required\":true") || responseBodyString.contains("\"otp_required\":true")) {
                                Log.d(TAG, "🚨 2FA/OTP Required!")
                                val isOtp = responseBodyString.contains("\"otp_required\":true")
                                runOnUiThread {
                                    show2FAInput(isOtp)
                                }
                            } else {
                                try {
                                    val json = org.json.JSONObject(responseBodyString)
                                    
                                    if (json.has("token")) {
                                        val token = json.getString("token")
                                        
                                        var username = "Kick User"
                                        var profilePic: String? = null
                                        var userId = 0L
                                        var slug: String? = null
                                        
                                            if (json.has("user")) {
                                            val userObj = json.getJSONObject("user")
                                            username = userObj.optString("username", username)
                                            profilePic = userObj.optString("profile_pic").takeIf { it.isNotEmpty() } 
                                                ?: userObj.optString("profile_picture").takeIf { it.isNotEmpty() }
                                            userId = userObj.optLong("id", 0L)
                                        }
                                        
                                        try {
                                            Log.d(TAG, "🔍 Fetching Full User Details...")
                                            val userReq = Request.Builder()
                                                .url("https://kick.com/api/v1/user")
                                                .header("Authorization", "Bearer $token")
                                                .header("Accept", "application/json")
                                                .header("User-Agent", "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/132.0.6834.163 Mobile Safari/537.36")
                                                .header("Cookie", cookieStr ?: "") 
                                                .build()
                                                
                                            val userRes = client.newCall(userReq).execute()
                                            if (userRes.isSuccessful) {
                                                val userBody = userRes.body?.string() ?: "{}"
                                                val userJson = org.json.JSONObject(userBody)
                                                
                                                username = userJson.optString("username", username)
                                                userId = userJson.optLong("id", userId)
                                                profilePic = if (userJson.has("profilepic") && !userJson.isNull("profilepic")) {
                                                    userJson.getString("profilepic")
                                                } else {
                                                    profilePic
                                                }
                                                val chatColor = userJson.optString("chat_color").takeIf { it.isNotEmpty() }
                                                
                                                val streamerChannel = userJson.optJSONObject("streamer_channel")
                                                slug = streamerChannel?.optString("slug")
                                                if (slug.isNullOrEmpty()) slug = username
                                                
                                                Log.d(TAG, "✅ User Details Fetched: $username (ID: $userId, Slug: $slug, Color: $chatColor)")
                                                
                                                prefs.saveAuth(token, username, profilePic, userId, slug, chatColor)
                                            } else {
                                                Log.w(TAG, "⚠️ Failed to fetch user details: ${userRes.code}")
                                                prefs.saveAuth(token, username, profilePic, userId, slug)
                                            }
                                        } catch (e: Exception) {
                                            Log.e(TAG, "Error fetching user details", e)
                                        }

                                        // Merge Set-Cookie into the WebView store first so the snapshot below includes it (getCookie() also returns HttpOnly)
                                        val responseCookies = response.headers("Set-Cookie")
                                        for (c in responseCookies) {
                                            cookieManager.setCookie("https://kick.com", c)
                                        }
                                        cookieManager.flush()

                                        // The WebView+KPSDK bridge needs the full cookie set; without XSRF-TOKEN and navigation cookies it gets 429s
                                        val fullCookieSnapshot = cookieManager.getCookie("https://kick.com")
                                        if (!fullCookieSnapshot.isNullOrEmpty()) {
                                            prefs.savedCookies = fullCookieSnapshot
                                            Log.d(TAG, "🍪 Saved full cookie snapshot (${fullCookieSnapshot.length} chars)")
                                        }

                                        runOnUiThread {
                                            // Cookies are in encrypted prefs now; don't leave them in app_webview/Cookies
                                            cookieManager.removeAllCookies(null)
                                            cookieManager.flush()
                                            Log.d(TAG, "🧹 WebView Cookies cleared for security after login")

                                            prefs.commitActiveAccountToList()
                                            Toast.makeText(this@LoginActivity, getString(R.string.login_success_welcome, username), Toast.LENGTH_LONG).show()
                                            setResult(android.app.Activity.RESULT_OK)
                                            finish()
                                        }
                                    }
                                } catch (e: Exception) {
                                    Log.e(TAG, "Failed to parse successful login json", e)
                                }
                            }
                        } else {
                            Log.e(TAG, "❌ Login Failed (${response.code}) Body: $responseBodyString")
                            
                            runOnUiThread {
                                binding.loginSubmitButton.isEnabled = true
                                binding.loginSubmitText.text = getString(R.string.login_button_label)
                                binding.loginLoadingSpinner.visibility = View.GONE
                                
                                var errorMsg = getString(R.string.login_failed_code, response.code)
                                try {
                                    val json = org.json.JSONObject(responseBodyString)
                                    if (json.has("message")) errorMsg = json.getString("message")
                                    else if (json.has("error")) errorMsg = json.getString("error")
                                    else if (json.has("errors")) {
                                        val errors = json.getJSONObject("errors")
                                        val keys = errors.keys()
                                        if (keys.hasNext()) errorMsg = errors.getJSONArray(keys.next()).getString(0)
                                    }
                                } catch (e: Exception) {}
                                
                                binding.loginErrorText.text = errorMsg
                                binding.loginErrorText.visibility = View.VISIBLE
                                
                                if (is2FaMode) {
                                     Toast.makeText(this@LoginActivity, errorMsg, Toast.LENGTH_LONG).show()
                                }
                            }
                        }
                        
                        return android.webkit.WebResourceResponse(
                            "application/json",
                            "UTF-8",
                            response.code,
                            response.message.ifEmpty { "OK" },
                            mapOf(
                                "Content-Type" to "application/json",
                                "Access-Control-Allow-Origin" to "*",
                                "Access-Control-Allow-Credentials" to "true"
                            ),
                            java.io.ByteArrayInputStream(responseBodyBytes)
                        )
                        
                    } catch (e: Exception) {
                        Log.e(TAG, "Login proxy failed: ${e.message}")
                        return null
                    }
                }
                
                return null
            }
            
            override fun shouldOverrideUrlLoading(view: WebView?, request: WebResourceRequest?): Boolean {
                return false
            }
            
            override fun onPageStarted(view: WebView?, url: String?, favicon: android.graphics.Bitmap?) {
                super.onPageStarted(view, url, favicon)
                binding.webViewLoading.visibility = View.VISIBLE
            }
            
            override fun onPageFinished(view: WebView?, url: String?) {
                super.onPageFinished(view, url)
                binding.webViewLoading.visibility = View.GONE
                cookieManager.flush()
                checkCookieForLogin()
                
                Log.d(TAG, "Page loaded: $url")
                
                view?.evaluateJavascript("""
                    (function() {
                        // MUTE ALL MEDIA
                        document.querySelectorAll('video, audio').forEach(el => { el.muted = true; el.pause(); });

                        // Auto-click Login Button
                        setTimeout(function() {
                            try {
                                var loginBtn = document.querySelector('[data-testid="login"]');
                                if(loginBtn) {
                                    console.log('[KCIKTV] Auto-clicking login button');
                                    loginBtn.click();
                                }
                            } catch(e) {}
                        }, 1000);

                        if (window._KCIKTVIntercepted) return;
                        window._KCIKTVIntercepted = true;
                        
                        console.log('[KCIKTV] Page loaded, waiting for KPSDK...');
                        
                        // Just check periodically if KPSDK is ready
                        var checkInterval = setInterval(function() {
                            if (window.KPSDK || document.querySelector('script[src*="fp"]')) {
                                console.log('[KCIKTV] KPSDK Found!');
                                clearInterval(checkInterval);
                                try { window.AndroidLogin.onKpsdkReady(); } catch(e) {}
                            }
                        }, 500);

                    })();
                """.trimIndent(), null)
            
            }
            
            override fun onReceivedSslError(view: WebView?, handler: android.webkit.SslErrorHandler?, error: android.net.http.SslError?) {
                Log.w(TAG, "SSL Error: ${error?.toString()}")
                handler?.proceed()
            }
            
            override fun onReceivedHttpError(view: WebView?, request: WebResourceRequest?, errorResponse: android.webkit.WebResourceResponse?) {
                val url = request?.url?.toString() ?: "unknown"
                val statusCode = errorResponse?.statusCode ?: 0
                
                // KPSDK fingerprint endpoints routinely return 429
                if (statusCode == 429 && (url.contains("/fp?") || url.contains("kpsdk"))) {
                    Log.d(TAG, "KPSDK fingerprint response (429 is normal): $url")
                    return
                }
                
                Log.e(TAG, "HTTP Error: $statusCode for $url")
            }
            
            override fun onReceivedError(view: WebView?, request: WebResourceRequest?, error: android.webkit.WebResourceError?) {
                val url = request?.url?.toString() ?: "unknown"
                val errorCode = error?.errorCode ?: 0
                val description = error?.description?.toString() ?: "unknown"
                Log.e(TAG, "Load Error: $errorCode - $description for $url")
            }
        }
        
        webView.webChromeClient = object : android.webkit.WebChromeClient() {
            override fun onProgressChanged(view: WebView?, newProgress: Int) {
                if (newProgress == 100) {
                    binding.webViewLoading.visibility = View.GONE
                }
            }
            
            override fun onConsoleMessage(consoleMessage: android.webkit.ConsoleMessage?): Boolean {
                Log.d(TAG, "Console: ${consoleMessage?.message()}")
                return true
            }
        }
        
        binding.webViewCloseButton.setOnClickListener {
            binding.webViewContainer.visibility = View.GONE
        }
        
        binding.btnSwitchToWebView.setOnClickListener {
            binding.webViewContainer.visibility = View.VISIBLE
            binding.webViewContainer.alpha = 1.0f
            binding.webViewContainer.translationZ = 100f
            
            binding.loginWebView.alpha = 1.0f
            binding.loginWebView.isClickable = true
            binding.loginWebView.isFocusable = true
            binding.loginWebView.isFocusableInTouchMode = true
            binding.webViewContainer.isClickable = true
            
            binding.loginWebView.requestFocus()
            
            val currentUrl = binding.loginWebView.url
            if (currentUrl == null || currentUrl == "about:blank" || !dev.xacnio.kciktv.shared.util.UrlSafety.isKickUrl(currentUrl)) {
                 binding.loginWebView.loadUrl("https://kick.com")
            }
        }
        
        fetchInitialTokens(webView)
    }
    
    private fun fetchInitialTokens(webView: WebView) {
        lifecycleScope.launch(Dispatchers.IO) {
            try {
                Log.d(TAG, "🚀 Fetching initial tokens from provider...")
                
                val client = okhttp3.OkHttpClient.Builder()
                    .connectionSpecs(listOf(okhttp3.ConnectionSpec.RESTRICTED_TLS, okhttp3.ConnectionSpec.CLEARTEXT))
                    .protocols(listOf(okhttp3.Protocol.HTTP_2, okhttp3.Protocol.HTTP_1_1))
                    .followRedirects(true)
                    .followSslRedirects(true)
                    .cookieJar(okhttp3.CookieJar.NO_COOKIES)
                    .connectTimeout(30, java.util.concurrent.TimeUnit.SECONDS)
                    .build()

                val request = Request.Builder()
                    .url("https://kick.com/kick-token-provider")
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
                    .header("User-Agent", "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/132.0.6834.163 Mobile Safari/537.36")
                    .build()

                val response = client.newCall(request).execute()
                Log.d(TAG, "Token Provider Response: ${response.code}")
                
                Log.d(TAG, "--- Token Provider Headers ---")
                // Names only: Set-Cookie values and the body carry session tokens
                response.headers.forEach { (name, _) ->
                    Log.d(TAG, name)
                }
                
                val responseBodyStr = response.peekBody(Long.MAX_VALUE).string()
                Log.d(TAG, "--- Token Provider Body (${responseBodyStr.length} chars) ---")

                val cookies = response.headers("Set-Cookie")
                val cookieManager = CookieManager.getInstance()
                
                if (cookies.isNotEmpty()) {
                    withContext(Dispatchers.Main) {
                        for (cookie in cookies) {
                            cookieManager.setCookie("https://kick.com", cookie)
                            Log.d(TAG, "🍪 Cookie set: ${cookie.substringBefore("=")}")
                        }
                        cookieManager.flush()
                        
                        // Load the main page so KPSDK initializes
                        webView.loadUrl("https://kick.com") 
                        
                        // Nearly invisible but still laid out, so KPSDK keeps running
                        binding.webViewContainer.visibility = View.VISIBLE
                        binding.webViewContainer.alpha = 0.01f
                        binding.webViewContainer.translationZ = -100f
                        binding.loginWebView.visibility = View.VISIBLE
                        binding.loginWebView.alpha = 0.01f
                        
                        binding.webViewContainer.isClickable = false
                        binding.webViewContainer.isFocusable = false
                        binding.loginWebView.isClickable = false
                        binding.loginWebView.isFocusable = false
                    }
                } else {
                    Log.w(TAG, "⚠️ No cookies received from token provider")
                     withContext(Dispatchers.Main) {
                        webView.loadUrl("https://kick.com")
                     }
                }
            } catch (e: Exception) {
                Log.e(TAG, "Failed to fetch tokens", e)
                withContext(Dispatchers.Main) {
                    webView.loadUrl("https://kick.com")
                }
            }
        }
    }
    
    private fun setupNativeLoginFlow(webView: WebView) {
        
        binding.loginSubmitButton.setOnClickListener {
            if (is2FaMode) {
                val code = getOtpCode()
                if (code.length != 6) {
                    binding.loginErrorText.setText(getString(R.string.enter_6_digit_code))
                    binding.loginErrorText.visibility = View.VISIBLE
                    return@setOnClickListener
                }
                
                binding.loginSubmitButton.isEnabled = false
                binding.loginSubmitText.text = getString(R.string.verifying)
                binding.loginLoadingSpinner.visibility = View.VISIBLE
                binding.loginErrorText.visibility = View.GONE
                
                try {
                    val json = org.json.JSONObject(capturedLoginBody ?: "{}")
                    json.put("one_time_password", code)
                    capturedLoginBody = json.toString()
                    
                    Log.d(TAG, "🚀 Resubmitting request with 2FA code...")
                    
                     webView.evaluateJavascript("""
                        var loginPayload = $capturedLoginBody;
                        fetch('https://kick.com/mobile/login', {
                            method: 'POST',
                            headers: { 'Content-Type': 'application/json' },
                            body: JSON.stringify(loginPayload)
                        }).catch(err => console.error(err));
                    """.trimIndent(), null)
                    
                } catch (e: Exception) {
                    Log.e(TAG, "Failed to update 2FA payload", e)
                }
                return@setOnClickListener
            }

            val email = binding.loginEmailInput.text.toString()
            val password = binding.loginPasswordInput.text.toString()
            
            if (email.isBlank() || password.isBlank()) {
                binding.loginErrorText.setText(getString(R.string.fill_all_fields))
                binding.loginErrorText.visibility = View.VISIBLE
                return@setOnClickListener
            }
            
            binding.loginSubmitButton.isEnabled = false
            binding.loginSubmitText.text = getString(R.string.logging_in)
            binding.loginLoadingSpinner.visibility = View.VISIBLE
            
            lifecycleScope.launch(Dispatchers.IO) {
                try {
                    Log.d(TAG, "⚡ Requesting Sanctum CSRF...")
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
                        .header("User-Agent", "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/132.0.6834.163 Mobile Safari/537.36")
                        .header("Cookie", currentCookies ?: "")
                        .build()

                    Log.d(TAG, "--- Sanctum Request Headers ---")
                    request.headers.forEach {
                        Log.d(TAG, it.first)
                    }

                    val response = client.newCall(request).execute()
                    Log.d(TAG, "Sanctum CSRF Response: ${response.code}")
                    
                    Log.d(TAG, "--- Sanctum Response Headers ---")
                    response.headers.forEach {
                        Log.d(TAG, it.first)
                    }
                    
                    val bodyStr = response.peekBody(Long.MAX_VALUE).string()
                    Log.d(TAG, "--- Sanctum Response Body (${bodyStr.length} chars) ---")
                    
                    // Inject Sanctum JS Config if present (Extract from HTML)
                    if (bodyStr.contains("window.KPSDK")) {
                        try {
                            val scriptRegex = Regex("<script[^>]*>(.*?)</script>", setOf(RegexOption.DOT_MATCHES_ALL, RegexOption.IGNORE_CASE))
                            val matches = scriptRegex.findAll(bodyStr)
                            
                            val configScript = matches.map { it.groupValues[1] }.find { it.contains("window.KPSDK") }
                            
                            if (configScript != null) {
                                withContext(Dispatchers.Main) {
                                    if (isFinishing || isDestroyed) return@withContext
                                    Log.d(TAG, "💉 Injecting Extracted Sanctum KPSDK Config...")
                                    try {
                                        webView.evaluateJavascript(configScript, null)
                                    } catch (t: Throwable) {
                                        Log.e(TAG, "Failed to inject Sanctum config script", t)
                                    }
                                }
                            }
                        } catch (e: Exception) {
                            Log.e(TAG, "Failed to extract/inject Sanctum script", e)
                        }
                    }
                    
                    val newCookies = response.headers("Set-Cookie")
                    if (newCookies.isNotEmpty()) {
                         withContext(Dispatchers.Main) {
                            Log.d(TAG, "🍪 Setting ${newCookies.size} Sanctum cookies...")
                            for (cookie in newCookies) {
                                cookieManager.setCookie("https://kick.com", cookie)
                                Log.d(TAG, "   Sets-Cookie: ${cookie.substringBefore("=")}")
                            }
                            cookieManager.flush()
                        }
                    }
                    
                } catch (e: Exception) {
                    Log.e(TAG, "Sanctum CSRF Check Failed", e)
                }
                
                withContext(Dispatchers.Main) {
                    if (isFinishing || isDestroyed) return@withContext

                    val bodyJson = org.json.JSONObject().apply {
                        put("email", email)
                        put("password", password)
                        put("isMobileRequest", true)
                    }.toString()
                    
                    capturedLoginBody = bodyJson
                    Log.d(TAG, "🚀 Triggering native login flow...")
                    
                    // Fire a dummy fetch with the real body so KPSDK computes matching headers; shouldInterceptRequest replays it
                    try {
                        webView.evaluateJavascript("""
                            var loginPayload = $capturedLoginBody;
                            fetch('https://kick.com/mobile/login', {
                                method: 'POST',
                                headers: { 'Content-Type': 'application/json' },
                                body: JSON.stringify(loginPayload)
                            }).then(res => {
                                console.log('Dummy fetch completed');
                            }).catch(err => {
                                console.error('Dummy fetch error', err);
                            });
                        """.trimIndent(), null)
                    } catch (t: Throwable) {
                        Log.e(TAG, "Failed to inject login script", t)
                    }
                }
            }
        }
    
        val watcher = object : android.text.TextWatcher {
            override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
            override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {
                binding.loginErrorText.visibility = View.GONE
            }
            override fun afterTextChanged(s: android.text.Editable?) {}
        }
        binding.loginEmailInput.addTextChangedListener(watcher)
        binding.loginPasswordInput.addTextChangedListener(watcher)
        
        setupOtpFields()
        
        binding.otpCloseButton.setOnClickListener {
            is2FaMode = false
            binding.loginOtpContainer.visibility = View.GONE
            binding.loginEmailInput.isEnabled = true
            binding.loginPasswordInput.isEnabled = true
            binding.loginSubmitButton.isEnabled = true
            binding.loginSubmitText.text = getString(R.string.login_button_label)
        }
        
        binding.otpTitle.setOnClickListener {
            binding.otpCloseButton.performClick()
        }
    }
    
    private fun checkCookieForLogin() {
        if (isLoginCompleted) return
        
        val cookieManager = CookieManager.getInstance()
        val cookieStr = cookieManager.getCookie("https://kick.com") ?: return
        
        if (cookieStr.contains("session_token")) {
             val pairs = cookieStr.split(";")
             for (pair in pairs) {
                val parts = pair.trim().split("=")
                if (parts.size >= 2) {
                    val key = parts[0].trim()
                    if (key == "session_token") {
                         val value = parts.drop(1).joinToString("=")
                         val token = java.net.URLDecoder.decode(value, "UTF-8")
                         
                         if (!token.isNullOrEmpty() && !isLoginCompleted) {
                             Log.d(TAG, "🍪 Detected session_token cookie! Initiating login check...")
                             performCookieLogin(token, cookieStr)
                             return
                         }
                    }
                }
             }
        }
    }

    private fun performCookieLogin(token: String, allCookies: String) {
        if (isLoginCompleted) return
        isLoginCompleted = true 
        
        lifecycleScope.launch(Dispatchers.IO) {
            try {
                 Log.d(TAG, "🔍 Verifying session_token with api/v1/user...")
                 val client = okhttp3.OkHttpClient.Builder()
                    .connectTimeout(30, java.util.concurrent.TimeUnit.SECONDS)
                    .build()
                    
                 val request = Request.Builder()
                    .url("https://kick.com/api/v1/user")
                    .header("Authorization", "Bearer $token")
                    .header("Cookie", allCookies)
                    .header("Accept", "application/json")
                    .build()
                
                val response = client.newCall(request).execute()
                if (response.isSuccessful) {
                    val body = response.body?.string() ?: "{}"
                    val json = org.json.JSONObject(body)
                    
                    val userId = json.optLong("id")
                    val username = json.optString("username")
                    val profilePic = json.optString("profile_pic") ?: json.optString("profile_picture")
                    var slug = json.optJSONObject("streamer_channel")?.optString("slug")
                    if (slug.isNullOrEmpty()) slug = username
                    
                     withContext(Dispatchers.Main) {
                        prefs.saveAuth(token, username, profilePic, userId, slug)
                        prefs.cookies = allCookies
                        prefs.commitActiveAccountToList()
                        Toast.makeText(this@LoginActivity, getString(R.string.login_success_cookie), Toast.LENGTH_LONG).show()
                        setResult(android.app.Activity.RESULT_OK)
                        finish()
                     }
                } else {
                    Log.w(TAG, "⚠️ session_token found but API returned ${response.code}")
                    isLoginCompleted = false 
                }
            } catch (e: Exception) {
                Log.e(TAG, "Cookie login check failed", e)
                isLoginCompleted = false
            }
        }
    }

    private fun getOtpCode(): String {
        return binding.otp1.text.toString() +
               binding.otp2.text.toString() +
               binding.otp3.text.toString() +
               binding.otp4.text.toString() +
               binding.otp5.text.toString() +
               binding.otp6.text.toString()
    }

    private fun setupOtpFields() {
        val edits = listOf(binding.otp1, binding.otp2, binding.otp3, binding.otp4, binding.otp5, binding.otp6)
        
        val themeColor = prefs.themeColor
        
        for (i in edits.indices) {
            val editText = edits[i]
            
            editText.setOnFocusChangeListener { view, hasFocus ->
                val bg = android.graphics.drawable.GradientDrawable()
                bg.cornerRadius = 12f * resources.displayMetrics.density
                
                if (hasFocus) {
                    bg.setStroke((2f * resources.displayMetrics.density).toInt(), themeColor)
                    bg.setColor(0)
                } else {
                    if ((view as android.widget.EditText).text.isNotEmpty()) {
                         bg.setStroke((1f * resources.displayMetrics.density).toInt(), android.graphics.Color.WHITE)
                    } else {
                         bg.setStroke((1f * resources.displayMetrics.density).toInt(), android.graphics.Color.parseColor("#444444"))
                    }
                    bg.setColor(0)
                }
                view.background = bg
            }
            
            editText.addTextChangedListener(object : android.text.TextWatcher {
                override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
                override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {
                    // More than one char means a paste
                    if (s != null && s.length > 1) {
                         if (i == 0) {
                            val pasted = s.toString()
                            for (j in 0 until minOf(pasted.length, 6)) {
                                if (j < edits.size) edits[j].setText(pasted[j].toString())
                            }
                            val safeIdx = minOf(pasted.length - 1, 5)
                            edits[safeIdx].requestFocus()
                            try { edits[safeIdx].setSelection(edits[safeIdx].text.length) } catch(e:Exception){}
                            
                            if (pasted.length >= 6) handleOtpSubmit()
                        } else {
                            try {
                                val lastChar = s.last().toString()
                                editText.setText(lastChar)
                                editText.setSelection(lastChar.length)
                            } catch(e:Exception){}
                        }
                        return
                    }
                    
                    if (s?.length == 1) {
                         binding.loginErrorText.visibility = View.GONE
                        if (i < edits.size - 1) {
                            edits[i + 1].requestFocus()
                        } else {
                             val imm = getSystemService(android.content.Context.INPUT_METHOD_SERVICE) as? android.view.inputmethod.InputMethodManager
                             imm?.hideSoftInputFromWindow(editText.windowToken, 0)
                             
                             handleOtpSubmit()
                        }
                    }
                }
                override fun afterTextChanged(s: android.text.Editable?) {}
            })
            
            editText.setOnKeyListener { _, keyCode, event ->
                if (keyCode == android.view.KeyEvent.KEYCODE_DEL && event.action == android.view.KeyEvent.ACTION_DOWN) {
                    if (editText.text.isEmpty() && i > 0) {
                        edits[i - 1].requestFocus()
                        edits[i - 1].setText("")
                        return@setOnKeyListener true
                    }
                }
                false
            }
        }
    }
    
    private fun hideFormBasedLogin() {
        try {
            binding.loginEmailInput.visibility = View.GONE
            binding.loginPasswordInput.visibility = View.GONE
            binding.loginOtpContainer.visibility = View.GONE
            binding.loginSubmitButton.visibility = View.GONE
            binding.loginErrorText.visibility = View.GONE
            binding.btnSwitchToWebView.visibility = View.GONE
        } catch (e: Exception) {
        }
    }
    
    private fun show2FAInput(isOtp: Boolean = false) {
        is2FaMode = true
        binding.loginLoadingSpinner.visibility = View.GONE
        
        binding.loginEmailInput.isEnabled = false
        binding.loginPasswordInput.isEnabled = false
        
        binding.loginOtpContainer.visibility = View.VISIBLE
        binding.otp1.requestFocus()

        if (isOtp) {
            binding.otpTitle.text = getString(R.string.otp_required_title)
            binding.otpSubtitle.text = getString(R.string.otp_required_desc)
        } else {
            binding.otpTitle.text = getString(R.string.verify_2fa_title)
            binding.otpSubtitle.text = getString(R.string.verify_2fa_desc)
        }
        
        Toast.makeText(this, if(isOtp) getString(R.string.otp_required_title) else getString(R.string.twofa_required), Toast.LENGTH_SHORT).show()
    }
    
    private fun handleOtpSubmit() {
        val code = getOtpCode()
        if (code.length == 6) {
            binding.loginSubmitButton.performClick()
        }
    }
}
