package dev.xacnio.kciktv.mobile.ui.chat

import android.os.Handler
import android.os.Looper
import android.view.View
import android.widget.Toast
import androidx.recyclerview.widget.LinearLayoutManager
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.shared.data.model.ChatMessage

class ChatReplyManager(private val activity: MobilePlayerActivity) {

    private val prefs get() = activity.prefs
    private val binding get() = activity.binding
    private val chatAdapter get() = activity.chatAdapter
    private val chatUiManager get() = activity.chatUiManager

    fun prepareReply(message: ChatMessage) {
        if (!prefs.isLoggedIn) {
            Toast.makeText(activity, activity.getString(R.string.login_required_chat), Toast.LENGTH_SHORT).show()
            return
        }

        activity.currentReplyMessageId = message.id

        binding.replyContainer.visibility = View.VISIBLE
        binding.replyUsername.text = activity.getString(R.string.chat_replying_to, "@${message.sender.username}")
        showPreview(message)
        binding.replyCloseButton.setOnClickListener {
            cancelReply()
        }

        binding.chatInput.postDelayed({
            binding.chatInput.requestFocus()
            val imm = activity.getSystemService(android.content.Context.INPUT_METHOD_SERVICE) as android.view.inputmethod.InputMethodManager
            imm.showSoftInput(binding.chatInput, android.view.inputmethod.InputMethodManager.SHOW_IMPLICIT)
        }, 200)
    }

    fun cancelReply() {
        activity.currentReplyMessageId = null
        binding.replyContainer.visibility = View.GONE
        binding.replyUsername.text = ""
        previewToken++
        binding.replyMessage.text = ""
        binding.replyMessage.visibility = View.GONE
    }

    private var previewToken = 0

    /** One-line preview of the replied message; emotes load after the text and a newer reply cancels older loads. */
    fun showPreview(message: ChatMessage) {
        val view = binding.replyMessage
        val content = message.content.trim()
        val token = ++previewToken
        if (content.isEmpty()) {
            view.text = ""
            view.visibility = View.GONE
            return
        }
        val size = (view.textSize * 1.25f).toInt()
        val builder = android.text.SpannableStringBuilder()
        val emotes = mutableListOf<Triple<Int, String, String>>() // start, id, name
        var last = 0
        for (m in EMOTE.findAll(content)) {
            builder.append(content, last, m.range.first)
            emotes += Triple(builder.length, m.groupValues[1], m.groupValues[2])
            builder.append(m.groupValues[2])
            last = m.range.last + 1
        }
        builder.append(content, last, content.length)
        view.text = builder
        view.visibility = View.VISIBLE
        val spanned = android.text.SpannableStringBuilder(builder)
        emotes.forEach { (start, id, name) ->
            com.bumptech.glide.Glide.with(view)
                .load("https://files.kick.com/emotes/$id/fullsize")
                .into(object : com.bumptech.glide.request.target.CustomTarget<android.graphics.drawable.Drawable>(size, size) {
                    override fun onResourceReady(
                        resource: android.graphics.drawable.Drawable,
                        transition: com.bumptech.glide.request.transition.Transition<in android.graphics.drawable.Drawable>?,
                    ) {
                        if (token != previewToken) return
                        val w = if (resource.intrinsicHeight > 0) size * resource.intrinsicWidth / resource.intrinsicHeight else size
                        resource.setBounds(0, 0, w.coerceAtLeast(1), size)
                        spanned.setSpan(
                            android.text.style.ImageSpan(resource, android.text.style.DynamicDrawableSpan.ALIGN_BASELINE),
                            start, start + name.length, android.text.Spanned.SPAN_EXCLUSIVE_EXCLUSIVE,
                        )
                        view.text = android.text.SpannableStringBuilder(spanned)
                    }

                    override fun onLoadCleared(placeholder: android.graphics.drawable.Drawable?) {}
                })
        }
    }

    private companion object {
        val EMOTE = Regex("""\[emote:(\d+):([^\]]+)]""")
    }

    fun scrollToRepliedMessage(messageId: String) {
        val position = chatAdapter.currentList.indexOfFirst { it.id == messageId }
        if (position != -1) {
            chatUiManager.isChatAutoScrollEnabled = false
            binding.chatJumpToBottom.visibility = View.VISIBLE

            val layoutManager = binding.chatRecyclerView.layoutManager as LinearLayoutManager
            val offset = binding.chatRecyclerView.height / 2
            layoutManager.scrollToPositionWithOffset(position, offset)

            chatAdapter.highlightMessage(messageId)

            Handler(Looper.getMainLooper()).postDelayed({
                chatAdapter.highlightMessage(null)
            }, 2000)

        } else {
        }
    }
}
