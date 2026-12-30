package dev.xacnio.kciktv.shared.ui.adapter

import android.content.res.ColorStateList
import android.graphics.Color
import android.view.LayoutInflater
import android.view.View
import android.view.ViewGroup
import android.widget.ImageView
import android.widget.TextView
import androidx.recyclerview.widget.RecyclerView
import com.bumptech.glide.Glide
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.shared.data.prefs.AppPreferences

class SearchHistoryAdapter(
    private val items: List<AppPreferences.HistoryEntry>,
    private val onRemove: ((AppPreferences.HistoryEntry) -> Unit)? = null,
    private val onClick: (AppPreferences.HistoryEntry) -> Unit
) : RecyclerView.Adapter<SearchHistoryAdapter.SearchHistoryViewHolder>() {

    class SearchHistoryViewHolder(view: View) : RecyclerView.ViewHolder(view) {
        val text: TextView = view.findViewById(R.id.historyText)
        val subtitle: TextView = view.findViewById(R.id.historySubtitle)
        val icon: ImageView = view.findViewById(R.id.historyIcon)
        val art: ImageView = view.findViewById(R.id.historyArt)
        val remove: View = view.findViewById(R.id.historyRemove)
    }

    override fun onCreateViewHolder(parent: ViewGroup, viewType: Int): SearchHistoryViewHolder {
        val view = LayoutInflater.from(parent.context).inflate(R.layout.item_search_history, parent, false)
        return SearchHistoryViewHolder(view)
    }

    override fun onBindViewHolder(holder: SearchHistoryViewHolder, position: Int) {
        val entry = items[position]
        val ctx = holder.itemView.context
        val pad = (9 * ctx.resources.displayMetrics.density).toInt()

        holder.icon.visibility = View.VISIBLE
        holder.art.visibility = View.GONE
        holder.subtitle.visibility = View.GONE
        holder.icon.background = null
        holder.icon.setPadding(0, 0, 0, 0)
        holder.icon.imageTintList = null
        Glide.with(holder.icon).clear(holder.icon)

        when (entry.type) {
            "query" -> {
                holder.text.text = entry.query
                holder.icon.setBackgroundResource(R.drawable.bg_search_disc)
                holder.icon.setPadding(pad, pad, pad, pad)
                holder.icon.scaleType = ImageView.ScaleType.FIT_CENTER
                holder.icon.setImageResource(R.drawable.ic_history)
                holder.icon.imageTintList = ColorStateList.valueOf(Color.parseColor("#8C9099"))
            }
            "channel" -> {
                val channel = entry.channelItem
                holder.text.text = channel?.username
                holder.subtitle.text = ctx.getString(R.string.type_channel)
                holder.subtitle.visibility = View.VISIBLE
                holder.icon.scaleType = ImageView.ScaleType.CENTER_CROP
                if (channel != null) {
                    SearchAvatars.loadInto(holder.icon, SearchAvatars.urlFor(channel.slug, channel.username, channel.profilePic))
                } else {
                    holder.icon.setImageResource(R.drawable.default_avatar)
                }
            }
            "category" -> {
                val category = entry.categoryItem
                holder.text.text = category?.name
                holder.subtitle.text = ctx.getString(R.string.type_category)
                holder.subtitle.visibility = View.VISIBLE
                holder.icon.visibility = View.GONE
                holder.art.visibility = View.VISIBLE
                SearchAvatars.loadArt(holder.art, category?.imageUrl, category?.slug)
            }
        }

        holder.remove.visibility = if (onRemove != null) View.VISIBLE else View.GONE
        holder.remove.setOnClickListener { onRemove?.invoke(entry) }
        holder.itemView.setOnClickListener { onClick(entry) }
    }

    override fun getItemCount() = items.size
}
