package dev.xacnio.kciktv.shared.ui.utils

import android.graphics.drawable.Drawable
import android.os.Handler
import android.os.Looper
import android.view.View
import java.lang.ref.WeakReference
import java.nio.ByteBuffer
import java.util.concurrent.ConcurrentHashMap

/** Caches APNG bytes per URL; each ImageView gets its own APNGDrawable (the ImageView is its Drawable.Callback). */
object ApngBadgeManager {
    private const val MAX_CACHED_ENTRIES = 64

    private val bytesCache = object : java.util.LinkedHashMap<String, ByteArray>(
        MAX_CACHED_ENTRIES, 0.75f, true
    ) {
        override fun removeEldestEntry(eldest: MutableMap.MutableEntry<String, ByteArray>?): Boolean =
            size > MAX_CACHED_ENTRIES
    }

    private val pendingLoads = ConcurrentHashMap<String, MutableList<Pair<WeakReference<View>, (Drawable?) -> Unit>>>()
    private val mainHandler = Handler(Looper.getMainLooper())

    private val client by lazy {
        okhttp3.OkHttpClient.Builder()
            .connectTimeout(15, java.util.concurrent.TimeUnit.SECONDS)
            .readTimeout(15, java.util.concurrent.TimeUnit.SECONDS)
            .build()
    }

    fun loadBadge(
        url: String,
        size: Int,
        targetView: View,
        onReady: (Drawable?) -> Unit
    ) {
        val cachedBytes = synchronized(bytesCache) { bytesCache[url] }
        if (cachedBytes != null) {
            onReady(buildDrawable(cachedBytes, size))
            return
        }

        synchronized(pendingLoads) {
            val pending = pendingLoads[url]
            if (pending != null) {
                pending.add(Pair(WeakReference(targetView), onReady))
                return
            }
            pendingLoads[url] = mutableListOf(Pair(WeakReference(targetView), onReady))
        }

        Thread {
            try {
                val request = okhttp3.Request.Builder()
                    .url(url)
                    .header("User-Agent", dev.xacnio.kciktv.shared.util.Constants.USER_AGENT)
                    .build()
                val response = client.newCall(request).execute()
                if (response.isSuccessful) {
                    val bytes = response.body?.bytes()
                    if (bytes != null) {
                        synchronized(bytesCache) { bytesCache[url] = bytes }
                        mainHandler.post {
                            val callbacks = synchronized(pendingLoads) { pendingLoads.remove(url) } ?: return@post
                            for ((viewRef, callback) in callbacks) {
                                if (viewRef.get() != null) callback(buildDrawable(bytes, size))
                            }
                        }
                        return@Thread
                    }
                }
                android.util.Log.e("ApngBadgeManager", "Response failed for $url: ${response.code}")
            } catch (e: Exception) {
                android.util.Log.e("ApngBadgeManager", "Load failed: ${e.message}", e)
            }
            mainHandler.post {
                val callbacks = synchronized(pendingLoads) { pendingLoads.remove(url) }
                callbacks?.forEach { (_, callback) -> callback(null) }
            }
        }.start()
    }

    /** Not started: call (drawable as Animatable).start() after setImageDrawable() so the ImageView is its callback. */
    private fun buildDrawable(bytes: ByteArray, size: Int): Drawable? {
        // A plain PNG / WebP / GIF badge goes through APNGDrawable as a blank drawable that
        // still takes its size: an invisible gap in the chat line. Callers load those statically.
        if (!isApng(bytes)) return null
        return try {
            val loader = object : com.github.penfeizhou.animation.loader.ByteBufferLoader() {
                override fun getByteBuffer(): ByteBuffer = ByteBuffer.wrap(bytes)
            }
            com.github.penfeizhou.animation.apng.APNGDrawable(loader).also { apng ->
                apng.setBounds(0, 0, size, size)
            }
        } catch (e: Exception) {
            android.util.Log.e("ApngBadgeManager", "Failed to build APNGDrawable: ${e.message}")
            null
        }
    }

    /** True when the bytes are a PNG with an animation control chunk (acTL) before its image data. */
    private fun isApng(bytes: ByteArray): Boolean {
        val sig = byteArrayOf(0x89.toByte(), 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A)
        if (bytes.size < 16 || (0 until 8).any { bytes[it] != sig[it] }) return false
        var i = 8
        while (i + 8 <= bytes.size) {
            val len = ((bytes[i].toInt() and 0xFF) shl 24) or ((bytes[i + 1].toInt() and 0xFF) shl 16) or
                ((bytes[i + 2].toInt() and 0xFF) shl 8) or (bytes[i + 3].toInt() and 0xFF)
            val type = String(bytes, i + 4, 4, Charsets.US_ASCII)
            if (type == "acTL") return true
            if (type == "IDAT" || type == "IEND" || len < 0) return false
            i += 12 + len
        }
        return false
    }

    fun clearCache() {
        synchronized(bytesCache) { bytesCache.clear() }
    }
}
