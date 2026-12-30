package dev.xacnio.kciktv.shared.ui.adapter

import android.view.LayoutInflater
import android.view.View
import android.view.ViewGroup
import android.widget.ImageView
import android.widget.TextView
import androidx.recyclerview.widget.RecyclerView
import com.bumptech.glide.Glide
import com.bumptech.glide.load.resource.bitmap.CenterCrop
import com.bumptech.glide.load.resource.bitmap.RoundedCorners
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.shared.data.model.SearchResultItem
import dev.xacnio.kciktv.shared.util.CategoryUtils

/** Channel pictures by slug for search: hits often lack one, so each slug is looked up once per session ("" = none found). */
object SearchAvatars {
    private val known = java.util.concurrent.ConcurrentHashMap<String, String>()

    fun get(slug: String): String? = known[slug.lowercase()]?.takeIf { it.isNotEmpty() }

    /** True if `slug` should be looked up now (first ask this session). */
    fun claim(slug: String): Boolean = known.putIfAbsent(slug.lowercase(), "") == null

    fun put(slug: String, url: String?) {
        known[slug.lowercase()] = url.orEmpty()
    }

    /** The picture to show: the hit's, the looked-up one, or Kick's default for the name. */
    fun urlFor(slug: String, username: String, own: String?): String =
        own?.takeIf { it.isNotEmpty() } ?: get(slug) ?: uniffi.kciktv_mobile.defaultAvatarUrl(username)

    fun loadInto(view: ImageView, url: String) {
        Glide.with(view).load(url).circleCrop()
            .placeholder(R.drawable.default_avatar)
            .error(R.drawable.default_avatar)
            .into(view)
    }

    fun loadArt(view: ImageView, url: String?, slug: String?) {
        val radius = (6 * view.resources.displayMetrics.density).toInt()
        val fallback = CategoryUtils.getCategoryIcon(slug)
        if (url.isNullOrEmpty()) {
            Glide.with(view).clear(view)
            view.scaleType = ImageView.ScaleType.CENTER_INSIDE
            view.setImageResource(fallback)
            return
        }
        view.scaleType = ImageView.ScaleType.CENTER_CROP
        Glide.with(view).load(url).transform(CenterCrop(), RoundedCorners(radius))
            .error(fallback)
            .into(view)
    }
}

