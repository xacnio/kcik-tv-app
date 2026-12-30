package dev.xacnio.kciktv.mobile.ui.player

import android.animation.ValueAnimator
import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import android.graphics.Bitmap
import android.graphics.Rect
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.view.PixelCopy
import android.view.View
import android.view.ViewGroup
import android.view.ViewTreeObserver
import android.view.animation.PathInterpolator
import android.widget.FrameLayout
import android.widget.ImageView
import kotlin.math.PI
import kotlin.math.min
import kotlin.math.sin

/**
 * Bottom bar as liquid glass: [start] melts it into a drop that falls off screen, [form] plays it in reverse.
 * Draws a bitmap of the bar through one shader (no per-frame layout); without the shader the bar just slides.
 */
internal class NavMelt(
    private val decor: ViewGroup,
    private val root: View,
    private val pill: View?,
    private val items: List<View>,
) {
    private val ctx = decor.context
    private val density = ctx.resources.displayMetrics.density
    private val main = Handler(Looper.getMainLooper())
    private var overlay: FrameLayout? = null
    private var anim: ValueAnimator? = null
    private var over = false
    private var reverse = false
    private val savedAlpha = root.alpha
    private val savedTy = root.translationY

    fun start() {
        if (dev.xacnio.kciktv.mobile.ui.motion.Motion.reduced) {
            // Animations reduced: the bar is just hidden with its screen.
            over = true
            return
        }
        val sh = shader()
        val r = PlayerTransition.rectOf(root)
        // The bar's own context is the activity (the decor's is not).
        val window = (activityOf(root.context) ?: activityOf(ctx))?.window
        if (sh == null || r == null || window == null || Build.VERSION.SDK_INT < 33) {
            slideAway()
            return
        }
        val area = Rect(r.left.toInt(), r.top.toInt(), r.right.toInt(), r.bottom.toInt())
        val bmp = Bitmap.createBitmap(area.width(), area.height(), Bitmap.Config.ARGB_8888)
        try {
            PixelCopy.request(window, area, bmp, { result ->
                if (over) return@request
                if (result == PixelCopy.SUCCESS) {
                    shot = bmp
                    play(bmp, area, sh)
                } else {
                    slideAway()
                }
            }, main)
        } catch (t: Throwable) {
            slideAway()
        }
    }

    private fun slideAway() {
        if (over) return
        root.animate().translationY(root.height * 1.4f).alpha(0f).setDuration(260L)
            .setInterpolator(PathInterpolator(0.4f, 0f, 1f, 1f)).start()
    }

    /** No glass (or no picture of the bar yet): the bar rises into place. */
    private fun riseIn() {
        root.animate().cancel()
        root.translationY = root.height * 1.2f + 16f * density
        root.alpha = 0f
        root.animate().translationY(savedTy).alpha(1f).setDuration(420L)
            .setInterpolator(android.view.animation.OvershootInterpolator(1.1f))
            .withEndAction { over = true }
            .start()
    }

    private fun play(bmp: Bitmap, area: Rect, shAny: Any) {
        if (Build.VERSION.SDK_INT < 33) return
        val sh = shAny as android.graphics.RuntimeShader
        val dp = density
        val m = (30f * dp).toInt()
        val fl = FrameLayout(ctx)
        fl.isClickable = false
        fl.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
        val iv = ImageView(ctx)
        iv.setImageBitmap(bmp)
        iv.scaleType = ImageView.ScaleType.FIT_XY
        fl.addView(iv, FrameLayout.LayoutParams(area.width(), area.height()).apply {
            leftMargin = m
            topMargin = m
        })
        decor.addView(fl, FrameLayout.LayoutParams(area.width() + 2 * m, area.height() + 2 * m).apply {
            leftMargin = area.left - m
            topMargin = area.top - m
        })
        overlay = fl

        // Everything in the overlay's own pixels.
        val ox = (area.left - m).toFloat()
        val oy = (area.top - m).toFloat()
        val pr = pill?.let { PlayerTransition.rectOf(it) }
        val pillC = floatArrayOf(0f, 0f, 0f, 0f)
        if (pr != null) {
            pillC[0] = pr.centerX() - ox
            pillC[1] = pr.centerY() - oy
            pillC[2] = pr.width() / 2f
            pillC[3] = pr.height() / 2f
        }
        // Up to five beads, one per button; a button outside the pill is a round button of its own.
        val homes = ArrayList<FloatArray>()
        var orb = floatArrayOf(0f, 0f, 0f)
        items.take(5).forEach { v ->
            val ir = PlayerTransition.rectOf(v) ?: return@forEach
            val cx = ir.centerX() - ox
            val cy = ir.centerY() - oy
            val inside = pr != null && pr.contains(ir.centerX(), ir.centerY())
            val rad = if (inside) min(ir.width(), ir.height()) * 0.36f else min(ir.width(), ir.height()) / 2f
            homes += floatArrayOf(cx, cy, rad)
            if (!inside) orb = floatArrayOf(cx, cy, min(ir.width(), ir.height()) / 2f)
        }
        if (pr == null && homes.isEmpty()) {
            removeOverlay()
            if (reverse) riseIn() else slideAway()
            return
        }
        root.animate().cancel()
        root.alpha = 0f
        root.translationY = savedTy

        val mx = area.width() / 2f + m
        val my = area.height() / 2f + m
        val dropR = 18f * dp
        val fall = (decor.height - area.top).toFloat() + 2f * m + dropR * 3f

        val morphEase = PathInterpolator(0.3f, 0f, 0.2f, 1f)
        val joinEase = PathInterpolator(0.45f, 0f, 0.2f, 1f)
        val fallEase = android.view.animation.AccelerateInterpolator(1.8f)
        val total = TOTAL_MS

        sh.setFloatUniform("pill", pillC[0], pillC[1], pillC[2], pillC[3])
        sh.setFloatUniform("orb", orb[0], orb[1], orb[2])
        sh.setFloatUniform("img", m.toFloat(), m.toFloat(), (m + area.width()).toFloat(), (m + area.height()).toFloat())
        sh.setFloatUniform("band", 9f * dp)
        sh.setFloatUniform("px", 1f)
        for (i in 0 until 5) {
            val h = homes.getOrNull(i)
            sh.setFloatUniform("home$i", h?.get(0) ?: 0f, h?.get(1) ?: 0f)
        }

        fun clamp01(v: Float) = v.coerceIn(0f, 1f)

        // [t]: time along the leaving move (coming back plays it from the end).
        fun frameAt(t: Float) {
            val mo = morphEase.getInterpolation(clamp01(t / 230f))
            val jn = joinEase.getInterpolation(clamp01((t - 150f) / 400f))
            val wk = clamp01((t - 520f) / 200f)
            val wob = 0.13f * sin(PI * 2.0 * wk).toFloat() * (1f - wk) * (if (wk > 0f) 1f else 0f)
            val fk = clamp01((t - 660f) / (total - 660f))
            val fe = fallEase.getInterpolation(fk)
            // The drop gathers a little above the bar, then falls.
            val rise = -8f * dp * jn
            val cy = my + rise
            for (i in 0 until 5) {
                val h = homes.getOrNull(i)
                if (h == null) {
                    sh.setFloatUniform("blob$i", 0f, 0f, -1f)
                } else {
                    val bx = h[0] + (mx - h[0]) * jn
                    val by = h[1] + (cy - h[1]) * jn
                    val rad = h[2] + (dropR * 0.8f - h[2]) * jn
                    sh.setFloatUniform("blob$i", bx, by, rad)
                }
            }
            sh.setFloatUniform("morph", mo)
            sh.setFloatUniform("goo", (9f + 18f * jn) * dp)
            sh.setFloatUniform("light", mo)
            sh.setFloatUniform("amount", (5f + 4f * jn) * dp * mo)
            sh.setFloatUniform("fallC", mx, cy)
            sh.setFloatUniform("fallSt", 0.6f * fk)
            sh.setFloatUniform("wob", wob)
            sh.setFloatUniform("glint", mx, cy, dropR, jn * jn)
            fl.setRenderEffect(android.graphics.RenderEffect.createRuntimeShaderEffect(sh, "content"))
            fl.translationY = fall * fe
        }
        frameAt(if (reverse) total else 0f)
        val a = ValueAnimator.ofFloat(0f, 1f)
        a.duration = if (reverse) (total * 0.85f).toLong() else total.toLong()
        a.interpolator = android.view.animation.LinearInterpolator()
        a.addUpdateListener {
            val k = it.animatedValue as Float
            frameAt(if (reverse) total * (1f - k) else total * k)
        }
        a.addListener(object : android.animation.AnimatorListenerAdapter() {
            override fun onAnimationEnd(animation: android.animation.Animator) {
                if (reverse) {
                    // The bar takes over where its picture stands, then the picture goes.
                    root.alpha = savedAlpha.takeIf { it > 0f } ?: 1f
                    over = true
                    fl.post { removeOverlay() }
                } else {
                    removeOverlay()
                    if (releaseAtEnd) restore()
                }
            }
        })
        anim = a
        a.start()
    }

    private fun removeOverlay() {
        overlay?.let { (it.parent as? ViewGroup)?.removeView(it) }
        overlay = null
    }

    /** Call once the screen is hidden; restores the bar when the drop is gone (immediately if it already is). */
    fun release() {
        if (anim?.isRunning == true && !reverse) {
            releaseAtEnd = true
        } else {
            restore()
        }
    }
    private var releaseAtEnd = false

    /** The bar is back as it was (hidden with its screen by then, or the flight ended early). */
    fun restore() {
        if (over) return
        over = true
        anim?.cancel()
        anim = null
        removeOverlay()
        root.animate().cancel()
        root.alpha = savedAlpha
        root.translationY = savedTy
    }

    companion object {
        private const val TOTAL_MS = 980f
        private var cache: Any? = null
        private var failed = false
        /** The bar's picture from when it last left: it comes back from it. */
        private var shot: Bitmap? = null
        private var forming: NavMelt? = null

        /**
         * [root] (just made visible) rises from below as a drop and flows into place, using the bitmap
         * captured when it left; without one it just slides in.
         */
        fun form(root: View, pill: View?, items: List<View>) {
            forming?.restore()
            if (dev.xacnio.kciktv.mobile.ui.motion.Motion.reduced) {
                root.animate().cancel()
                root.alpha = 1f
                return
            }
            val decor = root.rootView as? ViewGroup ?: return
            val f = NavMelt(decor, root, pill, items)
            f.reverse = true
            forming = f
            root.animate().cancel()
            root.alpha = 0f
            // Its place is known after its next layout.
            root.viewTreeObserver.addOnPreDrawListener(object : ViewTreeObserver.OnPreDrawListener {
                override fun onPreDraw(): Boolean {
                    root.viewTreeObserver.removeOnPreDrawListener(this)
                    if (f.over) return true
                    val sh = shader()
                    val r = PlayerTransition.rectOf(root)
                    val bmp = shot
                    if (root.visibility != View.VISIBLE || r == null) {
                        f.over = true
                        root.alpha = 1f
                        return true
                    }
                    val area = Rect(r.left.toInt(), r.top.toInt(), r.right.toInt(), r.bottom.toInt())
                    if (sh == null || bmp == null || bmp.width != area.width() || bmp.height != area.height()) {
                        f.riseIn()
                    } else {
                        f.play(bmp, area, sh)
                    }
                    return true
                }
            })
        }

        private fun shader(): Any? {
            if (Build.VERSION.SDK_INT < 33 || failed) return null
            cache?.let { return it }
            return try {
                android.graphics.RuntimeShader(SHADER).also { cache = it }
            } catch (t: Throwable) {
                android.util.Log.w("NavMelt", "shader: ${t.message}")
                failed = true
                null
            }
        }

        private fun activityOf(c: Context?): Activity? {
            var x = c
            while (x != null) {
                if (x is Activity) return x
                x = (x as? ContextWrapper)?.baseContext
            }
            return null
        }

        /**
         * Uniforms: morph (bar shape -> beads), blob0-4 (centre, radius), goo (merge), amount/light (glass edge),
         * glint (centre, radius, strength), wob (wobble), fallC/fallSt (upward stretch while falling), img.
         */
        private const val SHADER = """
uniform shader content;
uniform float4 pill;
uniform float3 orb;
uniform float4 img;
uniform float3 blob0;
uniform float3 blob1;
uniform float3 blob2;
uniform float3 blob3;
uniform float3 blob4;
uniform float2 home0;
uniform float2 home1;
uniform float2 home2;
uniform float2 home3;
uniform float2 home4;
uniform float morph;
uniform float goo;
uniform float band;
uniform float amount;
uniform float light;
uniform float px;
uniform float2 fallC;
uniform float fallSt;
uniform float wob;
uniform float4 glint;

float smin(float a, float b, float k) {
    float h = max(k - abs(a - b), 0.0) / max(k, 0.0001);
    return min(a, b) - h * h * k * 0.25;
}

float sdBar(float2 p) {
    float d = 100000.0;
    if (pill.z > 0.0) {
        float r = min(pill.z, pill.w);
        float2 q = abs(p - pill.xy) - (pill.zw - float2(r));
        d = length(max(q, 0.0)) - r + min(max(q.x, q.y), 0.0);
    }
    if (orb.z > 0.0) {
        d = min(d, length(p - orb.xy) - orb.z);
    }
    return d;
}

float sdBlob(float2 p, float3 b) {
    return b.z > 0.0 ? length(p - b.xy) - b.z : 100000.0;
}

float2 warp(float2 p) {
    float2 d = p - fallC;
    if (wob != 0.0) {
        d.x = d.x / (1.0 + wob);
        d.y = d.y / (1.0 - wob * 0.8);
    }
    if (fallSt > 0.0) {
        d.y = d.y / (d.y < 0.0 ? 1.0 + fallSt * 1.8 : 1.0 + fallSt * 0.3);
        d.x = d.x * (1.0 + fallSt * 0.35);
    }
    return fallC + d;
}

float field(float2 p) {
    float2 q = warp(p);
    float b = sdBlob(q, blob0);
    b = smin(b, sdBlob(q, blob1), goo);
    b = smin(b, sdBlob(q, blob2), goo);
    b = smin(b, sdBlob(q, blob3), goo);
    b = smin(b, sdBlob(q, blob4), goo);
    if (morph >= 1.0) {
        return b;
    }
    return mix(sdBar(q), b, morph);
}

float3 pull(float3 acc, float2 p, float3 b, float2 h) {
    if (b.z <= 0.0) {
        return acc;
    }
    float2 d = p - b.xy;
    float w = exp(-dot(d, d) / (b.z * b.z * 1.3)) + 0.0001;
    return float3(acc.xy + w * (b.xy - h), acc.z + w);
}

half4 main(float2 coord) {
    float sd = field(coord);
    float cover = clamp(0.5 - sd / px, 0.0, 1.0);
    if (cover <= 0.0) {
        return half4(0.0);
    }
    float2 n = float2(field(coord + float2(1.0, 0.0)) - sd, field(coord + float2(0.0, 1.0)) - sd);
    n = n / max(length(n), 0.0001);
    float depth = max(-sd, 0.0);
    float x = clamp(1.0 - depth / band, 0.0, 1.0);
    float2 off = -(1.0 - sqrt(max(1.0 - x * x, 0.0))) * amount * n;
    float2 q = warp(coord);
    float3 acc = float3(0.0);
    acc = pull(acc, q, blob0, home0);
    acc = pull(acc, q, blob1, home1);
    acc = pull(acc, q, blob2, home2);
    acc = pull(acc, q, blob3, home3);
    acc = pull(acc, q, blob4, home4);
    float2 move = acc.z > 0.0 ? acc.xy / acc.z : float2(0.0);
    float2 src = q - move * morph;
    // The joined drop magnifies what it holds, like a lens.
    if (glint.w > 0.0) {
        float2 gc = glint.xy;
        float t = clamp(length(q - gc) / max(glint.z, 1.0), 0.0, 1.0);
        src = mix(src, gc - move * morph + (q - gc) * (0.55 + 0.45 * t * t), glint.w * 0.6);
    }
    float2 at = clamp(src + off, img.xy + float2(1.0), img.zw - float2(1.0));
    float4 c = float4(content.eval(at));
    float3 col = c.rgb;
    if (light > 0.0) {
        float2 L = float2(-0.70710678, -0.70710678);
        float lit = max(dot(n, L), 0.0);
        float back = max(dot(n, -L), 0.0);
        float e3 = x * x * x;
        col = mix(col, float3(1.0), 0.07 * light);
        col = col * (1.0 - 0.2 * e3 * light);
        float rim = e3 * (0.55 * lit * lit + 0.3 * back * back);
        float edgeLine = clamp(1.0 - depth / 2.0, 0.0, 1.0) * (0.3 + 0.6 * lit + 0.25 * back);
        col = mix(col, float3(1.0), clamp((rim + edgeLine) * light, 0.0, 0.9));
    }
    if (glint.w > 0.0) {
        float r = glint.z;
        float2 gd = q - (glint.xy + float2(-0.36, -0.42) * r);
        float2 gr = float2(gd.x - gd.y, gd.x + gd.y) * 0.70710678 / (float2(0.42, 0.2) * r);
        float g = exp(-dot(gr, gr) * 1.8) * 0.65;
        float2 cd = (q - (glint.xy + float2(0.22, 0.5) * r)) / (float2(0.5, 0.2) * r);
        float cs = exp(-dot(cd, cd) * 2.0) * 0.22;
        col = mix(col, float3(1.0), clamp((g + cs) * glint.w, 0.0, 0.9));
    }
    return half4(float4(col * cover, cover));
}
"""
    }
}
