package dev.xacnio.kciktv.shared.ui.utils

import android.content.Context
import android.graphics.*
import android.graphics.drawable.Animatable
import android.graphics.drawable.Drawable
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.view.View
import com.bumptech.glide.Glide
import com.bumptech.glide.load.engine.DiskCacheStrategy
import com.bumptech.glide.load.resource.gif.GifDrawable
import com.bumptech.glide.request.target.CustomTarget
import com.bumptech.glide.request.target.Target
import com.bumptech.glide.request.transition.Transition
import com.bumptech.glide.signature.ObjectKey
import com.github.penfeizhou.animation.apng.APNGDrawable
import java.lang.ref.WeakReference
import java.util.Collections
import java.util.WeakHashMap
import dev.xacnio.kciktv.shared.ui.adapter.ChatAdapter
import dev.xacnio.kciktv.shared.util.Constants

/** One shared animated master per emote id; views are invalidated directly so emotes inside TextView spans keep animating. */
object EmoteManager {
    private const val EMOTE_BASE_URL = "https://files.kick.com/emotes/"
    
    // 33ms ≈ 30fps: emotes are tiny, so 60fps looks the same at about twice the decode/draw work.
    private const val DEFAULT_FRAME_INTERVAL_MS = 33L
    private const val INVALIDATION_BATCH_MS = 33L

    enum class Category { EMOTE, BADGE }

    // Battery saver per-surface settings (mirrored from AppPreferences): when off, the first frame shows statically.
    // The quick-emote bar is gated in QuickEmoteAdapter.
    @Volatile var chatEmotesAnimated: Boolean = true
        private set
    @Volatile var badgesAnimated: Boolean = true
        private set
    @Volatile var quickPanelEmotesAnimated: Boolean = true
    // Frame interval for animated chat emotes, derived from the user's FPS choice (15/30/60).
    @Volatile private var chatEmoteFrameIntervalMs: Long = DEFAULT_FRAME_INTERVAL_MS
    
    /** Broader Battery Saver flag (quality cap, slower timers); doesn't gate emote/badge animation. Read by e.g. ShimmerLayout. */
    @Volatile var lowBatteryMode: Boolean = false

    /** prefs.lowBatteryModeEnabled && prefs.batterySaverDisableShimmer, read by ShimmerLayout. */
    @Volatile var shimmerDisabled: Boolean = false

    /** Set while no chat surface is visible (screen off / backgrounded); new entries start static until resumeAllAnimations(). */
    @Volatile var animationsPaused: Boolean = false
        private set

    private val emoteEntries = mutableMapOf<String, EmoteEntry>()
    // Chat can reference unlimited distinct emotes: keep at most this many decoded masters
    private const val MAX_EMOTE_ENTRIES = 300

    /** Adds an entry (newest last) and drops the oldest ones no visible view is drawing. */
    private fun putEntry(key: String, entry: EmoteEntry) {
        val evicted = ArrayList<EmoteEntry>()
        synchronized(emoteEntries) {
            emoteEntries.remove(key)
            emoteEntries[key] = entry
            if (emoteEntries.size > MAX_EMOTE_ENTRIES) {
                val it = emoteEntries.entries.iterator()
                while (emoteEntries.size > MAX_EMOTE_ENTRIES && it.hasNext()) {
                    val e = it.next()
                    if (e.key != key && !e.value.isInUse()) {
                        it.remove()
                        evicted.add(e.value)
                    }
                }
            }
        }
        for (e in evicted) e.pauseMaster()
    }
    private val activeTargets = mutableMapOf<String, Target<*>>()

    /** Card-shaped emotes (collectibles), drawn at their own aspect ratio instead of square. */
    private val aspectRatioEmoteIds = Collections.synchronizedSet(mutableSetOf<String>())

    /** Ids come from the channel's emote categories; true = changed, so rebind visible rows (history may have rendered first). */
    fun setAspectRatioEmotes(ids: Set<String>): Boolean {
        synchronized(aspectRatioEmoteIds) {
            if (aspectRatioEmoteIds == ids) return false
            // Drop entries cached with the wrong shape; this only happens on channel switch.
            val changed = (aspectRatioEmoteIds - ids) + (ids - aspectRatioEmoteIds)
            aspectRatioEmoteIds.clear()
            aspectRatioEmoteIds.addAll(ids)
            changed.forEach { emoteEntries.remove(it) }
            return changed.isNotEmpty()
        }
    }

