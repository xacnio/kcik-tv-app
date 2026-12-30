package dev.xacnio.kciktv.shared.data.model

import com.google.gson.annotations.SerializedName

/** Channel, global or emoji set. */
data class EmoteCategory(
    @SerializedName("id") val id: Any?, // Long for channels, String for global/emoji
    @SerializedName("slug") val slug: String? = null,
    @SerializedName("name") val name: String? = null,
    @SerializedName("emotes") val emotes: List<Emote> = emptyList(),
    @SerializedName("user") val user: EmoteUser? = null,
    val isModEmoteOnly: Boolean = false,
    val isRecents: Boolean = false
) {
    val displayName: String
        get() = when {
            slug != null -> user?.username ?: slug
            name != null -> name
            else -> "Unknown"
        }
    
    val isChannelEmotes: Boolean
        get() = slug != null
    
    val isGlobal: Boolean
        get() = name == "Global"
    
    val isEmoji: Boolean
        get() = name == "Emojis"

    // Prefix match: Kick ships variants of the "Collectibles" category name.
    val isCollectibles: Boolean
        get() = name?.startsWith("Collectibles", ignoreCase = true) == true
    
    val profilePic: String?
        get() = user?.profilePic
}

data class Emote(
    @SerializedName("id") val id: Long,
    @SerializedName("channel_id") val channelId: Long? = null,
    @SerializedName("name") val name: String,
    @SerializedName("subscribers_only") val subscribersOnly: Boolean = false
) {
    val imageUrl: String
        get() = "https://files.kick.com/emotes/$id/fullsize"
}

data class EmoteUser(
    @SerializedName("id") val id: Long,
    @SerializedName("username") val username: String,
    @SerializedName("profile_pic") val profilePic: String? = null
)
