package dev.xacnio.kciktv.mobile.ui.rewards

import android.graphics.Color
import android.graphics.drawable.GradientDrawable
import android.util.Log
import android.view.LayoutInflater
import android.view.View
import android.view.ViewGroup
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.TextView
import androidx.lifecycle.LifecycleCoroutineScope
import androidx.recyclerview.widget.GridLayoutManager
import androidx.recyclerview.widget.RecyclerView
import com.bumptech.glide.Glide
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.databinding.ActivityMobilePlayerBinding
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.mobile.ui.collectibles.RarityColors
import dev.xacnio.kciktv.shared.data.model.DailyChallenge
import dev.xacnio.kciktv.shared.data.model.InventoryReward
import dev.xacnio.kciktv.shared.data.prefs.AppPreferences
import dev.xacnio.kciktv.shared.data.repository.ChannelRepository
import dev.xacnio.kciktv.shared.util.CardImageUrl
import kotlinx.coroutines.async
import kotlinx.coroutines.launch
import java.text.SimpleDateFormat
import java.util.Locale
import java.util.TimeZone

class RewardsHubManager(
    private val activity: MobilePlayerActivity,
    private val binding: ActivityMobilePlayerBinding,
    private val prefs: AppPreferences,
    private val repository: ChannelRepository,
    private val lifecycleScope: LifecycleCoroutineScope
) {
    private companion object {
        const val TAG = "RewardsHub"
        const val RECENT_COUNT = 10
        const val FRESH_MS = 5 * 60_000L
    }

    private enum class Tab { OVERVIEW, INVENTORY }

    var isVisible = false
        private set

    private var isSetup = false
    private var tab = Tab.OVERVIEW
    private var challenges: List<DailyChallenge> = emptyList()
    private var inventory: List<InventoryReward>? = null
    private var inventoryFailed = false
    private var loadedAt = 0L
    private var loading = false
    private var screenBefore = MobilePlayerActivity.AppScreen.HOME
    private var headerVisibilityBefore = View.VISIBLE
    private val inventoryAdapter = InventoryAdapter()

    private val root get() = binding.rewardsHubContainer.root
    private fun <T : View> find(id: Int): T = root.findViewById(id)
    private fun dp(v: Int): Int = (v * activity.resources.displayMetrics.density).toInt()

    fun show() {
        if (!isSetup) setup()
        if (!isVisible) {
            screenBefore = activity.currentScreen
            headerVisibilityBefore = binding.mobileHeader.visibility
        }
        binding.mobileHeader.visibility = View.GONE
        root.visibility = View.VISIBLE
        isVisible = true
        activity.setCurrentScreen(MobilePlayerActivity.AppScreen.REWARDS_HUB)
        showTab(tab)
        render()
        if (System.currentTimeMillis() - loadedAt > FRESH_MS) load()
    }

    fun close() {
        if (!isVisible) return
        root.visibility = View.GONE
        isVisible = false
        binding.mobileHeader.visibility = headerVisibilityBefore
        activity.setCurrentScreen(screenBefore)
    }

    /** Doesn't restore the previous screen; the caller navigates. */
    fun hide() {
        if (!isVisible) return
        root.visibility = View.GONE
        isVisible = false
    }

    private fun setup() {
        find<View>(R.id.rewardsHubBack).setOnClickListener { close() }
        find<View>(R.id.rewardsHubRefresh).setOnClickListener { load() }

        val icon = dp(16)
        listOf(R.id.hubTabOverview, R.id.hubTabInventory, R.id.hubTabDrops, R.id.hubTabCollection).forEach { id ->
            val chip = find<TextView>(id)
            chip.compoundDrawablesRelative[0]?.let { d ->
                d.setBounds(0, 0, icon, icon)
                chip.setCompoundDrawablesRelative(d, null, null, null)
            }
        }
        find<View>(R.id.hubTabOverview).setOnClickListener { showTab(Tab.OVERVIEW) }
        find<View>(R.id.hubTabInventory).setOnClickListener { showTab(Tab.INVENTORY) }
        find<View>(R.id.hubTabDrops).setOnClickListener { activity.showDropsScreen() }
        find<View>(R.id.hubTabCollection).setOnClickListener { activity.showCollectiblesScreen() }
        find<View>(R.id.hubSeeAll).setOnClickListener { showTab(Tab.INVENTORY) }

        val grid = find<RecyclerView>(R.id.rewardsHubInventory)
        grid.layoutManager = GridLayoutManager(activity, activity.resources.getInteger(R.integer.collectibles_span_count))
        grid.adapter = inventoryAdapter
        isSetup = true
    }

    private fun showTab(next: Tab) {
        tab = next
        find<View>(R.id.hubTabOverview).isSelected = next == Tab.OVERVIEW
        find<View>(R.id.hubTabInventory).isSelected = next == Tab.INVENTORY
        find<View>(R.id.rewardsHubOverview).visibility = if (next == Tab.OVERVIEW) View.VISIBLE else View.GONE
        renderInventory()
    }

    private fun load() {
        val token = prefs.authToken ?: return
        if (loading) return
        loading = true
        val refresh = find<View>(R.id.rewardsHubRefresh)
        refresh.animate().rotationBy(360f).setDuration(700).start()
        if (challenges.isEmpty() && inventory == null) find<View>(R.id.rewardsHubLoading).visibility = View.VISIBLE

        lifecycleScope.launch {
            val level = async { repository.getUserLevel(token) }
            val cases = async { repository.getChallenges(token) }
            val won = async { repository.getRewardInventory(token) }
            val userId = prefs.userId
            val streak = if (userId > 0) async { repository.getUserStreak(token, userId) } else null

            level.await().onSuccess { activity.cachedUserLevel = it }
            streak?.await()?.onSuccess { activity.cachedStreakDays = it }
            cases.await().onSuccess { challenges = it }.onFailure { Log.w(TAG, "cases: ${it.message}") }
            won.await().onSuccess {
                inventory = it
                inventoryFailed = false
            }.onFailure {
                Log.w(TAG, "inventory: ${it.message}")
                if (inventory == null) inventoryFailed = true
            }
            loading = false
            loadedAt = System.currentTimeMillis()
            find<View>(R.id.rewardsHubLoading).visibility = View.GONE
            if (isVisible) render()
        }
    }

    private fun render() {
        renderLevel()
        renderCases()
        renderRecent()
        renderInventory()
    }

    private fun renderLevel() {
        val data = activity.cachedUserLevel
        val card = find<View>(R.id.hubLevelCard)
        if (data == null) {
            card.visibility = View.GONE
        } else {
            card.visibility = View.VISIBLE
            find<TextView>(R.id.hubLevelText).text = activity.getString(R.string.level_format, data.level)
            find<TextView>(R.id.hubLevelXp).text =
                activity.getString(R.string.xp_progress_format, data.progressXp, data.progressXp + data.xpToNextLevel)
            find<ProgressBar>(R.id.hubLevelProgress).progress = data.progressPercent
            find<TextView>(R.id.hubLevelNext).text =
                activity.getString(R.string.level_towards_next_format, data.progressPercent, data.level + 1)
            val badge = find<ImageView>(R.id.hubLevelBadge)
            val url = data.badge?.imageUrl
            if (!url.isNullOrEmpty()) {
                badge.imageTintList = null
                Glide.with(badge).load(url).into(badge)
            }
        }
        val streak = find<TextView>(R.id.hubStreakPill)
        val days = activity.cachedStreakDays
        if (days != null && days > 0) {
            streak.text = activity.getString(R.string.streak_days, days)
            streak.compoundDrawablesRelative[0]?.let { d ->
                d.setBounds(0, 0, dp(15), dp(15))
                streak.setCompoundDrawablesRelative(d, null, null, null)
            }
            streak.visibility = View.VISIBLE
        } else {
            streak.visibility = View.GONE
        }
    }

    private fun caseTitle(c: DailyChallenge): String = dev.xacnio.kciktv.mobile.ui.reward.RewardText.caseTitle(activity, c)

    private fun renderCases() {
        val box = find<LinearLayout>(R.id.hubCasesContainer)
        box.removeAllViews()
        find<View>(R.id.hubCasesState).visibility =
            if (challenges.isEmpty() && loadedAt > 0) View.VISIBLE else View.GONE
        val inflater = LayoutInflater.from(activity)
        challenges.forEach { c -> box.addView(caseCard(inflater, box, c)) }
    }

    private fun caseCard(inflater: LayoutInflater, parent: ViewGroup, c: DailyChallenge): View {
        val v = inflater.inflate(R.layout.item_hub_case, parent, false)
        val threshold = c.condition.threshold.coerceAtLeast(1)
        val done = c.condition.progress.coerceIn(0, threshold)

        v.findViewById<TextView>(R.id.hubCaseName).text = caseTitle(c)
        v.findViewById<ImageView>(R.id.hubCaseIcon).setImageResource(
            if (c.recurrence == "weekly") R.drawable.ic_clock else R.drawable.ic_daily_reward
        )
        v.findViewById<View>(R.id.hubCaseFeatured).visibility = if (c.featured) View.VISIBLE else View.GONE

        // Shown once claimed; until then the watch time is what matters.
        val reset = v.findViewById<TextView>(R.id.hubCaseReset)
        val left = secondsUntil(c.window.endsAt)
        if (left != null && left > 0 && (c.isClaimed || c.recurrence != "daily")) {
            reset.text = activity.getString(R.string.rewards_resets_in, span(left))
            sizeStartIcon(reset, 12)
            reset.visibility = View.VISIBLE
        }

        val status = v.findViewById<TextView>(R.id.hubCaseStatus)
        val progress = v.findViewById<ProgressBar>(R.id.hubCaseProgress)
        val claim = v.findViewById<View>(R.id.hubCaseClaim)
        val footer = v.findViewById<TextView>(R.id.hubCaseFooter)
        val winner = c.winner
        when {
            winner != null -> {
                v.findViewById<View>(R.id.hubCaseWinner).visibility = View.VISIBLE
                val wonCard = dev.xacnio.kciktv.mobile.ui.reward.RewardText.wonCard(c)
                val rarity = if (wonCard) winner.rarity.orEmpty() else ""
                val tint = RarityColors.of(rarity)
                val card = v.findViewById<ImageView>(R.id.hubCaseWinnerCard)
                card.background = GradientDrawable().apply {
                    cornerRadius = dp(8).toFloat()
                    setColor(0x40000000)
                    setStroke(dp(2), (tint and 0x00FFFFFF) or (0xB3 shl 24))
                }
                winner.cardUrl?.let { Glide.with(card).load(CardImageUrl.sized(it, 160)).into(card) }
                val rarityText = v.findViewById<TextView>(R.id.hubCaseWinnerRarity)
                if (rarity.isNotEmpty()) {
                    rarityText.text = activity.getString(R.string.rewards_card_rarity, rarityName(rarity))
                    rarityText.setTextColor(tint)
                } else {
                    rarityText.text = activity.getString(R.string.daily_reward_better_luck)
                    rarityText.setTextColor(Color.WHITE)
                    card.setPadding(dp(12), dp(12), dp(12), dp(12))
                    card.scaleType = ImageView.ScaleType.FIT_CENTER
                }
            }
            c.isUnlocked -> {
                status.text = activity.getString(R.string.rewards_ready)
                status.setTextColor(Color.WHITE)
                status.setTypeface(status.typeface, android.graphics.Typeface.BOLD)
                status.visibility = View.VISIBLE
                claim.visibility = View.VISIBLE
                claim.setOnClickListener { openCase(c) }
            }
            else -> {
                status.text = activity.getString(R.string.rewards_locked, minutes(threshold - done))
                status.visibility = View.VISIBLE
                progress.progress = (done * 1000 / threshold).toInt()
                progress.visibility = View.VISIBLE
            }
        }
        if (winner == null) {
            footer.text = activity.getString(R.string.rewards_watched_of, minutes(done), minutes(threshold))
            footer.visibility = View.VISIBLE
        }
        dev.xacnio.kciktv.mobile.ui.reward.RewardText.bonusMinutes(c).takeIf { it > 0 }?.let { bonus ->
            v.findViewById<TextView>(R.id.hubCaseBonus).apply {
                text = activity.getString(R.string.rewards_bonus, minutes(bonus))
                visibility = View.VISIBLE
            }
        }
        v.setOnClickListener { openCase(c) }
        return v
    }

    private fun openCase(c: DailyChallenge) {
        activity.dailyRewardManager.showDailyRewardDialog(caseId = c.id) {
            // The case's state and the inventory may have changed.
            if (isVisible) {
                loadedAt = 0
                load()
            }
        }
    }

    private fun renderRecent() {
        val row = find<LinearLayout>(R.id.hubRecentRow)
        val state = find<TextView>(R.id.hubRecentState)
        val scroll = find<View>(R.id.hubRecentScroll)
        val seeAll = find<View>(R.id.hubSeeAll)
        row.removeAllViews()
        val list = inventory
        when {
            list == null && inventoryFailed -> {
                scroll.visibility = View.GONE
                seeAll.visibility = View.GONE
                state.text = activity.getString(R.string.inventory_load_failed)
                state.visibility = View.VISIBLE
            }
            list == null -> {
                scroll.visibility = View.GONE
                seeAll.visibility = View.GONE
                state.visibility = View.GONE
            }
            list.isEmpty() -> {
                scroll.visibility = View.GONE
                seeAll.visibility = View.GONE
                state.text = activity.getString(R.string.inventory_empty)
                state.visibility = View.VISIBLE
            }
            else -> {
                state.visibility = View.GONE
                scroll.visibility = View.VISIBLE
                seeAll.visibility = View.VISIBLE
                val inflater = LayoutInflater.from(activity)
                list.take(RECENT_COUNT).forEach { r ->
                    val cell = inflater.inflate(R.layout.item_hub_reward, row, false)
                    cell.layoutParams = LinearLayout.LayoutParams(dp(112), ViewGroup.LayoutParams.WRAP_CONTENT)
                    bindReward(cell, r)
                    row.addView(cell)
                }
            }
        }
    }

    private fun renderInventory() {
        val grid = find<View>(R.id.rewardsHubInventory)
        val state = find<TextView>(R.id.rewardsHubInventoryState)
        if (tab != Tab.INVENTORY) {
            grid.visibility = View.GONE
            state.visibility = View.GONE
            return
        }
        val list = inventory
        when {
            list == null -> {
                grid.visibility = View.GONE
                state.text = if (inventoryFailed) activity.getString(R.string.inventory_load_failed) else ""
                state.visibility = if (inventoryFailed) View.VISIBLE else View.GONE
            }
            list.isEmpty() -> {
                grid.visibility = View.GONE
                state.text = activity.getString(R.string.inventory_empty)
                state.visibility = View.VISIBLE
            }
            else -> {
                state.visibility = View.GONE
                grid.visibility = View.VISIBLE
                inventoryAdapter.submit(list)
            }
        }
    }

    private fun bindReward(cell: View, r: InventoryReward) {
        val tint = RarityColors.of(r.rarity)
        cell.findViewById<View>(R.id.hubRewardFrame).background = GradientDrawable().apply {
            cornerRadius = dp(14).toFloat()
            setColor(0x0FFFFFFF)
            setStroke(dp(2), (tint and 0x00FFFFFF) or (0x80 shl 24))
        }
        val image = cell.findViewById<ImageView>(R.id.hubRewardImage)
        val url = r.thumbnailUrl
        if (url.isNullOrEmpty()) {
            Glide.with(image).clear(image)
            image.setImageResource(R.drawable.ic_gift)
        } else {
            Glide.with(image).load(CardImageUrl.sized(url, 192)).error(R.drawable.ic_gift).into(image)
        }
        cell.findViewById<View>(R.id.hubRewardDot).background = GradientDrawable().apply {
            shape = GradientDrawable.OVAL
            setColor(tint)
        }
        cell.findViewById<TextView>(R.id.hubRewardName).text =
            r.displayLabel?.takeIf { it.isNotBlank() } ?: rarityName(r.rarity.orEmpty())
        cell.findViewById<TextView>(R.id.hubRewardSource).text =
            r.sourceLabel?.takeIf { it.isNotBlank() } ?: sourceName(r.source)
    }

    private inner class InventoryAdapter : RecyclerView.Adapter<RecyclerView.ViewHolder>() {
        private var items: List<InventoryReward> = emptyList()

        fun submit(list: List<InventoryReward>) {
            if (list === items) return
            items = list
            notifyDataSetChanged()
        }

        override fun getItemCount() = items.size

        override fun onCreateViewHolder(parent: ViewGroup, viewType: Int): RecyclerView.ViewHolder =
            object : RecyclerView.ViewHolder(
                LayoutInflater.from(parent.context).inflate(R.layout.item_hub_reward, parent, false)
            ) {}

        override fun onBindViewHolder(holder: RecyclerView.ViewHolder, position: Int) =
            bindReward(holder.itemView, items[position])
    }

    private fun sourceName(source: String?): String = activity.getString(
        when (source) {
            "drops" -> R.string.reward_source_drops
            "gamification_reward_chest" -> R.string.reward_source_chest
            "daily_rewards" -> R.string.reward_source_daily
            "seasonal_rewards" -> R.string.reward_source_seasonal
            else -> R.string.reward_source_manual
        }
    )

    private fun rarityName(rarity: String): String = activity.getString(
        when (rarity.lowercase(Locale.US)) {
            "uncommon" -> R.string.rarity_uncommon
            "rare" -> R.string.rarity_rare
            "epic" -> R.string.rarity_epic
            "legendary" -> R.string.rarity_legendary
            "mythic", "mythical" -> R.string.rarity_mythic
            else -> R.string.rarity_common
        }
    )

    private fun minutes(m: Long): String = dev.xacnio.kciktv.mobile.ui.reward.RewardText.minutes(activity, m)

    /** Seconds as "3d 4h", "5h 12m" or "8m". */
    private fun span(secs: Long): String {
        val m = secs / 60
        val h = m / 60
        val d = h / 24
        return when {
            d > 0 -> activity.getString(R.string.duration_dh, d.toInt(), (h % 24).toInt())
            h > 0 -> activity.getString(R.string.duration_hm, h.toInt(), (m % 60).toInt())
            else -> activity.getString(R.string.duration_m, m.coerceAtLeast(1).toInt())
        }
    }

    /** Seconds from now until an RFC 3339 time (API 23 has no `XXX` in SimpleDateFormat). */
    private fun secondsUntil(iso: String?): Long? {
        if (iso.isNullOrEmpty()) return null
        return try {
            var s = iso.trim()
            s = s.replace(Regex("\\.\\d+"), "")
            s = if (s.endsWith("Z")) s.dropLast(1) + "+0000"
            else s.replace(Regex("([+-]\\d{2}):(\\d{2})$"), "$1$2")
            val fmt = SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ssZ", Locale.US)
            fmt.timeZone = TimeZone.getTimeZone("UTC")
            val at = fmt.parse(s) ?: return null
            (at.time - System.currentTimeMillis()) / 1000
        } catch (e: Exception) {
            null
        }
    }

    private fun sizeStartIcon(view: TextView, sizeDp: Int) {
        view.compoundDrawablesRelative[0]?.let { d ->
            d.setBounds(0, 0, dp(sizeDp), dp(sizeDp))
            view.setCompoundDrawablesRelative(d, null, null, null)
        }
    }
}
