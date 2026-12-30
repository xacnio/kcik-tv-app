package dev.xacnio.kciktv.mobile.ui.player

import android.animation.ValueAnimator
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.ColorFilter
import android.graphics.Matrix
import android.graphics.Outline
import android.graphics.Paint
import android.graphics.Path
import android.graphics.PixelFormat
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.SurfaceTexture
import android.graphics.drawable.Drawable
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.view.Surface
import android.view.TextureView
import android.view.View
import android.view.ViewGroup
import android.view.ViewOutlineProvider
import android.view.ViewTreeObserver
import android.view.animation.PathInterpolator
import android.widget.FrameLayout
import android.widget.ImageView
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.min
import kotlin.math.sin

/** Opening flight: the source picture becomes a liquid-glass drop that flows into the player's video; per frame only
 *  render properties and one shader change (no layout). Name a source, then [run] (or [drop]), then [onPlaying]. */
object PlayerTransition {
    /** A source named this long ago and never used is let go. */
    private const val PENDING_FOR_MS = 3000L
    /** The drop waits this long at most for the player's own picture. */
    private const val HOLD_MAX_MS = 9000L
    /** The avatar drop waits this long at most for the player's avatar to show. */
    private const val AVATAR_WAIT_MS = 5000L

    /** A playing video the flight borrows: [lend] with a surface draws it into the drop, with null gives it back. */
    class VideoSource(
        val view: TextureView,
        val videoSize: () -> Pair<Int, Int>?,
        val lend: (Surface?) -> Unit,
    )

    /** Player screen parts the flight uses; [loadingCover] is the black cover the held picture stands in for. */
    class Ui(
        val loadingCover: View?,
        val nav: View?,
        val navPill: View?,
        val navItems: List<View>,
        val avatar: ImageView?,
        /** True while the animation runs (pause what would redraw much meanwhile), then false. */
        val onBusy: ((Boolean) -> Unit)? = null,
    )

    private class Pending(
        val rect: RectF,
        val corner: Float,
        val bitmap: Bitmap?,
        val drawable: Drawable?,
        val video: VideoSource?,
        val avatar: Boolean = false,
    )

    private val main = Handler(Looper.getMainLooper())
    private var dropShaderCache: Any? = null
    private var dropShaderFailed = false

    /** The drop's shader, compiled once; null below API 33 or when it doesn't compile. */
    private fun dropShader(): Any? {
        if (android.os.Build.VERSION.SDK_INT < 33 || dropShaderFailed) return null
        dropShaderCache?.let { return it }
        return try {
            android.graphics.RuntimeShader(DROP_SHADER).also { dropShaderCache = it }
        } catch (t: Throwable) {
            android.util.Log.w("PlayerTransition", "drop shader: ${t.message}")
            dropShaderFailed = true
            null
        }
    }

    /** A drop of liquid glass over the picture (its shape, lens, light, shadow and ripple); see [Flight]. */
    private const val DROP_SHADER = """
uniform shader content;
uniform float2 center;
uniform float2 hs;
uniform float radius;
uniform float2 axis;
uniform float stretch;
uniform float band;
uniform float amount;
uniform float dome;
uniform float chroma;
uniform float light;
uniform float shadow;
uniform float2 shadowOff;
uniform float shadowBlur;
uniform float px;
uniform float3 ripple;

float sdRoundRect(float2 p, float2 h, float r) {
    float2 q = abs(p) - (h - float2(r));
    return length(max(q, 0.0)) - r + min(max(q.x, q.y), 0.0);
}

float2 gradRoundRect(float2 p, float2 h, float r) {
    float2 q = abs(p) - (h - float2(r));
    float2 sg = float2(p.x >= 0.0 ? 1.0 : -1.0, p.y >= 0.0 ? 1.0 : -1.0);
    if (q.x >= 0.0 || q.y >= 0.0) {
        return sg * normalize(max(q, 0.0) + 0.0001);
    }
    float gx = step(q.y, q.x);
    return sg * float2(gx, 1.0 - gx);
}

float2 shapeSpace(float2 p) {
    if (stretch <= 0.0) {
        return p;
    }
    float2 perp = float2(-axis.y, axis.x);
    float al = dot(p, axis);
    float ac = dot(p, perp);
    al = al / (al < 0.0 ? 1.0 + stretch * 1.6 : 1.0 + stretch * 0.3);
    ac = ac * (1.0 + stretch * 0.32);
    return axis * al + perp * ac;
}

half4 main(float2 coord) {
    float2 p = coord - center;
    float2 q = shapeSpace(p);
    float sd = sdRoundRect(q, hs, radius);
    float shade = 0.0;
    if (shadow > 0.0 && sd > -px) {
        float ss = sdRoundRect(shapeSpace(p - shadowOff), hs, radius);
        float f = clamp(1.0 - ss / shadowBlur, 0.0, 1.0);
        shade = shadow * f * f;
    }
    float cover = clamp(0.5 - sd / px, 0.0, 1.0);
    if (cover <= 0.0) {
        return half4(0.0, 0.0, 0.0, shade);
    }
    float mn = max(min(hs.x, hs.y), 1.0);
    float depth = max(-sd, 0.0);
    float2 n = gradRoundRect(q, hs, min(radius * 1.5, mn));
    float t = clamp(depth / mn, 0.0, 1.0);
    float2 lp = p * (1.0 - dome * t * (2.0 - t));
    float2 off = float2(0.0);
    float edge = 0.0;
    if (band > 0.0 && depth < band) {
        float x = 1.0 - depth / band;
        edge = x;
        off = -(1.0 - sqrt(max(1.0 - x * x, 0.0))) * amount * n;
    }
    float wave = 0.0;
    if (ripple.y > 0.0) {
        float dist = length(p);
        float k = (dist - ripple.x) / ripple.z;
        if (abs(k) < 3.0) {
            wave = exp(-k * k) * sin(k * 3.14159);
            off += (dist > 0.001 ? p / dist : float2(0.0)) * wave * ripple.y;
        }
    }
    float2 at = center + lp + off;
    float4 c = float4(content.eval(at));
    if (chroma > 0.0 && edge > 0.0) {
        c.r = float(content.eval(at + off * chroma).r);
        c.b = float(content.eval(at - off * chroma).b);
    }
    float3 col = c.rgb;
    if (light > 0.0) {
        float2 L = float2(-0.70710678, -0.70710678);
        float lit = max(dot(n, L), 0.0);
        float back = max(dot(n, -L), 0.0);
        float e3 = edge * edge * edge;
        col = col * (1.0 - 0.22 * e3 * light);
        float rim = e3 * (0.5 * lit * lit + 0.25 * back * back);
        float edgeLine = clamp(1.0 - depth / (1.5 * px), 0.0, 1.0) * (0.25 + 0.55 * lit + 0.2 * back);
        float2 gd = q - float2(-0.36 * hs.x, -0.44 * hs.y);
        float2 gr = float2(gd.x - gd.y, gd.x + gd.y) * 0.70710678 / (float2(0.36, 0.17) * mn);
        float glint = exp(-dot(gr, gr) * 1.8) * 0.55;
        float add = clamp((rim + edgeLine + glint) * light, 0.0, 0.92);
        col = mix(col, float3(1.0), add);
    }
    if (wave != 0.0) {
        col = col * (1.0 + 0.5 * wave * clamp(ripple.y / ripple.z, 0.0, 1.0));
    }
    float4 outc = float4(col * cover, cover) + float4(0.0, 0.0, 0.0, shade) * (1.0 - cover);
    return half4(outc);
}
"""

