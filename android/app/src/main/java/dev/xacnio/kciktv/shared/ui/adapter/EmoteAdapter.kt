package dev.xacnio.kciktv.shared.ui.adapter

import android.view.LayoutInflater
import android.view.View
import android.view.ViewGroup
import android.widget.ImageView
import android.widget.TextView
import androidx.recyclerview.widget.RecyclerView
import com.bumptech.glide.Glide
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.shared.data.model.Emote
import dev.xacnio.kciktv.shared.ui.utils.EmoteManager

class EmoteAdapter(
    private val onEmoteClick: (Emote) -> Unit
) : RecyclerView.Adapter<RecyclerView.ViewHolder>() {

    companion object {
        private const val TYPE_EMOTE = 0
        private const val TYPE_SECTION_HEADER = 1
    }

    sealed class EmoteItem {
        data class EmoteEntry(val emote: Emote) : EmoteItem()
        data class SectionHeader(val titleResId: Int?) : EmoteItem()
    }

    private val items = mutableListOf<EmoteItem>()
    private var isSubscribedToCurrentChannel: Boolean = false
    private var currentChannelId: Long? = null

    fun setSubscriptionStatus(subscribed: Boolean) {
        if (isSubscribedToCurrentChannel != subscribed) {
            isSubscribedToCurrentChannel = subscribed
            notifyDataSetChanged()
        }
    }

    fun setCurrentChannelId(channelId: Long?) {
        currentChannelId = channelId
    }

    fun setEmotes(newEmotes: List<Emote>) {
        items.clear()
        
        val normalEmotes = newEmotes.filter { !it.subscribersOnly }
        val subscriberEmotes = newEmotes.filter { it.subscribersOnly }
        
        normalEmotes.forEach { items.add(EmoteItem.EmoteEntry(it)) }
        
        if (subscriberEmotes.isNotEmpty()) {
            items.add(EmoteItem.SectionHeader(null))
            subscriberEmotes.forEach { items.add(EmoteItem.EmoteEntry(it)) }
        }
        
        notifyDataSetChanged()
    }

    override fun getItemViewType(position: Int): Int {
        return when (items[position]) {
            is EmoteItem.EmoteEntry -> TYPE_EMOTE
            is EmoteItem.SectionHeader -> TYPE_SECTION_HEADER
        }
    }


    override fun onCreateViewHolder(parent: ViewGroup, viewType: Int): RecyclerView.ViewHolder {
        return when (viewType) {
            TYPE_SECTION_HEADER -> {
                val view = LayoutInflater.from(parent.context).inflate(R.layout.item_emote_section, parent, false)
                SectionViewHolder(view)
            }
            else -> {
                val view = LayoutInflater.from(parent.context).inflate(R.layout.item_emote, parent, false)
                EmoteViewHolder(view)
            }
        }
    }

    override fun onBindViewHolder(holder: RecyclerView.ViewHolder, position: Int) {
        when (val item = items[position]) {
            is EmoteItem.EmoteEntry -> (holder as EmoteViewHolder).bind(item.emote)
            is EmoteItem.SectionHeader -> {
                // Full basis puts the header on its own line instead of inline with the emotes.
                (holder.itemView.layoutParams as? com.google.android.flexbox.FlexboxLayoutManager.LayoutParams)
                    ?.flexBasisPercent = 1f
                (holder as SectionViewHolder).bind(item.titleResId)
            }
        }
    }

    override fun getItemCount(): Int = items.size

    /** Width of one grid cell (margins included); 0 until the list has been measured. */
    private var cellWidth = 0

    /** Equal cells so emotes run edge to edge; wide (collectible) emotes span as many cells as needed. */
    fun setCellWidth(px: Int) {
        if (px <= 0 || px == cellWidth) return
        cellWidth = px
        notifyDataSetChanged()
    }

    private fun sizeCell(view: View, drawable: android.graphics.drawable.Drawable?) {
        if (cellWidth <= 0) return
        val lp = view.layoutParams as? ViewGroup.MarginLayoutParams ?: return
        val margins = lp.leftMargin + lp.rightMargin
        var span = 1
        if (drawable != null && drawable.intrinsicWidth > 0 && drawable.intrinsicHeight > 0) {
            val d = view.resources.displayMetrics.density
            val art = 32 * d * drawable.intrinsicWidth / drawable.intrinsicHeight
            val needed = art + view.paddingLeft + view.paddingRight + margins
            span = kotlin.math.ceil(needed / cellWidth).toInt().coerceAtLeast(1)
        }
        val w = span * cellWidth - margins
        if (lp.width != w) {
            lp.width = w
            view.layoutParams = lp
        }
    }

    override fun onViewRecycled(holder: RecyclerView.ViewHolder) {
        if (holder is EmoteViewHolder) {
            dev.xacnio.kciktv.shared.ui.utils.EmoteManager.unregisterViewer(holder.itemView.findViewById(R.id.emoteImage))
        }
        super.onViewRecycled(holder)
    }
    
    /** Other channels' sub emotes are always usable: they only show up when the user is subscribed there. */
    private fun canUseEmote(emote: Emote): Boolean {
        if (!emote.subscribersOnly) return true
        
        val emoteChannelId = emote.channelId
        if (emoteChannelId != null && currentChannelId != null && emoteChannelId == currentChannelId) {
            return isSubscribedToCurrentChannel
        }
        
        return true
    }

    inner class EmoteViewHolder(itemView: View) : RecyclerView.ViewHolder(itemView) {
        private val emoteImage: ImageView = itemView.findViewById(R.id.emoteImage)
        private val emotePlaceholder: View = itemView.findViewById(R.id.emotePlaceholder)

        fun bind(emote: Emote) {
            val size = (40 * itemView.context.resources.displayMetrics.density).toInt()
            // Lets stale async loads be discarded
            emoteImage.tag = emote.id
            emoteImage.setImageDrawable(null)

            // A recycled holder may arrive already revealed.
            emotePlaceholder.visibility = View.VISIBLE
            emoteImage.visibility = View.INVISIBLE
            sizeCell(itemView, null)

            dev.xacnio.kciktv.shared.ui.utils.EmoteManager.loadSynchronizedEmote(
                itemView.context,
                emote.id.toString(),
                size,
                emoteImage
            ) { sharedDrawable ->
                if (emoteImage.tag == emote.id) {
                    emoteImage.setImageDrawable(sharedDrawable)
                    sizeCell(itemView, sharedDrawable)
                    emotePlaceholder.visibility = View.GONE
                    emoteImage.visibility = View.VISIBLE
                }
            }

            val canUse = canUseEmote(emote)
            
            emoteImage.alpha = if (canUse) 1.0f else 0.4f
            
            itemView.setOnClickListener {
                if (canUse) {
                    emoteImage.animate().cancel()
                    emoteImage.scaleX = 0.8f
                    emoteImage.scaleY = 0.8f
                    emoteImage.animate().scaleX(1f).scaleY(1f).setDuration(200)
                        .setInterpolator(android.view.animation.OvershootInterpolator(3f)).start()
                    onEmoteClick(emote)
                } else {
                    android.widget.Toast.makeText(
                        itemView.context,
                        itemView.context.getString(R.string.emote_available_only_for_subscribers),
                        android.widget.Toast.LENGTH_SHORT
                    ).show()
                }
            }
            
            itemView.setOnLongClickListener {
                val suffix = if (emote.subscribersOnly) itemView.context.getString(R.string.emote_subscriber_only_suffix) else ""
                android.widget.Toast.makeText(itemView.context, emote.name + suffix, android.widget.Toast.LENGTH_SHORT).show()
                true
            }
        }
    }

    inner class SectionViewHolder(itemView: View) : RecyclerView.ViewHolder(itemView) {
        private val titleText: TextView = itemView.findViewById(R.id.sectionTitle)

        fun bind(titleResId: Int?) {
            titleText.text = itemView.context.getString(titleResId ?: R.string.emote_category_subscribers)
        }
    }
}