    private fun preservesAspect(emoteId: String): Boolean =
        synchronized(aspectRatioEmoteIds) { aspectRatioEmoteIds.contains(emoteId) }

    /** Call when no chat surface is visible; idempotent, pair with [resumeAllAnimations]. */
    fun pauseAllAnimations() {
        if (animationsPaused) return
        animationsPaused = true
        val snapshot = synchronized(emoteEntries) { emoteEntries.values.toList() }
        for (entry in snapshot) entry.pauseMaster()
    }

    /** Restarts animations stopped by [pauseAllAnimations] (per-surface settings still apply). */
    fun resumeAllAnimations() {
        if (!animationsPaused) return
        animationsPaused = false
        val snapshot = synchronized(emoteEntries) { emoteEntries.values.toList() }
        for (entry in snapshot) entry.ensureRunning()
    }

    /** Per-surface toggles only apply while the Battery Saver master is on; FPS always applies. Safe at runtime. */
    fun applyBatterySettings(
        masterEnabled: Boolean,
        chatEmotes: Boolean,
        badges: Boolean,
        quickPanel: Boolean,
        chatEmoteFps: Int
    ) {
        setChatEmoteFps(chatEmoteFps)
        setChatEmotesAnimated(!masterEnabled || chatEmotes)
        setBadgesAnimated(!masterEnabled || badges)
        quickPanelEmotesAnimated = !masterEnabled || quickPanel
    }

    /** Toggles animated chat emotes, applying to existing entries immediately. */
    fun setChatEmotesAnimated(enabled: Boolean) {
        chatEmotesAnimated = enabled
        forEachEntryOfCategory(Category.EMOTE) { if (enabled) it.ensureRunning() else it.pauseMaster() }
    }

    /** Toggles animated subscriber badges, applying to existing entries immediately. */
    fun setBadgesAnimated(enabled: Boolean) {
        badgesAnimated = enabled
        if (enabled) {
            // Static BitmapDrawables can't animate: drop them so the next bind loads the APNG.
            synchronized(emoteEntries) {
                val it = emoteEntries.entries.iterator()
                while (it.hasNext()) {
                    val e = it.next().value
                    if (e.category == Category.BADGE && e.master !is android.graphics.drawable.Animatable) {
                        it.remove()
                    }
                }
            }
            forEachEntryOfCategory(Category.BADGE) { it.ensureRunning() }
        } else {
            forEachEntryOfCategory(Category.BADGE) { it.pauseMaster() }
        }
    }

    /** Updates the chat-emote FPS cap (15/30/60). Applies live — entries read it per frame. */
    fun setChatEmoteFps(fps: Int) {
        chatEmoteFrameIntervalMs = fpsToInterval(fps)
    }

    /** Public emote image URL, for surfaces that load their own (static) copy. */
    fun emoteUrl(emoteId: String): String = "$EMOTE_BASE_URL$emoteId/fullsize"

    private fun fpsToInterval(fps: Int): Long =
        when (fps) {
            60 -> 16L
            15 -> 66L
            else -> 33L // 30fps default
        }

    private inline fun forEachEntryOfCategory(category: Category, action: (EmoteEntry) -> Unit) {
        val snapshot = synchronized(emoteEntries) { emoteEntries.values.toList() }
        for (entry in snapshot) if (entry.category == category) action(entry)
    }
    
    // Pending loads for loadSynchronizedImage
    private val pendingCallbacks = mutableMapOf<String, MutableList<Pair<WeakReference<View>, (Drawable) -> Unit>>>()
    
    // Pending loads for loadSynchronizedEmote (callbacks get the EmoteEntry)
    private val sharedPendingCallbacks = mutableMapOf<String, MutableList<Pair<WeakReference<View>, (EmoteEntry) -> Unit>>>()

