package dev.xacnio.kciktv.tv

import android.view.LayoutInflater
import android.view.View
import android.view.ViewGroup
import android.view.ViewOutlineProvider
import android.widget.ImageView
import android.widget.TextView
import androidx.recyclerview.widget.RecyclerView
import com.bumptech.glide.Glide
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.shared.data.model.ChannelItem

/**
 * The channel cards in the TV player's channel strip (LEFT). It keeps its own copy of the player's list,
 * given with [submit]; positions are the list's indexes. A last "more channels" card loads the next page.
 */
class TvChannelStripAdapter(
    private val currentIndex: () -> Int,
    private val formatViewers: (Int) -> String,
    private val onFocused: (Int) -> Unit,
    private val onSelected: (Int) -> Unit,
    private val onLongPressed: (Int) -> Unit,
    private val onLoadMore: () -> Unit,
    private val animate: () -> Boolean,
) : RecyclerView.Adapter<TvChannelStripAdapter.Holder>() {

    private val channels = ArrayList<ChannelItem>()
    private var hasMore = false

    init {
        // Stable IDs keep the focus on the same channel when the list refreshes under it.
        setHasStableIds(true)
    }

    fun submit(list: List<ChannelItem>, more: Boolean) {
        channels.clear()
        channels.addAll(list)
        hasMore = more
        notifyDataSetChanged()
    }

    class Holder(view: View) : RecyclerView.ViewHolder(view) {
        val thumbnail: ImageView = view.findViewById(R.id.cardThumbnail)
        val name: TextView = view.findViewById(R.id.cardName)
        val viewers: TextView = view.findViewById(R.id.cardViewers)
        val nowPlaying: View = view.findViewById(R.id.cardNowPlaying)
        val mature: View = view.findViewById(R.id.cardMature)
        val more: View = view.findViewById(R.id.cardMore)
    }

    override fun getItemCount(): Int = channels.size + if (hasMore) 1 else 0

    override fun getItemId(position: Int): Long =
        channels.getOrNull(position)?.id?.hashCode()?.toLong() ?: Long.MIN_VALUE

    override fun onCreateViewHolder(parent: ViewGroup, viewType: Int): Holder {
        val view = LayoutInflater.from(parent.context).inflate(R.layout.item_tv_channel_card, parent, false)
        // The picture follows the card's rounded corners.
        view.outlineProvider = ViewOutlineProvider.BACKGROUND
        view.clipToOutline = true
        return Holder(view)
    }

    override fun onBindViewHolder(holder: Holder, position: Int) {
        val item = holder.itemView
        val channel = channels.getOrNull(position)
        val isMore = channel == null
        holder.more.visibility = if (isMore) View.VISIBLE else View.GONE
        holder.name.visibility = if (isMore) View.GONE else View.VISIBLE
        holder.viewers.visibility = if (isMore || channel?.isLive != true) View.GONE else View.VISIBLE
        holder.nowPlaying.visibility = if (!isMore && position == currentIndex()) View.VISIBLE else View.GONE
        holder.mature.visibility = if (channel?.isMature == true) View.VISIBLE else View.GONE

        if (channel == null) {
            Glide.with(holder.thumbnail).clear(holder.thumbnail)
            holder.thumbnail.setImageDrawable(null)
            onLoadMore()
        } else {
            holder.name.text = channel.username
            holder.viewers.text = formatViewers(channel.viewerCount)
            val picture = if (channel.isLive) channel.thumbnailUrl else channel.getEffectiveOfflineBannerUrl()
            Glide.with(holder.thumbnail)
                .load(picture ?: channel.getEffectiveProfilePicUrl())
                .centerCrop()
                .into(holder.thumbnail)
        }

        item.setOnClickListener { if (channel == null) onLoadMore() else onSelected(holder.adapterPosition) }
        item.setOnLongClickListener {
            if (channel != null) onLongPressed(holder.adapterPosition)
            channel != null
        }
        item.setOnFocusChangeListener { v, hasFocus ->
            val scale = if (hasFocus) 1.14f else 1f
            v.translationZ = if (hasFocus) 8f else 0f
            if (animate()) {
                v.animate().scaleX(scale).scaleY(scale).setDuration(150).start()
            } else {
                v.scaleX = scale
                v.scaleY = scale
            }
            if (hasFocus && channel != null) onFocused(holder.adapterPosition)
        }
        val focused = item.hasFocus()
        item.scaleX = if (focused) 1.14f else 1f
        item.scaleY = item.scaleX
    }
}
