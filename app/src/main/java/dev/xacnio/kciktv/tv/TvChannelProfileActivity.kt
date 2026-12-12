/**
 * File: TvChannelProfileActivity.kt
 *
 * Description: Channel profile for Android TV: channel header, follow / watch live
 * actions and a row of past broadcasts (VODs) that open in [TvVodPlayerActivity].
 *
 * Author: Xacnio
 *
 */
package dev.xacnio.kciktv.tv

import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.view.LayoutInflater
import android.view.View
import android.view.ViewGroup
import android.widget.ImageView
import android.widget.ProgressBar
import android.widget.TextView
import android.widget.Toast
import androidx.fragment.app.FragmentActivity
import androidx.lifecycle.lifecycleScope
import androidx.recyclerview.widget.LinearLayoutManager
import androidx.recyclerview.widget.RecyclerView
import com.bumptech.glide.Glide
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.databinding.ActivityTvChannelProfileBinding
import dev.xacnio.kciktv.shared.data.model.ChannelClip
import dev.xacnio.kciktv.shared.data.model.ChannelDetailResponse
import dev.xacnio.kciktv.shared.data.model.ListChannelVideo
import dev.xacnio.kciktv.shared.data.prefs.AppPreferences
import dev.xacnio.kciktv.shared.data.repository.ChannelRepository
import dev.xacnio.kciktv.shared.util.DateParseUtils
import kotlinx.coroutines.launch
import java.util.Locale

class TvChannelProfileActivity : FragmentActivity() {

    companion object {
        const val EXTRA_SLUG = "slug"
        private const val EXTRA_NAME = "name"
        private const val EXTRA_AVATAR = "avatar"

        /** Result code when the user chose "Watch live"; the data carries [EXTRA_SLUG]. */
        const val RESULT_WATCH_LIVE = RESULT_FIRST_USER + 1

        fun intent(context: Context, slug: String, name: String? = null, avatarUrl: String? = null): Intent =
            Intent(context, TvChannelProfileActivity::class.java)
                .putExtra(EXTRA_SLUG, slug)
                .putExtra(EXTRA_NAME, name)
                .putExtra(EXTRA_AVATAR, avatarUrl)
    }

    private lateinit var binding: ActivityTvChannelProfileBinding
    private lateinit var prefs: AppPreferences
    private val repository = ChannelRepository()
    private lateinit var slug: String
    private var details: ChannelDetailResponse? = null
    private var isFollowing = false
    private val adapter = CardAdapter { binding.profileVideoList }
    private val clipAdapter = CardAdapter { binding.profileClipList }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        binding = ActivityTvChannelProfileBinding.inflate(layoutInflater)
        setContentView(binding.root)
        prefs = AppPreferences(this)

        slug = intent.getStringExtra(EXTRA_SLUG)?.trim()?.lowercase().orEmpty()
        if (slug.isEmpty()) {
            finish()
            return
        }

        binding.profileName.text = intent.getStringExtra(EXTRA_NAME) ?: slug
        intent.getStringExtra(EXTRA_AVATAR)?.let { loadAvatar(it) }

        binding.profileVideoList.layoutManager = LinearLayoutManager(this, LinearLayoutManager.HORIZONTAL, false)
        binding.profileVideoList.adapter = adapter
        binding.profileClipList.layoutManager = LinearLayoutManager(this, LinearLayoutManager.HORIZONTAL, false)
        binding.profileClipList.adapter = clipAdapter

        binding.btnProfileWatchLive.setOnClickListener {
            setResult(RESULT_WATCH_LIVE, Intent().putExtra(EXTRA_SLUG, slug))
            finish()
        }
        binding.btnProfileFollow.setOnClickListener { toggleFollow() }

