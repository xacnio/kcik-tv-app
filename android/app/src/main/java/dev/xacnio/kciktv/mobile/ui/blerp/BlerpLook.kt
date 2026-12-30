package dev.xacnio.kciktv.mobile.ui.blerp

import android.content.Context
import android.content.res.ColorStateList
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.Drawable
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
import android.text.TextUtils
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import androidx.core.content.ContextCompat
import dev.xacnio.kciktv.R
import kotlin.math.roundToInt

internal object BlerpLook {
    // The extension's default palette, c* from light to dark
    const val C3 = 0xFFD1D4DA.toInt()
    const val C5 = 0xFF9CA1AC.toInt()
    const val C6 = 0xFF5C616C.toInt()
    const val C7 = 0xFF2C2E32.toInt()
    const val C8 = 0xFF25272B.toInt()
    const val C9 = 0xFF1A1B1E.toInt()
    const val C10 = 0xFF141518.toInt()
    const val NOT_BLACK = 0xFFF3F3F3.toInt()
    const val SEAFOAM = 0xFF0FEBC5.toInt()
    const val POPN_YELLOW = 0xFFFFD400.toInt()
    const val IBIS_RED = 0xFFFE295C.toInt()
    const val TEXT2 = 0xFFB7BBC4.toInt()
    const val LINK = 0xFF27AAFF.toInt()
    const val TOAST_OK = 0xFF61F2C2.toInt()
    const val TOAST_ERROR = 0xFFFF5C8A.toInt()
    const val TOAST_INFO = 0xFFFFD166.toInt()

    const val CONFETTI_GIF = "https://cdn.blerp.com/design/browser-extension/giftconfetti.gif"
    const val ENGAGING_GIF = "https://cdn.blerp.com/design/emotes/angry_transparent.gif"
    const val GHOST_GIF = "https://cdn.blerp.com/design/emotes/ghost_gif.gif"
    const val NO_AVATAR = "https://cdn.blerp.com/design/web/gamerblerpylarge.png"
    const val SITE = "https://blerp.com"

    fun white(alpha: Float) = Color.argb((alpha * 255).roundToInt(), 255, 255, 255)
    fun black(alpha: Float) = Color.argb((alpha * 255).roundToInt(), 0, 0, 0)
    fun withAlpha(color: Int, alpha: Float) = (color and 0x00FFFFFF) or ((alpha * 255).roundToInt() shl 24)
}

internal fun Context.dp(value: Float): Int = (value * resources.displayMetrics.density).roundToInt()
internal fun View.dp(value: Float): Int = context.dp(value)

internal fun rounded(
    context: Context,
    color: Int,
    radiusDp: Float,
    strokeColor: Int? = null,
    strokeDp: Float = 1f
): GradientDrawable = GradientDrawable().apply {
    setColor(color)
    cornerRadius = context.dp(radiusDp).toFloat()
    if (strokeColor != null) setStroke(context.dp(strokeDp).coerceAtLeast(1), strokeColor)
}

internal fun pressable(context: Context, content: Drawable?, radiusDp: Float = 8f, light: Boolean = true): Drawable {
    val mask = rounded(context, Color.WHITE, radiusDp)
    val color = if (light) BlerpLook.white(0.14f) else BlerpLook.black(0.14f)
    return RippleDrawable(ColorStateList.valueOf(color), content, mask)
}

internal fun text(
    context: Context,
    value: CharSequence? = null,
    sizeSp: Float = 12f,
    color: Int = Color.WHITE,
    bold: Boolean = false,
    semibold: Boolean = false,
    lines: Int = 0
): TextView = TextView(context).apply {
    text = value
    setTextSize(TypedValue.COMPLEX_UNIT_SP, sizeSp)
    setTextColor(color)
    includeFontPadding = false
    when {
        bold -> typeface = Typeface.DEFAULT_BOLD
        semibold -> typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
    }
    if (lines > 0) {
        maxLines = lines
        ellipsize = TextUtils.TruncateAt.END
    }
}

