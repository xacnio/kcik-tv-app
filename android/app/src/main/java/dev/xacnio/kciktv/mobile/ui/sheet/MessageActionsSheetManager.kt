package dev.xacnio.kciktv.mobile.ui.sheet

import dev.xacnio.kciktv.mobile.ui.channel.ChannelLoadManager

import android.util.Log
import android.view.View
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import android.widget.Toast
import androidx.lifecycle.lifecycleScope
import com.bumptech.glide.Glide
import com.bumptech.glide.load.DataSource
import com.bumptech.glide.load.engine.GlideException
import com.bumptech.glide.request.RequestListener
import com.bumptech.glide.request.target.Target
import com.google.android.material.bottomsheet.BottomSheetDialog
import com.google.android.material.button.MaterialButton
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.shared.data.model.ChannelUserBadge
import dev.xacnio.kciktv.shared.data.model.ChatMessage
import dev.xacnio.kciktv.shared.data.model.ChatSender
import dev.xacnio.kciktv.shared.ui.utils.BadgeRenderUtils
import dev.xacnio.kciktv.shared.ui.utils.kickDate
import dev.xacnio.kciktv.shared.ui.utils.EmoteManager
import dev.xacnio.kciktv.shared.util.ShimmerDrawable
import dev.xacnio.kciktv.shared.util.TimeUtils
import kotlinx.coroutines.launch

class MessageActionsSheetManager(private val activity: MobilePlayerActivity) {
    
    private val TAG = "MessageActionsSheetManager"
    
    private val prefs get() = activity.prefs
    private val repository get() = activity.repository
    private val chatStateManager get() = activity.chatStateManager
    
    var messageActionsSheet: BottomSheetDialog? = null
        private set
    
    var selectedMessage: ChatMessage? = null
        private set
    
    fun showMessageActionsSheet(message: ChatMessage) {
        Log.d(TAG, "Showing message actions for: ${message.sender.username}")
        selectedMessage = message
        
        val sheetView = activity.layoutInflater.inflate(R.layout.bottom_sheet_message_actions, null)
        Log.d(TAG, "Inflated action sheet view")
        messageActionsSheet = dev.xacnio.kciktv.mobile.ui.glass.GlassSheet.dialog(activity).apply {
            setContentView(sheetView)
            
            window?.findViewById<View>(com.google.android.material.R.id.design_bottom_sheet)
                ?.setBackgroundColor(android.graphics.Color.TRANSPARENT)
        }
        
        sheetView.findViewById<TextView>(R.id.previewUsername)?.apply {
            text = message.sender.username
            try {
                val color = message.sender.color?.let { android.graphics.Color.parseColor(it) } ?: 0xFF53FC18.toInt()
                setTextColor(color)
            } catch (_: Exception) {
                setTextColor(0xFF53FC18.toInt())
            }
        }
        sheetView.findViewById<TextView>(R.id.previewMessage)?.let { previewText ->
            val emoteSize = (previewText.textSize * 1.5f).toInt()
            EmoteManager.renderEmoteText(previewText, message.content, emoteSize)
        }
        
        sheetView.findViewById<View>(R.id.btnCopyMessageInSheet)?.setOnClickListener {
            try {
                val clipboard = activity.getSystemService(android.content.Context.CLIPBOARD_SERVICE) as android.content.ClipboardManager
                val clip = android.content.ClipData.newPlainText("Kick Message", message.content)
                clipboard.setPrimaryClip(clip)
                Toast.makeText(activity, activity.getString(R.string.message_copied), Toast.LENGTH_SHORT).show()
                
                it.animate().scaleX(1.2f).scaleY(1.2f).setDuration(100).withEndAction {
                    it.animate().scaleX(1.0f).scaleY(1.0f).setDuration(100).start()
                }.start()
            } catch (e: Exception) {
                Log.e(TAG, "Failed to copy message from sheet", e)
            }
        }
        
        setupMessageActionButtons(sheetView, message)
        
        loadDetailedUserInfoForSheet(sheetView, message.sender)
        
        Log.d(TAG, "Showing bottom sheet...")
        messageActionsSheet?.show()
    }
    
