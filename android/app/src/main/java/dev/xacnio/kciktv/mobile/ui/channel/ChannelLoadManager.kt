package dev.xacnio.kciktv.mobile.ui.channel

import android.util.Log
import android.widget.Toast
import androidx.lifecycle.lifecycleScope
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.shared.data.model.ChannelItem
import kotlinx.coroutines.async
import kotlinx.coroutines.launch

class ChannelLoadManager(private val activity: MobilePlayerActivity) {

    companion object {
        private const val TAG = "ChannelLoadManager"

        /** A ban reason worth showing: Kick fills empty ones with "No reason provided". */
        fun realBanReason(reason: String?): String? =
            reason?.trim()?.takeIf { it.isNotEmpty() && !it.equals("No reason provided", ignoreCase = true) }
    }

    private val prefs get() = activity.prefs
    private val repository get() = activity.repository


    fun loadChannelBySlug(slug: String) {
        val token = prefs.authToken

        // Pre-fetch chat info and /me in parallel — both only need the slug
        val chatInfoDeferred = activity.lifecycleScope.async { repository.getChatInfo(slug, token) }
        val userMeDeferred = if (prefs.isLoggedIn && token != null) {
            activity.lifecycleScope.async { repository.getChannelUserMe(slug, token) }
        } else null

        activity.lifecycleScope.launch {
            activity.showLoading()

            val result = repository.getChannelDetails(slug)
            result.onSuccess { channelDetail ->
                val newChannel = ChannelItem(
                    id = (channelDetail.id ?: 0L).toString(),
                    slug = channelDetail.slug ?: slug,
                    username = channelDetail.user?.username ?: slug,
                    title = channelDetail.livestream?.sessionTitle ?: "",
                    categoryName = channelDetail.livestream?.categories?.firstOrNull()?.name,
                    categorySlug = channelDetail.livestream?.categories?.firstOrNull()?.slug,
                    viewerCount = channelDetail.livestream?.viewerCount ?: 0,
                    isLive = channelDetail.livestream != null,
                    profilePicUrl = channelDetail.user?.profilePic,
                    thumbnailUrl = channelDetail.livestream?.thumbnail?.url,
                    playbackUrl = channelDetail.playbackUrl,
                    language = null
                )

                activity.runOnUiThread {
                    activity.isSubscriptionEnabled = channelDetail.subscriptionEnabled == true
                    // No hideLoading(): playChannel() re-shows it.
                    // Pre-fetched results let startChannelSession skip duplicate calls
                    activity.sessionManager.pendingChatInfoDeferred = chatInfoDeferred
                    activity.sessionManager.pendingUserMeDeferred = userMeDeferred
                    activity.playChannel(newChannel)
                }
            }.onFailure {
                chatInfoDeferred.cancel()
                userMeDeferred?.cancel()
                activity.runOnUiThread {
                    activity.hideLoading()
                    Toast.makeText(
                        activity,
                        activity.getString(R.string.channel_not_found, slug),
                        Toast.LENGTH_SHORT
                    ).show()
                }
            }
        }
    }

    fun playCurrentChannel() {
        activity.currentChannel?.let {
            activity.playChannel(it)
        }
    }

    /** Fetches the whole list now; the user sheet uses [banFor], which fetches lazily. */
    fun fetchCurrentChannelBans(slug: String) {
        activity.lifecycleScope.launch { loadBans(slug) }
    }

    // The channel's ban list is big (thousands of entries, seconds to download): it is fetched
    // once per channel, and only when a moderator opens a banned user whose record lacks details.
    private var bansSlug: String? = null
    private var bansLoad: kotlinx.coroutines.Deferred<List<dev.xacnio.kciktv.shared.data.model.BanItem>>? = null

    fun hasBans(slug: String): Boolean = bansSlug == slug && bansLoad?.isCompleted == true

    fun cachedBanFor(slug: String, username: String): dev.xacnio.kciktv.shared.data.model.BanItem? =
        if (bansSlug == slug) activity.currentChannelBans.find { it.bannedUser?.username.equals(username, ignoreCase = true) } else null

     /** A tap downloads the channel's ban list (once per channel) and passes the user's entry to [onFound]. */
    fun bindBanDetailsButton(
        button: android.widget.TextView?,
        slug: String,
        username: String,
        sheet: android.view.View,
        onFound: (dev.xacnio.kciktv.shared.data.model.BanItem) -> Unit,
    ) {
        button ?: return
        button.visibility = android.view.View.VISIBLE
        button.isEnabled = true
        button.text = activity.getString(R.string.ban_details_show)
        val px = (12 * activity.resources.displayMetrics.density).toInt()
        val chevron = androidx.core.content.ContextCompat.getDrawable(activity, R.drawable.ic_chevron_right)?.mutate()?.apply {
            setBounds(0, 0, px, px)
            setTint(0xB3FFFFFF.toInt())
        }
        button.setCompoundDrawablesRelative(null, null, chevron, null)
        button.setOnClickListener {
            button.isEnabled = false
            button.text = activity.getString(R.string.loading)
            button.setCompoundDrawablesRelative(null, null, null, null)
            activity.lifecycleScope.launch {
                val found = banFor(slug, username)
                if (!sheet.isAttachedToWindow) return@launch
                if (found != null) {
                    onFound(found)
                    button.visibility = android.view.View.GONE
                } else {
                    button.text = activity.getString(R.string.ban_details_not_found)
                }
            }
        }
    }

    suspend fun banFor(slug: String, username: String): dev.xacnio.kciktv.shared.data.model.BanItem? =
        loadBans(slug).find { it.bannedUser?.username.equals(username, ignoreCase = true) }

    private suspend fun loadBans(slug: String): List<dev.xacnio.kciktv.shared.data.model.BanItem> {
        val token = prefs.authToken ?: return emptyList()
        val running = bansLoad?.takeIf { bansSlug == slug }
        val load = running ?: activity.lifecycleScope.async {
            repository.getBans(slug, token).getOrElse {
                Log.e(TAG, "Failed to fetch bans for $slug")
                emptyList()
            }.also { if (bansSlug == slug) activity.currentChannelBans = it }
        }.also {
            bansSlug = slug
            bansLoad = it
            activity.currentChannelBans = emptyList()
        }
        return load.await()
    }
}
