package dev.xacnio.kciktv.shared.ui.chat

import android.animation.Animator
import android.animation.AnimatorListenerAdapter
import android.animation.AnimatorSet
import android.animation.ObjectAnimator
import android.content.Context
import android.os.Handler
import android.os.Looper
import android.view.LayoutInflater
import android.view.View
import android.view.ViewGroup
import android.view.animation.OvershootInterpolator
import android.widget.ImageView
import android.widget.TextView
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.shared.ui.utils.EmoteManager
import dev.xacnio.kciktv.shared.data.prefs.AppPreferences
import java.util.concurrent.ConcurrentHashMap
import java.util.regex.Pattern

/** Shows a streak counter when the same emote is spammed. */
class EmoteComboManager(
    private val context: Context,
    private val container: ViewGroup,
    private val prefs: AppPreferences
) {
    
    private val COMBO_THRESHOLD = 5
    private val COMBO_TIMEOUT_MS = 4000L // Time without new emotes before combo fades out
    private val MAX_VISIBLE_COMBOS = 3
    
    private val activeCombos = ConcurrentHashMap<String, ComboState>()
    private val mainHandler = Handler(Looper.getMainLooper())
    
    data class ComboState(
        val emoteId: String,
        val emoteName: String,
        var count: Int = 0,
        var lastUpdateTime: Long = 0L,
        var view: View? = null,
        var timeoutRunnable: Runnable? = null
    )
    
    fun processMessage(messageContent: String) {
        if (!prefs.emoteComboEnabled) return

        // Cosmetic only: suspended under thermal pressure.
        if (dev.xacnio.kciktv.shared.util.ThermalMonitor.level >= 1) return

        val trimmed = messageContent.trim()
        
        val tags = dev.xacnio.kciktv.shared.util.EmoteTags.find(trimmed)
        val emotesFound = tags.map { it.idText to it.name }
        
        if (emotesFound.isEmpty()) return
        
        // Only messages made of nothing but emotes count
        val textWithoutEmotes = dev.xacnio.kciktv.shared.util.EmoteTags.replace(trimmed) { "" }.trim()
        if (textWithoutEmotes.isNotEmpty()) return
        
        val firstEmoteId = emotesFound[0].first
        val allSame = emotesFound.all { it.first == firstEmoteId }
        
        if (allSame) {
            // +1 per message, however many emotes it holds
            handleEmoteOccurrence(firstEmoteId, emotesFound[0].second)
        }
    }
    
    private fun handleEmoteOccurrence(emoteId: String, emoteName: String) {
        mainHandler.post {
            val combo = activeCombos.getOrPut(emoteId) {
                ComboState(emoteId, emoteName)
            }
            
            combo.count++
            combo.lastUpdateTime = System.currentTimeMillis()
            
            combo.timeoutRunnable?.let { mainHandler.removeCallbacks(it) }
            combo.timeoutRunnable = Runnable {
                removeCombo(emoteId)
            }
            mainHandler.postDelayed(combo.timeoutRunnable!!, COMBO_TIMEOUT_MS)
            
            if (combo.count >= COMBO_THRESHOLD) {
                updateComboUI(combo)
            }
        }
    }
    
    private fun updateComboUI(combo: ComboState) {
        if (combo.view == null) {
            if (container.childCount >= MAX_VISIBLE_COMBOS) {
                return 
            }
            createComboView(combo)
        } else {
            val view = combo.view!!
            val countText = view.findViewById<TextView>(R.id.comboCount)
            countText.text = "x${combo.count}"
            
            playBumpAnimation(view)
        }
    }
    
    private fun createComboView(combo: ComboState) {
        val view = LayoutInflater.from(context).inflate(R.layout.item_emote_combo, container, false)
        combo.view = view
        
        val emoteImage = view.findViewById<ImageView>(R.id.emoteImage)
        val countText = view.findViewById<TextView>(R.id.comboCount)
        
        countText.text = "x${combo.count}"
        
        val size = (32 * context.resources.displayMetrics.density).toInt()
        EmoteManager.loadSynchronizedEmote(context, combo.emoteId, size, emoteImage) { drawable ->
            emoteImage.setImageDrawable(drawable)
        }
        
        container.addView(view)
        
        view.translationX = 200f
        view.scaleX = 0.5f
        view.scaleY = 0.5f
        view.alpha = 0f
        
        view.animate()
            .translationX(0f)
            .scaleX(1f)
            .scaleY(1f)
            .alpha(1f)
            .setDuration(300)
            .setInterpolator(OvershootInterpolator(1.2f))
            .start()
    }
    
    private fun playBumpAnimation(view: View) {
        view.animate()
            .scaleX(1.2f)
            .scaleY(1.2f)
            .setDuration(80)
            .withEndAction {
                view.animate()
                    .scaleX(1f)
                    .scaleY(1f)
                    .setDuration(120)
                    .setInterpolator(OvershootInterpolator())
                    .start()
            }
            .start()
            
        val countText = view.findViewById<TextView>(R.id.comboCount)
        countText.animate()
            .scaleX(1.3f)
            .scaleY(1.3f)
            .setDuration(100)
            .withEndAction {
                countText.animate()
                    .scaleX(1f)
                    .scaleY(1f)
                    .setDuration(100)
                    .start()
            }
            .start()
    }
    
    private fun removeCombo(emoteId: String) {
        val combo = activeCombos[emoteId] ?: return
        
        combo.view?.let { view ->
            view.animate()
                .alpha(0f)
                .setDuration(250)
                .setListener(object : AnimatorListenerAdapter() {
                    override fun onAnimationEnd(animation: Animator) {
                        container.removeView(view)
                    }
                })
                .start()
        }
        
        activeCombos.remove(emoteId)
    }
    
    fun clear() {
        mainHandler.removeCallbacksAndMessages(null)
        activeCombos.clear()
        container.removeAllViews()
    }
}
