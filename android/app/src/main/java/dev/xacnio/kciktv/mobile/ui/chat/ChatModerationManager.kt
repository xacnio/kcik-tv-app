package dev.xacnio.kciktv.mobile.ui.chat

import android.app.AlertDialog
import android.widget.Toast
import androidx.lifecycle.lifecycleScope
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.shared.data.model.ChatMessage
import dev.xacnio.kciktv.shared.util.TimeUtils
import kotlinx.coroutines.launch
import java.text.SimpleDateFormat
import java.util.Locale

class ChatModerationManager(private val activity: MobilePlayerActivity) {

    private val prefs get() = activity.prefs
    private val repository get() = activity.repository
    private val currentChannel get() = activity.currentChannel
    private val currentChatroom get() = activity.chatStateManager.currentChatroom

    fun pinMessageToChannel(message: ChatMessage) {
        AlertDialog.Builder(activity)
            .setTitle(R.string.mod_pin_confirm_title)
            .setMessage(R.string.mod_pin_confirm_msg)
            .setPositiveButton(R.string.action_pin) { _, _ ->
                performPinMessage(message)
            }
            .setNegativeButton(R.string.cancel, null)
            .show()
    }

    private fun performPinMessage(message: ChatMessage) {
        val token = prefs.authToken ?: return
        val slug = currentChannel?.slug ?: return
        val chatroomId = currentChatroom?.id ?: 0

        val messageJson = """
        {
            "id": "${message.id}",
            "chatroom_id": $chatroomId,
            "content": "${message.content.replace("\"", "\\\"")}",
            "type": "message",
            "created_at": "${SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss+00:00", Locale.US).format(java.util.Date(message.createdAt))}",
            "sender": {
                "id": ${message.sender.id},
                "username": "${message.sender.username}",
                "slug": "${message.sender.username.lowercase()}",
                "identity": {
                    "color": "${message.sender.color ?: "#53FC18"}",
                    "badges": [${message.sender.badges?.joinToString(",") { 
                        """{"type":"${it.type}","text":"${it.text ?: ""}","count":${it.count ?: 0},"active":true}"""
                    } ?: ""}]
                }
            }
        }
        """.trimIndent()
        
        activity.lifecycleScope.launch {
            repository.pinMessage(slug, token, messageJson).onSuccess {
                activity.runOnUiThread {
                    Toast.makeText(activity, activity.getString(R.string.message_pinned), Toast.LENGTH_SHORT).show()
                }
            }.onFailure { error ->
                activity.runOnUiThread {
                    Toast.makeText(activity, activity.getString(R.string.error_format, error.message), Toast.LENGTH_SHORT).show()
                }
            }
        }
    }

    fun deleteMessageFromChat(message: ChatMessage) {
        val token = prefs.authToken ?: return
        val chatroomId = currentChatroom?.id ?: return
        
        AlertDialog.Builder(activity)
            .setTitle(R.string.action_delete_message)
            .setMessage(R.string.delete_message_confirm_msg)
            .setPositiveButton(R.string.action_delete) { _, _ ->
                activity.lifecycleScope.launch {
                    repository.deleteMessage(chatroomId, message.id, token).onSuccess {
                        activity.runOnUiThread {
                            Toast.makeText(activity, R.string.mod_delete_success, Toast.LENGTH_SHORT).show()
                            activity.chatUiManager.chatAdapter.markMessageAsDeleted(message.id)
                        }
                    }.onFailure { error ->
                        activity.runOnUiThread {
                            Toast.makeText(activity, activity.getString(R.string.chat_error_generic, error.message ?: ""), Toast.LENGTH_SHORT).show()
                        }
                    }
                }
            }
            .setNegativeButton(R.string.cancel, null)
            .show()
    }

    fun timeoutUserFromChat(username: String, durationMinutes: Int) {
        val token = prefs.authToken ?: return
        val slug = currentChannel?.slug ?: return
        
        activity.lifecycleScope.launch {
            repository.timeoutUser(slug, username, durationMinutes, token).onSuccess {
                activity.runOnUiThread {
                    val durationStr = TimeUtils.formatDuration(activity, durationMinutes)
                    Toast.makeText(activity, activity.getString(R.string.mod_timeout_success, durationStr), Toast.LENGTH_SHORT).show()
                }
            }.onFailure { error ->
                activity.runOnUiThread {
                    val localizedMsg = getLocalizedModerationError(error.message ?: "")
                    Toast.makeText(activity, localizedMsg, Toast.LENGTH_SHORT).show()
                }
            }
        }
    }