internal fun icon(context: Context, res: Int, sizeDp: Float, tint: Int? = Color.WHITE): ImageView =
    ImageView(context).apply {
        setImageResource(res)
        if (tint != null) imageTintList = ColorStateList.valueOf(tint)
        scaleType = ImageView.ScaleType.FIT_CENTER
        layoutParams = LinearLayout.LayoutParams(context.dp(sizeDp), context.dp(sizeDp))
    }

internal fun iconButton(context: Context, res: Int, sizeDp: Float, description: String, onClick: () -> Unit): ImageView =
    ImageView(context).apply {
        setImageResource(res)
        imageTintList = ColorStateList.valueOf(Color.WHITE)
        val pad = context.dp(8f)
        setPadding(pad, pad, pad, pad)
        background = pressable(context, null, 6f)
        contentDescription = description
        layoutParams = LinearLayout.LayoutParams(context.dp(sizeDp + 16f), context.dp(sizeDp + 16f))
        setOnClickListener { onClick() }
    }

/** The extension's white pill (Login, the play button's shape at a smaller size). */
internal fun loginButton(context: Context, label: String, onClick: () -> Unit): TextView =
    text(context, label, 13f, Color.BLACK, semibold = true).apply {
        gravity = Gravity.CENTER
        minHeight = context.dp(34f)
        setPadding(context.dp(16f), context.dp(6f), context.dp(16f), context.dp(6f))
        background = pressable(context, rounded(context, BlerpLook.NOT_BLACK, 100f), 100f, light = false)
        setOnClickListener { onClick() }
    }

/** An outlined button (Create a Blerp, Help, Log out). */
internal fun secondaryButton(context: Context, iconRes: Int?, label: String, onClick: () -> Unit): LinearLayout =
    LinearLayout(context).apply {
        orientation = LinearLayout.HORIZONTAL
        gravity = Gravity.CENTER
        minimumHeight = context.dp(40f)
        setPadding(context.dp(14f), 0, context.dp(14f), 0)
        background = pressable(context, rounded(context, Color.TRANSPARENT, 100f, BlerpLook.white(0.5f)), 100f)
        if (iconRes != null) addView(icon(context, iconRes, 16f).apply {
            (layoutParams as LinearLayout.LayoutParams).marginEnd = context.dp(6f)
        })
        addView(text(context, label, 13f, Color.WHITE, semibold = true))
        setOnClickListener { onClick() }
    }

/** A currency mark: Blerp's Beet or the channel points' coin. */
internal fun mark(context: Context, beets: Boolean, sizeDp: Float): ImageView =
    icon(context, if (beets) R.drawable.ic_blerp_beet else R.drawable.ic_blerp_points, sizeDp, null)

internal fun spinner(context: Context, sizeDp: Float, color: Int = Color.WHITE): android.widget.ProgressBar =
    android.widget.ProgressBar(context).apply {
        isIndeterminate = true
        indeterminateTintList = ColorStateList.valueOf(color)
        layoutParams = LinearLayout.LayoutParams(context.dp(sizeDp), context.dp(sizeDp))
    }

internal fun lp(width: Int, height: Int, weight: Float = 0f) = LinearLayout.LayoutParams(width, height, weight)
internal fun flp(width: Int, height: Int, gravity: Int = Gravity.NO_GRAVITY) = FrameLayout.LayoutParams(width, height, gravity)
internal const val MATCH = ViewGroup.LayoutParams.MATCH_PARENT
internal const val WRAP = ViewGroup.LayoutParams.WRAP_CONTENT

internal fun View.margins(start: Int = 0, top: Int = 0, end: Int = 0, bottom: Int = 0): View {
    (layoutParams as? ViewGroup.MarginLayoutParams)?.setMargins(start, top, end, bottom)
    return this
}

internal fun Context.color(res: Int) = ContextCompat.getColor(this, res)
