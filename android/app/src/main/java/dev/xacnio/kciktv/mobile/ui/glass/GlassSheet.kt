package dev.xacnio.kciktv.mobile.ui.glass

import android.animation.ValueAnimator
import android.app.Activity
import android.app.Dialog
import android.content.Context
import android.content.ContextWrapper
import android.graphics.Bitmap
import android.graphics.BitmapShader
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.ColorFilter
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Path
import android.graphics.PixelFormat
import android.graphics.RectF
import android.graphics.Shader
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.LayerDrawable
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.os.SystemClock
import android.view.PixelCopy
import android.view.View
import android.view.ViewGroup
import android.view.ViewTreeObserver
import android.view.WindowManager
import androidx.core.content.ContextCompat
import com.google.android.material.bottomsheet.BottomSheetDialog
import dev.xacnio.kciktv.R
import java.util.concurrent.Executors

/** Bottom sheets on glass: a one-off PixelCopy of the window blurred off-thread, so it works where cross-window blur is off (e.g. Samsung). */
object GlassSheet {

    /** A [BottomSheetDialog] styled as glass. */
    @JvmStatic
    @JvmOverloads
    fun dialog(context: Context, theme: Int = 0): BottomSheetDialog {
        val dialog = if (theme == 0) {
            BottomSheetDialog(context, R.style.ThemeOverlay_KCIKTV_BottomSheetDialog_Glass)
        } else {
            BottomSheetDialog(context, theme)
        }
        style(dialog)
        if (theme == 0) padForSystemBars(dialog)
        return dialog
    }