    private var pending: Pending? = null
    private val expire = Runnable { drop() }
    private var flight: Flight? = null
    private val idle = ArrayList<() -> Unit>()

    /** Runs [block] once no opening animation is on screen, so heavy UI work doesn't stutter it. */
    fun whenIdle(block: () -> Unit) {
        if (flight?.busy == true) idle += block else block()
    }

    private fun runIdle() {
        if (idle.isEmpty()) return
        val q = ArrayList(idle)
        idle.clear()
        q.forEach { runCatching { it() } }
    }

    internal fun rectOf(v: View): RectF? {
        if (!v.isAttachedToWindow || v.width <= 0 || v.height <= 0) return null
        val at = IntArray(2)
        v.getLocationInWindow(at)
        return RectF(at[0].toFloat(), at[1].toFloat(), (at[0] + v.width).toFloat(), (at[1] + v.height).toFloat())
    }

    private fun setPending(p: Pending?) {
        drop()
        pending = p
        if (p != null) main.postDelayed(expire, PENDING_FOR_MS)
    }

    /** The picture of an image view (a card's thumbnail). Nothing when it shows none. */
    fun fromImage(view: View?, cornerDp: Float = 12f) {
        val iv = view as? ImageView ?: return
        val d = iv.drawable?.constantState?.newDrawable(iv.resources)?.mutate() ?: return
        val rect = rectOf(iv) ?: return
        setPending(Pending(rect, cornerDp * iv.resources.displayMetrics.density, null, d, null))
    }

    /** A still of what [view] shows (a preview, a paused video), where it is. */
    fun fromBitmap(view: View, bitmap: Bitmap?, cornerDp: Float = 12f) {
        bitmap ?: return
        val rect = rectOf(view) ?: return
        setPending(Pending(rect, cornerDp * view.resources.displayMetrics.density, bitmap, null, null))
    }

    /** A playing video: it keeps playing in the drop until the player has its own picture. */
    fun fromVideo(source: VideoSource, cornerDp: Float = 0f) {
        val v = source.view
        val rect = rectOf(v)
        if (rect == null || !v.isAvailable) {
            source.lend(null)
            return
        }
        val still = runCatching { v.bitmap }.getOrNull()
        setPending(Pending(rect, cornerDp * v.resources.displayMetrics.density, still, null, source))
    }

    /** A channel's round avatar: it flies to the player's avatar (not to the video). */
    fun fromAvatar(view: View?) {
        val iv = view as? ImageView ?: return
        val d = iv.drawable?.constantState?.newDrawable(iv.resources)?.mutate() ?: return
        val rect = rectOf(iv) ?: return
        setPending(Pending(rect, min(rect.width(), rect.height()) / 2f, null, d, null, avatar = true))
    }

    /** The source named last isn't used (the player was already up, or something else opened). */
    fun drop() {
        main.removeCallbacks(expire)
        val p = pending ?: return
        pending = null
        p.video?.lend?.invoke(null)
    }

