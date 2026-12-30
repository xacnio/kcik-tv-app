package dev.xacnio.kciktv.mobile.ui.chat

import android.view.View
import android.view.ViewGroup
import android.view.ViewTreeObserver
import android.view.animation.DecelerateInterpolator
import androidx.constraintlayout.widget.ConstraintLayout
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.recyclerview.widget.RecyclerView
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.databinding.ActivityMobilePlayerBinding

/** Chat input as a glass dock over the list, which runs beneath it. Slides away while reading back
 *  and, with [autoFold], folds to [ChatDockMini] when idle; theatre mode drops the glass ([setOverlayMode]). */
class ChatDock(private val binding: ActivityMobilePlayerBinding) {

    private val density = binding.root.resources.displayMetrics.density
    private var overlay = false
    private var applied = -1
    private val baseMargins = HashMap<View, Int>()
    private val listTop = (8 * density).toInt()

    /** Height of the info panel + action bar lying over the chat's top (see [setTopInset]). */
    var topInset = 0
        private set

    /** Room left after the last message besides the dock (a VOD leaves more for its controls). */
    var extraBottom: Int = (8 * density).toInt()
        set(value) {
            field = value
            applied = -1
            sync()
        }

    private val floating: List<View>
        get() = listOf(
            binding.chatJumpToBottom,
            binding.viewerConnectionContainer,
            binding.chatConnectionContainer,
            binding.emoteComboContainer,
        )

    private val onLayout = ViewTreeObserver.OnGlobalLayoutListener {
        if (hidden && !canHide()) setHidden(false)
        // Something needs the dock (a reply, the emote panel, the keyboard): open it out.
        if (folded && (!canHide() || !canFold())) poke()
        sync()
    }

    private var hidden = false
    /** Minimal (by [autoFold]): the tool strip folded away and the input row slim. */
    private var folded = false
    private val foldHandler = android.os.Handler(android.os.Looper.getMainLooper())
    private val foldRunnable = Runnable { fold() }

    /** Go minimal after [FOLD_AFTER_MS] untouched. */
    var autoFold = false
        set(value) {
            field = value
            if (value) scheduleFold(FIRST_FOLD_AFTER_MS) else {
                foldHandler.removeCallbacks(foldRunnable)
                unfold()
            }
        }

    private var scrollAcc = 0
    private val hideSlop = (28 * density).toInt()

    private val scrollHide = object : RecyclerView.OnScrollListener() {
        private var userDriven = false

        override fun onScrollStateChanged(rv: RecyclerView, newState: Int) {
            when (newState) {
                RecyclerView.SCROLL_STATE_DRAGGING -> userDriven = true
                RecyclerView.SCROLL_STATE_IDLE -> {
                    userDriven = false
                    scrollAcc = 0
                    if (!rv.canScrollVertically(1)) setHidden(false)
                }
            }
        }

        override fun onScrolled(rv: RecyclerView, dx: Int, dy: Int) {
            if (!rv.canScrollVertically(1)) {
                scrollAcc = 0
                setHidden(false)
                return
            }
            if (!userDriven || dy == 0) return
            if ((scrollAcc > 0 && dy < 0) || (scrollAcc < 0 && dy > 0)) scrollAcc = 0
            scrollAcc += dy
            if (scrollAcc < -hideSlop) {
                scrollAcc = 0
                setHidden(true)
            } else if (scrollAcc > hideSlop) {
                scrollAcc = 0
                setHidden(false)
            }
        }
    }

    /** Whether the dock may slide away now: never while it is being used. */
    private fun canHide(): Boolean {
        if (overlay || binding.chatInputRoot.visibility != View.VISIBLE) return false
        val input = binding.chatInput
        if (!input.text.isNullOrEmpty()) return false
        if (input.hasFocus()) {
            val ime = ViewCompat.getRootWindowInsets(binding.root)
                ?.isVisible(WindowInsetsCompat.Type.ime()) == true
            if (ime) return false
        }
        return binding.emotePanelContainer.visibility != View.VISIBLE &&
            binding.replyContainer.visibility != View.VISIBLE &&
            binding.commandSuggestionsRecycler.visibility != View.VISIBLE &&
            binding.celebrationContextContainer.root.visibility != View.VISIBLE
    }

