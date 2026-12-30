package dev.xacnio.kciktv.mobile.ui.collectibles

import android.util.Log
import android.view.View
import android.widget.ImageButton
import androidx.lifecycle.LifecycleCoroutineScope
import androidx.recyclerview.widget.GridLayoutManager
import androidx.recyclerview.widget.RecyclerView
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.databinding.ActivityMobilePlayerBinding
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.shared.data.model.CollectibleCard
import dev.xacnio.kciktv.shared.data.prefs.AppPreferences
import dev.xacnio.kciktv.shared.data.repository.ChannelRepository
import kotlinx.coroutines.launch
import java.util.Locale

class CollectiblesManager(
    private val activity: MobilePlayerActivity,
    private val binding: ActivityMobilePlayerBinding,
    private val prefs: AppPreferences,
    private val repository: ChannelRepository,
    private val lifecycleScope: LifecycleCoroutineScope
) {
    private companion object {
        const val TAG = "CollectiblesManager"

        // Rarest first, matching how Kick orders its own inventory.
        val RARITY_ORDER = listOf("mythic", "legendary", "epic", "rare", "uncommon", "common")
    }

    enum class SortMode { RARITY, TYPE, UNLOCKED }

    var isVisible = false
        private set

    private var isSetup = false
    private var sortMode = SortMode.RARITY
    private var ownedOnly = false
    private var cards: List<CollectibleCard> = emptyList()
    private var adapter: CollectiblesAdapter? = null
    private var screenBefore: MobilePlayerActivity.AppScreen = MobilePlayerActivity.AppScreen.HOME
    private var headerVisibilityBefore = View.VISIBLE

    private val container get() = binding.collectiblesContainer

    fun show() {
        if (!isSetup) setup()

        // This page overlays the previous screen, so remember what to hand control back to.
        if (!isVisible) {
            screenBefore = activity.currentScreen
            headerVisibilityBefore = binding.mobileHeader.visibility
        }

        // The global header (elevation 30dp) would sit above this page, which has its own header.
        binding.mobileHeader.visibility = View.GONE
        container.root.visibility = View.VISIBLE
        isVisible = true
        activity.setCurrentScreen(MobilePlayerActivity.AppScreen.COLLECTIBLES)

        if (cards.isEmpty()) load() else applyData()
    }

    fun close() {
        if (!isVisible) return
        container.root.visibility = View.GONE
        isVisible = false
        binding.mobileHeader.visibility = headerVisibilityBefore
        activity.setCurrentScreen(screenBefore)
    }

    /** Doesn't restore the previous screen or the header; the caller navigates itself. */
    fun hide() {
        if (!isVisible) return
        container.root.visibility = View.GONE
        isVisible = false
    }

    private fun setup() {
        val recyclerView = container.root.findViewById<RecyclerView>(R.id.collectiblesRecyclerView)

        val collectiblesAdapter = CollectiblesAdapter(
            onSortClick = { anchor -> showSortMenu(anchor) },
            onCardClick = { card -> showCardZoom(card) },
            onFilter = { owned ->
                ownedOnly = owned
                applyData()
            },
            rarityName = { r -> activity.getString(rarityNameRes(r.lowercase(Locale.US))) }
        )
        adapter = collectiblesAdapter
        recyclerView.adapter = collectiblesAdapter

        val spanCount = activity.resources.getInteger(R.integer.collectibles_span_count)
        val layoutManager = GridLayoutManager(activity, spanCount)
        layoutManager.spanSizeLookup = object : GridLayoutManager.SpanSizeLookup() {
            override fun getSpanSize(position: Int): Int =
                if (collectiblesAdapter.isFullSpan(position)) spanCount else 1
        }
        recyclerView.layoutManager = layoutManager

        container.root.findViewById<ImageButton>(R.id.btnCollectiblesBack).setOnClickListener { close() }
        container.root.findViewById<ImageButton>(R.id.btnCollectiblesClose).setOnClickListener { close() }

        isSetup = true
    }

    private fun load() {
        val token = prefs.authToken ?: return
        val shimmer = container.collectiblesShimmer.root
        val error = container.root.findViewById<View>(R.id.collectiblesError)
        val recyclerView = container.root.findViewById<View>(R.id.collectiblesRecyclerView)

        shimmer.visibility = View.VISIBLE
        error.visibility = View.GONE
        recyclerView.visibility = View.GONE

        lifecycleScope.launch {
            val result = repository.getCollectibles(token)
            if (!isVisible) return@launch
            shimmer.visibility = View.GONE

            result.onSuccess { loaded ->
                cards = loaded
                recyclerView.visibility = View.VISIBLE
                applyData()
            }.onFailure {
                Log.e(TAG, "Failed to load collectibles", it)
                error.visibility = View.VISIBLE
            }
        }
    }

    private fun applyData() {
        val items = mutableListOf<CollectiblesAdapter.Item>()
        items.add(
            CollectiblesAdapter.Item.Inventory(
                unlocked = cards.count { it.owned },
                total = cards.size,
                sortLabel = activity.getString(sortLabelRes(sortMode)),
                ownedOnly = ownedOnly
            )
        )

        groupCards().forEach { (title, groupCards) ->
            val tint = if (sortMode == SortMode.RARITY) {
                groupCards.firstOrNull()?.rarity?.let { RarityColors.of(it) }
            } else null
            items.add(
                CollectiblesAdapter.Item.Section(
                    title = title,
                    unlocked = groupCards.count { it.owned },
                    total = groupCards.size,
                    tint = tint
                )
            )
            groupCards.forEach { items.add(CollectiblesAdapter.Item.Card(it)) }
        }

        adapter?.submit(items)
    }

    /** Unknown rarities rank last. */
    private fun rarityRank(card: CollectibleCard): Int {
        val index = RARITY_ORDER.indexOf(card.rarity?.lowercase(Locale.US))
        return if (index >= 0) index else RARITY_ORDER.size
    }

    /** Owned cards first, rarest first within each half. */
    private fun sortedForDisplay(group: List<CollectibleCard>): List<CollectibleCard> =
        group.sortedWith(
            compareByDescending<CollectibleCard> { it.owned }.thenBy { rarityRank(it) }
        )

    private fun groupCards(): List<Pair<String, List<CollectibleCard>>> {
        val cards = if (ownedOnly) this.cards.filter { it.owned } else this.cards
        return when (sortMode) {
        SortMode.RARITY -> RARITY_ORDER.mapNotNull { rarity ->
            val group = cards.filter { it.rarity?.lowercase(Locale.US) == rarity }
            if (group.isEmpty()) null else activity.getString(rarityNameRes(rarity)) to sortedForDisplay(group)
        }
        SortMode.TYPE -> listOf("emote", "badge").mapNotNull { type ->
            val group = cards.filter { it.type?.lowercase(Locale.US) == type }
            if (group.isEmpty()) null else activity.getString(typeNameRes(type)) to sortedForDisplay(group)
        }
        SortMode.UNLOCKED -> listOf(true, false).mapNotNull { owned ->
            val group = cards.filter { it.owned == owned }
            if (group.isEmpty()) null else {
                val title = activity.getString(
                    if (owned) R.string.collectibles_group_unlocked else R.string.collectibles_group_locked
                )
                title to sortedForDisplay(group)
            }
        }
        }
    }

    private fun showSortMenu(anchor: View) {
        val popup = android.widget.PopupMenu(activity, anchor)
        SortMode.entries.forEachIndexed { index, mode ->
            popup.menu.add(0, index, index, activity.getString(sortLabelRes(mode)))
        }
        popup.setOnMenuItemClickListener { menuItem ->
            val selected = SortMode.entries[menuItem.itemId]
            if (selected != sortMode) {
                sortMode = selected
                applyData()
            }
            true
        }
        popup.show()
    }

    private fun showCardZoom(card: CollectibleCard) {
        val url = card.cardUrl ?: return
        activity.dailyRewardManager.showCardZoom(url)
    }

    private fun sortLabelRes(mode: SortMode): Int = when (mode) {
        SortMode.RARITY -> R.string.collectibles_sort_rarity
        SortMode.TYPE -> R.string.collectibles_sort_type
        SortMode.UNLOCKED -> R.string.collectibles_sort_unlocked
    }

    private fun typeNameRes(type: String): Int = when (type) {
        "badge" -> R.string.collectibles_type_badge
        else -> R.string.collectibles_type_emote
    }

    private fun rarityNameRes(rarity: String): Int = when (rarity) {
        "common" -> R.string.rarity_common
        "uncommon" -> R.string.rarity_uncommon
        "rare" -> R.string.rarity_rare
        "epic" -> R.string.rarity_epic
        "legendary" -> R.string.rarity_legendary
        "mythic" -> R.string.rarity_mythic
        else -> R.string.rarity_common
    }
}
