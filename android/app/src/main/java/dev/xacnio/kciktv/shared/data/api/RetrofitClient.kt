package dev.xacnio.kciktv.shared.data.api

import okhttp3.HttpUrl.Companion.toHttpUrlOrNull

import okhttp3.OkHttpClient
import okhttp3.logging.HttpLoggingInterceptor
import retrofit2.Retrofit
import retrofit2.converter.gson.GsonConverterFactory
import java.util.concurrent.TimeUnit
import dev.xacnio.kciktv.shared.data.api.AuthApiService
import dev.xacnio.kciktv.shared.data.api.BlerpApiService
import dev.xacnio.kciktv.shared.data.api.ChannelApiService
import dev.xacnio.kciktv.shared.data.api.GithubApiService
import dev.xacnio.kciktv.shared.data.api.LiveStreamsApiService
import dev.xacnio.kciktv.shared.data.api.RetrofitClient
import dev.xacnio.kciktv.shared.data.api.SearchApiService

object RetrofitClient {
    
    private const val WEB_BASE_URL = "https://web.kick.com/"
    
    private const val BASE_URL = "https://kick.com/"
    
    private const val GITHUB_BASE_URL = "https://api.github.com/"
    
    private const val SEARCH_BASE_URL = "https://search.kick.com/"
    
    private const val BLERP_BASE_URL = "https://api.blerp.com/"
    
    private val loggingInterceptor = HttpLoggingInterceptor().apply {
        level = HttpLoggingInterceptor.Level.BODY
    }

    /** Called off the main thread on a kick.com 401. Debounced so parallel 401s report once;
     *  [isSessionCheck] requests always report. */
    @Volatile
    var onUnauthorized: ((authHeader: String?, url: okhttp3.HttpUrl) -> Unit)? = null

    /** The request that tells whether the token itself is still valid (kick.com/api/v1/user). */
    fun isSessionCheck(url: okhttp3.HttpUrl): Boolean =
        url.host == "kick.com" && url.encodedPath == "/api/v1/user"

    @Volatile
    private var lastUnauthorizedNotifyMs = 0L

    // Platform default trust manager: trust-all would be an MITM risk through a user-configured proxy.
    private fun newOkHttpClientBuilder(): OkHttpClient.Builder = OkHttpClient.Builder()

    val okHttpClient = newOkHttpClientBuilder()
        .addInterceptor(dev.xacnio.kciktv.shared.data.mock.MockInterceptor())
        .addInterceptor { chain ->
            val originalRequest = chain.request()

            val request = originalRequest.newBuilder()
                .header("User-Agent", "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Mobile Safari/537.36 OPR/94.0.0.0")
                .header("Accept", "application/json")
                .build()
            chain.proceed(request)
        }
        .addInterceptor { chain ->
            val request = chain.request()
            val response = chain.proceed(request)
            if (response.code == 401 && !dev.xacnio.kciktv.shared.data.mock.MockConfig.enabled) {
                val authHeader = request.header("Authorization")
                val host = request.url.host
                if (!authHeader.isNullOrBlank() && (host == "kick.com" || host == "web.kick.com")) {
                    android.util.Log.w("RetrofitClient", "401 from ${request.method} ${request.url.host}${request.url.encodedPath}")
                    val now = System.currentTimeMillis()
                    if (isSessionCheck(request.url) || now - lastUnauthorizedNotifyMs > 3000L) {
                        lastUnauthorizedNotifyMs = now
                        onUnauthorized?.invoke(authHeader, request.url)
                    }
                }
            }
            response
        }
        .addInterceptor(loggingInterceptor)
        .connectTimeout(15, TimeUnit.SECONDS)
        .readTimeout(15, TimeUnit.SECONDS)
        .writeTimeout(15, TimeUnit.SECONDS)
        .build()

    // checkUrl (link previews) can hit arbitrary external hosts via absolute @Url — never proxy those.
    private val PROXY_ELIGIBLE_HOSTS = setOf("kick.com", "web.kick.com", "search.kick.com")

    // Default (SCOPE_CRITICAL) proxy scope: paths Kick is known to geo-block per channel/video.
    private val CRITICAL_PROXY_PATH_PREFIXES = listOf(
        "/api/v2/channels/",
        "/api/v1/channels/",
        "/api/v1/video/",
        "/api/v1/stream/"
    )

    // Resolves ProxyConfig live per connection so toggling the proxy applies without a restart.
    private val proxySelector = object : java.net.ProxySelector() {
        override fun select(uri: java.net.URI): List<java.net.Proxy> {
            if (!ProxyConfig.isConfigured) return listOf(java.net.Proxy.NO_PROXY)
            if (ProxyConfig.isWireGuard) {
                // No tunnel: a closed port, so the request fails instead of bypassing it.
                val port = WireGuardProxy.awaitPort().takeIf { it > 0 } ?: 1
                val local = java.net.InetSocketAddress(java.net.InetAddress.getLoopbackAddress(), port)
                return listOf(java.net.Proxy(java.net.Proxy.Type.SOCKS, local))
            }
            val type = if (ProxyConfig.type == ProxyConfig.TYPE_SOCKS5) {
                java.net.Proxy.Type.SOCKS
            } else {
                java.net.Proxy.Type.HTTP
            }
            val address = java.net.InetSocketAddress.createUnresolved(ProxyConfig.host, ProxyConfig.port)
            return listOf(java.net.Proxy(type, address))
        }

        override fun connectFailed(uri: java.net.URI, sa: java.net.SocketAddress, ioe: java.io.IOException) {
            // No-op: OkHttp already surfaces the failure to the caller.
        }
    }

