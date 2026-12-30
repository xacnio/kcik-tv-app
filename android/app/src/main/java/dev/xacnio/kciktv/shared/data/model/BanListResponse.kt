package dev.xacnio.kciktv.shared.data.model

import com.google.gson.annotations.SerializedName

/** GET /api/v2/channels/{slug}/bans returns a bare list of these. */
data class BanItem(
    @SerializedName("banned_user")
    val bannedUser: BanUserInfo?,
    
    @SerializedName("banned_by")
    val bannedBy: BanUserInfo?,
    
    @SerializedName("ban")
    val banInfo: BanDetails?
)

data class BanUserInfo(
    @SerializedName("id")
    val id: Long?,
    
    @SerializedName("username")
    val username: String?,
    
    @SerializedName("profile_pic")
    val profilePic: String?
)

data class BanDetails(
    @SerializedName("reason")
    val reason: String?,
    
    @SerializedName("banned_at")
    val bannedAt: String?,
    
    @SerializedName("permanent")
    val permanent: Boolean?,
    
    @SerializedName("expires_at")
    val expiresAt: String?
)