    // Batched view invalidation — collects views and flushes every INVALIDATION_BATCH_MS
    private val viewsToInvalidate = Collections.synchronizedSet(mutableSetOf<View>())
    private val invalidationHandler = Handler(Looper.getMainLooper())
    @Volatile private var invalidationScheduled = false
    private val invalidationRunnable = Runnable {
        invalidationScheduled = false
        synchronized(viewsToInvalidate) {
            val iterator = viewsToInvalidate.iterator()
            while (iterator.hasNext()) {
                iterator.next().invalidate()
                iterator.remove()
            }
        }
    }

    private fun requestViewInvalidation(view: View) {
        viewsToInvalidate.add(view)
        if (!invalidationScheduled) {
            invalidationScheduled = true
            invalidationHandler.postDelayed(invalidationRunnable, INVALIDATION_BATCH_MS)
        }
    }

    internal class EmoteEntry(
        val id: String,
        val master: Drawable,
        val size: Int,
        val category: Category = Category.EMOTE,
        preserveAspect: Boolean = false
    ) {
        // Collectibles keep their aspect: height is the anchor (`size`), width follows the art's ratio.
        val bufferWidth: Int
        val bufferHeight: Int
        val buffer: Bitmap
        private val bufferCanvas: Canvas

        init {
            val artWidth = master.intrinsicWidth
            val artHeight = master.intrinsicHeight
            if (preserveAspect && artWidth > 0 && artHeight > 0) {
                val scale = size.toFloat() / artHeight
                bufferWidth = (artWidth * scale).toInt().coerceAtLeast(1)
                bufferHeight = size
            } else {
                bufferWidth = size
                bufferHeight = size
            }
            buffer = Bitmap.createBitmap(bufferWidth, bufferHeight, Bitmap.Config.ARGB_8888)
            bufferCanvas = Canvas(buffer)
        }
        val viewers = Collections.synchronizedSet(Collections.newSetFromMap(WeakHashMap<Drawable, Boolean>()))
        private val mainHandler = Handler(Looper.getMainLooper())
        @Volatile private var lastCaptureTime: Long = -1
        @Volatile private var lastInvalidationTime: Long = 0

        // Per-surface settings: badges use a fixed cap; chat emotes follow the user's FPS.
        private fun frameIntervalMs(): Long =
            if (category == Category.BADGE) DEFAULT_FRAME_INTERVAL_MS else chatEmoteFrameIntervalMs

        private fun categoryAnimated(): Boolean =
            if (category == Category.BADGE) badgesAnimated else chatEmotesAnimated

        @androidx.annotation.Keep
        private val callback = object : Drawable.Callback {
            override fun invalidateDrawable(who: Drawable) {
                val now = SystemClock.uptimeMillis()
                if (now - lastInvalidationTime < frameIntervalMs()) return
                lastInvalidationTime = now

                // Drop only GC'd viewers; detached ones are kept so the animation resumes on re-attach.
                // pauseMaster only once every viewer is gone.
                var hasAnyViewer = false
                synchronized(viewers) {
                    val iterator = viewers.iterator()
                    while (iterator.hasNext()) {
                        val proxy = iterator.next()
                        if (proxy == null) {
                            iterator.remove()
                        } else {
                            val v = when (proxy) {
                                is ScalingProxyDrawable -> proxy.viewRef.get()
                                is ProxyDrawable -> proxy.viewRef.get()
                                else -> null
                            }
                            if (v == null) {
                                iterator.remove()
                            } else {
                                hasAnyViewer = true
                                if (v.isAttachedToWindow) {
                                    when (proxy) {
                                        is ScalingProxyDrawable -> proxy.triggerInvalidation()
                                        is ProxyDrawable -> proxy.triggerInvalidation()
                                    }
                                }
                            }
                        }
                    }
                }
                if (!hasAnyViewer) {
                    pauseMaster()
                }
            }

            override fun scheduleDrawable(who: Drawable, what: Runnable, `when`: Long) {
                mainHandler.removeCallbacks(what)
                val delay = Math.max(0L, `when` - SystemClock.uptimeMillis())
                val clampedDelay = Math.max(delay, frameIntervalMs())
                mainHandler.postDelayed(what, clampedDelay)
            }

            override fun unscheduleDrawable(who: Drawable, what: Runnable) {
                mainHandler.removeCallbacks(what)
            }
        }

        init {
            master.callback = callback
            master.setBounds(0, 0, bufferWidth, bufferHeight)
            // Only the per-surface settings gate animation, not Battery Saver mode.
            if (master is Animatable && !animationsPaused && categoryAnimated()) {
                if (master is GifDrawable) {
                    master.setLoopCount(GifDrawable.LOOP_FOREVER)
                }
                master.start()
            }
        }

        fun attachViewer(proxy: Drawable) {
            viewers.add(proxy)
            ensureRunning()
        }

        /** Whether any attached view still draws this entry. */
        fun isInUse(): Boolean = synchronized(viewers) {
            viewers.any { proxy ->
                val v = when (proxy) {
                    is ScalingProxyDrawable -> proxy.viewRef.get()
                    is ProxyDrawable -> proxy.viewRef.get()
                    else -> null
                }
                v != null && v.isAttachedToWindow
            }
        }

        fun ensureRunning() {
            if (animationsPaused || !categoryAnimated()) return
            try {
                val d = master
                if (d is Animatable && !d.isRunning) {
                    d.start()
                }
            } catch (_: Exception) { }
        }

        /** Stop master animation so the APNG/GIF decoder thread stops scheduling frames. */
        fun pauseMaster() {
            try {
                val d = master
                if (d is Animatable && d.isRunning) {
                    d.stop()
                }
            } catch (_: Exception) { }
        }

        fun captureFrame() {
            val currentTime = SystemClock.uptimeMillis()
            if (currentTime - lastCaptureTime < frameIntervalMs()) return
            lastCaptureTime = currentTime
            try {
                buffer.eraseColor(Color.TRANSPARENT)
                master.draw(bufferCanvas)
            } catch (e: Exception) {
                // e.g. "Buffer not large enough for pixels" on some Android versions
                android.util.Log.e("EmoteManager", "Error capturing frame for $id: ${e.message}")
            }
        }
    }

