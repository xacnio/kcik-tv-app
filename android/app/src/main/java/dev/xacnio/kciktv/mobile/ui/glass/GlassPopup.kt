package dev.xacnio.kciktv.mobile.ui.glass

import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.animation.DecelerateInterpolator
import android.widget.FrameLayout
import android.widget.ScrollView
import androidx.activity.ComponentActivity
import androidx.activity.OnBackPressedCallback

/** A drop-down on real glass: it lives in the activity window (unlike a PopupWindow), so it can blur the screens under it. */
class GlassPopup(
    private val activity: ComponentActivity,
    private val content: View,
    private val widthPx: Int,
    private val sources: () -> List<View>,
) {
    private val density = activity.resources.displayMetrics.density
    private var overlay: FrameLayout? = null
    private var back: OnBackPressedCallback? = null
    val isShowing: Boolean get() = overlay != null
    /** Called once when the menu starts closing (outside tap, Back or [dismiss]). */
    var onDismiss: (() -> Unit)? = null

    fun showAsDropDown(anchor: View, yOffset: Int) {
        if (overlay != null) return
        val decor = activity.window.decorView as? ViewGroup ?: return

        val scrim = FrameLayout(activity).apply {
            setBackgroundColor(0x33000000)
            alpha = 0f
            isClickable = true
            setOnClickListener { dismiss() }
        }

        val panel = GlassFrameLayout(activity).apply {
            glass.cornerRadius = 22f * density
            glass.tint = 0x99181A1E.toInt()
            glass.fallbackTint = 0xF7181A1E.toInt()
            glass.blurRadius = 26f * density
            glass.sources = sources
            isClickable = true // taps on the panel don't fall through to the scrim
        }
        content.background = null
        content.elevation = 0f
        val scroll = ScrollView(activity).apply {
            isVerticalScrollBarEnabled = false
            overScrollMode = View.OVER_SCROLL_NEVER
            addView(content, ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        }
        panel.addView(scroll, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))

        // Under the anchor, its end edge lined up with the anchor's (kept on screen).
        val at = IntArray(2)
        anchor.getLocationInWindow(at)
        val margin = (8 * density).toInt()
        val screenW = decor.width
        val left = (at[0] + anchor.width - widthPx).coerceIn(margin, (screenW - widthPx - margin).coerceAtLeast(margin))
        val top = at[1] + anchor.height + yOffset
        val bottomInset = androidx.core.view.ViewCompat.getRootWindowInsets(decor)
            ?.getInsets(androidx.core.view.WindowInsetsCompat.Type.systemBars())?.bottom ?: 0
        val params = FrameLayout.LayoutParams(widthPx, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.TOP or Gravity.START).apply {
            leftMargin = left
            topMargin = top
            bottomMargin = bottomInset + margin
        }
        scrim.addView(panel, params)
        decor.addView(scrim, ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        overlay = scrim

        panel.pivotX = widthPx.toFloat()
        panel.pivotY = 0f
        panel.scaleX = 0.88f
        panel.scaleY = 0.88f
        panel.alpha = 0f
        scrim.animate().alpha(1f).setDuration(160L).start()
        panel.animate().scaleX(1f).scaleY(1f).alpha(1f).setDuration(200L)
            .setInterpolator(DecelerateInterpolator(2f)).start()

        back = object : OnBackPressedCallback(true) {
            override fun handleOnBackPressed() = dismiss()
        }.also { activity.onBackPressedDispatcher.addCallback(activity, it) }
    }

    fun dismiss() {
        val scrim = overlay ?: return
        overlay = null
        onDismiss?.invoke()
        onDismiss = null
        back?.remove()
        back = null
        scrim.isClickable = false
        scrim.animate().alpha(0f).setDuration(140L).withEndAction {
            (scrim.parent as? ViewGroup)?.removeView(scrim)
            (content.parent as? ViewGroup)?.removeView(content)
        }.start()
    }
}
