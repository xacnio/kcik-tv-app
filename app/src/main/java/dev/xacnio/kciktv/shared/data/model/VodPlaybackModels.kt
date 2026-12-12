/**
 * File: VodPlaybackModels.kt
 *
 * Description: Models for Kick's web.kick.com VOD list and playback endpoints.
 * The legacy kick.com video endpoints no longer return a playable source, so
 * playback URLs are resolved through POST /api/v1/stream/{videoId}/playback.
 *
 * Author: Xacnio
 *
 */
package dev.xacnio.kciktv.shared.data.model

import com.google.gson.annotations.SerializedName

/** GET web.kick.com/api/v1/channels/{channelId}/videos */
data class WebChannelVideosResponse(
    @SerializedName("data") val data: List<WebChannelVideo>?
)

data class WebChannelVideo(
    /** Current video id (UUIDv7). This is the id the playback endpoint accepts. */
    @SerializedName("id") val id: String?,
    @SerializedName("start_time") val startTime: String?,
    @SerializedName("is_live") val isLive: Boolean?,
    /** A frame from this broadcast (the legacy list only has the channel's current thumbnail). */
    @SerializedName("thumbnail") val thumbnail: WebVideoThumbnail?
)

data class WebVideoThumbnail(
    @SerializedName("src") val src: String?,
    @SerializedName("srcset") val srcset: String?
)

/** Body for POST web.kick.com/api/v1/stream/{videoId}/playback */
data class StreamPlaybackRequest(
    @SerializedName("video_player") val videoPlayer: Map<String, Any> = mapOf("player" to emptyMap<String, String>()),
    @SerializedName("video_session") val videoSession: Map<String, String> = emptyMap(),
    @SerializedName("user_session") val userSession: Map<String, Any> = mapOf("non_personalised_ads" to true)
)

data class StreamPlaybackResponse(
    @SerializedName("playback_url") val playbackUrl: StreamPlaybackUrls?,
    @SerializedName("video_session") val videoSession: StreamVideoSession?
)

data class StreamPlaybackUrls(
    @SerializedName("vod") val vod: String?,
    @SerializedName("dvr") val dvr: String?,
    @SerializedName("live") val live: String?
)

data class StreamVideoSession(
    @SerializedName("video_id") val videoId: String?,
    @SerializedName("video_title") val videoTitle: String?,
    @SerializedName("video_duration") val videoDurationSeconds: Long?,
    @SerializedName("video_language_code") val languageCode: String?,
    @SerializedName("video_stream_status") val streamStatus: String?
)