    internal class ProxyDrawable(private val entry: EmoteEntry, view: View) : Drawable() {
        private val paint = Paint(Paint.FILTER_BITMAP_FLAG or Paint.ANTI_ALIAS_FLAG)
        internal val viewRef = WeakReference(view)

        fun triggerInvalidation() {
            val view = viewRef.get() ?: return
            if (!view.isAttachedToWindow) return
            requestViewInvalidation(view)
            invalidateSelf()
        }

        override fun draw(canvas: Canvas) {
            entry.captureFrame()
            // The buffer is already at its target size
            canvas.drawBitmap(entry.buffer, 0f, 0f, paint)
        }

        override fun getIntrinsicWidth(): Int = entry.bufferWidth
        override fun getIntrinsicHeight(): Int = entry.bufferHeight

        override fun setAlpha(alpha: Int) {
            paint.alpha = alpha
            invalidateSelf()
        }

        override fun setColorFilter(colorFilter: ColorFilter?) {
            paint.colorFilter = colorFilter
            invalidateSelf()
        }

        @Suppress("DEPRECATION")
        override fun getOpacity(): Int = PixelFormat.TRANSLUCENT
    }

    /** Draws the shared master buffer scaled to the display size. */
    internal class ScalingProxyDrawable(
        private val entry: EmoteEntry,
        view: View,
        private val targetSize: Int
    ) : Drawable() {
        private val paint = Paint(Paint.FILTER_BITMAP_FLAG or Paint.ANTI_ALIAS_FLAG)
        internal val viewRef = WeakReference(view)
        private val srcRect = Rect(0, 0, entry.bufferWidth, entry.bufferHeight)

        // Scale by height, matching how the buffer was sized — width follows from the art's ratio.
        private val fitScale = targetSize.toFloat() / entry.bufferHeight
        private val drawnWidth = (entry.bufferWidth * fitScale).toInt().coerceAtLeast(1)
        private val drawnHeight = targetSize
        private val dstRect = RectF(0f, 0f, drawnWidth.toFloat(), drawnHeight.toFloat())

        fun triggerInvalidation() {
            val view = viewRef.get() ?: return
            if (!view.isAttachedToWindow) return
            requestViewInvalidation(view)
            invalidateSelf()
        }

        override fun draw(canvas: Canvas) {
            entry.captureFrame()
            canvas.drawBitmap(entry.buffer, srcRect, dstRect, paint)
        }

        override fun getIntrinsicWidth(): Int = drawnWidth
        override fun getIntrinsicHeight(): Int = drawnHeight

        override fun setAlpha(alpha: Int) {
            paint.alpha = alpha
            invalidateSelf()
        }

        override fun setColorFilter(colorFilter: ColorFilter?) {
            paint.colorFilter = colorFilter
            invalidateSelf()
        }

        @Suppress("DEPRECATION")
        override fun getOpacity(): Int = PixelFormat.TRANSLUCENT
    }