    private fun loadDetailedUserInfoForSheet(sheetView: View, sender: ChatSender) {
        val currentSlug = activity.currentChannel?.slug ?: return

        val avatarView = sheetView.findViewById<ImageView>(R.id.userAvatar)
        val avatarShimmer = sheetView.findViewById<View>(R.id.avatarShimmer)
        val progress = sheetView.findViewById<View>(R.id.userDetailProgress)
        val content = sheetView.findViewById<View>(R.id.userDetailContent)
        val badgesContainer = sheetView.findViewById<android.view.ViewGroup>(R.id.previewBadgesContainer)
        val infoDivider = sheetView.findViewById<View>(R.id.badgeInfoDivider)
        val followText = sheetView.findViewById<TextView>(R.id.followDateText)
        val subText = sheetView.findViewById<TextView>(R.id.subDurationText)
        val createdText = sheetView.findViewById<TextView>(R.id.accountCreatedText)
        
        val banStatusContainer = sheetView.findViewById<View>(R.id.banStatusContainer)
        val banStatusTitle = sheetView.findViewById<TextView>(R.id.banStatusTitle)
        val banStatusDetail = sheetView.findViewById<TextView>(R.id.banStatusDetail)
        val unbanButton = sheetView.findViewById<MaterialButton>(R.id.unbanButton)
        
        val actionTimeoutContainer = sheetView.findViewById<View>(R.id.actionTimeoutContainer)
        val actionBan = sheetView.findViewById<View>(R.id.actionBan)

        val shimmerDrawable = ShimmerDrawable()
        avatarShimmer?.background = shimmerDrawable

        progress?.visibility = View.VISIBLE
        content?.visibility = View.GONE

        activity.lifecycleScope.launch {
            repository.getChannelUserInfo(currentSlug, sender.username, prefs.authToken).onSuccess { u ->
                activity.runOnUiThread {
                    val profileUrl = if (!u.profilePic.isNullOrEmpty()) {
                        u.profilePic
                    } else {
                        uniffi.kciktv_mobile.defaultAvatarUrl(sender.username)
                    }
                    
                    Log.d(TAG, "Loading avatar for ${sender.username}: $profileUrl")
                    
                    Glide.with(activity)
                        .load(profileUrl)
                        .circleCrop()
                        .listener(object : RequestListener<android.graphics.drawable.Drawable> {
                            override fun onLoadFailed(
                                e: GlideException?,
                                model: Any?,
                                target: Target<android.graphics.drawable.Drawable>,
                                isFirstResource: Boolean
                            ): Boolean {
                                shimmerDrawable.stop()
                                avatarShimmer?.visibility = View.GONE
                                avatarView.visibility = View.VISIBLE
                                return false
                            }
                            
                            override fun onResourceReady(
                                resource: android.graphics.drawable.Drawable,
                                model: Any,
                                target: Target<android.graphics.drawable.Drawable>?,
                                dataSource: DataSource,
                                isFirstResource: Boolean
                            ): Boolean {
                                shimmerDrawable.stop()
                                avatarShimmer?.visibility = View.GONE
                                avatarView.visibility = View.VISIBLE
                                return false
                            }
                        })
                        .into(avatarView)

                    badgesContainer?.removeAllViews()
                    val badgeSize = (18 * activity.resources.displayMetrics.density).toInt()
                    val margin = (4 * activity.resources.displayMetrics.density).toInt()
                    
                    BadgeRenderUtils.renderAllBadgesIntoSheet(
                        activity, badgesContainer, u.badges, sender.badgesV2,
                        badgeSize, margin, chatStateManager.subscriberBadges
                    )

                    var hasInfo = false
                    
                    val followDate = u.followingSince
                    if (!followDate.isNullOrEmpty()) {
                        try {
                            val cleanDate = followDate.substringBefore(".")
                            val inputFormat = java.text.SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss", java.util.Locale.US)
                            val date = inputFormat.parse(cleanDate)
                            if (date != null) {
                                val outputFormat = java.text.SimpleDateFormat("dd.MM.yyyy HH:mm:ss", java.util.Locale.getDefault())
                                followText?.text = activity.getString(R.string.follow_date_format, outputFormat.format(date))
                                followText?.visibility = View.VISIBLE
                                hasInfo = true
                            }
                        } catch (_: Exception) {
                            followText?.text = activity.getString(R.string.follow_date_format, followDate)
                            followText?.visibility = View.VISIBLE
                            hasInfo = true
                        }
                    } else {
                        followText?.visibility = View.GONE
                    }

                    val months = u.subscribedFor ?: 0
                    if (months > 0) {
                        subText?.text = activity.getString(R.string.subscription_months_format, months)
                        subText?.visibility = View.VISIBLE
                        hasInfo = true
                    } else {
                        subText?.visibility = View.GONE
                    }

                    val created = kickDate(u.createdAt)
                    if (created != null) {
                        createdText?.text = activity.getString(R.string.account_created_format, created)
                        createdText?.visibility = View.VISIBLE
                        hasInfo = true
                    } else {
                        createdText?.visibility = View.GONE
                    }

                    infoDivider?.visibility = if (hasInfo && badgesContainer?.visibility == View.VISIBLE) View.VISIBLE else View.GONE

                    val showModerationControls = activity.isModeratorOrOwner && prefs.isLoggedIn
                    if (u.isBanned && showModerationControls) {
                        banStatusContainer?.visibility = View.VISIBLE
                        actionTimeoutContainer?.visibility = View.GONE
                        actionBan?.visibility = View.GONE
                        
                        if (u.isPermanentBan) {
                            banStatusTitle?.text = activity.getString(R.string.ban_permanent)
                        } else {
                            banStatusTitle?.text = activity.getString(R.string.ban_timeout)
                        }
                        
                        unbanButton?.text = activity.getString(R.string.action_unban)
                        
                        // Ban details from the user's record; the channel's ban list fills gaps but is big, so it's fetched only on request
                        val banSlug = activity.currentChannel?.slug.orEmpty()
                        fun renderBanDetail(banFallback: dev.xacnio.kciktv.shared.data.model.BanItem?) {
                            val detailParts = mutableListOf<String>()
                        
                            if (!u.isPermanentBan) {
                                u.banExpiresAt?.let { expiresAt ->
                                    try {
                                        val format = java.text.SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss", java.util.Locale.US)
                                        format.timeZone = java.util.TimeZone.getTimeZone("UTC")
                                        val cleanedDate = expiresAt.substringBefore(".")
                                        val expirationDate = format.parse(cleanedDate)
                                        if (expirationDate != null) {
                                            val remainingMs = expirationDate.time - System.currentTimeMillis()
                                            if (remainingMs > 0) {
                                                val remainingStr = TimeUtils.formatRemainingTime(activity, remainingMs)
                                                detailParts.add(activity.getString(R.string.ban_remaining_format, remainingStr))
                                            }
                                        }
                                    } catch (_: Exception) {}
                                }
                            }
                        
                            // banner, then bannedBy, then bannerId
                            val bannerName = u.banned?.banner?.username 
                                ?: u.banned?.bannedBy?.username 
                                ?: banFallback?.bannedBy?.username
                                ?: u.banned?.bannerId?.toString()
                        
                            if (bannerName != null) {
                                detailParts.add(activity.getString(R.string.ban_banned_by_format, bannerName))
                            }
                        
                            val reason = ChannelLoadManager.realBanReason(u.banned?.reason)
                                ?: ChannelLoadManager.realBanReason(banFallback?.banInfo?.reason)
                            if (reason != null) {
                                detailParts.add(activity.getString(R.string.ban_reason_format, reason))
                            } else if (banFallback != null) {
                                detailParts.add(activity.getString(R.string.ban_reason_format, activity.getString(R.string.ban_no_reason)))
                            }
                        
                            (u.banned?.createdAt ?: banFallback?.banInfo?.bannedAt)?.let { createdAt ->
                                try {
                                    val format = java.text.SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss", java.util.Locale.US)
                                    format.timeZone = java.util.TimeZone.getTimeZone("UTC")
                                    val cleanedDate = createdAt.substringBefore(".")
                                    val banDate = format.parse(cleanedDate)
                                    if (banDate != null) {
                                        val displayFormat = java.text.SimpleDateFormat("dd.MM.yyyy HH:mm", java.util.Locale.getDefault())
                                        detailParts.add(activity.getString(R.string.ban_date_format, displayFormat.format(banDate)))
                                    }
                                } catch (_: Exception) {}
                            }
                        
                            if (detailParts.isNotEmpty()) {
                                banStatusDetail?.text = detailParts.joinToString(" • ")
                                banStatusDetail?.visibility = View.VISIBLE
                            } else {
                                banStatusDetail?.visibility = View.GONE
                            }
                        
                        }
                        renderBanDetail(activity.channelLoadManager.cachedBanFor(banSlug, sender.username))
                        val needsList = (u.banned?.banner?.username ?: u.banned?.bannedBy?.username) == null ||
                            ChannelLoadManager.realBanReason(u.banned?.reason) == null || u.banned?.createdAt == null
                        val detailsButton = sheetView.findViewById<TextView>(R.id.banDetailsButton)
                        if (banSlug.isNotEmpty() && needsList && !activity.channelLoadManager.hasBans(banSlug)) {
                            activity.channelLoadManager.bindBanDetailsButton(detailsButton, banSlug, sender.username, sheetView) { found ->
                                renderBanDetail(found)
                            }
                        } else {
                            detailsButton?.visibility = View.GONE
                        }

                        unbanButton?.setOnClickListener {
                            unbanButton.isEnabled = false
                            val username = sender.username
                            activity.lifecycleScope.launch unbanLaunch@{
                                val channel = activity.currentChannel ?: return@unbanLaunch
                                val result = repository.unbanUser(channel.slug, username, prefs.authToken ?: "")
                                activity.runOnUiThread runOnUiThreadUnban@{
                                    unbanButton.isEnabled = true
                                    result.onSuccess {
                                        banStatusContainer?.visibility = View.GONE
                                        actionTimeoutContainer?.visibility = View.VISIBLE
                                        actionBan?.visibility = View.VISIBLE
                                        Toast.makeText(activity, R.string.mod_unban_success, Toast.LENGTH_SHORT).show()
                                    }.onFailure {
                                        Toast.makeText(activity, R.string.mod_unban_failed, Toast.LENGTH_SHORT).show()
                                    }
                                }
                            }
                        }
                    } else {
                        banStatusContainer?.visibility = View.GONE
                        // Timeout/ban buttons stay as setupMessageActionButtons left them
                    }

                    progress?.visibility = View.GONE
                    content?.apply {
                        alpha = 0f
                        visibility = View.VISIBLE
                        animate().alpha(1f).setDuration(300).start()
                    }
                }
            }.onFailure {
                Log.e(TAG, "Failed to load detailed user info for sheet: ${it.message}")
                activity.runOnUiThread {
                    shimmerDrawable.stop()
                    avatarShimmer?.visibility = View.GONE
                    avatarView.visibility = View.VISIBLE
                    progress?.visibility = View.GONE
                }
            }
        }
    }
    
