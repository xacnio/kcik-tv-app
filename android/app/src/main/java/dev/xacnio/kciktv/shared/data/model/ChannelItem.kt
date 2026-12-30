package dev.xacnio.kciktv.shared.data.model

import android.os.Parcelable
import kotlinx.parcelize.Parcelize
import java.text.SimpleDateFormat
import java.util.TimeZone
import java.util.Locale
import dev.xacnio.kciktv.shared.data.model.ChannelDetailResponse
import dev.xacnio.kciktv.shared.data.model.ChannelItem

@Parcelize
data class ChannelItem(
    val id: String,
    val slug: String,
    val username: String,
    val title: String?,
    var viewerCount: Int,
    val thumbnailUrl: String?,
    val profilePicUrl: String?,
    val playbackUrl: String?,
    val categoryName: String?,
    val categorySlug: String?,
    val language: String?,
    val isLive: Boolean = true,
    val isMature: Boolean = false,
    val verified: Boolean = false,
    val offlineBannerUrl: String? = null,
    val startTimeMillis: Long? = null,
    val tags: List<String>? = null,
    val livestreamId: Long? = null,
    val categoryId: Long? = null,
    val livestreamSlug: String? = null,
    val chatroomId: Long? = null
) : Parcelable {
    companion object {
        fun fromLiveStreamItem(item: LiveStreamItem): ChannelItem {
            val username = item.channel?.username ?: item.channel?.user?.username ?: ""
            val profilePicUrl = item.channel?.profilePic ?: item.channel?.user?.profilePic
            val title = item.title ?: item.sessionTitle
            val categoryName = item.category?.name ?: item.categories?.firstOrNull()?.name
            val categorySlug = item.category?.slug ?: item.categories?.firstOrNull()?.slug
            val viewerCount = if (item.viewerCount > 0) item.viewerCount else (item.viewers ?: 0)
            
            val startTime = item.startTime?.let { dateStr ->
                try {
                    val cleaned = if (dateStr.contains(".")) dateStr.substringBefore(".") + "Z" else dateStr
                    val sdf = SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss'Z'", Locale.US)
                    sdf.timeZone = TimeZone.getTimeZone("UTC")
                    sdf.parse(cleaned)?.time
                } catch (e: Exception) {
                    try {
                        val sdf = SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss", Locale.US)
                        sdf.timeZone = TimeZone.getTimeZone("UTC")
                        sdf.parse(dateStr)?.time
                    } catch (e2: Exception) { null }
                }
            }

            val livestreamIdParsed = item.id.toLongOrNull()
            return ChannelItem(
                id = item.channel?.id?.toString() ?: item.id,
                slug = item.channel?.slug ?: "",
                username = username,
                title = title,
                viewerCount = viewerCount,
                thumbnailUrl = getBestImageUrl(item.thumbnail?.src, item.thumbnail?.srcset),
                profilePicUrl = profilePicUrl,
                playbackUrl = null, // fetched separately
                categoryName = categoryName,
                categorySlug = categorySlug,
                language = item.language,
                isLive = true,
                isMature = item.isMature ?: false,
                verified = item.channel?.verified ?: false,
                offlineBannerUrl = null,
                startTimeMillis = startTime,
                tags = item.tags,
                livestreamId = livestreamIdParsed,
                categoryId = item.category?.id ?: item.categories?.firstOrNull()?.id
            )
        }

        fun fromFollowedChannelItem(item: FollowedChannelItem): ChannelItem {
            return ChannelItem(
                id = item.channelSlug, // followed API has no channel id
                slug = item.channelSlug,
                username = item.userUsername,
                title = item.sessionTitle,
                viewerCount = item.viewerCount,
                thumbnailUrl = item.bannerPicture,
                profilePicUrl = item.profilePicture,
                playbackUrl = null,
                categoryName = item.categoryName,
                categorySlug = null,
                language = null,
                isLive = item.isLive,
                isMature = false,
                verified = false,
                offlineBannerUrl = null,
                tags = null,
                categoryId = null
            )
        }

        fun fromChannelDetailResponse(response: ChannelDetailResponse): ChannelItem {
            val ls = response.livestream
            val cat = ls?.categories?.firstOrNull() ?: response.recentCategories?.firstOrNull()
            return ChannelItem(
                id = response.id?.toString() ?: "",
                slug = response.slug ?: "",
                username = response.user?.username ?: "",
                title = ls?.sessionTitle,
                viewerCount = ls?.viewerCount ?: 0,
                thumbnailUrl = getBestImageUrl(ls?.thumbnail?.src, ls?.thumbnail?.srcset) ?: getBestImageUrl(response.bannerImage?.src, response.bannerImage?.srcset),
                profilePicUrl = response.user?.profilePic,
                playbackUrl = response.playbackUrl,
                categoryName = cat?.name,
                categorySlug = cat?.slug,
                language = ls?.langIso,
                isLive = ls?.isLive ?: false,
                isMature = false,
                verified = response.verified ?: false,
                offlineBannerUrl = getBestImageUrl(response.offlineBannerImage?.src, response.offlineBannerImage?.srcset)
                    ?: "https://kick.com/img/default-channel-banners/offline-banner.webp",
                startTimeMillis = ls?.startTime?.let { dateStr ->
                    try {
                        val sdf = SimpleDateFormat("yyyy-MM-dd HH:mm:ss", Locale.US)
                        sdf.timeZone = TimeZone.getTimeZone("UTC")
                        sdf.parse(dateStr)?.time
                    } catch (e: Exception) { null }
                },
                tags = ls?.tags,
                livestreamId = ls?.id,
                categoryId = cat?.id,
                livestreamSlug = ls?.slug,
                chatroomId = response.chatroom?.id
            )
        }

        /** Takes the last srcset entry (usually Kick's smallest/optimized one). */
        fun getBestImageUrl(src: String?, srcset: String?): String? {
            if (srcset.isNullOrEmpty()) return src
            return try {
                val sources = srcset.split(",")
                if (sources.isNotEmpty()) {
                    val lastSource = sources.last().trim()
                    val url = lastSource.split(" ").firstOrNull()
                    if (!url.isNullOrEmpty()) url else src
                } else src
            } catch (e: Exception) {
                src
            }
        }
    }
    
    fun getStreamUrl(): String? {
        return playbackUrl
    }

    fun getEffectiveProfilePicUrl(): String {
        if (!profilePicUrl.isNullOrEmpty()) return profilePicUrl
        return uniffi.kciktv_mobile.defaultAvatarUrl(username)
    }

    fun getEffectiveOfflineBannerUrl(): String {
        if (!offlineBannerUrl.isNullOrEmpty()) return offlineBannerUrl
        return "https://kick.com/img/default-channel-banners/offline-banner.webp"
    }
}