    /** Every instance of an emote id shares one animation frame, whatever its display size. */
    fun loadSynchronizedEmote(
        context: Context,
        emoteId: String,
        size: Int,
        targetView: View,
        priority: com.bumptech.glide.Priority = com.bumptech.glide.Priority.NORMAL,
        onReady: (Drawable) -> Unit
    ) {
        val key = emoteId
        
        // Largest common size, for quality
        val masterSize = 48
        
        // Bounds come from the proxy's own intrinsics rather than a square `size`, or a
        // card-shaped emote would be stretched back out — chat spans size off these bounds.
        val entry = emoteEntries[key]
        if (entry != null) {
            val proxy = ScalingProxyDrawable(entry, targetView, size)
            entry.attachViewer(proxy)
            proxy.setBounds(0, 0, proxy.intrinsicWidth, proxy.intrinsicHeight)
            onReady(proxy)
            return
        }

        val pending = sharedPendingCallbacks[key]
        if (pending != null) {
            pending.add(Pair(WeakReference(targetView), { loadedEntry: EmoteEntry ->
                val proxy = ScalingProxyDrawable(loadedEntry, targetView, size)
                loadedEntry.attachViewer(proxy)
                proxy.setBounds(0, 0, proxy.intrinsicWidth, proxy.intrinsicHeight)
                onReady(proxy)
            }))
            return
        }

        sharedPendingCallbacks[key] = mutableListOf(Pair(WeakReference(targetView), { loadedEntry: EmoteEntry ->
            val proxy = ScalingProxyDrawable(loadedEntry, targetView, size)
            loadedEntry.attachViewer(proxy)
            proxy.setBounds(0, 0, proxy.intrinsicWidth, proxy.intrinsicHeight)
            onReady(proxy)
        }))

        val url = "$EMOTE_BASE_URL$emoteId/fullsize"
        loadInternalShared(context, url, key, masterSize, priority)
    }

    fun loadSynchronizedImage(
        context: Context,
        url: String,
        size: Int,
        targetView: View,
        onReady: (Drawable) -> Unit
    ) {
        val key = "url_${url.hashCode()}_$size"
        
        val entry = emoteEntries[key]
        if (entry != null) {
            val proxy = ProxyDrawable(entry, targetView)
            entry.attachViewer(proxy)
            proxy.setBounds(0, 0, size, size)
            onReady(proxy)
            return
        }
        
        val pending = pendingCallbacks[key]
        if (pending != null) {
            pending.add(Pair(WeakReference(targetView), onReady))
            return
        }
        
        pendingCallbacks[key] = mutableListOf(Pair(WeakReference(targetView), onReady))
        loadInternal(context, url, key, size, onReady)
    }