class SearchResultAdapter(
    items: List<SearchResultItem>,
    @Suppress("unused") private val themeColor: Int = 0xFF53FC18.toInt(),
    /** Looks a channel's picture up; calls back on the main thread with it (or null). */
    private val fetchAvatar: ((slug: String, done: (String?) -> Unit) -> Unit)? = null,
    private val onItemClick: (SearchResultItem) -> Unit
) : RecyclerView.Adapter<RecyclerView.ViewHolder>() {

    private sealed class Row {
        data class Header(val titleRes: Int) : Row()
        data class Hit(val item: SearchResultItem, val rank: Int) : Row()
    }

    /** Channels, categories, tags, each under its own header. */
    private val rows: List<Row> = buildList {
        fun section(titleRes: Int, hits: List<SearchResultItem>) {
            if (hits.isEmpty()) return
            add(Row.Header(titleRes))
            hits.forEachIndexed { i, hit -> add(Row.Hit(hit, i)) }
        }
        section(R.string.sidebar_channels, items.filterIsInstance<SearchResultItem.ChannelResult>())
        section(R.string.tab_categories, items.filterIsInstance<SearchResultItem.CategoryResult>())
        section(R.string.search_section_tags, items.filterIsInstance<SearchResultItem.TagResult>())
    }

    class HeaderHolder(view: View) : RecyclerView.ViewHolder(view) {
        val title: TextView = view.findViewById(R.id.searchHeaderTitle)
    }

    class HitHolder(view: View) : RecyclerView.ViewHolder(view) {
        val avatar: ImageView = view.findViewById(R.id.resultAvatar)
        val liveRing: View = view.findViewById(R.id.resultLiveRing)
        val art: ImageView = view.findViewById(R.id.resultArt)
        val tagDisc: View = view.findViewById(R.id.resultTagDisc)
        val title: TextView = view.findViewById(R.id.resultTitle)
        val subtitle: TextView = view.findViewById(R.id.resultSubtitle)
        val verifiedBadge: ImageView = view.findViewById(R.id.verifiedBadge)
        val liveChip: View = view.findViewById(R.id.resultLiveChip)
    }

    override fun getItemViewType(position: Int): Int = if (rows[position] is Row.Header) 0 else 1

    override fun onCreateViewHolder(parent: ViewGroup, viewType: Int): RecyclerView.ViewHolder {
        val inflater = LayoutInflater.from(parent.context)
        return if (viewType == 0) HeaderHolder(inflater.inflate(R.layout.item_search_header, parent, false))
        else HitHolder(inflater.inflate(R.layout.item_search_result, parent, false))
    }

    override fun onBindViewHolder(holder: RecyclerView.ViewHolder, position: Int) {
        when (val row = rows[position]) {
            is Row.Header -> (holder as HeaderHolder).title.setText(row.titleRes)
            is Row.Hit -> bindHit(holder as HitHolder, row)
        }
    }

    private fun bindHit(holder: HitHolder, row: Row.Hit) {
        val ctx = holder.itemView.context
        val item = row.item
        holder.avatar.visibility = View.GONE
        holder.liveRing.visibility = View.GONE
        holder.art.visibility = View.GONE
        holder.tagDisc.visibility = View.GONE
        holder.verifiedBadge.visibility = View.GONE
        holder.liveChip.visibility = View.GONE

        when (item) {
            is SearchResultItem.ChannelResult -> {
                holder.title.text = item.username
                holder.subtitle.text = ctx.getString(R.string.search_followers, dev.xacnio.kciktv.shared.util.FormatUtils.formatViewerCount(item.followersCount))
                holder.verifiedBadge.visibility = if (item.verified) View.VISIBLE else View.GONE
                holder.liveRing.visibility = if (item.isLive) View.VISIBLE else View.GONE
                holder.liveChip.visibility = if (item.isLive) View.VISIBLE else View.GONE
                holder.avatar.visibility = View.VISIBLE
                SearchAvatars.loadInto(holder.avatar, SearchAvatars.urlFor(item.slug, item.username, item.profilePic))
                // The first few without a picture are looked up (Kick limits bursts of channel calls).
                if (item.profilePic.isNullOrEmpty() && row.rank < 6 && fetchAvatar != null && SearchAvatars.claim(item.slug)) {
                    fetchAvatar.invoke(item.slug) { url ->
                        SearchAvatars.put(item.slug, url)
                        if (!url.isNullOrEmpty()) {
                            val at = rows.indexOf(row)
                            if (at >= 0) notifyItemChanged(at)
                        }
                    }
                }
            }
            is SearchResultItem.CategoryResult -> {
                holder.title.text = item.name
                holder.subtitle.text = item.parent?.replace('-', ' ')?.replaceFirstChar { it.uppercase() }
                    ?: ctx.getString(R.string.type_category)
                holder.art.visibility = View.VISIBLE
                SearchAvatars.loadArt(holder.art, item.imageUrl, item.slug)
            }
            is SearchResultItem.TagResult -> {
                holder.title.text = item.label
                holder.subtitle.text = ctx.getString(R.string.type_tag)
                holder.tagDisc.visibility = View.VISIBLE
            }
        }

        holder.itemView.setOnClickListener {
            // History keeps the picture that was found for it.
            val picked = if (item is SearchResultItem.ChannelResult && item.profilePic.isNullOrEmpty())
                item.copy(profilePic = SearchAvatars.get(item.slug)) else item
            onItemClick(picked)
        }
    }

    override fun getItemCount() = rows.size
}
