package dev.xacnio.kciktv.mobile.ui.chat

import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.shared.data.model.ChatMessage
import dev.xacnio.kciktv.shared.data.model.ChatSender
import dev.xacnio.kciktv.shared.data.model.MessageType

class ChatSystemMessageManager(private val activity: MobilePlayerActivity) {

    private val binding get() = activity.binding
    private val chatUiManager get() = activity.chatUiManager
    private val chatAdapter get() = activity.chatAdapter

    fun addSystemMessage(content: String, iconResId: Int? = null) {
        activity.runOnUiThread {
            val systemMessage = ChatMessage(
                id = "system_${System.nanoTime()}",
                content = content,
                sender = ChatSender(0, activity.getString(R.string.chat_system_username), null, null),
                type = MessageType.SYSTEM,
                iconResId = iconResId
            )
            chatUiManager.chatAdapter.addMessages(listOf(systemMessage))
            if (chatUiManager.isChatAutoScrollEnabled) {
                scrollToBottom()
            }
        }
    }

    fun addInfoMessage(content: String) {
        activity.runOnUiThread {
            val infoMessage = ChatMessage(
                id = "info_${System.nanoTime()}",
                content = content,
                sender = ChatSender(0, activity.getString(R.string.chat_system_username), null, null),
                type = MessageType.INFO
            )
            chatUiManager.chatAdapter.addMessages(listOf(infoMessage))
            if (chatUiManager.isChatAutoScrollEnabled) {
                scrollToBottom()
            }
        }
    }

    fun scrollToBottom() {
        val count = chatAdapter.itemCount
        if (count > 0) {
            binding.chatRecyclerView.post {
                binding.chatRecyclerView.scrollToPosition(count - 1)
            }
        }
    }
}