    private fun loadInternal(
        context: Context,
        url: String,
        key: String,
        size: Int,
        @Suppress("UNUSED_PARAMETER") onReady: (Drawable) -> Unit
    ) {
        // Use APNGDrawable for PNG URLs (animated subscriber badges)
        if (url.contains(".png", ignoreCase = true)) {
            loadInternalApng(url, key, size)
            return
        }

        val target = object : CustomTarget<Drawable>(size, size) {
            override fun onResourceReady(resource: Drawable, transition: Transition<in Drawable>?) {
                android.util.Log.d("EmoteManager", "✅ Loaded emote: $url")
                val newEntry = EmoteEntry(key, resource, size)
                putEntry(key, newEntry)
                
                val callbacks = pendingCallbacks.remove(key) ?: return
                for ((viewRef, callback) in callbacks) {
                    val view = viewRef.get() ?: continue
                    val proxy = ProxyDrawable(newEntry, view)
                    newEntry.attachViewer(proxy)
                    proxy.setBounds(0, 0, size, size)
                    callback(proxy)
                }
                
                activeTargets.remove(key)
            }

            override fun onLoadCleared(placeholder: Drawable?) {}
            
            override fun onLoadFailed(errorDrawable: Drawable?) {
                android.util.Log.e("EmoteManager", "❌ Failed to load emote: $url")
                pendingCallbacks.remove(key)
                activeTargets.remove(key)
            }
        }

        activeTargets[key] = target

        val glideUrl = com.bumptech.glide.load.model.GlideUrl(
            url,
            com.bumptech.glide.load.model.LazyHeaders.Builder()
                .addHeader("User-Agent", dev.xacnio.kciktv.shared.util.Constants.USER_AGENT)
                .build()
        )

        Glide.with(context.applicationContext)
            .asDrawable()
            .load(glideUrl)
            .signature(ObjectKey("v10_sync_render_$key"))
            .diskCacheStrategy(DiskCacheStrategy.DATA)
            .disallowHardwareConfig() // needed for BitmapShader/span drawing
            .into(target)
    }

    /** Glide flattens APNG to a static bitmap; penfeizhou's APNGDrawable plays it. */
    private fun loadInternalApng(url: String, key: String, size: Int) {
        val targetView = pendingCallbacks[key]?.firstOrNull()?.first?.get()
        if (targetView == null) {
            android.util.Log.e("EmoteManager", "❌ Failed to load APNG badge: targetView is null for key $key")
            pendingCallbacks.remove(key)
            return
        }

        // An APNGDrawable that is never started draws blank, so load the static first frame via Glide.
        if (!badgesAnimated) {
            loadStaticBadge(targetView.context.applicationContext, url, key, size)
            return
        }

        ApngBadgeManager.loadBadge(url, size, targetView) { apngDrawable ->
            if (apngDrawable != null) {
                (apngDrawable as? APNGDrawable)?.setAutoPlay(true)
                android.util.Log.d("EmoteManager", "✅ Loaded APNG badge via ApngBadgeManager: $url")

                Handler(Looper.getMainLooper()).post {
                    val newEntry = EmoteEntry(key, apngDrawable, size, Category.BADGE)
                    putEntry(key, newEntry)

                    val callbacks = pendingCallbacks.remove(key) ?: return@post
                    for ((viewRef, callback) in callbacks) {
                        val view = viewRef.get() ?: continue
                        val proxy = ProxyDrawable(newEntry, view)
                        newEntry.attachViewer(proxy)
                        proxy.setBounds(0, 0, size, size)
                        callback(proxy)
                    }
                }
            } else {
                // Plain PNG/WebP or failed APNG decode: load statically rather than leave a gap in the line.
                val ctx = pendingCallbacks[key]?.firstNotNullOfOrNull { it.first.get() }?.context
                if (ctx != null) loadStaticBadge(ctx.applicationContext, url, key, size)
                else pendingCallbacks.remove(key)
            }
        }
    }

