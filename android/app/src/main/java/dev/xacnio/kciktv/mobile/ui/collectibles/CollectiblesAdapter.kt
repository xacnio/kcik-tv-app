package dev.xacnio.kciktv.mobile.ui.collectibles

import android.graphics.drawable.Drawable
import android.view.LayoutInflater
import android.view.View
import android.view.ViewGroup
import android.widget.ImageView
import android.widget.TextView
import androidx.recyclerview.widget.RecyclerView
import com.bumptech.glide.Glide
import com.bumptech.glide.load.DataSource
import com.bumptech.glide.load.engine.GlideException
import com.bumptech.glide.request.RequestListener
import com.bumptech.glide.request.target.Target
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.shared.data.model.CollectibleCard
import dev.xacnio.kciktv.shared.util.CardImageUrl

class CollectiblesAdapter(
    private val onSortClick: (View) -> Unit,
    private val onCardClick: (CollectibleCard) -> Unit,
    private val onFilter: (ownedOnly: Boolean) -> Unit = {},
    private val rarityName: (String) -> String = { it }
) : RecyclerView.Adapter<RecyclerView.ViewHolder>() {

    companion object {
        const val TYPE_INVENTORY = 0
        const val TYPE_SECTION = 1
        const val TYPE_CARD = 2
    }

    sealed class Item {
        data class Inventory(val unlocked: Int, val total: Int, val sortLabel: String, val ownedOnly: Boolean = false) : Item()
        /** `tint`: the rarity's colour when grouped by rarity (a dot before the title). */
        data class Section(val title: String, val unlocked: Int, val total: Int, val tint: Int? = null) : Item()
        data class Card(val card: CollectibleCard) : Item()
    }

    private val items = mutableListOf<Item>()

    fun submit(newItems: List<Item>) {
        items.clear()
        items.addAll(newItems)
        notifyDataSetChanged()
    }

    fun isFullSpan(position: Int): Boolean = getItemViewType(position) != TYPE_CARD

    override fun getItemCount(): Int = items.size

    override fun getItemViewType(position: Int): Int = when (items[position]) {
        is Item.Inventory -> TYPE_INVENTORY
        is Item.Section -> TYPE_SECTION
        is Item.Card -> TYPE_CARD
    }

    override fun onCreateViewHolder(parent: ViewGroup, viewType: Int): RecyclerView.ViewHolder {
        val inflater = LayoutInflater.from(parent.context)
        return when (viewType) {
            TYPE_INVENTORY -> InventoryViewHolder(inflater.inflate(R.layout.item_collectible_inventory, parent, false))
            TYPE_SECTION -> SectionViewHolder(inflater.inflate(R.layout.item_collectible_section, parent, false))
            else -> CardViewHolder(inflater.inflate(R.layout.item_collectible_card, parent, false))
        }
    }

    override fun onBindViewHolder(holder: RecyclerView.ViewHolder, position: Int) {
        when (val item = items[position]) {
            is Item.Inventory -> (holder as InventoryViewHolder).bind(item)
            is Item.Section -> (holder as SectionViewHolder).bind(item)
            is Item.Card -> (holder as CardViewHolder).bind(item.card)
        }
    }

    inner class InventoryViewHolder(itemView: View) : RecyclerView.ViewHolder(itemView) {
        private val count: TextView = itemView.findViewById(R.id.collectiblesInventoryCount)
        private val sortButton: View = itemView.findViewById(R.id.collectiblesSortButton)
        private val sortLabel: TextView = itemView.findViewById(R.id.collectiblesSortLabel)
        private val percent: TextView = itemView.findViewById(R.id.collectiblesInventoryPercent)
        private val progress: android.widget.ProgressBar = itemView.findViewById(R.id.collectiblesInventoryProgress)
        private val filterAll: TextView = itemView.findViewById(R.id.collectiblesFilterAll)
        private val filterOwned: TextView = itemView.findViewById(R.id.collectiblesFilterOwned)

        fun bind(item: Item.Inventory) {
            val ctx = itemView.context
            count.text = ctx.getString(R.string.collectibles_unlocked_count, item.unlocked, item.total)
            val share = if (item.total > 0) item.unlocked.toFloat() / item.total else 0f
            percent.text = "${(share * 100).toInt()}%"
            progress.progress = (share * 1000).toInt()
            sortLabel.text = item.sortLabel
            sortButton.setOnClickListener { onSortClick(sortButton) }
            filterAll.text = "${ctx.getString(R.string.clip_filter_all)} · ${item.total}"
            filterOwned.text = "${ctx.getString(R.string.collectibles_group_unlocked)} · ${item.unlocked}"
            filterAll.isSelected = !item.ownedOnly
            filterOwned.isSelected = item.ownedOnly
            filterAll.setOnClickListener { if (item.ownedOnly) onFilter(false) }
            filterOwned.setOnClickListener { if (!item.ownedOnly) onFilter(true) }
        }
    }

    inner class SectionViewHolder(itemView: View) : RecyclerView.ViewHolder(itemView) {
        private val title: TextView = itemView.findViewById(R.id.collectibleSectionTitle)
        private val subtitle: TextView = itemView.findViewById(R.id.collectibleSectionSubtitle)
        private val dot: View = itemView.findViewById(R.id.collectibleSectionDot)

        fun bind(item: Item.Section) {
            title.text = item.title
            subtitle.text = "${item.unlocked}/${item.total}"
            if (item.tint != null) {
                dot.visibility = View.VISIBLE
                dot.background = android.graphics.drawable.GradientDrawable().apply {
                    shape = android.graphics.drawable.GradientDrawable.OVAL
                    setColor(item.tint)
                }
            } else {
                dot.visibility = View.GONE
            }
        }
    }

    inner class CardViewHolder(itemView: View) : RecyclerView.ViewHolder(itemView) {
        private val image: ImageView = itemView.findViewById(R.id.collectibleCardImage)
        private val lockBadge: View = itemView.findViewById(R.id.collectibleLockBadge)
        private val shimmer: View = itemView.findViewById(R.id.collectibleShimmer)
        private val box: View = itemView.findViewById(R.id.collectibleCardBox)
        private val rarityRow: View = itemView.findViewById(R.id.collectibleRarityRow)
        private val rarityDot: View = itemView.findViewById(R.id.collectibleRarityDot)
        private val rarityText: TextView = itemView.findViewById(R.id.collectibleRarityName)

        fun bind(card: CollectibleCard) {
            val d = itemView.resources.displayMetrics.density
            val tint = RarityColors.of(card.rarity)
            // Owned: edged in its rarity's colour. Not owned: faded to grey under a "Locked" pill.
            box.background = android.graphics.drawable.GradientDrawable().apply {
                cornerRadius = 12 * d
                setColor(0x38000000)
                setStroke((2 * d).toInt(), if (card.owned) (tint and 0x00FFFFFF) or (0x99 shl 24) else 0x14FFFFFF)
            }
            image.alpha = if (card.owned) 1.0f else 0.3f
            image.colorFilter = if (card.owned) null else android.graphics.ColorMatrixColorFilter(
                android.graphics.ColorMatrix().apply { setSaturation(0f) }
            )
            lockBadge.visibility = if (card.owned) View.GONE else View.VISIBLE

            val rarity = card.rarity.orEmpty()
            if (rarity.isEmpty()) {
                rarityRow.visibility = View.GONE
            } else {
                rarityRow.visibility = View.VISIBLE
                rarityDot.background = android.graphics.drawable.GradientDrawable().apply {
                    shape = android.graphics.drawable.GradientDrawable.OVAL
                    setColor(tint)
                }
                rarityText.text = rarityName(rarity)
                rarityText.setTextColor(if (card.owned) tint else 0xFF8C9099.toInt())
            }

            // Reset per-bind: this holder may be recycled from an already-loaded card.
            shimmer.visibility = View.VISIBLE
            image.setImageDrawable(null)

            Glide.with(itemView.context)
                .load(CardImageUrl.sized(card.cardUrl.orEmpty()))
                .listener(object : RequestListener<Drawable> {
                    override fun onLoadFailed(
                        e: GlideException?,
                        model: Any?,
                        target: Target<Drawable>,
                        isFirstResource: Boolean
                    ): Boolean {
                        shimmer.visibility = View.GONE
                        return false
                    }

                    override fun onResourceReady(
                        resource: Drawable,
                        model: Any,
                        target: Target<Drawable>?,
                        dataSource: DataSource,
                        isFirstResource: Boolean
                    ): Boolean {
                        shimmer.visibility = View.GONE
                        return false
                    }
                })
                .into(image)

            itemView.setOnClickListener { onCardClick(card) }
        }
    }
}