    @JvmStatic
    fun style(dialog: Dialog) {
        val window = dialog.window ?: return
        val backdrop = SheetBackdrop(dialog)
        backdrop.capture()
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S && blurBehind(dialog.context)) {
            window.addFlags(WindowManager.LayoutParams.FLAG_BLUR_BEHIND)
            window.attributes = window.attributes.also {
                it.blurBehindRadius = (18f * dialog.context.resources.displayMetrics.density).toInt()
            }
            window.setDimAmount(0.32f)
        }
        // BottomSheetBehavior restores the material container's surface on first layout, so keep clearing it until then.
        window.decorView.addOnAttachStateChangeListener(object : View.OnAttachStateChangeListener {
            private var listener: ViewTreeObserver.OnPreDrawListener? = null

            override fun onViewAttachedToWindow(v: View) {
                v.post { backdrop.apply() }
                val observer = v.viewTreeObserver
                val l = object : ViewTreeObserver.OnPreDrawListener {
                    override fun onPreDraw(): Boolean {
                        val container = dialog.findViewById<ViewGroup>(
                            com.google.android.material.R.id.design_bottom_sheet
                        ) ?: return true
                        clearContainer(container)
                        backdrop.apply()
                        if (container.isLaidOut && v.viewTreeObserver.isAlive) {
                            v.viewTreeObserver.removeOnPreDrawListener(this)
                            listener = null
                        }
                        return true
                    }
                }
                listener = l
                observer.addOnPreDrawListener(l)
            }

            override fun onViewDetachedFromWindow(v: View) {
                listener?.let { if (v.viewTreeObserver.isAlive) v.viewTreeObserver.removeOnPreDrawListener(it) }
                listener = null
            }
        })
    }

    /** Bottom padding for the nav bar and keyboard, so the glass runs to the screen edge. */
    private fun padForSystemBars(dialog: Dialog) {
        val decor = dialog.window?.decorView ?: return
        var padded: View? = null
        var base = 0
        fun update(insets: androidx.core.view.WindowInsetsCompat) {
            val container = dialog.findViewById<ViewGroup>(
                com.google.android.material.R.id.design_bottom_sheet
            ) ?: return
            val content = container.getChildAt(0) ?: return
            if (padded !== content) {
                padded = content
                base = content.paddingBottom
            }
            val bars = insets.getInsets(
                androidx.core.view.WindowInsetsCompat.Type.navigationBars() or
                    androidx.core.view.WindowInsetsCompat.Type.ime()
            ).bottom
            val want = base + bars
            if (content.paddingBottom != want) {
                content.setPadding(content.paddingLeft, content.paddingTop, content.paddingRight, want)
            }
        }
        androidx.core.view.ViewCompat.setOnApplyWindowInsetsListener(decor) { v, insets ->
            val result = androidx.core.view.ViewCompat.onApplyWindowInsets(v, insets)
            update(insets)
            result
        }
        decor.addOnAttachStateChangeListener(object : View.OnAttachStateChangeListener {
            override fun onViewAttachedToWindow(v: View) {
                v.post {
                    androidx.core.view.ViewCompat.getRootWindowInsets(v)?.let { update(it) }
                }
            }

            override fun onViewDetachedFromWindow(v: View) = Unit
        })
    }

    /** When the sheet's layout brings its own (rounded, glass) panel, the container shows nothing. */
    @JvmStatic
    fun clearContainer(container: ViewGroup) {
        val content = container.getChildAt(0) ?: return
        if (content.background == null) return
        val bg = container.background
        if (bg != null && !(bg is ColorDrawable && bg.color == Color.TRANSPARENT)) {
            container.background = null
        }
        container.backgroundTintList = null
        if (container.elevation != 0f) container.elevation = 0f
    }

    /** A menu popup on glass: the compositor blurs and dims the screen behind it (Android 12+). */
    @JvmStatic
    fun popup(popup: android.widget.PopupWindow) {
        val context = popup.contentView?.context ?: return
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S || !blurBehind(context)) return
        val root = popup.contentView?.rootView ?: return
        val params = root.layoutParams as? WindowManager.LayoutParams ?: return
        params.flags = params.flags or WindowManager.LayoutParams.FLAG_BLUR_BEHIND or
            WindowManager.LayoutParams.FLAG_DIM_BEHIND
        params.blurBehindRadius = (14f * context.resources.displayMetrics.density).toInt()
        params.dimAmount = 0.22f
        // A shadow would show through the translucent panel as a dark smudge.
        popup.elevation = 0f
        popup.contentView?.elevation = 0f
        try {
            (context.getSystemService(Context.WINDOW_SERVICE) as WindowManager).updateViewLayout(root, params)
        } catch (_: Exception) {
        }
    }

    /** A frozen, blurred copy of the screen behind one sheet, painted under its panel. */
    private class SheetBackdrop(private val dialog: Dialog) {
        private var bitmap: Bitmap? = null
        private var hostOnScreen = IntArray(2)
        private var hostWidth = 1
        private var hostHeight = 1
        private var applied = false

        fun capture() {
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
            if (!GlassBackdrop.userEnabled || powerSave(dialog.context)) return
            val activity = findActivity(dialog.context) ?: return
            val hostWindow = activity.window ?: return
            val host = hostWindow.decorView
            if (host.width <= 0 || host.height <= 0 || !host.isAttachedToWindow) return
            hostWidth = host.width
            hostHeight = host.height
            host.getLocationOnScreen(hostOnScreen)
            val w = (hostWidth * SNAP_SCALE).toInt().coerceAtLeast(1)
            val h = (hostHeight * SNAP_SCALE).toInt().coerceAtLeast(1)
            val bmp = try {
                Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
            } catch (_: Throwable) {
                return
            }
            try {
                PixelCopy.request(hostWindow, bmp, { result ->
                    if (result != PixelCopy.SUCCESS) return@request
                    worker.execute {
                        blur(bmp, BLUR_RADIUS)
                        main.post {
                            bitmap = bmp
                            apply()
                        }
                    }
                }, main)
            } catch (_: Throwable) {
            }
        }

        fun apply() {
            if (applied) return
            val bmp = bitmap ?: return
            val container = dialog.findViewById<ViewGroup>(
                com.google.android.material.R.id.design_bottom_sheet
            ) ?: return
            if (!container.isLaidOut) return
            val content = container.getChildAt(0) ?: return
            val ctx = content.context
            val own = content.background
            // The sheet's own panel, or the container's when the layout brings none.
            val target: View = if (own != null) content else container
            val current = target.background
            val panel = if (current == null || own == null || isSheetPanel(ctx, current)) {
                ContextCompat.getDrawable(ctx, R.drawable.bg_bottom_sheet_glass) ?: return
            } else {
                current
            }
            applied = true
            val radius = 28f * ctx.resources.displayMetrics.density
            val layer = BackdropDrawable(target, bmp, hostOnScreen, hostWidth, hostHeight, radius)
            target.background = LayerDrawable(arrayOf(layer, panel))
            if (target === content) {
                container.background = null
                container.elevation = 0f
            }
            ValueAnimator.ofInt(0, 255).apply {
                duration = 180L
                addUpdateListener { layer.alpha = it.animatedValue as Int }
                start()
            }
        }

        private fun isSheetPanel(ctx: Context, d: android.graphics.drawable.Drawable): Boolean {
            val ref = ContextCompat.getDrawable(ctx, R.drawable.bg_bottom_sheet)?.constantState
            return ref != null && d.constantState == ref
        }
    }

    /** Draws the window copy so each pixel sits over where it was copied from; redraws when the sheet moves. */
    private class BackdropDrawable(
        private val view: View,
        bitmap: Bitmap,
        private val hostOnScreen: IntArray,
        hostWidth: Int,
        hostHeight: Int,
        private val radius: Float,
    ) : android.graphics.drawable.Drawable() {
        private val paint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
        private val shader = BitmapShader(bitmap, Shader.TileMode.CLAMP, Shader.TileMode.CLAMP)
        private val matrix = Matrix()
        private val path = Path()
        private val rect = RectF()
        private val loc = IntArray(2)
        private val drawnAt = IntArray(2) { Int.MIN_VALUE }
        private val sx = hostWidth.toFloat() / bitmap.width
        private val sy = hostHeight.toFloat() / bitmap.height
        private val radii = floatArrayOf(radius, radius, radius, radius, 0f, 0f, 0f, 0f)

        private val watcher = ViewTreeObserver.OnPreDrawListener {
            view.getLocationOnScreen(loc)
            if (loc[0] != drawnAt[0] || loc[1] != drawnAt[1]) invalidateSelf()
            true
        }

        init {
            paint.shader = shader
            view.viewTreeObserver.addOnPreDrawListener(watcher)
            view.addOnAttachStateChangeListener(object : View.OnAttachStateChangeListener {
                override fun onViewAttachedToWindow(v: View) = Unit
                override fun onViewDetachedFromWindow(v: View) {
                    if (v.viewTreeObserver.isAlive) v.viewTreeObserver.removeOnPreDrawListener(watcher)
                    v.removeOnAttachStateChangeListener(this)
                }
            })
        }

        override fun draw(canvas: Canvas) {
            view.getLocationOnScreen(loc)
            drawnAt[0] = loc[0]
            drawnAt[1] = loc[1]
            matrix.setScale(sx, sy)
            matrix.postTranslate((hostOnScreen[0] - loc[0]).toFloat(), (hostOnScreen[1] - loc[1]).toFloat())
            shader.setLocalMatrix(matrix)
            rect.set(bounds)
            path.reset()
            path.addRoundRect(rect, radii, Path.Direction.CW)
            canvas.drawPath(path, paint)
        }

        override fun setAlpha(alpha: Int) {
            paint.alpha = alpha
            invalidateSelf()
        }

        override fun getAlpha(): Int = paint.alpha

        override fun setColorFilter(colorFilter: ColorFilter?) {
            paint.colorFilter = colorFilter
        }

        @Deprecated("Deprecated in Java")
        override fun getOpacity(): Int = PixelFormat.TRANSLUCENT
    }

    private const val SNAP_SCALE = 0.2f
    private const val BLUR_RADIUS = 7

    private val main by lazy { Handler(Looper.getMainLooper()) }
    private val worker by lazy {
        Executors.newSingleThreadExecutor { r -> Thread(r, "glass-sheet").apply { priority = Thread.NORM_PRIORITY - 1 } }
    }

    private var saverCheckedAt = -1_000_000L
    private var saver = false

    private fun powerSave(context: Context): Boolean {
        val now = SystemClock.uptimeMillis()
        if (now - saverCheckedAt > 3000L) {
            saverCheckedAt = now
            val pm = context.applicationContext.getSystemService(Context.POWER_SERVICE) as? PowerManager
            saver = pm?.isPowerSaveMode == true
        }
        return saver
    }

    private fun findActivity(context: Context): Activity? {
        var c: Context? = context
        while (c is ContextWrapper) {
            if (c is Activity) return c
            c = c.baseContext
        }
        return null
    }

    /** Three box-blur passes each way (close to a gaussian), in place. Runs off the main thread. */
    private fun blur(bmp: Bitmap, radius: Int) {
        val w = bmp.width
        val h = bmp.height
        val a = IntArray(w * h)
        val b = IntArray(w * h)
        bmp.getPixels(a, 0, w, 0, 0, w, h)
        repeat(3) {
            boxPass(a, b, w, h, radius, horizontal = true)
            boxPass(b, a, w, h, radius, horizontal = false)
        }
        bmp.setPixels(a, 0, w, 0, 0, w, h)
    }

    private fun boxPass(src: IntArray, dst: IntArray, w: Int, h: Int, r: Int, horizontal: Boolean) {
        val lines = if (horizontal) h else w
        val len = if (horizontal) w else h
        val div = 2 * r + 1
        for (line in 0 until lines) {
            val base = if (horizontal) line * w else line
            val step = if (horizontal) 1 else w
            var sr = 0
            var sg = 0
            var sb = 0
            for (i in -r..r) {
                val p = src[base + i.coerceIn(0, len - 1) * step]
                sr += (p shr 16) and 0xFF
                sg += (p shr 8) and 0xFF
                sb += p and 0xFF
            }
            for (i in 0 until len) {
                dst[base + i * step] = (0xFF shl 24) or ((sr / div) shl 16) or ((sg / div) shl 8) or (sb / div)
                val out = src[base + (i - r).coerceIn(0, len - 1) * step]
                val inn = src[base + (i + r + 1).coerceIn(0, len - 1) * step]
                sr += ((inn shr 16) and 0xFF) - ((out shr 16) and 0xFF)
                sg += ((inn shr 8) and 0xFF) - ((out shr 8) and 0xFF)
                sb += (inn and 0xFF) - (out and 0xFF)
            }
        }
    }

    private fun blurBehind(context: Context): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) return false
        if (!GlassBackdrop.enabled(context)) return false
        val wm = context.getSystemService(Context.WINDOW_SERVICE) as? WindowManager ?: return false
        return wm.isCrossWindowBlurEnabled
    }
}