    /** For disabled badge animation: an unstarted APNGDrawable would render blank. */
    private fun loadStaticBadge(context: Context, url: String, key: String, size: Int) {
        val glideUrl = com.bumptech.glide.load.model.GlideUrl(
            url,
            com.bumptech.glide.load.model.LazyHeaders.Builder()
                .addHeader("User-Agent", dev.xacnio.kciktv.shared.util.Constants.USER_AGENT)
                .build()
        )
        Glide.with(context)
            .asDrawable()
            .load(glideUrl)
            .dontAnimate()
            .signature(ObjectKey("static_badge_$key"))
            .diskCacheStrategy(DiskCacheStrategy.DATA)
            .disallowHardwareConfig()
            .into(object : CustomTarget<Drawable>(size, size) {
                override fun onResourceReady(resource: Drawable, transition: Transition<in Drawable>?) {
                    val newEntry = EmoteEntry(key, resource, size, Category.BADGE)
                    putEntry(key, newEntry)
                    val callbacks = pendingCallbacks.remove(key) ?: return
                    for ((viewRef, callback) in callbacks) {
                        val view = viewRef.get() ?: continue
                        val proxy = ProxyDrawable(newEntry, view)
                        newEntry.attachViewer(proxy)
                        proxy.setBounds(0, 0, size, size)
                        callback(proxy)
                    }
                }

                override fun onLoadCleared(placeholder: Drawable?) {}

                override fun onLoadFailed(errorDrawable: Drawable?) {
                    android.util.Log.e("EmoteManager", "❌ Failed to load static badge: $url")
                    pendingCallbacks.remove(key)
                }
            })
    }

    /** Skips the PNG URL check and goes straight to the APNG load. */
    fun loadBadgeSynchronized(
        @Suppress("UNUSED_PARAMETER") context: Context,
        url: String,
        size: Int,
        targetView: View,
        onReady: (Drawable) -> Unit
    ) {
        val key = "v6_$url"

        val callbacks = pendingCallbacks[key]
        if (callbacks != null) {
            callbacks.add(Pair(WeakReference(targetView), onReady))
            return
        }

        val entry = emoteEntries[key]
        if (entry != null) {
            val proxy = ProxyDrawable(entry, targetView)
            entry.attachViewer(proxy)
            proxy.setBounds(0, 0, size, size)
            onReady(proxy)
            return
        }

        pendingCallbacks[key] = mutableListOf(Pair(WeakReference(targetView), onReady))
        loadInternalApng(url, key, size)
    }

    /** Callbacks get the EmoteEntry so each can make its own sized proxy. */
    private fun loadInternalShared(
        context: Context,
        url: String,
        key: String,
        masterSize: Int,
        priority: com.bumptech.glide.Priority = com.bumptech.glide.Priority.NORMAL,
    ) {
        val target = object : CustomTarget<Drawable>(masterSize, masterSize) {
            override fun onResourceReady(resource: Drawable, transition: Transition<in Drawable>?) {
                android.util.Log.d("EmoteManager", "✅ Loaded shared emote: $url")
                // key is the emote id here, which is what marks a collectible.
                val newEntry = EmoteEntry(
                    key,
                    resource,
                    masterSize,
                    preserveAspect = preservesAspect(key)
                )
                putEntry(key, newEntry)
                
                val callbacks = sharedPendingCallbacks.remove(key) ?: return
                for ((viewRef, callback) in callbacks) {
                    if (viewRef.get() == null) continue
                    callback(newEntry)
                }
                
                activeTargets.remove(key)
            }

            override fun onLoadCleared(placeholder: Drawable?) {}
            
            override fun onLoadFailed(errorDrawable: Drawable?) {
                android.util.Log.e("EmoteManager", "❌ Failed to load shared emote: $url")
                sharedPendingCallbacks.remove(key)
                activeTargets.remove(key)
            }
        }

        activeTargets[key] = target

        val glideUrl = com.bumptech.glide.load.model.GlideUrl(
            url,
            com.bumptech.glide.load.model.LazyHeaders.Builder()
                .addHeader("User-Agent", dev.xacnio.kciktv.shared.util.Constants.USER_AGENT)
                .build()
        )

        Glide.with(context.applicationContext)
            .asDrawable()
            .load(glideUrl)
            .signature(ObjectKey("v12_shared_sync_$key"))
            .diskCacheStrategy(DiskCacheStrategy.DATA)
            .disallowHardwareConfig()
            .priority(priority)
            .into(target)
    }

    fun unregisterViewer(view: View) {
        // Prevents ghost viewers piling up as RecyclerView recycles rows.
        for (entry in emoteEntries.values) {
            synchronized(entry.viewers) {
                entry.viewers.removeAll { proxy ->
                    when (proxy) {
                        is ScalingProxyDrawable -> proxy.viewRef.get().let { it == null || it == view }
                        is ProxyDrawable -> proxy.viewRef.get().let { it == null || it == view }
                        else -> false
                    }
                }
            }
        }
    }