    /** Asks before banning, with the option to cross-ban in every channel the viewer moderates.
     *  [withReason] opens a reason field (long press on Ban); null [slug] means the player's channel. */
    fun showBanConfirmationDialog(username: String, slug: String? = null, withReason: Boolean = false) {
        val sheet = dev.xacnio.kciktv.mobile.ui.chats.SecureSheet.open(
            activity,
            activity.getString(if (withReason) R.string.ban_with_reason else R.string.mod_ban_confirm_title),
            activity.getString(R.string.mod_ban_confirm_msg, username),
            R.drawable.ic_block,
            dev.xacnio.kciktv.mobile.ui.chats.SecureSheet.RED,
        )
        val origin = slug?.takeIf { it.isNotEmpty() } ?: currentChannel?.slug
        val reasonField = if (withReason) {
            dev.xacnio.kciktv.mobile.ui.chats.SecureSheet.field(
                activity,
                activity.getString(R.string.xban_reason),
                activity.getString(R.string.ban_reason_hint),
                R.drawable.ic_chat_write,
            ).also {
                it.edit.inputType = android.text.InputType.TYPE_CLASS_TEXT or android.text.InputType.TYPE_TEXT_FLAG_CAP_SENTENCES
                dev.xacnio.kciktv.mobile.ui.chats.SecureSheet.add(sheet, it.view, 16f)
            }
        } else null
        if (origin != null) {
            dev.xacnio.kciktv.mobile.ui.chats.SecureSheet.add(
                sheet,
                dev.xacnio.kciktv.mobile.ui.chats.SecureSheet.button(activity, activity.getString(R.string.xban_title), icon = R.drawable.ic_shield).apply {
                    setOnClickListener {
                        sheet.dismiss()
                        CrossBanSheet.show(activity, username, origin, reasonField?.text.orEmpty())
                    }
                    layoutParams = android.widget.LinearLayout.LayoutParams(android.view.ViewGroup.LayoutParams.MATCH_PARENT, (46 * activity.resources.displayMetrics.density).toInt())
                    // How many channels it would reach, once Kick's list is in.
                    val button = this
                    val token = prefs.authToken
                    if (token != null) activity.lifecycleScope.launch {
                        CrossBanSheet.channels(token, prefs.username.orEmpty().lowercase()).onSuccess { list ->
                            button.text = activity.getString(R.string.xban_with_count, CrossBanSheet.count(list, origin))
                        }
                    }
                },
                18f,
            )
        }
        dev.xacnio.kciktv.mobile.ui.chats.SecureSheet.actions(
            sheet,
            activity.getString(R.string.cancel),
            activity.getString(R.string.mod_ban_confirm_title),
            dev.xacnio.kciktv.mobile.ui.chats.SecureSheet.RED,
        ) {
            sheet.dismiss()
            banUserFromChat(username, slug, reasonField?.text)
        }
        sheet.show()
        if (reasonField != null) {
            sheet.dialog.window?.setSoftInputMode(android.view.WindowManager.LayoutParams.SOFT_INPUT_STATE_VISIBLE)
            reasonField.edit.requestFocus()
        }
    }

    fun banUserFromChat(username: String, channel: String? = null, reason: String? = null) {
        val token = prefs.authToken ?: return
        val slug = channel?.takeIf { it.isNotEmpty() } ?: currentChannel?.slug ?: return
        
        activity.lifecycleScope.launch {
            repository.banUser(slug, username, token, reason).onSuccess {
                activity.runOnUiThread {
                    Toast.makeText(activity, activity.getString(R.string.mod_ban_success, username), Toast.LENGTH_SHORT).show()
                }
            }.onFailure { error ->
                activity.runOnUiThread {
                    val localizedMsg = getLocalizedModerationError(error.message ?: "")
                    Toast.makeText(activity, localizedMsg, Toast.LENGTH_SHORT).show()
                }
            }
        }
    }
    
    private fun getLocalizedModerationError(error: String): String {
        return when {
            error.contains("You can not ban a moderator", ignoreCase = true) -> 
                activity.getString(R.string.error_cannot_ban_moderator)
            else -> activity.getString(R.string.error_moderation_failed_reason, error)
        }
    }
}