    private fun setupMessageActionButtons(sheetView: View, message: ChatMessage) {
        val replyAction = sheetView.findViewById<View>(R.id.actionReply)
        if (prefs.isLoggedIn) {
            replyAction?.visibility = View.VISIBLE
            replyAction?.setOnClickListener {
                messageActionsSheet?.dismiss()
                activity.chatReplyManager.prepareReply(message)
            }
        } else {
            replyAction?.visibility = View.GONE
        }
        
        val mentionAction = sheetView.findViewById<View>(R.id.actionMention)
        if (prefs.isLoggedIn) {
            mentionAction?.visibility = View.VISIBLE
            mentionAction?.setOnClickListener {
                messageActionsSheet?.dismiss()
                activity.chatUiManager.appendMention(message.sender.username)
            }
        } else {
            mentionAction?.visibility = View.GONE
        }
        
        sheetView.findViewById<View>(R.id.actionUserInfo)?.setOnClickListener {
            messageActionsSheet?.dismiss()
            activity.showUserActionsSheet(message.sender)
        }
        
        val showModerationControls = activity.isModeratorOrOwner && prefs.isLoggedIn
        
        sheetView.findViewById<View>(R.id.moderationDivider)?.visibility = if (showModerationControls) View.VISIBLE else View.GONE
        sheetView.findViewById<View>(R.id.actionPin)?.visibility = if (showModerationControls) View.VISIBLE else View.GONE
        sheetView.findViewById<View>(R.id.actionTimeoutContainer)?.visibility = if (showModerationControls) View.VISIBLE else View.GONE
        sheetView.findViewById<View>(R.id.actionBan)?.visibility = if (showModerationControls) View.VISIBLE else View.GONE
        sheetView.findViewById<View>(R.id.actionDelete)?.visibility = if (showModerationControls) View.VISIBLE else View.GONE
        
        if (showModerationControls) {
            sheetView.findViewById<View>(R.id.actionPin)?.setOnClickListener {
                messageActionsSheet?.dismiss()
                activity.chatModerationManager.pinMessageToChannel(message)
            }
            
            sheetView.findViewById<View>(R.id.actionDelete)?.setOnClickListener {
                messageActionsSheet?.dismiss()
                activity.chatModerationManager.deleteMessageFromChat(message)
            }
            
            sheetView.findViewById<View>(R.id.actionBan)?.setOnClickListener {
                messageActionsSheet?.dismiss()
                activity.chatModerationManager.showBanConfirmationDialog(message.sender.username)
            }
            // Long press: the same, but asks for a reason
            sheetView.findViewById<View>(R.id.actionBan)?.setOnLongClickListener {
                messageActionsSheet?.dismiss()
                activity.chatModerationManager.showBanConfirmationDialog(message.sender.username, withReason = true)
                true
            }
            
            setupTimeoutButtons(sheetView, message.sender.username)
        }
    }
    
    private fun setupTimeoutButtons(sheetView: View, username: String) {
        val timeouts = mapOf(
            R.id.timeout1min to 1,
            R.id.timeout5min to 5,
            R.id.timeout1hour to 60,
            R.id.timeout1day to 1440,
            R.id.timeout1week to 10080
        )
        
        timeouts.forEach { (viewId, duration) ->
            sheetView.findViewById<View>(viewId)?.setOnClickListener {
                messageActionsSheet?.dismiss()
                activity.chatModerationManager.timeoutUserFromChat(username, duration)
            }
        }
    }
    
    fun dismiss() {
        messageActionsSheet?.dismiss()
        messageActionsSheet = null
        selectedMessage = null
    }
}