    /** Brings the dock back, e.g. when the chat is reset for another channel. */
    fun show(animate: Boolean = true) {
        restartFold()
        if (!hidden) return
        if (animate) setHidden(false) else {
            hidden = false
            scrollAcc = 0
            binding.chatInputRoot.animate().cancel()
            binding.chatInputRoot.translationY = 0f
            binding.chatInputRoot.alpha = 1f
            floating.forEach { it.animate().cancel(); it.translationY = 0f }
        }
        sync()
    }

    /** A touch on the dock (or a sign it is in use): opens it out, and the fold waits another while. */
    fun poke() = scheduleFold(FOLD_AFTER_MS)

    private fun scheduleFold(delay: Long) {
        foldHandler.removeCallbacks(foldRunnable)
        if (folded) unfold()
        if (autoFold) foldHandler.postDelayed(foldRunnable, delay)
    }

    /** On channel open the dock starts full so the points/emote strip is seen, and folds only after a longer wait. */
    private fun restartFold() {
        foldAnim?.cancel()
        foldAnim = null
        if (folded || foldProgress != 0f) {
            folded = false
            setFoldProgress(0f)
            finishFold(false)
        }
        if (autoFold) scheduleFold(FIRST_FOLD_AFTER_MS)
    }

    /** The input row (the field and its buttons) and its own height, read before the first fold. */
    private val row: View get() = binding.chatInputContainer.parent as View
    private var rowBase = 0

    val mini: ChatDockMini by lazy {
        ChatDockMini(binding.chatInputContainer.parent as ViewGroup) { listOf<View>(binding.chatListContainer) }
    }

    private var foldAnim: android.animation.ValueAnimator? = null
    /** Where the fold animation stands: 0 full, 1 minimal. */
    private var foldProgress = 0f
    /** The strip's own height (wrap_content) and its full height in px, read before a fold. */
    private val stripBaseHeight = ViewGroup.LayoutParams.WRAP_CONTENT
    private var stripFullPx = 0
    private val miniRowPx = (54 * density).toInt()

    private fun measureStrip(): Int {
        val strip = binding.chatToolStrip
        val w = (strip.parent as View).width.takeIf { it > 0 } ?: binding.chatInputRoot.width
        strip.measure(
            View.MeasureSpec.makeMeasureSpec(w, View.MeasureSpec.EXACTLY),
            View.MeasureSpec.makeMeasureSpec(0, View.MeasureSpec.UNSPECIFIED),
        )
        return strip.measuredHeight
    }

    private fun lerp(a: Int, b: Int, t: Float) = (a + (b - a) * t).toInt()

    /** A status or error bar is up: the dock keeps its glass under it while folded. */
    private fun barsUp() = binding.chatErrorContainer.visibility == View.VISIBLE ||
        binding.chatStatusContainer.visibility == View.VISIBLE

    /** One frame of the fold: the strip closes and fades, the field shrinks, the mini buttons swell in, the glass thins. */
    private fun setFoldProgress(t: Float) {
        foldProgress = t
        if (rowBase <= 0) rowBase = row.layoutParams.height.takeIf { it > 0 } ?: row.height
        val rlp = row.layoutParams
        val want = lerp(rowBase, miniRowPx, t)
        if (rlp.height != want) {
            rlp.height = want
            row.layoutParams = rlp
        }
        val strip = binding.chatToolStrip
        val lp = strip.layoutParams
        lp.height = lerp(stripFullPx, 0, t)
        strip.layoutParams = lp
        // Fades out ahead of closing, comes back in after it has opened up.
        strip.alpha = (1f - t * 1.6f).coerceIn(0f, 1f)
        strip.translationY = stripFullPx * 0.25f * t

        val field = binding.chatInputContainer
        val out = (t / 0.55f).coerceIn(0f, 1f)
        field.alpha = 1f - out
        field.scaleX = 1f - 0.08f * out
        field.scaleY = 1f - 0.08f * out
        field.visibility = if (t >= 0.999f) View.INVISIBLE else View.VISIBLE

        mini.reveal(((t - 0.35f) / 0.65f).coerceIn(0f, 1f))

        binding.chatInputRoot.glass.presence = if (barsUp()) 1f else 1f - t
    }