    /** Debug builds talking to scripts/demo's server (see [demoServer]). */
    var demoMode = false
        private set

    init {
        // JDK SOCKS5 asks the default Authenticator for creds; scoped to the configured proxy's host/port.
        java.net.Authenticator.setDefault(object : java.net.Authenticator() {
            override fun getPasswordAuthentication(): java.net.PasswordAuthentication? {
                val user = ProxyConfig.username
                if (ProxyConfig.isWireGuard) return null
                if (requestorType != RequestorType.PROXY || user.isNullOrBlank()) return null
                if (!requestingHost.equals(ProxyConfig.host, ignoreCase = true) || requestingPort != ProxyConfig.port) return null
                return java.net.PasswordAuthentication(user, (ProxyConfig.password ?: "").toCharArray())
            }
        })
        // The Rust core sends the API calls: its 401s reach onUnauthorized the same way.
        runCatching {
            uniffi.kciktv_mobile.initLogging(dev.xacnio.kciktv.BuildConfig.DEBUG)
            if (dev.xacnio.kciktv.BuildConfig.DEBUG) demoServer()?.let { uniffi.kciktv_mobile.setDemoServer(it); demoMode = true }
            uniffi.kciktv_mobile.setSessionListener(object : uniffi.kciktv_mobile.SessionListener {
                override fun onUnauthorized(authHeader: String?, url: String) {
                    if (dev.xacnio.kciktv.shared.data.mock.MockConfig.enabled) return
                    val httpUrl = url.toHttpUrlOrNull() ?: return
                    onUnauthorized?.invoke(authHeader, httpUrl)
                }
            })
        }.onFailure { android.util.Log.e("RetrofitClient", "Rust core unavailable", it) }
    }

    /**
     * Debug builds: `adb shell setprop debug.kciktv.demo http://10.0.2.2:8787` sends every request to
     * scripts/demo's server (made-up channels for screenshots). Read once, at start.
     */
    private fun demoServer(): String? = runCatching {
        Class.forName("android.os.SystemProperties").getMethod("get", String::class.java)
            .invoke(null, "debug.kciktv.demo") as String
    }.getOrNull()?.takeIf { it.startsWith("http://") || it.startsWith("https://") }

    /** Hands ProxyConfig to the Rust core, which routes the API calls. */
    private fun syncRustProxy() {
        val wg = ProxyConfig.isWireGuard
        // While WireGuard starts the core goes direct briefly; after a failure, to a closed port.
        val wgPort = WireGuardProxy.port
        runCatching {
            uniffi.kciktv_mobile.setProxy(
                if (wg) uniffi.kciktv_core.ProxySettings(
                    enabled = ProxyConfig.isConfigured && (wgPort > 0 || WireGuardProxy.error != null),
                    kind = uniffi.kciktv_core.ProxyKind.SOCKS5,
                    scope = if (ProxyConfig.scope == ProxyConfig.SCOPE_ALL) uniffi.kciktv_core.ProxyScope.ALL
                        else uniffi.kciktv_core.ProxyScope.CRITICAL,
                    host = "127.0.0.1",
                    port = (if (wgPort > 0) wgPort else 1).toUShort(),
                    username = null,
                    password = null,
                ) else uniffi.kciktv_core.ProxySettings(
                    enabled = ProxyConfig.enabled,
                    kind = if (ProxyConfig.type == ProxyConfig.TYPE_HTTP) uniffi.kciktv_core.ProxyKind.HTTP
                        else uniffi.kciktv_core.ProxyKind.SOCKS5,
                    scope = if (ProxyConfig.scope == ProxyConfig.SCOPE_ALL) uniffi.kciktv_core.ProxyScope.ALL
                        else uniffi.kciktv_core.ProxyScope.CRITICAL,
                    host = ProxyConfig.host,
                    port = ProxyConfig.port.coerceIn(0, 65535).toUShort(),
                    username = ProxyConfig.username,
                    password = ProxyConfig.password,
                )
            )
        }.onFailure { android.util.Log.e("RetrofitClient", "Rust proxy settings rejected", it) }
    }

        // Only reached through proxiedOkHttpClient's routing interceptor, never by Retrofit directly.
    private val proxyBackendClient: OkHttpClient = okHttpClient.newBuilder()
        .proxySelector(proxySelector)
        .proxyAuthenticator { _, response ->
            val user = ProxyConfig.username
            if (ProxyConfig.type != ProxyConfig.TYPE_HTTP || user.isNullOrBlank()) return@proxyAuthenticator null
            if (response.request.header("Proxy-Authorization") != null) return@proxyAuthenticator null
            response.request.newBuilder()
                .header("Proxy-Authorization", okhttp3.Credentials.basic(user, ProxyConfig.password ?: ""))
                .build()
        }
        .build()