    private val pendingEmoteLoads = java.util.WeakHashMap<View, java.util.concurrent.atomic.AtomicInteger>()

    fun renderEmoteText(textView: android.widget.TextView, content: String, emoteSize: Int) {
        val resultText = StringBuilder()
        val emotePlaceholders = mutableListOf<Triple<Int, String, String>>()
        var lastEnd = 0

        for (tag in dev.xacnio.kciktv.shared.util.EmoteTags.find(content)) {
            resultText.append(content.substring(lastEnd, tag.start))
            val emoteId = tag.idText
            val emoteName = tag.name
            val actualPosition = resultText.length
            // U+FFFC (object replacement character) holds the span's place
            resultText.append("\uFFFC")
            emotePlaceholders.add(Triple(actualPosition, emoteId, emoteName))
            lastEnd = tag.end
        }
        resultText.append(content.substring(lastEnd))

        val spannable = android.text.SpannableStringBuilder(resultText.toString())
        textView.setText(spannable, android.widget.TextView.BufferType.SPANNABLE)
        // A recycled row shows other text by the time an emote loads: that load is dropped.
        val token = Any()
        textView.setTag(dev.xacnio.kciktv.R.id.emote_render_token, token)

        if (emotePlaceholders.isEmpty()) return

        // Counted so the layout refreshes once, after the last emote loads
        val remaining = java.util.concurrent.atomic.AtomicInteger(emotePlaceholders.size)
        pendingEmoteLoads[textView] = remaining

        for ((pos, emoteId, _) in emotePlaceholders) {
            loadSynchronizedEmote(textView.context, emoteId, emoteSize, textView) { sharedDrawable ->
                if (textView.getTag(dev.xacnio.kciktv.R.id.emote_render_token) !== token) return@loadSynchronizedEmote
                try {
                    val currentText = textView.text
                    if (currentText is android.text.Spannable && pos < currentText.length) {
                        val span = try {
                           dev.xacnio.kciktv.shared.ui.adapter.ChatAdapter.CenterImageSpan(sharedDrawable, 4)
                         } catch (e: Exception) {
                           android.text.style.ImageSpan(sharedDrawable, android.text.style.ImageSpan.ALIGN_BOTTOM)
                         }
                         
                         currentText.getSpans(pos, pos + 1, android.text.style.ImageSpan::class.java).forEach {
                             currentText.removeSpan(it)
                         }
                         currentText.setSpan(span, pos, pos + 1, android.text.Spannable.SPAN_EXCLUSIVE_EXCLUSIVE)
                         
                         if (remaining.decrementAndGet() <= 0) {
                             // Rebuilding the text forces a relayout; otherwise the top line can stay invisible.
                             val fresh = android.text.SpannableStringBuilder()
                             fresh.append(currentText.toString())
                             val allSpans = currentText.getSpans(0, currentText.length, Any::class.java)
                             for (s in allSpans) {
                                 val start = currentText.getSpanStart(s)
                                 val end = currentText.getSpanEnd(s)
                                 val flags = currentText.getSpanFlags(s)
                                 
                                 val newSpan = if (s is dev.xacnio.kciktv.shared.ui.adapter.ChatAdapter.CenterImageSpan) {
                                     dev.xacnio.kciktv.shared.ui.adapter.ChatAdapter.CenterImageSpan(s.drawable, s.rightMargin)
                                 } else {
                                     s
                                 }
                                 fresh.setSpan(newSpan, start, end, flags)
                             }
                             textView.text = ""
                             textView.setText(fresh, android.widget.TextView.BufferType.SPANNABLE)
                         } else {
                             textView.invalidate()
                         }
                    } else {
                        remaining.decrementAndGet()
                    }
                } catch (e: Exception) {
                    remaining.decrementAndGet()
                    android.util.Log.e("EmoteManager", "Error applying span: ${e.message}")
                }
            }
        }
    }
}
