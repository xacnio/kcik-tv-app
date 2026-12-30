package dev.xacnio.kciktv.shared.ui.adapter

import android.content.Context
import android.graphics.Color
import android.text.TextUtils
import android.view.LayoutInflater
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import androidx.recyclerview.widget.RecyclerView
import com.bumptech.glide.Glide
import com.bumptech.glide.load.engine.DiskCacheStrategy
import com.google.android.material.card.MaterialCardView
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.shared.data.model.ChannelItem
import dev.xacnio.kciktv.shared.util.CategoryUtils
import dev.xacnio.kciktv.shared.util.Constants
import dev.xacnio.kciktv.shared.util.ShimmerDrawable
import dev.xacnio.kciktv.shared.util.ThumbnailCacheHelper
import java.util.Locale

class MobileChannelAdapter(
    private val context: Context,
    private val channels: List<ChannelItem>,
    private var selectedSlug: String?,
    private val isGrid: Boolean,
    private val themeColor: Int,
    private val formatViewerCount: (Long) -> String,
    private val getLanguageName: (String?) -> String,
    private var isLoading: Boolean = false,
    private var isLoadingMore: Boolean = false,
    private val onItemClick: (Int) -> Unit,
    private val onProfileClick: ((ChannelItem) -> Unit)? = null
) : RecyclerView.Adapter<RecyclerView.ViewHolder>() {

    private val VIEW_TYPE_ITEM = 0
    private val VIEW_TYPE_SHIMMER = 1

    // Captured at construction; toggle changes take effect on next list re-creation.
    private val lowBattery = context.getSharedPreferences("kick_tv_prefs", Context.MODE_PRIVATE)
        .getBoolean("low_battery_mode_enabled", false)

    fun setIsLoading(loading: Boolean) {
        if (this.isLoading != loading) {
            this.isLoading = loading
            notifyDataSetChanged()
        }
    }

    fun setIsLoadingMore(loadingMore: Boolean) {
        if (this.isLoadingMore != loadingMore) {
            this.isLoadingMore = loadingMore
            notifyDataSetChanged()
        }
    }

    override fun getItemViewType(position: Int): Int {
        return if (isLoading || (isLoadingMore && position >= channels.size)) VIEW_TYPE_SHIMMER else VIEW_TYPE_ITEM
    }

    inner class ViewHolder(view: View) : RecyclerView.ViewHolder(view) {
        val thumbnail: ImageView? = view.findViewById(R.id.channelThumbnail)
        val avatar: ImageView = view.findViewById(R.id.channelProfilePic)
        val blurredBackground: ImageView? = view.findViewById(R.id.blurredBackground)
        val name: TextView = view.findViewById(R.id.channelUsername)
        val verifiedBadge: ImageView = view.findViewById(R.id.verifiedBadge)
        val title: TextView = view.findViewById(R.id.channelStreamerName)
        val viewers: TextView = view.findViewById(R.id.viewerCount)
        val category: TextView = view.findViewById(R.id.channelCategory)
        val uptime: TextView? = view.findViewById(R.id.uptime)
        val matureBadge: TextView? = view.findViewById(R.id.matureBadge)
        val languageTag: TextView? = view.findViewById(R.id.languageTag)
        val tagsContainer: LinearLayout? = view.findViewById(R.id.tagsContainer)
        val container: View = view
    }

    inner class ShimmerViewHolder(view: View) : RecyclerView.ViewHolder(view) {
        val thumbnail: View? = view.findViewById(R.id.shimmerThumbnail)
        val avatar: View? = view.findViewById(R.id.shimmerAvatar)
        val name: View? = view.findViewById(R.id.shimmerName)
        val title: View? = view.findViewById(R.id.shimmerTitle)
        val category: View? = view.findViewById(R.id.shimmerCategory)

        init {
            thumbnail?.background = ShimmerDrawable(false)
            avatar?.background = ShimmerDrawable(true)
            name?.background = ShimmerDrawable(false)
            title?.background = ShimmerDrawable(false)
            category?.background = ShimmerDrawable(false)
        }
    }

    override fun onCreateViewHolder(parent: ViewGroup, viewType: Int): RecyclerView.ViewHolder {
        return if (viewType == VIEW_TYPE_SHIMMER) {
            val layoutRes = if (isGrid) R.layout.item_shimmer_mobile_channel_grid else R.layout.item_shimmer_mobile_channel
            val view = LayoutInflater.from(parent.context)
                .inflate(layoutRes, parent, false)
            ShimmerViewHolder(view)
        } else {
            val layoutRes = if (isGrid) R.layout.item_mobile_channel_grid else R.layout.item_mobile_channel
            val view = LayoutInflater.from(parent.context)
                .inflate(layoutRes, parent, false)
            ViewHolder(view)
        }
    }

    override fun onBindViewHolder(holder: RecyclerView.ViewHolder, position: Int) {
        if (holder is ShimmerViewHolder) return

        val vh = holder as ViewHolder
        val channel = channels[position]

        vh.name.text = channel.username
        vh.verifiedBadge.visibility = if (channel.verified) View.VISIBLE else View.GONE
        vh.title.text = channel.title ?: channel.username
        vh.viewers.text = formatViewerCount(channel.viewerCount.toLong())

        val localizedCategory = CategoryUtils.getLocalizedCategoryName(
            vh.category.context,
            channel.categoryName,
            channel.categorySlug
        )
        vh.category.text = localizedCategory
        vh.category.setTextColor(themeColor)

        val avatarUrl = channel.getEffectiveProfilePicUrl()
        if (vh.avatar.tag != avatarUrl) {
            vh.avatar.tag = avatarUrl
            val avatarRequest = Glide.with(vh.avatar.context)
                .load(avatarUrl)
                .circleCrop()
                .placeholder(ShimmerDrawable())
            // Battery saver skips the low-res thumbnail prefetch (a second request for the same URL).
            if (!lowBattery) {
                avatarRequest.thumbnail(
                    Glide.with(vh.avatar.context).load(avatarUrl).override(100)
                )
            }
            avatarRequest.into(vh.avatar)
        }

        // Purely decorative and blurred: heavy downsample is fine; skipped in battery saver.
        if (!lowBattery) {
            vh.blurredBackground?.takeIf { it.visibility == View.VISIBLE }?.let { bgView ->
                if (bgView.tag != avatarUrl) {
                    bgView.tag = avatarUrl
                    Glide.with(bgView.context)
                        .load(avatarUrl)
                        .override(400, 400)
                        .centerCrop()
                        .into(bgView)
                }
            }
        } else {
            vh.blurredBackground?.setImageDrawable(null)
        }

        // Kick thumbs are 1280x720+; the 720x405 hint lets Glide downsample at decode time.
        vh.thumbnail?.let { imageView ->
            val thumbnailUrl = channel.thumbnailUrl
            val thumbToLoad = thumbnailUrl ?: Constants.Urls.DEFAULT_LIVESTREAM_THUMBNAIL

            if (imageView.tag != thumbToLoad) {
                imageView.tag = thumbToLoad
                val defaultThumbnailBuilder = Glide.with(imageView.context)
                    .load(Constants.Urls.DEFAULT_LIVESTREAM_THUMBNAIL)
                    .override(720, 405)
                    .fitCenter()

                if (!thumbnailUrl.isNullOrEmpty()) {
                    val requestBuilder = Glide.with(imageView.context)
                        .load(thumbnailUrl)
                        .override(if (lowBattery) 480 else 720, if (lowBattery) 270 else 405)
                        .signature(ThumbnailCacheHelper.getCacheSignature())
                        .placeholder(ShimmerDrawable(isCircle = false))
                        .diskCacheStrategy(DiskCacheStrategy.AUTOMATIC)
                        .error(defaultThumbnailBuilder)

                    requestBuilder.fitCenter()
                    imageView.setBackgroundColor(Color.BLACK)

                    // Cross-fade so the shimmer doesn't show through transparent images.
                    val factory = com.bumptech.glide.request.transition.DrawableCrossFadeFactory.Builder().setCrossFadeEnabled(true).build()
                    requestBuilder.transition(com.bumptech.glide.load.resource.drawable.DrawableTransitionOptions.withCrossFade(factory))

                    requestBuilder.into(imageView)
                } else {
                    defaultThumbnailBuilder.into(imageView)
                }
            }
        }

        vh.matureBadge?.visibility = if (channel.isMature) View.VISIBLE else View.GONE

        vh.languageTag?.let { langView ->
            val langCode = channel.language
            if (!langCode.isNullOrEmpty()) {
                langView.visibility = View.VISIBLE
                langView.text = getLanguageName(langCode)
            } else {
                langView.visibility = View.GONE
            }
        }

        vh.tagsContainer?.let { container ->
            container.removeAllViews()
            channel.tags?.take(2)?.forEach { tag: String ->
                val d = container.resources.displayMetrics.density
                val tagView = TextView(container.context).apply {
                    text = tag
                    setTextColor(0xCCFFFFFF.toInt())
                    textSize = 11f
                    maxLines = 1
                    ellipsize = TextUtils.TruncateAt.END
                    setPadding((8 * d).toInt(), (3 * d).toInt(), (8 * d).toInt(), (3 * d).toInt())
                    setBackgroundResource(R.drawable.bg_badge_chip)
                    layoutParams = LinearLayout.LayoutParams(
                        LinearLayout.LayoutParams.WRAP_CONTENT,
                        LinearLayout.LayoutParams.WRAP_CONTENT
                    ).apply {
                        marginStart = (6 * d).toInt()
                    }
                }
                container.addView(tagView)
            }
        }

        // startedAt isn't available in ChannelItem
        vh.uptime?.visibility = View.GONE

        val cardView = vh.container as? MaterialCardView
        cardView?.let { cv ->
            if (channel.slug == selectedSlug) {
                cv.strokeWidth = (2 * cv.context.resources.displayMetrics.density).toInt()
                cv.strokeColor = themeColor
                val bgColor = Color.argb(
                    40,
                    Color.red(themeColor),
                    Color.green(themeColor),
                    Color.blue(themeColor)
                )
                cv.setCardBackgroundColor(bgColor)
            } else {
                cv.strokeWidth = 0
                cv.setCardBackgroundColor(Color.TRANSPARENT)
            }
        }

        vh.title.ellipsize = TextUtils.TruncateAt.MARQUEE
        vh.title.isSingleLine = true
        vh.title.marqueeRepeatLimit = -1
        vh.title.isSelected = false

        val previewThumb = vh.thumbnail
        vh.container.setOnTouchListener { v, event ->
            // Held: Kick's short preview of the stream plays over its picture.
            val taken = previewThumb != null && dev.xacnio.kciktv.mobile.ui.home.CardPreview.onTouch(
                v, previewThumb, { channel.id.toLongOrNull() }, event,
            )
            when (event.action) {
                MotionEvent.ACTION_DOWN -> {
                    vh.title.isSelected = true
                }
                MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                    vh.title.isSelected = false
                }
            }
            taken
        }

        vh.container.setOnClickListener {
            onItemClick(position)
        }
        
        // Avatar click opens channel profile instead of stream
        vh.avatar.setOnClickListener {
            onProfileClick?.invoke(channel) ?: onItemClick(position)
        }
    }

    override fun getItemCount(): Int {
        return if (isLoading) 12
        else if (isLoadingMore) channels.size + 4
        else channels.size
    }

    fun updateSelection(newSlug: String?) {
        val oldSlug = selectedSlug
        selectedSlug = newSlug

        val oldPos = channels.indexOfFirst { it.slug == oldSlug }
        val newPos = channels.indexOfFirst { it.slug == newSlug }

        if (oldPos != -1) notifyItemChanged(oldPos)
        if (newPos != -1) notifyItemChanged(newPos)
    }

}