    /** Flies into [videoArea] of the already-visible [container]; false when no source is waiting. [hideBehind] runs once the player covers the screen. */
    fun run(container: View, videoArea: View, hideBehind: () -> Unit, ui: Ui? = null): Boolean {
        main.removeCallbacks(expire)
        val p = pending ?: return false
        pending = null
        cancel()
        if (dev.xacnio.kciktv.mobile.ui.motion.Motion.reduced) {
            // Animations reduced: the player just opens.
            p.video?.lend?.invoke(null)
            return false
        }
        val decor = container.rootView as? ViewGroup
        if (decor == null || (p.avatar && ui?.avatar == null)) {
            p.video?.lend?.invoke(null)
            return false
        }
        val f = Flight(decor, p, container, videoArea, hideBehind, ui)
        flight = f
        f.begin()
        return true
    }

    /** The player plays: the drop fades into its picture. */
    fun onPlaying() {
        flight?.onPlaying()
    }

    /** Ends a flight at once (back pressed, another channel): no animation, nothing hidden. */
    fun cancel() {
        flight?.finish(completeReveal = true, runHide = false)
        flight = null
    }

    /** The liquid edge the player's lower part pours down behind: a curved front, lowest in the middle, with a lit lip. */
    private class Lip(density: Float) : Drawable() {
        private val path = Path()
        private val fill = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = 0xFF000000.toInt() }
        private val lip = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE
            strokeWidth = 1.4f * density
            strokeCap = Paint.Cap.ROUND
        }
        private val glow = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE
            strokeWidth = 7f * density
            strokeCap = Paint.Cap.ROUND
        }
        private var front = 0f
        private var bulge = 0f
        private var shine = 0f

        fun set(front: Float, bulge: Float, shine: Float, cover: Float = 1f) {
            fill.alpha = (255f * cover).toInt().coerceIn(0, 255)
            this.front = front
            this.bulge = bulge
            this.shine = shine
            invalidateSelf()
        }

        override fun draw(canvas: Canvas) {
            val w = bounds.width().toFloat()
            if (w <= 0f || shine <= 0f && bulge <= 0f) return
            val top = front - bulge
            // The sides of the front lag behind its middle: cover the parts shown there.
            path.reset()
            path.moveTo(0f, top)
            path.quadTo(w / 2f, front + bulge, w, top)
            path.lineTo(w, front + 1f)
            path.lineTo(0f, front + 1f)
            path.close()
            canvas.drawPath(path, fill)
            path.reset()
            path.moveTo(0f, top)
            path.quadTo(w / 2f, front + bulge, w, top)
            glow.color = (((0x14 * shine).toInt().coerceIn(0, 255)) shl 24) or 0xFFFFFF
            canvas.drawPath(path, glow)
            lip.color = (((0x80 * shine).toInt().coerceIn(0, 255)) shl 24) or 0xFFFFFF
            canvas.drawPath(path, lip)
        }

        override fun setAlpha(alpha: Int) {}
        override fun setColorFilter(colorFilter: ColorFilter?) {}
        @Deprecated("Deprecated in Java")
        override fun getOpacity(): Int = PixelFormat.TRANSLUCENT
    }

    private class Flight(
        val decor: ViewGroup,
        val p: Pending,
        val container: View,
        val videoArea: View,
        val hideBehind: () -> Unit,
        val ui: Ui?,
    ) {
        private val ctx = decor.context
        private val density = ctx.resources.displayMetrics.density
        /** Flying to the player's avatar (a channel's round avatar) rather than to its video. */
        private val toAvatar = p.avatar && ui?.avatar != null
        /** Laid out once where it lands and moved by translation/scale only; the shader (or outline) gives the drop shape. */
        private val frame = FrameLayout(ctx)
        private val still = ImageView(ctx)
        /** The liquid glass (API 33+); without it the drop is a plain rounded crop. */
        private val glass: Any? = dropShader()
        private var texture: TextureView? = null
        private var surface: Surface? = null
        private var lent = false

        /** The outline (without the shader), in the frame's own (unscaled) coordinates. */
        private val clip = RectF()
        private var clipRadius = 0f

        private val start = RectF(p.rect)
        private var target: RectF? = null
        private var landed = false
        private var playing = false
        private var finished = false
        private var hidden = false
        /** Ended early (back, another channel): the screens behind stay as they are. */
        private var cancelled = false
        private val anims = mutableListOf<android.animation.Animator>()
        private var preDraw: ViewTreeObserver.OnPreDrawListener? = null
        /** The screens behind, pushed back while the player comes forward. */
        private val behind = mutableListOf<View>()
        private val behindAlpha = HashMap<View, Float>()
        /** The player's parts below the video (they pour down behind the lip). */
        private val below = mutableListOf<View>()
        private var lip: Lip? = null
        private val holdTimeout = Runnable { fadeOut() }

        /** The picture, sunk into the video area under the player's controls until it plays. */
        private var hold: FrameLayout? = null
        private var holdSurface: Surface? = null
        /** The frame's own video went to the held picture: its surface going away is no give-back. */
        private var sunk = false
        private var coverAlpha = -1f

        private var melt: NavMelt? = null
        private var avatarSince = 0L
        /** The animation is on screen: layout-heavy work waits (see [whenIdle]). */
        var busy = true
            private set
        private var quietDone = false
        /** Dims the screens behind instead of fading them (which would redraw them into a layer each frame); opaque on landing. */
        private val bg = container.background?.mutate()
        private var bgK = 0f
        private val fadeBehind = HashSet<View>()
        private val travelPeak = HashMap<PathInterpolator, Float>()

        fun begin() {
            val nav = ui?.nav
            (container.parent as? ViewGroup)?.let { parent ->
                val at = parent.indexOfChild(container)
                for (i in 0 until parent.childCount) {
                    val c = parent.getChildAt(i)
                    if (c !== container && c !== nav && c.visibility == View.VISIBLE) {
                        behind += c
                        behindAlpha[c] = c.alpha
                        if (i > at || c.z > container.z) fadeBehind += c
                    }
                }
            }
            ui?.onBusy?.invoke(true)
            prepareHold()
            if (nav != null && nav.isShown && nav.alpha > 0f && ui != null) {
                melt = NavMelt(decor, nav, ui.navPill, ui.navItems).also { it.start() }
            }
            // The player comes in unseen; the picture is still on screen where it was.
            container.animate().cancel()
            container.translationY = 0f
            container.alpha = 1f
            reveal(0f, 0f)

            // Its video area is known after its first layout.
            val listener = object : ViewTreeObserver.OnPreDrawListener {
                override fun onPreDraw(): Boolean {
                    if (finished) return true
                    val r = (if (toAvatar) avatarRect() else rectOf(videoArea)) ?: return true
                    container.viewTreeObserver.removeOnPreDrawListener(this)
                    preDraw = null
                    target = r
                    go(r)
                    return true
                }
            }
            preDraw = listener
            container.viewTreeObserver.addOnPreDrawListener(listener)
            // Never laid out (a screen change in between): no flight, just the player.
            main.postDelayed({
                if (!finished && target == null) finish(completeReveal = true, runHide = true)
            }, 800L)
        }

        /** The player's avatar rect, or where it will be under the video if its panel isn't shown yet. */
        private fun avatarRect(): RectF? {
            val a = ui?.avatar ?: return null
            if (a.isShown) rectOf(a)?.let { return it }
            val v = rectOf(videoArea) ?: return null
            val row = a.parent as? View
            val size = (a.layoutParams?.width ?: 0).takeIf { it > 0 }?.toFloat() ?: (34f * density)
            val l = v.left + (row?.paddingLeft ?: (12f * density).toInt())
            val t = v.bottom + (row?.paddingTop ?: (8f * density).toInt())
            return RectF(l, t, l + size, t + size)
        }

        private fun containerTop(): Float {
            val at = IntArray(2)
            container.getLocationInWindow(at)
            return at[1].toFloat()
        }

        /** The video fills [tv] (centre crop). */
        private fun crop(tv: TextureView) {
            val (vw, vh) = p.video?.videoSize?.invoke()?.takeIf { it.first > 0 && it.second > 0 } ?: return
            val w = tv.width.toFloat()
            val h = tv.height.toFloat()
            if (w <= 0f || h <= 0f) return
            val s = maxOf(w / vw, h / vh)
            val m = Matrix()
            m.setScale(s * vw / w, s * vh / h, w / 2f, h / 2f)
            tv.setTransform(m)
        }

        private fun build(to: RectF) {
            frame.isClickable = false
            frame.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
            if (!toAvatar) frame.setBackgroundColor(0xFF000000.toInt())
            if (glass == null) {
                frame.outlineProvider = object : ViewOutlineProvider() {
                    override fun getOutline(view: View, outline: Outline) {
                        outline.setRoundRect(clip.left.toInt(), clip.top.toInt(), clip.right.toInt(), clip.bottom.toInt(), clipRadius)
                    }
                }
                frame.clipToOutline = true
            } else {
                // The shader draws the drop's shape, its edge and its shadow itself.
                frame.outlineProvider = null
                frame.clipToOutline = false
            }
            still.scaleType = ImageView.ScaleType.CENTER_CROP
            p.bitmap?.let { still.setImageBitmap(it) } ?: p.drawable?.let { still.setImageDrawable(it) }
            frame.addView(still, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
            p.video?.let { src ->
                val tv = TextureView(ctx)
                tv.alpha = 0f
                tv.surfaceTextureListener = object : TextureView.SurfaceTextureListener {
                    private var shown = false
                    override fun onSurfaceTextureAvailable(st: SurfaceTexture, w: Int, h: Int) {
                        if (finished) return
                        val s = Surface(st)
                        surface = s
                        lent = true
                        src.lend(s)
                        crop(tv)
                    }
                    override fun onSurfaceTextureSizeChanged(st: SurfaceTexture, w: Int, h: Int) = crop(tv)
                    override fun onSurfaceTextureDestroyed(st: SurfaceTexture): Boolean {
                        if (!sunk) giveBack()
                        return true
                    }
                    override fun onSurfaceTextureUpdated(st: SurfaceTexture) {
                        if (!shown) {
                            shown = true
                            tv.alpha = 1f
                        }
                    }
                }
                frame.addView(tv, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
                texture = tv
            }
            decor.addView(frame, FrameLayout.LayoutParams(to.width().toInt(), to.height().toInt()).apply {
                leftMargin = to.left.toInt()
                topMargin = to.top.toInt()
            })
        }

        /** The drop's shape and glass this frame, in the frame's own (unscaled) pixels. */
        private fun shapeDrop(
            tw: Float, th: Float, hx: Float, hy: Float, rad: Float, sc: Float,
            ax: Float, ay: Float, stretch: Float, glassK: Float, lift: Float,
            rippleR: Float, rippleDepth: Float,
        ) {
            val cx = tw / 2f
            val cy = th / 2f
            val sh = glass
            if (sh == null || android.os.Build.VERSION.SDK_INT < 33) {
                clip.set(cx - hx, cy - hy, cx + hx, cy + hy)
                clipRadius = rad
                frame.invalidateOutline()
                frame.elevation = 14f * density * glassK
                return
            }
            sh as android.graphics.RuntimeShader
            val inv = 1f / sc
            val mn = min(hx, hy)
            sh.setFloatUniform("center", cx, cy)
            sh.setFloatUniform("hs", hx, hy)
            sh.setFloatUniform("radius", rad.coerceAtMost(mn))
            sh.setFloatUniform("axis", ax, ay)
            sh.setFloatUniform("stretch", stretch)
            sh.setFloatUniform("band", mn * 0.72f)
            sh.setFloatUniform("amount", mn * 0.34f * glassK)
            sh.setFloatUniform("dome", 0.3f * glassK)
            sh.setFloatUniform("chroma", 0.35f * glassK)
            sh.setFloatUniform("light", glassK)
            sh.setFloatUniform("shadow", 0.42f * glassK)
            sh.setFloatUniform("shadowOff", 0f, (4f + 10f * lift) * density * inv)
            sh.setFloatUniform("shadowBlur", (12f + 10f * lift) * density * inv)
            sh.setFloatUniform("px", inv)
            sh.setFloatUniform("ripple", rippleR, rippleDepth, 30f * density * inv)
            frame.setRenderEffect(android.graphics.RenderEffect.createRuntimeShaderEffect(sh, "content"))
        }

        private fun clamp01(v: Float) = v.coerceIn(0f, 1f)
        private fun lerp(a: Float, b: Float, k: Float) = a + (b - a) * k
        private fun smooth(e0: Float, e1: Float, x: Float): Float {
            val k = clamp01((x - e0) / (e1 - e0))
            return k * k * (3f - 2f * k)
        }

        /** The travel's speed now (0 at rest, 1 at its fastest), for the stretch. */
        private fun speed(ease: PathInterpolator, m: Float): Float {
            if (m <= 0f || m >= 1f) return 0f
            val peak = travelPeak.getOrPut(ease) {
                var p = 0f
                for (i in 1..24) {
                    val x = i / 25f
                    p = max(p, (ease.getInterpolation(x + 0.01f) - ease.getInterpolation(x - 0.01f)) / 0.02f)
                }
                p
            }
            val v = (ease.getInterpolation((m + 0.01f).coerceAtMost(1f)) -
                ease.getInterpolation((m - 0.01f).coerceAtLeast(0f))) / 0.02f
            return clamp01(v / peak)
        }

        /** The screen behind falls back (and dims, under the player's background) as it comes in. */
        private fun pushBack(pr: Float) {
            val b = 1f - 0.06f * pr
            behind.forEach { v ->
                v.scaleX = b
                v.scaleY = b
                if (v in fadeBehind) v.alpha = (behindAlpha[v] ?: 1f) * (1f - 0.5f * pr)
            }
        }

        /** Background goes from a dim veil ([dim] of the way to half dark) to opaque; the video area by [k]. */
        private fun reveal(dim: Float, k: Float) {
            bgK = lerp(0.5f * dim, 1f, k)
            bg?.alpha = (255f * bgK).toInt().coerceIn(0, 255)
            videoArea.alpha = k
        }

        /** From [delay], the parts below the video pour down behind the liquid edge, each sliding into place. */
        private fun pour(videoBottom: Float, delay: Long) {
            (container as? ViewGroup)?.let { g ->
                for (i in 0 until g.childCount) {
                    val c = g.getChildAt(i)
                    if (c.visibility == View.VISIBLE && c.top >= videoBottom - 1f && c.clipBounds == null && c.height > 0) {
                        below += c
                    }
                }
            }
            if (below.isEmpty()) {
                main.postDelayed({ quiet() }, delay + 500L)
                return
            }
            below.forEach { it.clipBounds = Rect(0, 0, it.width, 0) }
            val h = container.height.toFloat()
            val l = Lip(density).also { it.setBounds(0, 0, container.width, container.height) }
            lip = l
            container.overlay.add(l)
            val maxBulge = 46f * density
            val slide = 18f * density
            val a = ValueAnimator.ofFloat(0f, 1f).setDuration(620L)
            a.startDelay = delay
            a.interpolator = PathInterpolator(0.45f, 0f, 0.15f, 1f)
            a.addUpdateListener {
                val k = it.animatedValue as Float
                val bulge = maxBulge * sin(PI * min(1f, k * 1.15f)).toFloat().coerceAtLeast(0f)
                val front = lerp(videoBottom, h + maxBulge, k)
                l.set(front, bulge, 1f - smooth(0.7f, 1f, k), bgK)
                below.forEach { v ->
                    val ty = -slide * (1f - k)
                    v.translationY = ty
                    val bottom = (front - (v.top + ty)).toInt().coerceIn(0, v.height)
                    v.clipBounds = Rect(0, 0, v.width, bottom)
                }
            }
            a.addListener(object : android.animation.AnimatorListenerAdapter() {
                override fun onAnimationEnd(animation: android.animation.Animator) {
                    endPour()
                    main.postDelayed({ quiet() }, 80L)
                }
            })
            anims += a
            a.start()
        }

        private fun endPour() {
            lip?.let { container.overlay.remove(it) }
            lip = null
            below.forEach { v ->
                v.clipBounds = null
                v.translationY = 0f
            }
        }

        /** Card to drop, flow to the video area (stretched by speed), land, spread into the video with a ripple. */
        private fun go(to: RectF) {
            build(to)
            if (toAvatar) {
                goAvatar(to)
                return
            }
            val tw = to.width()
            val th = to.height()
            val dp = density
            // Scaled so it covers where it was; the shape crops it to the card it was.
            val s0 = maxOf(start.width() / tw, start.height() / th)
            val cw0 = start.width() / s0
            val ch0 = start.height() / s0
            val r0 = p.corner / s0
            val tx0 = start.centerX() - to.centerX()
            val ty0 = start.centerY() - to.centerY()
            val dist = hypot(tx0, ty0)
            // The drop, on screen and in the frame's pixels.
            val dropOnScreen = (min(start.width(), start.height()) * 0.9f).coerceIn(84f * dp, 136f * dp)
            val dl = (dropOnScreen / s0).coerceAtMost(min(tw, th))
            val ax = if (dist > 1f) -tx0 / dist else 0f
            val ay = if (dist > 1f) -ty0 / dist else 1f
            val canStretch = dist > 32f * dp

            val gatherMs = 210f
            val travelMs = (230f + dist / dp * 0.32f).coerceIn(250f, 400f)
            val spreadMs = 460f
            val travelAt = gatherMs * 0.72f
            val spreadAt = travelAt + travelMs * 0.9f
            val total = spreadAt + spreadMs

            val gatherEase = PathInterpolator(0.3f, 0f, 0.1f, 1f)
            val gatherSize = android.view.animation.OvershootInterpolator(1.3f)
            val travelEase = PathInterpolator(0.5f, 0f, 0.2f, 1f)
            val spreadEase = PathInterpolator(0.22f, 0f, 0f, 1f)
            val rippleEase = android.view.animation.DecelerateInterpolator(1.4f)
            val behindEase = PathInterpolator(0.3f, 0f, 0.2f, 1f)
            val rippleTo = hypot(tw, th) / 2f * 1.15f

            frame.pivotX = tw / 2f
            frame.pivotY = th / 2f

            fun frameAt(t: Float) {
                val g = clamp01(t / gatherMs)
                val gE = gatherEase.getInterpolation(g)
                val gS = gatherSize.getInterpolation(g)
                val m = clamp01((t - travelAt) / travelMs)
                val mE = travelEase.getInterpolation(m)
                val sp = clamp01((t - spreadAt) / spreadMs)
                val e = spreadEase.getInterpolation(clamp01((sp - 0.08f) / 0.92f))

                // Where it is: lifted off the card, then flowing to the video area.
                val lift = gE * (1f - mE)
                frame.translationX = tx0 * (1f - mE)
                frame.translationY = ty0 * (1f - mE) - 8f * dp * lift
                val lifted = s0 * (1f + 0.05f * gE)
                val sc = lerp(lifted, 1f, e)
                frame.scaleX = sc
                frame.scaleY = sc

                // Its shape: the card draws into a round drop, lands (a short squash) and spreads.
                var hx = lerp(cw0 / 2f, dl / 2f, gS)
                var hy = lerp(ch0 / 2f, dl / 2f, gS)
                hx = lerp(hx, tw / 2f, e)
                hy = lerp(hy, th / 2f, e)
                val squash = 0.14f * sin(PI * clamp01(sp / 0.3f)).toFloat() * (1f - e)
                hx *= 1f + squash
                hy *= 1f - squash * 0.85f
                hx = max(hx, 1f)
                hy = max(hy, 1f)
                val round = min(hx, hy)
                val rad = lerp(min(r0, round), round, gE) * (1f - smooth(0.6f, 1f, e))

                val stretch = if (canStretch) 0.42f * speed(travelEase, m) * (1f - e) else 0f
                val glassK = gE * (1f - e)
                val rippleR = rippleTo * rippleEase.getInterpolation(sp)
                val rippleDepth = if (sp > 0f) 10f * dp / sc * (1f - sp) * (1f - sp) else 0f
                shapeDrop(tw, th, hx, hy, rad, sc, ax, ay, stretch, glassK, lift, rippleR, rippleDepth)

                pushBack(behindEase.getInterpolation(clamp01(t / total)))
                // The player comes in around the landing drop.
                reveal(behindEase.getInterpolation(clamp01(t / spreadAt)), smooth(0f, 0.6f, sp))
            }
            frameAt(0f)

            val a = ValueAnimator.ofFloat(0f, total).setDuration(total.toLong())
            a.interpolator = android.view.animation.LinearInterpolator()
            a.addUpdateListener { frameAt(it.animatedValue as Float) }
            a.addListener(object : android.animation.AnimatorListenerAdapter() {
                override fun onAnimationEnd(animation: android.animation.Animator) {
                    if (finished) return
                    frame.translationX = 0f
                    frame.translationY = 0f
                    frame.scaleX = 1f
                    frame.scaleY = 1f
                    frame.elevation = 0f
                    if (glass != null && android.os.Build.VERSION.SDK_INT >= 31) frame.setRenderEffect(null)
                    clip.set(0f, 0f, tw, th)
                    clipRadius = 0f
                    frame.invalidateOutline()
                    reveal(1f, 1f)
                    landed = true
                    // Screens behind go out of sight (the title bar draws above the held picture); only unseen,
                    // since really hiding them triggers a layout, done once all is still.
                    veilBehind()
                    if (playing) {
                        fadeOut()
                    } else {
                        sink()
                        main.postDelayed(holdTimeout, HOLD_MAX_MS)
                    }
                }
            })
            anims += a
            a.start()

            // Below the video, the player pours down as the drop spreads.
            pour(to.bottom - containerTop(), spreadAt.toLong() + 40L)
        }

        /** Avatar bead: lifts, flows to the player's avatar, lands with a wobble and waits for the real avatar. */
        private fun goAvatar(to: RectF) {
            val tw = to.width()
            val th = to.height()
            val dp = density
            val s0 = start.width() / tw
            val tx0 = start.centerX() - to.centerX()
            val ty0 = start.centerY() - to.centerY()
            val dist = hypot(tx0, ty0)
            val ax = if (dist > 1f) -tx0 / dist else 0f
            val ay = if (dist > 1f) -ty0 / dist else 1f

            val gatherMs = 170f
            val travelMs = (260f + dist / dp * 0.3f).coerceIn(280f, 440f)
            val landMs = 420f
            val travelAt = gatherMs * 0.6f
            val landAt = travelAt + travelMs
            val total = landAt + landMs

            val gatherEase = PathInterpolator(0.3f, 0f, 0.1f, 1f)
            val travelEase = PathInterpolator(0.5f, 0f, 0.2f, 1f)
            val behindEase = PathInterpolator(0.3f, 0f, 0.2f, 1f)

            frame.pivotX = tw / 2f
            frame.pivotY = th / 2f
            val r = tw / 2f

            fun frameAt(t: Float) {
                val g = clamp01(t / gatherMs)
                val gE = gatherEase.getInterpolation(g)
                val m = clamp01((t - travelAt) / travelMs)
                val mE = travelEase.getInterpolation(m)
                val ld = clamp01((t - landAt) / landMs)

                val lift = gE * (1f - mE)
                frame.translationX = tx0 * (1f - mE)
                frame.translationY = ty0 * (1f - mE) - 10f * dp * lift
                // It swells a little as it lifts, and takes the player avatar's size on the way.
                val sc = lerp(s0, 1f, mE) * (1f + 0.14f * lift)
                frame.scaleX = sc
                frame.scaleY = sc

                // Landing: a damped wobble, wider then taller.
                val wob = 0.16f * sin(PI * 2.0 * ld).toFloat() * (1f - ld) * (1f - ld)
                val hx = r * (1f + wob)
                val hy = r * (1f - wob * 0.85f)
                val stretch = 0.5f * speed(travelEase, m)
                val glassK = gE * (1f - smooth(0.2f, 1f, ld))
                shapeDrop(tw, th, hx, hy, min(hx, hy), sc, ax, ay, stretch, glassK, lift, 0f, 0f)

                pushBack(behindEase.getInterpolation(clamp01(t / total)))
                reveal(behindEase.getInterpolation(clamp01(t / landAt)), smooth(0.15f, 0.8f, m))
            }
            frameAt(0f)

            val a = ValueAnimator.ofFloat(0f, total).setDuration(total.toLong())
            a.interpolator = android.view.animation.LinearInterpolator()
            a.addUpdateListener { frameAt(it.animatedValue as Float) }
            a.addListener(object : android.animation.AnimatorListenerAdapter() {
                override fun onAnimationEnd(animation: android.animation.Animator) {
                    if (finished) return
                    frame.translationX = 0f
                    frame.translationY = 0f
                    frame.scaleX = 1f
                    frame.scaleY = 1f
                    frame.elevation = 0f
                    if (glass != null && android.os.Build.VERSION.SDK_INT >= 31) frame.setRenderEffect(null)
                    clip.set(0f, 0f, tw, th)
                    clipRadius = r
                    frame.invalidateOutline()
                    reveal(1f, 1f)
                    landed = true
                    veilBehind()
                    avatarSince = SystemClock.uptimeMillis()
                    main.post(avatarWait)
                }
            })
            anims += a
            a.start()

            rectOf(videoArea)?.let { v -> pour(v.bottom - containerTop(), landAt.toLong() - 120L) }
        }

        /** Waits for the player's avatar (its panel shown, its picture loaded), then hands over. */
        private val avatarWait = object : Runnable {
            override fun run() {
                if (finished) return
                val a = ui?.avatar
                val ready = a != null && a.isShown && a.drawable != null && !clippedAbove(a)
                if (ready || SystemClock.uptimeMillis() - avatarSince > AVATAR_WAIT_MS) {
                    val at = a?.let { rectOf(it) }
                    val t = target
                    if (ready && at != null && t != null) {
                        frame.animate().translationX(at.centerX() - t.centerX())
                            .translationY(at.centerY() - t.centerY())
                    }
                    fadeOut()
                } else {
                    main.postDelayed(this, 48L)
                }
            }
        }

        /** True while [v] or a parent of it is still being revealed (clipped). */
        private fun clippedAbove(v: View): Boolean {
            var c: View? = v
            while (c != null && c !== container) {
                val cb = c.clipBounds
                if (cb != null && cb.height() < c.height) return true
                c = c.parent as? View
            }
            return false
        }

        /** Created now while the screen is laid out anyway; adding it at landing would relayout mid-animation. */
        private fun prepareHold() {
            if (toAvatar) return
            val host = videoArea as? FrameLayout ?: return
            val h = FrameLayout(ctx)
            h.isClickable = false
            h.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
            h.setBackgroundColor(0xFF000000.toInt())
            h.visibility = View.INVISIBLE
            val iv = ImageView(ctx)
            iv.scaleType = ImageView.ScaleType.CENTER_CROP
            when {
                p.bitmap != null -> iv.setImageBitmap(p.bitmap)
                p.drawable != null -> iv.setImageDrawable(p.drawable.constantState?.newDrawable(ctx.resources)?.mutate() ?: p.drawable)
            }
            h.addView(iv, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
            val src = p.video
            if (src != null) {
                // Its surface comes once the held view shows (an invisible view isn't drawn).
                val tv = TextureView(ctx)
                tv.alpha = 0f
                tv.surfaceTextureListener = object : TextureView.SurfaceTextureListener {
                    private var shown = false
                    override fun onSurfaceTextureAvailable(st: SurfaceTexture, w: Int, h: Int) {
                        if (finished || !lent) return
                        val s = Surface(st)
                        holdSurface = s
                        sunk = true
                        src.lend(s)
                        crop(tv)
                    }
                    override fun onSurfaceTextureSizeChanged(st: SurfaceTexture, w: Int, h: Int) = crop(tv)
                    override fun onSurfaceTextureDestroyed(st: SurfaceTexture): Boolean {
                        if (holdSurface != null) giveBack()
                        return true
                    }
                    override fun onSurfaceTextureUpdated(st: SurfaceTexture) {
                        if (!shown) {
                            shown = true
                            tv.alpha = 1f
                            removeFrame()
                        }
                    }
                }
                h.addView(tv, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
            }
            var at = 0
            for (i in 0 until host.childCount) {
                if (host.getChildAt(i).javaClass.name.contains("PlayerView")) {
                    at = i + 1
                    break
                }
            }
            host.addView(h, at, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
            hold = h
        }

        /** Shows the landed picture in the video area, under the controls and over the loading cover, until the player plays.
         *  A borrowed video moves along and draws into the held view from now on. */
        private fun sink() {
            val h = hold ?: return
            h.visibility = View.VISIBLE
            ui?.loadingCover?.let {
                coverAlpha = it.alpha
                it.alpha = 0f
            }
            if (p.video == null || !lent) removeFrame()
        }

        /** The flying frame is no longer needed (the held picture shows the same). */
        private fun removeFrame() {
            sunk = true
            frame.animate().cancel()
            // Hidden now, taken out at the end (taking it out lays the window out again).
            frame.visibility = View.INVISIBLE
            surface?.release()
            surface = null
        }

        /** The screens behind, covered by the player now: not drawn any more (no layout). */
        private fun veilBehind() {
            behind.forEach { it.alpha = 0f }
        }

        /** Hides the screens behind for real (one unseen full layout), then runs the held-back work. */
        private fun quiet() {
            if (quietDone || finished && cancelled) return
            quietDone = true
            if (!cancelled) settleBehind()
            main.post { endBusy() }
        }

        private fun endBusy() {
            if (!busy) return
            busy = false
            ui?.onBusy?.invoke(false)
            runIdle()
        }

        /** The screens behind are covered now: hidden, and back to normal for when they return. */
        private fun settleBehind() {
            runHide()
            restoreBehind()
        }

        private fun restoreBehind() {
            behind.forEach { v ->
                v.scaleX = 1f
                v.scaleY = 1f
                v.alpha = behindAlpha[v] ?: 1f
            }
            behind.clear()
            behindAlpha.clear()
            if (cancelled) melt?.restore() else melt?.release()
            melt = null
        }

        fun onPlaying() {
            playing = true
            if (landed && !toAvatar) fadeOut()
        }

        private fun fadeOut() {
            if (finished) return
            main.removeCallbacks(holdTimeout)
            main.removeCallbacks(avatarWait)
            // The borrowed video goes home now (it would play twice under the fade otherwise).
            giveBack()
            val v: View = hold?.takeIf { it.visibility == View.VISIBLE } ?: frame
            v.animate().alpha(0f).setDuration(if (toAvatar) 180L else 220L).withEndAction {
                finish(completeReveal = false, runHide = false)
            }.start()
        }

        private fun runHide() {
            if (hidden) return
            hidden = true
            hideBehind()
        }

        private fun giveBack() {
            if (!lent) return
            lent = false
            p.video?.lend?.invoke(null)
        }

        fun finish(completeReveal: Boolean, runHide: Boolean) {
            if (finished) return
            finished = true
            main.removeCallbacks(holdTimeout)
            main.removeCallbacks(avatarWait)
            preDraw?.let { container.viewTreeObserver.removeOnPreDrawListener(it) }
            preDraw = null
            if (completeReveal) cancelled = !runHide
            anims.forEach { it.cancel() }
            anims.clear()
            giveBack()
            if (completeReveal) {
                container.animate().cancel()
                container.alpha = 1f
                reveal(1f, 1f)
                endPour()
                if (runHide) settleBehind() else restoreBehind()
            }
            if (cancelled) {
                melt?.restore()
                melt = null
            }
            frame.animate().cancel()
            (frame.parent as? ViewGroup)?.removeView(frame)
            if (!quietDone) {
                quietDone = true
                if (!cancelled && !hidden && landed) settleBehind()
            }
            hold?.let { h ->
                h.animate().cancel()
                (h.parent as? ViewGroup)?.removeView(h)
            }
            hold = null
            if (coverAlpha >= 0f) ui?.loadingCover?.alpha = coverAlpha
            coverAlpha = -1f
            // After the player no longer draws into them.
            surface?.release()
            surface = null
            holdSurface?.release()
            holdSurface = null
            if (flight === this) flight = null
            endBusy()
        }
    }
}