    private fun finishFold(minimal: Boolean) {
        val strip = binding.chatToolStrip
        if (minimal) {
            strip.visibility = View.GONE
        } else {
            val lp = strip.layoutParams
            lp.height = stripBaseHeight
            strip.layoutParams = lp
            strip.alpha = 1f
            strip.translationY = 0f
            strip.visibility = View.VISIBLE
            if (rowBase > 0) {
                val rlp = row.layoutParams
                rlp.height = rowBase
                row.layoutParams = rlp
            }
            val field = binding.chatInputContainer
            field.alpha = 1f
            field.scaleX = 1f
            field.scaleY = 1f
            field.visibility = View.VISIBLE
            mini.closeRow()
            mini.reveal(0f)
            binding.chatInputRoot.glass.presence = 1f
        }
    }

    private fun animateFold(minimal: Boolean) {
        val strip = binding.chatToolStrip
        foldAnim?.cancel()
        val from = foldProgress
        // The strip's full height: as it stands when folding from full, measured when it comes back.
        if (minimal && from == 0f && strip.visibility == View.VISIBLE && strip.height > 0) {
            stripFullPx = strip.height
        } else if (!minimal && strip.visibility != View.VISIBLE || stripFullPx == 0) {
            stripFullPx = measureStrip()
        }
        if (minimal) mini.refresh()
        setFoldProgress(from)
        strip.visibility = View.VISIBLE
        val to = if (minimal) 1f else 0f
        foldAnim = android.animation.ValueAnimator.ofFloat(from, to).apply {
            duration = ((if (minimal) 420L else 320L) * kotlin.math.abs(to - from)).toLong().coerceAtLeast(1L)
            interpolator = androidx.interpolator.view.animation.FastOutSlowInInterpolator()
            addUpdateListener { setFoldProgress(it.animatedValue as Float) }
            addListener(object : android.animation.AnimatorListenerAdapter() {
                private var cancelled = false
                override fun onAnimationCancel(animation: android.animation.Animator) { cancelled = true }
                override fun onAnimationEnd(animation: android.animation.Animator) {
                    if (!cancelled) finishFold(minimal)
                }
            })
            start()
        }
    }

    /** Folded only for someone who can write here (signed in, not banned). */
    private fun canFold(): Boolean =
        binding.chatLoginOverlay.visibility != View.VISIBLE &&
            binding.chatBannedOverlay.visibility != View.VISIBLE

    /** Open: delays the fold. Folded: stays folded (its buttons handle their own taps). */
    fun onTouchDown(rawX: Int, rawY: Int) {
        if (folded) return
        poke()
    }

    /** The pen: opens the dock and puts the cursor in the field, keyboard up. */
    fun write() {
        poke()
        val input = binding.chatInput
        input.requestFocus()
        val imm = input.context.getSystemService(android.content.Context.INPUT_METHOD_SERVICE)
            as android.view.inputmethod.InputMethodManager
        input.post { imm.showSoftInput(input, android.view.inputmethod.InputMethodManager.SHOW_IMPLICIT) }
    }

    private fun fold() {
        if (!autoFold || folded) return
        // Not on screen yet (the chat still opening): wait, the user hasn't seen it full.
        if (!binding.chatInputRoot.isShown || binding.chatInputRoot.height == 0) {
            scheduleFold(FIRST_FOLD_AFTER_MS)
            return
        }
        if (overlay || hidden || !canHide() || !canFold()) {
            poke()
            return
        }
        folded = true
        animateFold(true)
    }

    private fun unfold() {
        if (!folded) return
        folded = false
        animateFold(false)
    }

    private companion object {
        const val FOLD_AFTER_MS = 6000L
        const val FIRST_FOLD_AFTER_MS = 10_000L
    }

    private fun setHidden(hide: Boolean) {
        if (hide == hidden) return
        if (hide && !canHide()) return
        hidden = hide
        val dock = binding.chatInputRoot
        val shift = if (hide) dock.height.toFloat() else 0f
        dock.animate().cancel()
        dock.animate()
            .translationY(shift)
            .alpha(if (hide) 0f else 1f)
            .setDuration(if (hide) 200L else 240L)
            .setInterpolator(DecelerateInterpolator(1.6f))
            .start()
        // The buttons over the chat (jump to newest, combos) follow the dock down and back.
        floating.forEach { v ->
            v.animate().cancel()
            v.animate()
                .translationY(shift)
                .setDuration(if (hide) 200L else 240L)
                .setInterpolator(DecelerateInterpolator(1.6f))
                .start()
        }
    }

