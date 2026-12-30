package dev.xacnio.kciktv.shared.util

import android.content.Context
import com.bumptech.glide.Glide
import com.bumptech.glide.GlideBuilder
import com.bumptech.glide.Registry
import com.bumptech.glide.annotation.GlideModule
import com.bumptech.glide.integration.okhttp3.OkHttpUrlLoader
import com.bumptech.glide.load.engine.DiskCacheStrategy
import com.bumptech.glide.load.engine.cache.InternalCacheDiskCacheFactory
import com.bumptech.glide.load.engine.cache.LruResourceCache
import com.bumptech.glide.load.engine.cache.MemorySizeCalculator
import com.bumptech.glide.load.model.GlideUrl
import com.bumptech.glide.module.AppGlideModule
import com.bumptech.glide.request.RequestOptions
import com.bumptech.glide.signature.ObjectKey
import kotlinx.coroutines.runBlocking
import okhttp3.Interceptor
import okhttp3.OkHttpClient
import okhttp3.Protocol
import okhttp3.Response
import okhttp3.ResponseBody.Companion.toResponseBody
import java.io.IOException
import java.io.InputStream
import java.util.concurrent.TimeUnit

/** Glide .signature() key that rolls over every 5 minutes so thumbnails refresh. */
object ThumbnailCacheHelper {
    private const val CACHE_DURATION_MS = 5 * 60 * 1000L
    
    fun getCacheSignature(): ObjectKey {
        val timeBlock = System.currentTimeMillis() / CACHE_DURATION_MS
        return ObjectKey(timeBlock)
    }
}

/** Fetches kick.com/web.kick.com pictures via the Rust core: Cloudflare 429s OkHttp's TLS fingerprint after a burst. */
private class CorePictureInterceptor : Interceptor {
    override fun intercept(chain: Interceptor.Chain): Response {
        val request = chain.request()
        // In demo mode (debug builds, scripts/demo) every picture goes through the core, which sends it to the demo server.
        val viaCore = request.url.host in CORE_HOSTS || dev.xacnio.kciktv.shared.data.api.RetrofitClient.demoMode
        if (request.method != "GET" || !viaCore) return chain.proceed(request)
        val reply = try {
            runBlocking { uniffi.kciktv_mobile.fetchBytes(request.url.toString()) }
        } catch (e: Exception) {
            throw IOException("picture fetch failed: ${e.message}", e)
        }
        val status = reply.status.toInt()
        // web.kick.com sometimes answers 429 with the picture in the body; keep it.
        val code = if (status == 429 && looksLikePicture(reply.bytes)) 200 else status
        return Response.Builder()
            .request(request)
            .protocol(Protocol.HTTP_2)
            .code(code)
            .message(if (code in 200..299) "OK" else "HTTP $code")
            .body(reply.bytes.toResponseBody(null))
            .build()
    }

    private fun looksLikePicture(b: ByteArray): Boolean = b.size > 12 && (
        (b[0] == 0xFF.toByte() && b[1] == 0xD8.toByte()) || // JPEG
            (b[0] == 0x89.toByte() && b[1] == 'P'.code.toByte()) || // PNG
            (b[0] == 'R'.code.toByte() && b[8] == 'W'.code.toByte()) || // WebP
            (b[0] == 'G'.code.toByte() && b[1] == 'I'.code.toByte()) // GIF
        )

    companion object {
        private val CORE_HOSTS = setOf("web.kick.com", "kick.com")
    }
}

@GlideModule
class CustomAppGlideModule : AppGlideModule() {
    
    override fun applyOptions(context: Context, builder: GlideBuilder) {
        // Read directly so Glide init doesn't build AppPreferences (and its CryptoManager).
        // Toggle changes apply after restart.
        val lowBattery = context.getSharedPreferences("kick_tv_prefs", Context.MODE_PRIVATE)
            .getBoolean("low_battery_mode_enabled", false)

        // Glide's default is ~2 screens of bitmaps; 1.5 normally, 1.0 in battery saver.
        val screens = if (lowBattery) 1.0f else 1.5f
        val calculator = MemorySizeCalculator.Builder(context)
            .setMemoryCacheScreens(screens)
            .setBitmapPoolScreens(screens)
            .build()
        builder.setMemoryCache(LruResourceCache(calculator.memoryCacheSize.toLong()))

        // Thumbnails rotate every 5 minutes (ThumbnailCacheHelper), so a big disk cache buys little.
        val diskCacheSize = if (lowBattery) 30L * 1024 * 1024 else 100L * 1024 * 1024
        builder.setDiskCache(InternalCacheDiskCacheFactory(context, "glide_cache", diskCacheSize))

        // Default is one thread, where chat history's badges and emotes starve the quick emote bar.
        builder.setDiskCacheExecutor(
            com.bumptech.glide.load.engine.executor.GlideExecutor.newDiskCacheBuilder()
                .setThreadCount(2)
                .build()
        )

        builder.setDefaultRequestOptions(
            RequestOptions()
                .diskCacheStrategy(DiskCacheStrategy.AUTOMATIC)
                .timeout(15000)
        )
    }
    
    override fun registerComponents(context: Context, glide: Glide, registry: Registry) {
        // No retry interceptor: OkHttp and Glide already retry.
        val client = OkHttpClient.Builder()
            .connectTimeout(10, TimeUnit.SECONDS)
            .readTimeout(15, TimeUnit.SECONDS)
            .writeTimeout(15, TimeUnit.SECONDS)
            .retryOnConnectionFailure(true)
            .connectionPool(okhttp3.ConnectionPool(5, 30, TimeUnit.SECONDS))
            .addInterceptor(CorePictureInterceptor())
            .build()

        registry.replace(
            GlideUrl::class.java,
            InputStream::class.java,
            OkHttpUrlLoader.Factory(client)
        )
    }
    
    override fun isManifestParsingEnabled(): Boolean = false
}