    // OkHttp picks a proxy per host (Address ignores path), so SCOPE_CRITICAL switches clients per request.
    val proxiedOkHttpClient: OkHttpClient = OkHttpClient.Builder()
        .addInterceptor { chain ->
            val request = chain.request()
            val backend = if (shouldProxy(request.url)) proxyBackendClient else okHttpClient
            backend.newCall(request).execute()
        }
        .build()

    private fun shouldProxy(url: okhttp3.HttpUrl): Boolean {
        if (!ProxyConfig.isConfigured) return false
        if (url.host !in PROXY_ELIGIBLE_HOSTS) return false
        if (ProxyConfig.scope == ProxyConfig.SCOPE_ALL) return true
        val path = url.encodedPath
        return CRITICAL_PROXY_PATH_PREFIXES.any { path.startsWith(it) }
    }

    // Evicts pooled sockets so the old route isn't reused; off main since closing one is a blocking write.
    fun refreshProxy(prefs: dev.xacnio.kciktv.shared.data.prefs.AppPreferences) {
        ProxyConfig.syncFrom(prefs)
        syncRustProxy()
        proxyBackendClient.dispatcher.executorService.execute {
            proxyBackendClient.connectionPool.evictAll()
        }
        // WireGuard starts (or stops) off the main thread; the routes follow once it has.
        WireGuardProxy.apply {
            syncRustProxy()
            proxyBackendClient.connectionPool.evictAll()
        }
    }

    // Ignores ProxyConfig.enabled so a proxy can be verified before turning it on.
    fun buildProxyTestClient(proxy: java.net.Proxy): OkHttpClient {
        return newOkHttpClientBuilder()
            .proxy(proxy)
            .connectTimeout(8, TimeUnit.SECONDS)
            .readTimeout(8, TimeUnit.SECONDS)
            .build()
    }

    private val webRetrofit: Retrofit = Retrofit.Builder()
        .baseUrl(WEB_BASE_URL)
        .client(proxiedOkHttpClient)
        .addConverterFactory(GsonConverterFactory.create())
        .build()

    private val mainRetrofit: Retrofit = Retrofit.Builder()
        .baseUrl(BASE_URL)
        .client(proxiedOkHttpClient)
        .addConverterFactory(GsonConverterFactory.create())
        .build()

    private val githubRetrofit: Retrofit = Retrofit.Builder()
        .baseUrl(GITHUB_BASE_URL)
        .client(okHttpClient)
        .addConverterFactory(GsonConverterFactory.create())
        .build()

    private val searchRetrofit: Retrofit = Retrofit.Builder()
        .baseUrl(SEARCH_BASE_URL)
        .client(proxiedOkHttpClient)
        .addConverterFactory(GsonConverterFactory.create())
        .build()
    
    private val blerpRetrofit: Retrofit = Retrofit.Builder()
        .baseUrl(BLERP_BASE_URL)
        .client(okHttpClient)
        .addConverterFactory(GsonConverterFactory.create())
        .build()
    
    // Retrofit services: only for mock mode (MockInterceptor) and checkUrl's arbitrary hosts.
    private val retrofitLiveStreams: LiveStreamsApiService = webRetrofit.create(LiveStreamsApiService::class.java)
    private val retrofitChannel: ChannelApiService = mainRetrofit.create(ChannelApiService::class.java)
    private val retrofitAuth: AuthApiService = mainRetrofit.create(AuthApiService::class.java)
    private val retrofitGithub: GithubApiService = githubRetrofit.create(GithubApiService::class.java)
    private val retrofitSearch: SearchApiService = searchRetrofit.create(SearchApiService::class.java)
    private val retrofitBlerp: BlerpApiService = blerpRetrofit.create(BlerpApiService::class.java)

    // The Rust core (crates/kciktv-core) sends everything else.
    private val rustLiveStreams = RustLiveStreamsApiService()
    private val rustChannel = RustChannelApiService(retrofitChannel)
    private val rustAuth = RustAuthApiService()
    private val rustGithub = RustGithubApiService()
    private val rustSearch = RustSearchApiService()
    private val rustBlerp = RustBlerpApiService()

    private val mock: Boolean get() = dev.xacnio.kciktv.shared.data.mock.MockConfig.enabled

    val liveStreamsService: LiveStreamsApiService get() = if (mock) retrofitLiveStreams else rustLiveStreams

    val channelService: ChannelApiService get() = if (mock) retrofitChannel else rustChannel

    val authService: AuthApiService get() = if (mock) retrofitAuth else rustAuth

    val githubService: GithubApiService get() = if (mock) retrofitGithub else rustGithub

    val searchService: SearchApiService get() = if (mock) retrofitSearch else rustSearch

    val blerpService: BlerpApiService get() = if (mock) retrofitBlerp else rustBlerp
}