    fun install() {
        val list = { listOf<View>(binding.chatListContainer) }
        binding.chatInputRoot.glass.sources = list
        binding.pinnedBlurView.glass.sources = list
        // The panels opened over the chat's top are glass on the same list.
        binding.infoPanel.glass.sources = list
        binding.actionBar.glass.sources = list
        binding.pinnedGiftsBlur.glass.sources = list
        binding.pollGlass.glass.sources = list
        binding.predictionGlass.glass.sources = list
        // The emote panel and command list open inside the dock: its glass shows through them.
        binding.emotePickerLayout.root.background = null
        binding.commandSuggestionsRecycler.background = null
        floating.forEach { v ->
            (v.layoutParams as? ViewGroup.MarginLayoutParams)?.let { baseMargins[v] = it.bottomMargin }
        }
        binding.chatInputRoot.viewTreeObserver.addOnGlobalLayoutListener(onLayout)
        binding.chatRecyclerView.addOnScrollListener(scrollHide)
        sync()
    }

    /** Theatre mode (chat over the video): no glass, the list stops above the input. */
    fun setOverlayMode(on: Boolean) {
        if (overlay == on) return
        if (on) unfold()
        // Theatre mode moves the input itself; start it from its resting place.
        show(animate = false)
        overlay = on
        binding.chatInputRoot.glass.active = !on
        // Over the video (a SurfaceView, nothing to blur) the bars get plain dark backgrounds.
        binding.infoPanel.glass.active = !on
        binding.actionBar.glass.active = !on
        binding.pinnedGiftsBlur.glass.active = !on
        if (on) {
            binding.actionBar.setBackgroundResource(R.drawable.bg_player_bar)
            binding.pinnedGiftsBlur.setBackgroundResource(R.color.glass_strip)
            binding.emotePickerLayout.root.setBackgroundColor(0xFF121212.toInt())
            binding.commandSuggestionsRecycler.setBackgroundColor(0xE6141519.toInt())
        } else {
            binding.infoPanel.background = null
            binding.actionBar.background = null
            binding.pinnedGiftsBlur.background = null
            binding.emotePickerLayout.root.background = null
            binding.commandSuggestionsRecycler.background = null
        }
        val lp = binding.chatListContainer.layoutParams as ConstraintLayout.LayoutParams
        if (on) {
            lp.bottomToBottom = ConstraintLayout.LayoutParams.UNSET
            lp.bottomToTop = R.id.chatInputRoot
        } else {
            lp.bottomToTop = ConstraintLayout.LayoutParams.UNSET
            lp.bottomToBottom = ConstraintLayout.LayoutParams.PARENT_ID
        }
        binding.chatListContainer.layoutParams = lp
        applied = -1
        sync()
    }

    /** Room for the panels over the chat's top: the pinned strips start below them while the list
     *  still reaches the top, so older messages scroll beneath their glass. */
    fun setTopInset(px: Int) {
        val v = px.coerceAtLeast(0)
        val c = binding.chatContainer
        if (c.paddingTop != 0) c.setPadding(c.paddingLeft, 0, c.paddingRight, c.paddingBottom)
        if (v == topInset) return
        topInset = v
        val sp = binding.chatTopInset
        (sp.layoutParams as? ViewGroup.MarginLayoutParams)?.let {
            it.topMargin = v
            sp.layoutParams = it
        }
        val rv = binding.chatRecyclerView
        rv.setPadding(rv.paddingLeft, listTop + v, rv.paddingRight, rv.paddingBottom)
    }

    /** Cheap when nothing changed: runs on every layout of the window. */
    private fun sync() {
        val dock = binding.chatInputRoot
        val h = when {
            overlay || dock.visibility != View.VISIBLE -> 0
            else -> dock.height
        }
        if (h == applied) return
        applied = h

        val rv = binding.chatRecyclerView
        val atEnd = !rv.canScrollVertically(1)
        val bottom = extraBottom + h
        if (rv.paddingBottom != bottom) {
            rv.setPadding(rv.paddingLeft, rv.paddingTop, rv.paddingRight, bottom)
            // Following the newest messages: keep following them above the taller/shorter dock.
            if (atEnd) {
                rv.post {
                    val n = rv.adapter?.itemCount ?: 0
                    if (n > 0) rv.scrollToPosition(n - 1)
                }
            }
        }
        floating.forEach { v ->
            val lp = v.layoutParams as? ViewGroup.MarginLayoutParams ?: return@forEach
            val want = (baseMargins[v] ?: 0) + h
            if (lp.bottomMargin != want) {
                lp.bottomMargin = want
                v.layoutParams = lp
            }
        }
    }
}
