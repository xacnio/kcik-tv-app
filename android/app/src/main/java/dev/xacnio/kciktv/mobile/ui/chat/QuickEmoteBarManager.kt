package dev.xacnio.kciktv.mobile.ui.chat

import android.os.Handler
import android.view.View
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.shared.data.model.Emote
import dev.xacnio.kciktv.shared.data.model.EmoteCategory
import dev.xacnio.kciktv.shared.data.prefs.AppPreferences
import dev.xacnio.kciktv.databinding.ActivityMobilePlayerBinding
import dev.xacnio.kciktv.shared.ui.adapter.QuickEmoteAdapter
import dev.xacnio.kciktv.shared.util.VibrationUtils

class QuickEmoteBarManager(
    private val activity: MobilePlayerActivity,
    private val binding: ActivityMobilePlayerBinding,
    private val prefs: AppPreferences,
    private val mainHandler: Handler
) {
    companion object {
        /** Recent emote ids kept in prefs; also caps the emote panel's recents tab. */
        const val MAX_STORED_RECENTS = 60

        /** Recents that lead the quick bar before the rest of the emotes. */
        private const val QUICK_BAR_RECENTS = 15

        // Caps the bar's open time — every entry is a live decode the reveal waits on.
        private const val QUICK_BAR_MAX = 20
    }

    private lateinit var quickEmoteAdapter: QuickEmoteAdapter
    private var isInitialized = false
    private var revealRunnable: Runnable? = null
    
    var onEmoteSend: ((String) -> Unit)? = null
    var onEmoteAppend: ((Emote) -> Unit)? = null
    /** Fires when the bar's emotes change; the folded dock's button follows. */
    var onEmotesChanged: (() -> Unit)? = null

    /** The bar's emotes, most used first (empty until they are loaded). */
    fun shownEmotes(): List<Emote> = if (isInitialized) quickEmoteAdapter.shown else emptyList()

    fun sendQuick(emote: Emote) {
        onEmoteSend?.invoke("[emote:${emote.id}:${emote.name}]")
        VibrationUtils.lightTick(activity)
        addRecentEmote(emote)
    }
    
    private val currentChannelId: Long?
        get() = activity.currentChannel?.id?.toLongOrNull()
    
    private val isSubscribedToCurrentChannel: Boolean
        get() = activity.chatStateManager.isSubscribedToCurrentChannel
    
    private val emoteCategories: List<EmoteCategory>
        get() = activity.emotePanelManager.emoteCategories
    
    private val isEmotePanelVisible: Boolean
        get() = binding.emotePanelContainer.visibility == View.VISIBLE
    
    private val isKeyboardVisible: Boolean
        get() = ViewCompat.getRootWindowInsets(binding.root)
            ?.isVisible(WindowInsetsCompat.Type.ime()) == true
    
    fun setupQuickEmoteBar() {
        quickEmoteAdapter = QuickEmoteAdapter { emote ->
            // Focus alone isn't enough: the keyboard must actually be visible.
            if ((binding.chatInput.isFocused && isKeyboardVisible) || isEmotePanelVisible) {
                onEmoteAppend?.invoke(emote)
            } else {
                onEmoteSend?.invoke("[emote:${emote.id}:${emote.name}]")
                VibrationUtils.lightTick(activity)
            }
            addRecentEmote(emote)
        }
        
        quickEmoteAdapter.setSubscriptionStatus(isSubscribedToCurrentChannel)
        quickEmoteAdapter.setCurrentChannelId(currentChannelId)
        
        binding.quickEmoteRecyclerView.adapter = quickEmoteAdapter
        // The first emote's inset is an item offset, not list padding: padding would put the left fade
        // 6dp in from the edge, with unfaded emotes showing past it while scrolled.
        if (binding.quickEmoteRecyclerView.itemDecorationCount == 0) {
            val inset = (6 * activity.resources.displayMetrics.density).toInt()
            binding.quickEmoteRecyclerView.addItemDecoration(object : androidx.recyclerview.widget.RecyclerView.ItemDecoration() {
                override fun getItemOffsets(out: android.graphics.Rect, view: View, parent: androidx.recyclerview.widget.RecyclerView, state: androidx.recyclerview.widget.RecyclerView.State) {
                    if (parent.getChildAdapterPosition(view) == 0) out.left = inset
                }
            })
        }
        isInitialized = true

        // Shows the bar if emotes are loaded, otherwise the shimmer instead of a black gap.
        updateQuickEmoteBar()
    }

    fun updateQuickEmoteBar(showShimmer: Boolean = true) {
        if (!prefs.isLoggedIn) {
            binding.quickEmoteBarContainer.visibility = View.GONE
            return
        }

        binding.quickEmoteBarContainer.visibility = View.VISIBLE

        if (!isInitialized) {
            binding.quickEmoteRecyclerView.visibility = View.GONE
            binding.quickEmoteShimmer.root.visibility = View.GONE
            return
        }

        if (emoteCategories.isEmpty()) {
            binding.quickEmoteRecyclerView.visibility = View.GONE
            binding.quickEmoteShimmer.root.visibility = View.VISIBLE
            return
        }

        val channelId = currentChannelId

        val allUsableEmotes = emoteCategories.flatMap { category ->
            category.emotes.filter { emote ->
                if (!emote.subscribersOnly) return@filter true

                // Current channel's sub emotes need a sub; other channels' sub emotes came from the API,
                // so the user is subbed there.
                val emoteChannelId = emote.channelId
                if (emoteChannelId != null && channelId != null && emoteChannelId == channelId) {
                    isSubscribedToCurrentChannel
                } else {
                    true
                }
            }
        }

        if (allUsableEmotes.isEmpty()) {
            binding.quickEmoteRecyclerView.visibility = View.GONE
            binding.quickEmoteShimmer.root.visibility = View.GONE
            return
        }

        val channelRecent = if (channelId != null) prefs.getChannelRecentEmoteIds(channelId) else null
        val globalRecent = prefs.recentEmoteIds
        val effectiveRecent = channelRecent ?: globalRecent

        val recentIds = effectiveRecent?.split(",")?.mapNotNull { it.toLongOrNull() } ?: emptyList()
        val recentEmotes = recentIds.mapNotNull { id ->
            allUsableEmotes.find { it.id == id }
        }.take(QUICK_BAR_RECENTS)

        val finalEmotes = (recentEmotes + allUsableEmotes).distinctBy { it.id }.take(QUICK_BAR_MAX)

        // Already on screen: swap the list in place; re-showing the shimmer on every refresh
        // (cache, network, subscription check) makes the bar feel slow.
        val alreadyShown = binding.quickEmoteRecyclerView.visibility == View.VISIBLE && quickEmoteAdapter.itemCount > 0
        if (alreadyShown) {
            revealRunnable?.let { mainHandler.removeCallbacks(it) }
            revealRunnable = null
            binding.quickEmoteShimmer.root.visibility = View.GONE
            quickEmoteAdapter.onFirstImageReady = null
            if (!quickEmoteAdapter.sameIds(finalEmotes)) {
                quickEmoteAdapter.setEmotes(finalEmotes)
                onEmotesChanged?.invoke()
            }
            if (!showShimmer) binding.quickEmoteRecyclerView.scrollToPosition(0)
            return
        }
        // Same list already loading behind the shimmer: let that reveal finish.
        if (showShimmer && revealRunnable != null && quickEmoteAdapter.sameIds(finalEmotes)) return

        // Keep the shimmer until the first images decode, with a 600ms failsafe for slow or failed loads.
        if (showShimmer) {
            binding.quickEmoteRecyclerView.visibility = View.INVISIBLE
            binding.quickEmoteShimmer.root.visibility = View.VISIBLE

            revealRunnable?.let { mainHandler.removeCallbacks(it) }

            val runnable = Runnable {
                binding.quickEmoteShimmer.root.visibility = View.GONE
                binding.quickEmoteRecyclerView.visibility = View.VISIBLE
                revealRunnable = null
            }
            revealRunnable = runnable

            mainHandler.postDelayed(runnable, 600L)

            quickEmoteAdapter.onFirstImageReady = {
                // Each slot keeps its own placeholder until its image lands, so no minimum shimmer time.
                val delay = 0L
                
                revealRunnable?.let { mainHandler.removeCallbacks(it) }
                
                val revealAction = Runnable {
                    binding.quickEmoteShimmer.root.visibility = View.GONE
                    binding.quickEmoteRecyclerView.visibility = View.VISIBLE
                    revealRunnable = null
                }
                revealRunnable = revealAction
                if (delay > 0) {
                    mainHandler.postDelayed(revealAction, delay)
                } else {
                    revealAction.run()
                }
            }
        } else {
            quickEmoteAdapter.onFirstImageReady = null
        }
        quickEmoteAdapter.setEmotes(finalEmotes)
        onEmotesChanged?.invoke()

        if (!showShimmer) {
            binding.quickEmoteRecyclerView.scrollToPosition(0)
        }
    }

    fun addRecentEmote(emote: Emote) {
        val channelId = currentChannelId
        
        val channelRecent = if (channelId != null) prefs.getChannelRecentEmoteIds(channelId) else null
        val globalRecent = prefs.recentEmoteIds
        
        // Channel list if it exists, else the global list.
        val effectiveRecent = channelRecent ?: globalRecent
        val currentIds = effectiveRecent?.split(",")?.toMutableList() ?: mutableListOf()
        
        val idStr = emote.id.toString()
        
        currentIds.remove(idStr)
        currentIds.add(0, idStr)
        
        val newRecent = currentIds.take(MAX_STORED_RECENTS).joinToString(",")
        
        prefs.recentEmoteIds = newRecent
        
        if (channelId != null) {
            prefs.setChannelRecentEmoteIds(channelId, newRecent)
        }
        
        // Delayed so the click animation can finish.
        mainHandler.postDelayed({
            updateQuickEmoteBar(showShimmer = false)
        }, 250)

        // Both the bar and the emote panel route clicks here.
        activity.emotePanelManager.refreshRecents()
    }
    
    fun updateSubscriptionStatus(isSubscribed: Boolean) {
        if (isInitialized) {
            quickEmoteAdapter.setSubscriptionStatus(isSubscribed)
        }
    }
    
    fun updateCurrentChannelId(channelId: Long?) {
        if (isInitialized) {
            quickEmoteAdapter.setCurrentChannelId(channelId)
        }
    }
    
    fun isBarInitialized(): Boolean = isInitialized
}
