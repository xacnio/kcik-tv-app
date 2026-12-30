package dev.xacnio.kciktv.mobile.ui.player

import android.util.Log
import androidx.appcompat.app.AlertDialog
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.shared.data.model.ChannelItem

class InfoPanelManager(private val activity: MobilePlayerActivity) {

    private val binding get() = activity.binding
    private val prefs get() = activity.prefs
    private val channelProfileManager get() = activity.channelProfileManager

    companion object {
        private const val TAG = "InfoPanelManager"
    }

    /** Pushes the follow state to the channel profile screen's follow button. */
    fun updateFollowButtonState() {
        if (activity.isChannelOwner) return
        if (prefs.authToken.isNullOrEmpty()) return
        channelProfileManager.updateChannelProfileFollowButton(activity.currentIsFollowing)
    }

    fun setupInfoPanelListeners() {
        binding.infoPanelContent.setOnClickListener {
            activity.currentChannel?.slug?.let { slug -> channelProfileManager.openChannelProfile(slug) }
        }

        binding.infoProfileImage.setOnClickListener {
            activity.currentChannel?.slug?.let { slug -> channelProfileManager.openChannelProfile(slug) }
        }

        binding.infoChannelName.setOnClickListener {
            activity.currentChannel?.slug?.let { slug -> channelProfileManager.openChannelProfile(slug) }
        }

        binding.infoStreamTitle.setOnClickListener {
            activity.currentChannel?.slug?.let { slug -> channelProfileManager.openChannelProfile(slug) }
        }

        binding.infoCategoryName.setOnClickListener {
            activity.currentChannel?.slug?.let { slug -> channelProfileManager.openChannelProfile(slug) }
        }

    }

    fun followChannel(channel: ChannelItem) {
        val token = prefs.authToken ?: return

        if (channelProfileManager.isChannelProfileVisible) {
            channelProfileManager.showChannelProfileFollowLoading()
        }

        Log.d(TAG, "Starting Follow via WebView...")
        activity.performFollowViaWebView(channel.slug, token, true)
    }

    fun showUnfollowDialog(channel: ChannelItem) {
        AlertDialog.Builder(activity)
            .setTitle(activity.getString(R.string.unfollow_confirm_title, channel.username))
            .setPositiveButton(R.string.yes) { _, _ ->
                unfollowChannel(channel)
            }
            .setNegativeButton(R.string.cancel, null)
            .show()
    }

    private fun unfollowChannel(channel: ChannelItem) {
        val token = prefs.authToken ?: return

        if (channelProfileManager.isChannelProfileVisible) {
            channelProfileManager.showChannelProfileFollowLoading()
        }

        Log.d(TAG, "Starting Unfollow via WebView...")
        activity.performFollowViaWebView(channel.slug, token, false)
    }
}
