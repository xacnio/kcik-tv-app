package dev.xacnio.kciktv.shared.data.chat

import dev.xacnio.kciktv.shared.data.model.ChatMessage
import dev.xacnio.kciktv.shared.data.model.ChatSender

/**
 * A reply's quoted sender and text come from the replier's client, so anyone can claim to quote
 * anyone. Every received message is remembered here; a reply whose original was received shows
 * that original instead, and only such replies count as "replied to you".
 */
object ReplyQuotes {
    private const val MAX = 3000

    private class Seen(val sender: ChatSender, val content: String)

    private val seen = object : LinkedHashMap<String, Seen>(256, 0.75f, true) {
        override fun removeEldestEntry(eldest: MutableMap.MutableEntry<String, Seen>?): Boolean = size > MAX
    }

    /** Remembers [msg] and returns it with its reply quote checked against messages received here. */
    fun resolve(msg: ChatMessage): ChatMessage {
        val meta = msg.metadata
        val resolved = if (meta == null) {
            msg
        } else {
            val original = meta.originalMessageId?.takeIf { it.isNotEmpty() && it != msg.id }?.let { id ->
                synchronized(seen) { seen[id] }
            }
            if (original != null) {
                msg.copy(metadata = meta.copy(
                    originalSender = original.sender,
                    originalMessageContent = original.content,
                    originalVerified = true
                ))
            } else if (meta.originalVerified) {
                msg.copy(metadata = meta.copy(originalVerified = false))
            } else {
                msg
            }
        }
        if (msg.id.isNotEmpty()) {
            synchronized(seen) { seen[msg.id] = Seen(msg.sender, msg.content) }
        }
        return resolved
    }

    /** [resolve] in order, so replies within [messages] (oldest first) find their originals. */
    fun resolveAll(messages: List<ChatMessage>): List<ChatMessage> = messages.map { resolve(it) }
}

/** True only when this is a reply to [username]'s message as received here, not as the replier claims. */
fun ChatMessage.isVerifiedReplyTo(username: String?): Boolean {
    if (username.isNullOrBlank()) return false
    val meta = metadata ?: return false
    return meta.originalVerified && meta.originalSender?.username.equals(username, ignoreCase = true)
}
