package dev.xacnio.kciktv.mobile.ui.glass

import android.content.Context
import android.graphics.Canvas
import android.graphics.ColorMatrix
import android.graphics.ColorMatrixColorFilter
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.graphics.RenderEffect
import android.graphics.RenderNode
import android.graphics.RuntimeShader
import android.graphics.Shader
import android.os.Build
import android.os.PowerManager
import android.util.AttributeSet
import android.view.View
import android.view.ViewTreeObserver
import androidx.annotation.RequiresApi
import dev.xacnio.kciktv.R
import kotlin.math.abs
import kotlin.math.min

/** A view drawn on [GlassBackdrop]: a glass inside it may show this glass's backdrop (never its children). */
interface GlassHost {
    val glass: GlassBackdrop
}

/** Frosted glass behind a view: the screens under it ([sources]) blurred on the GPU (12+, bent edge on 13+), else a plain tint. */
class GlassBackdrop(private val view: View, context: Context, attrs: AttributeSet?) {

    /** Corner radius in px; negative = a pill (half the height). */
    var cornerRadius: Float
    var tint: Int
    var fallbackTint: Int
    var blurRadius: Float
    var rim: Boolean
    var sheen: Boolean
    /** Only a hairline at the bottom edge instead of a full rim (headers). */
    var bottomLine: Boolean
    var topCornersOnly: Boolean
    /** Only a hairline at the top edge instead of a full rim (docks at the bottom). */
    var topLine: Boolean
    var active = true
        set(value) {
            if (field == value) return
            field = value
            if (!value) captured = false
            view.invalidate()
        }
    /** 0..1: 0 draws nothing, 1 the full glass; headers raise it as content scrolls under them. */
    var presence = 1f
        set(value) {
            val v = value.coerceIn(0f, 1f)
            if (field == v) return
            field = v
            view.invalidate()
        }
    /** Keeps the last backdrop instead of re-recording (re-recording under a sliding card costs frames). */
    var frozen = false
    /** True while something opaque covers this glass (the player): it then skips its backdrop. */
    var hiddenWhen: (() -> Boolean)? = null
    /** The views drawn under this glass (siblings, or a glass ancestor); none = plain tint. */
    var sources: (() -> List<View>)? = null

    /** Edge refraction (Android 13+): how far in from the edge the glass bends, in px; 0 = flat. */
    var refraction = 0f
    /** How far the bent edge pulls the backdrop inwards, in px. */
    var refractionAmount = 0f
    /** Colour fringes at the bent edge (0 = none, 0.1 is plenty). */
    var chromatic = 0f
    /** The backdrop magnified around the centre (a lens over the tabs). */
    var magnify = 1f
    var saturation = 1.45f
    /** Strength of the rim light, 0..1. */
    var rimAlpha = 0.85f