        loadChannel()
        loadVideos()
        loadClips()
    }

    override fun onResume() {
        super.onResume()
        // Watch progress may have changed in the VOD player. A payload keeps the same
        // view holders, so the focused card stays focused.
        adapter.notifyItemRangeChanged(0, adapter.itemCount, "progress")
    }

    private fun loadChannel() {
        lifecycleScope.launch {
            repository.getChannelDetails(slug).onSuccess { d ->
                details = d
                bindHeader(d)
            }
        }
    }

    private fun bindHeader(d: ChannelDetailResponse) {
        binding.profileName.text = d.user?.username ?: slug
        binding.profileVerified.visibility = if (d.verified == true) View.VISIBLE else View.GONE
        loadAvatar(d.getEffectiveProfilePicUrl())
        Glide.with(this).load(d.getEffectiveBannerUrl()).centerCrop().into(binding.profileBanner)

        val isLive = d.livestream != null
        binding.profileLiveBadge.visibility = if (isLive) View.VISIBLE else View.GONE
        val followers = formatFollowers(d.followersCount ?: 0)
        binding.profileMeta.text = if (isLive) {
            listOfNotNull(followers, d.livestream?.sessionTitle).joinToString("  ·  ")
        } else {
            "$followers  ·  ${getString(R.string.offline)}"
        }
        d.user?.bio?.takeIf { it.isNotBlank() }?.let {
            binding.profileBio.text = it.trim()
            binding.profileBio.visibility = View.VISIBLE
        }

        binding.btnProfileWatchLive.visibility = if (isLive) View.VISIBLE else View.GONE
        if (prefs.isLoggedIn) {
            isFollowing = d.following == true
            updateFollowButton()
            binding.btnProfileFollow.visibility = View.VISIBLE
        }
        // The follow button has a start margin; drop it when it is the only action.
        (binding.btnProfileFollow.layoutParams as? ViewGroup.MarginLayoutParams)?.marginStart =
            if (isLive) (12 * resources.displayMetrics.density).toInt() else 0

        if (currentFocus == null) focusDefault()
    }

    private fun loadVideos() {
        lifecycleScope.launch {
            val result = repository.getChannelVideos(slug)
            binding.profileLoading.visibility = View.GONE
            // The ongoing broadcast is reachable through "Watch live".
            val videos = result.getOrNull().orEmpty().filter { it.isLive != true && !it.uuid.isNullOrBlank() }
            adapter.submit(videos.map { videoCard(it) })
            binding.profileEmpty.visibility = if (videos.isEmpty()) View.VISIBLE else View.GONE
            focusDefault()
        }
    }

    private fun loadClips() {
        lifecycleScope.launch {
            val clips = repository.getChannelClips(slug, sort = "view", time = "all")
                .getOrNull()?.clips.orEmpty().filter { !it.url.isNullOrBlank() }
            if (clips.isEmpty()) return@launch
            clipAdapter.submit(clips.map { clipCard(it) })
            binding.profileClipsTitle.visibility = View.VISIBLE
            binding.profileClipsFrame.visibility = View.VISIBLE
            if (currentFocus == null) focusDefault()
        }
    }

    private fun videoCard(video: ListChannelVideo) = Card(
        title = video.sessionTitle ?: getString(R.string.vod_title),
        thumbnailUrl = video.thumbnail?.src,
        durationMs = video.duration ?: 0L,
        time = video.startTime ?: video.createdAt,
        progressId = video.uuid,
        onClick = { openVideo(video) }
    )

    private fun clipCard(clip: ChannelClip) = Card(
        title = clip.title ?: getString(R.string.tab_clips),
        thumbnailUrl = clip.thumbnailUrl,
        durationMs = (clip.duration ?: 0) * 1000L,
        time = clip.createdAt,
        views = clip.views,
        onClick = { openClip(clip) }
    )

    private fun openClip(clip: ChannelClip) {
        val url = clip.url ?: return
        startActivity(
            TvVodPlayerActivity.clipIntent(
                context = this,
                clipId = clip.id,
                url = url,
                title = clip.title,
                channelName = details?.user?.username ?: binding.profileName.text?.toString(),
                channelSlug = slug
            )
        )
    }

    /** Puts focus on the first video, or on the first visible action when there are none. */
    private fun focusDefault() {
        val list = binding.profileVideoList
        if (adapter.itemCount > 0) {
            list.post { list.findViewHolderForAdapterPosition(0)?.itemView?.requestFocus() }
            return
        }
        when {
            binding.btnProfileWatchLive.visibility == View.VISIBLE -> binding.btnProfileWatchLive.requestFocus()
            binding.btnProfileFollow.visibility == View.VISIBLE -> binding.btnProfileFollow.requestFocus()
        }
    }

    private fun toggleFollow() {
        val token = prefs.authToken ?: return
        val follow = !isFollowing
        binding.btnProfileFollow.isEnabled = false
        lifecycleScope.launch {
            val result = if (follow) repository.followChannel(slug, token) else repository.unfollowChannel(slug, token)
            binding.btnProfileFollow.isEnabled = true
            result.onSuccess {
                isFollowing = follow
                updateFollowButton()
            }.onFailure {
                Toast.makeText(this@TvChannelProfileActivity, R.string.error_generic, Toast.LENGTH_SHORT).show()
            }
        }
    }

    private fun updateFollowButton() {
        binding.btnProfileFollow.setText(if (isFollowing) R.string.unfollow else R.string.follow)
    }

    private fun openVideo(video: ListChannelVideo) {
        val videoId = video.uuid ?: return
        val saved = prefs.getVodProgress(videoId)
        val resumeMs = saved?.takeIf { it.duration - it.watchedDuration > 10_000L }?.watchedDuration ?: 0L
        val d = details
        startActivity(
            TvVodPlayerActivity.intent(
                context = this,
                videoId = videoId,
                title = video.sessionTitle,
                thumbnailUrl = video.thumbnail?.src,
                channelSlug = slug,
                channelName = d?.user?.username ?: binding.profileName.text?.toString(),
                channelId = d?.id?.toString() ?: video.channelId?.toString(),
                profilePicUrl = d?.getEffectiveProfilePicUrl(),
                categoryName = video.categories?.firstOrNull()?.name,
                categorySlug = video.categories?.firstOrNull()?.slug,
                startPositionMs = resumeMs,
                streamStart = video.startTime ?: video.createdAt
            )
        )
    }

    private fun loadAvatar(url: String) {
        Glide.with(this).load(url).circleCrop().into(binding.profileAvatar)
    }

    private fun formatFollowers(count: Int): String = when {
        count >= 1_000_000 -> getString(R.string.followers_millions, count / 1_000_000.0)
        count >= 1_000 -> getString(R.string.followers_thousands, count / 1_000.0)
        else -> getString(R.string.followers_count, count)
    }

    private class Card(
        val title: String,
        val thumbnailUrl: String?,
        val durationMs: Long,
        val time: String?,
        /** VOD id whose saved watch progress is shown; null for clips. */
        val progressId: String? = null,
        val views: Int? = null,
        val onClick: () -> Unit
    )

    /** Horizontal row of VOD / clip cards. [list] is the RecyclerView it scrolls on focus. */
    private inner class CardAdapter(
        private val list: () -> RecyclerView
    ) : RecyclerView.Adapter<CardAdapter.Holder>() {

        private var items: List<Card> = emptyList()

        fun submit(cards: List<Card>) {
            items = cards
            notifyDataSetChanged()
        }

        override fun getItemCount() = items.size

        override fun onCreateViewHolder(parent: ViewGroup, viewType: Int) =
            Holder(LayoutInflater.from(parent.context).inflate(R.layout.item_tv_vod_card, parent, false))

        override fun onBindViewHolder(holder: Holder, position: Int) {
            val card = items[position]
            holder.title.text = card.title
            holder.duration.text = formatDuration(card.durationMs)
            holder.duration.visibility = if (card.durationMs > 0L) View.VISIBLE else View.GONE

            val meta = mutableListOf<String>()
            val ago = relativeTime(card.time)
            if (card.views != null) {
                meta.add(getString(R.string.clip_stats_format, formatCount(card.views), ago.orEmpty()).trimEnd(' ', '•'))
            } else {
                ago?.let { meta.add(it) }
            }
            val saved = card.progressId?.let { prefs.getVodProgress(it) }
            val percent = saved?.takeIf { it.duration > 0 }?.let { (it.watchedDuration * 100 / it.duration).toInt() }
            if (percent != null && percent > 0) {
                meta.add(getString(R.string.tv_vod_watched_percent, percent))
                holder.progress.progress = percent
                holder.progress.visibility = View.VISIBLE
            } else {
                holder.progress.visibility = View.GONE
            }
            holder.meta.text = meta.joinToString("  ·  ")

            Glide.with(holder.thumbnail).load(card.thumbnailUrl).centerCrop().into(holder.thumbnail)

            holder.itemView.setOnClickListener { card.onClick() }
            holder.itemView.setOnFocusChangeListener { v, hasFocus ->
                val scale = if (hasFocus) 1.05f else 1f
                v.animate().scaleX(scale).scaleY(scale).setDuration(150).start()
                if (hasFocus) list().smoothScrollToPosition(holder.adapterPosition.coerceAtLeast(0))
            }
        }

        inner class Holder(view: View) : RecyclerView.ViewHolder(view) {
            val thumbnail: ImageView = view.findViewById(R.id.vodThumbnail)
            val duration: TextView = view.findViewById(R.id.vodDuration)
            val progress: ProgressBar = view.findViewById(R.id.vodProgress)
            val title: TextView = view.findViewById(R.id.vodTitle)
            val meta: TextView = view.findViewById(R.id.vodMeta)
        }
    }

    private fun formatCount(n: Int): String = when {
        n >= 1_000_000 -> String.format(Locale.getDefault(), "%.1fM", n / 1_000_000.0)
        n >= 1_000 -> String.format(Locale.getDefault(), "%.1fK", n / 1_000.0)
        else -> n.toString()
    }

    private fun formatDuration(ms: Long): String {
        val total = ms / 1000
        val h = total / 3600
        val m = (total % 3600) / 60
        val s = total % 60
        return if (h > 0) String.format(Locale.US, "%d:%02d:%02d", h, m, s)
        else String.format(Locale.US, "%d:%02d", m, s)
    }

    /** "3 days ago" for Kick's "2026-12-11 23:26:07" (UTC) or ISO timestamps. */
    private fun relativeTime(value: String?): String? {
        val ms = DateParseUtils.parseIsoDate(value?.trim()?.replace(' ', 'T'))
        if (ms <= 0L) return null
        val minutes = (System.currentTimeMillis() - ms).coerceAtLeast(0L) / 60_000L
        val hours = minutes / 60
        val days = hours / 24
        return when {
            days > 365 -> getString(R.string.time_ago_years, days / 365)
            days > 30 -> getString(R.string.time_ago_months, days / 30)
            days > 0 -> getString(R.string.time_ago_days, days)
            hours > 0 -> getString(R.string.time_ago_hours, hours)
            minutes > 0 -> getString(R.string.time_ago_minutes, minutes)
            else -> getString(R.string.time_ago_just_now)
        }
    }
}
