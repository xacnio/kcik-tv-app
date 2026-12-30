package dev.xacnio.kciktv.shared.ui.chat

import android.animation.Animator
import android.animation.AnimatorListenerAdapter
import android.animation.ObjectAnimator
import android.animation.ValueAnimator
import android.content.Context
import android.graphics.Path
import android.graphics.PathMeasure
import android.os.Handler
import android.os.Looper
import android.view.View
import android.view.ViewGroup
import android.view.animation.LinearInterpolator
import android.widget.FrameLayout
import android.widget.ImageView
import dev.xacnio.kciktv.shared.ui.utils.EmoteManager
import dev.xacnio.kciktv.shared.data.prefs.AppPreferences
import java.util.Random
import java.util.regex.Pattern

/** Chat emotes float up from the bottom of the screen, like live-stream hearts. */
class FloatingEmoteManager(
    private val context: Context,
    private val container: ViewGroup,
    private val prefs: AppPreferences
) {
    private val random = Random()
    private val mainHandler = Handler(Looper.getMainLooper())
    
    private val MAX_SIMULTANEOUS_EMOTES = 15
    private val SPAWN_RATE_LIMIT_MS = 100L // per emote
    private var lastSpawnTime = 0L
    
    fun processMessage(messageContent: String) {
        if (!prefs.floatingEmotesEnabled) return

        // Purely cosmetic GPU overdraw: the first thing to cut when the device is hot.
        if (dev.xacnio.kciktv.shared.util.ThermalMonitor.level >= 1) return

        val now = System.currentTimeMillis()
        if (now - lastSpawnTime < 50) return // max 20/s globally
        
        var emotesInMessage = 0
        
        for (tag in dev.xacnio.kciktv.shared.util.EmoteTags.find(messageContent)) {
            if (emotesInMessage >= 3) break
            
            val emoteId = tag.idText
            
            if (container.childCount > 20 && random.nextFloat() > 0.5f) continue
            
            spawnFloatingEmote(emoteId)
            emotesInMessage++
            lastSpawnTime = System.currentTimeMillis()
        }
    }
    
    private fun spawnFloatingEmote(emoteId: String) {
        if (container.childCount >= MAX_SIMULTANEOUS_EMOTES) return
        
        val emoteView = ImageView(context)
        val size = (20 + random.nextInt(10)).dpToPx()
        val params = FrameLayout.LayoutParams(size, size)
        
        // Real position comes from the path animation
        params.leftMargin = 0
        params.topMargin = 0
        emoteView.layoutParams = params
        
        emoteView.alpha = 0.7f
        
        EmoteManager.loadSynchronizedEmote(context, emoteId, size, emoteView) { drawable ->
            emoteView.setImageDrawable(drawable)
        }
        
        container.addView(emoteView)
        
        animateEmote(emoteView, size)
    }
    
    private fun animateEmote(view: View, size: Int) {
        val parentHeight = container.height.toFloat()
        val parentWidth = container.width.toFloat()
        
        if (parentHeight == 0f || parentWidth == 0f) {
            container.removeView(view)
            return
        }
        
        val safeWidth = parentWidth - size
        val startX = (random.nextFloat() * safeWidth * 0.8f) + (safeWidth * 0.1f)
        val startY = parentHeight
        
        val path = Path()
        path.moveTo(startX, startY)
        
        // Gentle S-curve, keeping within width bounds
        val controlX1 = (startX + (random.nextInt(100) - 50).dpToPx()).coerceIn(0f, safeWidth)
        val controlY1 = parentHeight * 0.6f
        
        val controlX2 = (startX + (random.nextInt(100) - 50).dpToPx()).coerceIn(0f, safeWidth)
        val controlY2 = parentHeight * 0.3f
        
        val endX = (startX + (random.nextInt(60) - 30).dpToPx()).coerceIn(0f, safeWidth)
        val endY = -size.toFloat()
        
        path.cubicTo(controlX1, controlY1, controlX2, controlY2, endX, endY)
        
        val rotDuration = 2000L + random.nextInt(2000)
        val startRot = random.nextFloat() * 30f - 15f
        val endRot = random.nextFloat() * 60f - 30f
        
        view.rotation = startRot
        view.animate()
            .rotation(endRot)
            .setDuration(rotDuration)
            .start()
            
        val animator = ObjectAnimator.ofFloat(view, View.X, View.Y, path)
        animator.duration = 3000L + random.nextInt(2000)
        animator.interpolator = LinearInterpolator() // constant speed reads as floating
        
        view.animate()
            .alpha(0f)
            .setStartDelay(animator.duration - 1200)
            .setDuration(1000)
            .start()
            
        view.elevation = 20f
            
        animator.addListener(object : AnimatorListenerAdapter() {
            override fun onAnimationEnd(animation: Animator) {
                container.removeView(view)
            }
        })
        
        animator.start()
    }
    
    private fun Int.dpToPx(): Int {
        return (this * context.resources.displayMetrics.density).toInt()
    }
    
    fun clear() {
        mainHandler.removeCallbacksAndMessages(null)
        container.removeAllViews()
    }
}