    private val density = context.resources.displayMetrics.density
    private val shape = Path()
    private val bounds = RectF()
    private val fillPaint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val rimPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE }
    private val sheenPaint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val linePaint = Paint().apply { color = 0x1AFFFFFF }
    private var shaderW = -1
    private var shaderH = -1
    private var shapeKey = 0L

    private var source: View? = null
    private var node: Any? = null // RenderNode, kept as Any so older systems never load the class
    private var lensShader: Any? = null // RuntimeShader (13+)
    private val effectKey = FloatArray(9) { -1f }
    private val newKey = FloatArray(9)
    private var captured = false
    private val mine = IntArray(2)
    private val theirs = IntArray(2)

    private val preDraw = ViewTreeObserver.OnPreDrawListener {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            if (frozen && captured) {
                // keep the last backdrop
            } else if (live()) {
                capture()
            } else if (captured) {
                // Never show an old backdrop: until the next capture it is the plain tint.
                captured = false
                view.invalidate()
            }
        }
        true
    }

    init {
        val a = context.obtainStyledAttributes(attrs, R.styleable.GlassLayout)
        cornerRadius = a.getDimension(R.styleable.GlassLayout_glassCornerRadius, -1f)
        tint = a.getColor(R.styleable.GlassLayout_glassTint, 0x8C121317.toInt())
        fallbackTint = a.getColor(R.styleable.GlassLayout_glassFallbackTint, 0xF0121317.toInt())
        blurRadius = a.getDimension(R.styleable.GlassLayout_glassBlur, 22f * density)
        rim = a.getBoolean(R.styleable.GlassLayout_glassRim, true)
        sheen = a.getBoolean(R.styleable.GlassLayout_glassSheen, true)
        bottomLine = a.getBoolean(R.styleable.GlassLayout_glassBottomLine, false)
        topCornersOnly = a.getBoolean(R.styleable.GlassLayout_glassTopCornersOnly, false)
        topLine = a.getBoolean(R.styleable.GlassLayout_glassTopLine, false)
        a.recycle()
        rimPaint.strokeWidth = density.coerceAtLeast(1f)
        linePaint.strokeWidth = density.coerceAtLeast(1f)
    }

    /** Whether the last frame showed a real backdrop (not just the tint). */
    val isCaptured: Boolean get() = captured

    fun onAttached() {
        val root = view.rootView ?: return
        source = root
        root.viewTreeObserver.addOnPreDrawListener(preDraw)
    }

    fun onDetached() {
        source?.viewTreeObserver?.let { if (it.isAlive) it.removeOnPreDrawListener(preDraw) }
        source = null
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) (node as? RenderNode)?.discardDisplayList()
        captured = false
    }

    private fun blurAllowed(): Boolean = enabled(view.context)

    private val drawn = ArrayList<View>()

    private fun live(): Boolean {
        if (!active || !blurAllowed() || source == null) return false
        if (view.width == 0 || view.height == 0 || !view.isShown || view.alpha <= 0.01f) return false
        if (hiddenWhen?.invoke() == true) return false
        // Slid fully off screen (the bottom bar hides by translating down).
        val h = source!!.height
        view.getLocationInWindow(mine)
        if (mine[1] >= h || mine[1] + view.height <= 0) return false
        drawn.clear()
        sources?.invoke()?.forEach {
            if (it === view || !it.isShown || it.width <= 0 || it.height <= 0 || it.alpha <= 0.01f) return@forEach
            if (!holds(it) || it is GlassHost) drawn.add(it)
        }
        return drawn.isNotEmpty()
    }

    /** Whether [other] is this glass or one of its ancestors (drawing it here would loop). */
    private fun holds(other: View): Boolean {
        var v: Any? = view
        while (v is View) {
            if (v === other) return true
            v = v.parent
        }
        return false
    }

    @RequiresApi(Build.VERSION_CODES.S)
    private fun capture() {
        val w = view.width
        val h = view.height
        val rn = (node as? RenderNode) ?: RenderNode("glass").also { node = it }
        updateEffect(rn, w, h)
        view.getLocationInWindow(mine)
        rn.setPosition(0, 0, w, h)
        // A point p of this view shows at loc + scale·p, so the backdrop lines up at any scale of the glass.
        val sx = view.scaleX.takeIf { abs(it) > 0.01f } ?: 1f
        val sy = view.scaleY.takeIf { abs(it) > 0.01f } ?: 1f
        val wasCaptured = captured
        val canvas = rn.beginRecording(w, h)
        capturing++
        try {
            canvas.drawColor(android.graphics.Color.BLACK)
            canvas.scale(1f / sx, 1f / sy)
            if (magnify != 1f) {
                val cx = sx * w / 2f
                val cy = sy * h / 2f
                canvas.translate(cx, cy)
                canvas.scale(magnify, magnify)
                canvas.translate(-cx, -cy)
            }
            for (src in drawn) {
                src.getLocationInWindow(theirs)
                val save = canvas.save()
                canvas.translate((theirs[0] - mine[0]).toFloat(), (theirs[1] - mine[1]).toFloat())
                if (holds(src)) {
                    // A glass this view lies on: its backdrop and tint, not its children (us).
                    (src as GlassHost).glass.drawBehind(canvas)
                } else {
                    canvas.scale(src.scaleX, src.scaleY)
                    canvas.clipRect(0, 0, src.width, src.height)
                    if (src.alpha < 0.99f) {
                        canvas.saveLayerAlpha(0f, 0f, src.width.toFloat(), src.height.toFloat(), (src.alpha * 255).toInt())
                    }
                    src.draw(canvas)
                }
                canvas.restoreToCount(save)
            }
            captured = true
        } catch (_: Throwable) {
            captured = false
        } finally {
            capturing--
            rn.endRecording()
            drawn.clear()
        }
        // No invalidate needed: the display list points at the node. Only a first backdrop needs a redraw.
        if (captured != wasCaptured) view.invalidate()
    }

    /** Blur + saturation, and the lens shader on 13+; rebuilt only when one of them changes. */
    @RequiresApi(Build.VERSION_CODES.S)
    private fun updateEffect(rn: RenderNode, w: Int, h: Int) {
        val lens = Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU && !lensBroken &&
            refraction > 0.5f && abs(refractionAmount) > 0.25f
        val r = min(radius(), min(w, h) / 2f)
        // Small steps are invisible: a lens swelling frame by frame needn't rebuild every frame.
        newKey[0] = blurRadius
        newKey[1] = saturation
        newKey[2] = w.toFloat()
        newKey[3] = h.toFloat()
        newKey[4] = r
        newKey[5] = if (lens) refraction else 0f
        newKey[6] = if (lens) (refractionAmount * 2f).toInt() / 2f else 0f
        newKey[7] = if (lens) (chromatic * 50f).toInt() / 50f else 0f
        newKey[8] = if (topCornersOnly) 1f else 0f
        if (newKey.contentEquals(effectKey)) return
        newKey.copyInto(effectKey)

        var effect: RenderEffect? = null
        if (blurRadius > 0.5f) effect = RenderEffect.createBlurEffect(blurRadius, blurRadius, Shader.TileMode.CLAMP)
        if (saturation != 1f) {
            val sat = RenderEffect.createColorFilterEffect(
                ColorMatrixColorFilter(ColorMatrix().apply { setSaturation(saturation) }),
            )
            effect = if (effect == null) sat else RenderEffect.createChainEffect(sat, effect)
        }
        if (lens) {
            // A GPU driver that can't build the shader leaves the glass flat, not the app crashed.
            val bend = try {
                lensEffect(w, h, r, newKey[6], newKey[7])
            } catch (e: RuntimeException) {
                android.util.Log.w("GlassBackdrop", "lens shader unavailable: ${e.javaClass.simpleName}")
                lensBroken = true
                null
            }
            if (bend != null) effect = if (effect == null) bend else RenderEffect.createChainEffect(bend, effect)
        }
        rn.setRenderEffect(effect)
    }

    @RequiresApi(Build.VERSION_CODES.TIRAMISU)
    private fun lensEffect(w: Int, h: Int, r: Float, amount: Float, chroma: Float): RenderEffect {
        val shader = (lensShader as? RuntimeShader) ?: RuntimeShader(LENS_SHADER).also { lensShader = it }
        shader.setFloatUniform("size", w.toFloat(), h.toFloat())
        shader.setFloatUniform("radius", r)
        shader.setFloatUniform("height", refraction.coerceAtMost(min(w, h) / 2f))
        shader.setFloatUniform("amount", amount)
        shader.setFloatUniform("chroma", chroma)
        return RenderEffect.createRuntimeShaderEffect(shader, "content")
    }

    /** True while another glass records; marks itself dirty again so the next real frame doesn't reuse the empty recording. */
    fun skipDraw(): Boolean {
        if (capturing <= 0) return false
        view.invalidate()
        return true
    }

    private fun radius(): Float = if (cornerRadius < 0f) view.height / 2f else cornerRadius

    private fun updateShape() {
        val w = view.width
        val h = view.height
        val r = radius()
        val key = (w.toLong() shl 40) or (h.toLong() shl 20) or r.toLong()
        if (key == shapeKey) return
        shapeKey = key
        bounds.set(0f, 0f, w.toFloat(), h.toFloat())
        shape.reset()
        if (topCornersOnly) {
            shape.addRoundRect(bounds, floatArrayOf(r, r, r, r, 0f, 0f, 0f, 0f), Path.Direction.CW)
        } else {
            shape.addRoundRect(bounds, r, r, Path.Direction.CW)
        }
    }

    private fun updateShaders() {
        val w = view.width
        val h = view.height
        if (w == shaderW && h == shaderH) return
        shaderW = w
        shaderH = h
        sheenPaint.shader = LinearGradient(
            0f, 0f, 0f, h * 0.6f,
            0x17FFFFFF, 0x00FFFFFF, Shader.TileMode.CLAMP,
        )
        // Light from the top left at 45°; a softer glint at the opposite corner.
        val l = (w + h) / 2f
        rimPaint.shader = LinearGradient(
            0f, 0f, l, l,
            intArrayOf(0x80FFFFFF.toInt(), 0x24FFFFFF, 0x0DFFFFFF, 0x0DFFFFFF, 0x47FFFFFF),
            floatArrayOf(0f, 0.22f, 0.4f, 0.78f, 1f), Shader.TileMode.CLAMP,
        )
    }

    /** Backdrop + tint + sheen, under the view's content. */
    fun drawBehind(canvas: Canvas) {
        if (!active || view.width == 0 || view.height == 0) return
        updateShape()
        updateShaders()
        if (presence <= 0.001f) return
        val blurred = Build.VERSION.SDK_INT >= Build.VERSION_CODES.S && captured && blurAllowed()
        val save = if (presence < 0.999f) {
            canvas.saveLayerAlpha(0f, 0f, view.width.toFloat(), view.height.toFloat(), (presence * 255f).toInt())
        } else {
            canvas.save()
        }
        if (radius() > 0f) canvas.clipPath(shape)
        if (blurred) drawNode(canvas)
        fillPaint.color = if (blurred) tint else fallbackTint
        canvas.drawRect(bounds, fillPaint)
        if (sheen) canvas.drawRect(bounds, sheenPaint)
        canvas.restoreToCount(save)
    }

    /** Rim over the content. */
    fun drawOver(canvas: Canvas) {
        if (!active || view.width == 0 || view.height == 0) return
        if (presence <= 0.001f) return
        if (bottomLine || topLine) {
            val y = if (topLine) linePaint.strokeWidth / 2f else view.height - linePaint.strokeWidth / 2f
            linePaint.alpha = (0x1A * presence).toInt()
            canvas.drawLine(0f, y, view.width.toFloat(), y, linePaint)
            return
        }
        if (!rim || rimAlpha <= 0f) return
        updateShape()
        updateShaders()
        rimPaint.alpha = (rimAlpha * 255f).toInt().coerceIn(0, 255)
        if (topCornersOnly) {
            canvas.drawPath(shape, rimPaint)
            return
        }
        val inset = rimPaint.strokeWidth / 2f
        val r = (radius() - inset).coerceAtLeast(0f)
        bounds.inset(inset, inset)
        canvas.drawRoundRect(bounds, r, r, rimPaint)
        bounds.inset(-inset, -inset)
    }

    @RequiresApi(Build.VERSION_CODES.S)
    private fun drawNode(canvas: Canvas) {
        val rn = node as? RenderNode ?: return
        if (canvas.isHardwareAccelerated && rn.hasDisplayList()) canvas.drawRenderNode(rn)
    }

    companion object {
        private var capturing = 0

        @JvmStatic var userEnabled = true

        /** GPU blur is used: Android 12+, the user hasn't turned it off, and no battery saver. */
        @JvmStatic
        fun enabled(context: Context): Boolean {
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S || !userEnabled) return false
            // Battery saver is a binder call: asked at most every few seconds, not every frame.
            val now = android.os.SystemClock.uptimeMillis()
            if (now - saverCheckedAt > 3000L) {
                saverCheckedAt = now
                val pm = context.applicationContext.getSystemService(Context.POWER_SERVICE) as? PowerManager
                saver = pm?.isPowerSaveMode == true
            }
            return !saver
        }

        /** The lens shader runs here: Android 13+ with the glass on. */
        @JvmStatic
        fun refracts(context: Context): Boolean =
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU && enabled(context)

        private var lensBroken = false
        private var saverCheckedAt = -1_000_000L
        private var saver = false

        /** Thick-glass edge refraction (after Kyant's AndroidLiquidGlass, Apache-2.0). */
        internal const val LENS_SHADER = """
uniform shader content;
uniform float2 size;
uniform float radius;
uniform float height;
uniform float amount;
uniform float chroma;

float sdRoundRect(float2 p, float2 hs, float r) {
    float2 q = abs(p) - (hs - float2(r));
    return length(max(q, 0.0)) - r + min(max(q.x, q.y), 0.0);
}

float2 gradRoundRect(float2 p, float2 hs, float r) {
    float2 q = abs(p) - (hs - float2(r));
    float2 s = float2(p.x >= 0.0 ? 1.0 : -1.0, p.y >= 0.0 ? 1.0 : -1.0);
    if (q.x >= 0.0 || q.y >= 0.0) {
        return s * normalize(max(q, 0.0) + 0.0001);
    }
    float gx = step(q.y, q.x);
    return s * float2(gx, 1.0 - gx);
}

half4 main(float2 coord) {
    float2 hs = size * 0.5;
    float2 p = coord - hs;
    float sd = sdRoundRect(p, hs, radius);
    if (-sd >= height) {
        return content.eval(coord);
    }
    sd = min(sd, 0.0);
    float x = 1.0 - (-sd / height);
    float d = (1.0 - sqrt(max(1.0 - x * x, 0.0))) * amount;
    float gr = min(radius * 1.5, min(hs.x, hs.y));
    float2 off = -d * gradRoundRect(p, hs, gr);
    half4 c = content.eval(coord + off);
    if (chroma <= 0.0) {
        return c;
    }
    half r = content.eval(coord + off * (1.0 + chroma)).r;
    half b = content.eval(coord + off * (1.0 - chroma)).b;
    return half4(r, c.g, b, c.a);
}
"""
    }
}
