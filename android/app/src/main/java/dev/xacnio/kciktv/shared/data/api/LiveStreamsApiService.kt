package dev.xacnio.kciktv.shared.data.api

import dev.xacnio.kciktv.shared.data.model.ChatHistoryResponse
import dev.xacnio.kciktv.shared.data.model.ChallengesResponse
import dev.xacnio.kciktv.shared.data.model.ClaimChallengeResponse
import dev.xacnio.kciktv.shared.data.model.CollectiblesResponse
import dev.xacnio.kciktv.shared.data.model.LiveStreamsResponse
import dev.xacnio.kciktv.shared.data.model.UserLevelResponse
import retrofit2.Response
import retrofit2.http.GET
import retrofit2.http.Header
import retrofit2.http.POST
import retrofit2.http.Path
import retrofit2.http.Query
import dev.xacnio.kciktv.shared.data.api.LiveStreamsApiService

interface LiveStreamsApiService {
    
    @retrofit2.http.Headers("Accept: application/json")
    @GET("api/v1/livestreams")
    suspend fun getLiveStreams(
        @Query("language") languages: List<String>? = null,
        @Query("sort") sort: String = "viewer_count_desc",
        @Query("after") after: String? = null,
        @Query("limit") limit: Int = 100,
        @Query("category_id") categoryId: Long? = null
    ): Response<LiveStreamsResponse>
    
    /** [startTime]: optional ISO8601, for VOD/clip chat replay. */
    @retrofit2.http.Headers("Accept: application/json")
    @GET("api/v1/chat/{chatroomId}/history")
    suspend fun getChatHistory(
        @Path("chatroomId") chatroomId: Long,
        @Query("cursor") cursor: String? = null,
        @Query("start_time") startTime: String? = null
    ): Response<ChatHistoryResponse>

    @retrofit2.http.Headers("Accept: application/json")
    @GET("api/v1/kicks/{channelId}/pinned-gifts")
    suspend fun getPinnedGifts(
        @Path("channelId") channelId: Long
    ): Response<dev.xacnio.kciktv.shared.data.model.PinnedGiftsResponse>

    @retrofit2.http.Headers("Accept: application/json")
    @GET("api/v1/kicks/gifts")
    suspend fun getGifts(): Response<dev.xacnio.kciktv.shared.data.model.GiftsListResponse>

    @retrofit2.http.Headers("Accept: application/json")
    @GET("api/v1/channels/{channelId}/chat/settings")
    suspend fun getChatSettings(
        @Path("channelId") channelId: Long
    ): Response<dev.xacnio.kciktv.shared.data.model.ChatSettingsResponse>

    @retrofit2.http.Headers("Accept: application/json")
    @GET("api/v1/gamification/user/level")
    suspend fun getUserLevel(
        @Header("Authorization") token: String
    ): Response<UserLevelResponse>

    /** Consecutive claimed days. */
    @retrofit2.http.Headers("Accept: application/json")
    @GET("api/v1/gamification/users/{userId}/streak")
    suspend fun getUserStreak(
        @Path("userId") userId: Long,
        @Header("Authorization") token: String
    ): Response<dev.xacnio.kciktv.shared.data.model.UserStreakResponse>

    @retrofit2.http.Headers("Accept: application/json")
    @GET("api/v1/gamification/challenges")
    suspend fun getChallenges(
        @Header("Authorization") token: String
    ): Response<ChallengesResponse>

    /** Returns the roulette reel items and the winning item, animated client-side. */
    @retrofit2.http.Headers("Accept: application/json")
    @POST("api/v1/gamification/challenges/{id}/claim")
    suspend fun claimChallenge(
        @Path("id") challengeId: String,
        @Header("Authorization") token: String
    ): Response<ClaimChallengeResponse>

    /** Every emote/badge card, each flagged with whether the user owns it. */
    @retrofit2.http.Headers("Accept: application/json")
    @GET("api/v1/gamification/collectibles")
    suspend fun getCollectibles(
        @Header("Authorization") token: String
    ): Response<CollectiblesResponse>

    /** Active and expired campaigns; works without login. */
    @retrofit2.http.Headers("Accept: application/json")
    @GET("api/v1/drops/campaigns")
    suspend fun getDropCampaigns(
        @Header("Authorization") token: String?
    ): Response<dev.xacnio.kciktv.shared.data.model.DropCampaignsResponse>

    /** Only campaigns the user has watched. */
    @retrofit2.http.Headers("Accept: application/json")
    @GET("api/v1/drops/progress")
    suspend fun getDropProgress(
        @Header("Authorization") token: String
    ): Response<dev.xacnio.kciktv.shared.data.model.DropProgressResponse>

    @retrofit2.http.Headers("Accept: application/json", "Content-Type: application/json")
    @POST("api/v1/drops/claim")
    suspend fun claimDropReward(
        @Header("Authorization") token: String,
        @retrofit2.http.Body request: dev.xacnio.kciktv.shared.data.model.DropClaimRequest
    ): Response<okhttp3.ResponseBody>

    /** lang_code is required. */
    @retrofit2.http.Headers("Accept: application/json")
    @GET("api/v1/drops/campaigns/{campaignId}/livestreams")
    suspend fun getDropCampaignLivestreams(
        @Path("campaignId") campaignId: String,
        @Query("lang_code") langCode: String
    ): Response<dev.xacnio.kciktv.shared.data.model.DropLivestreamsResponse>

    /** Current video ids; the legacy kick.com list still has old UUIDs the playback endpoint rejects. */
    @retrofit2.http.Headers("Accept: application/json")
    @GET("api/v1/channels/{channelId}/videos")
    suspend fun getChannelVideoIds(
        @Path("channelId") channelId: Long
    ): Response<dev.xacnio.kciktv.shared.data.model.WebChannelVideosResponse>

    /** Signed HLS manifest: playback_url.vod, or playback_url.dvr for a stream still live. */
    @retrofit2.http.Headers("Accept: application/json", "Content-Type: application/json")
    @POST("api/v1/stream/{videoId}/playback")
    suspend fun getStreamPlayback(
        @Path("videoId") videoId: String,
        @retrofit2.http.Body request: dev.xacnio.kciktv.shared.data.model.StreamPlaybackRequest =
            dev.xacnio.kciktv.shared.data.model.StreamPlaybackRequest()
    ): Response<dev.xacnio.kciktv.shared.data.model.StreamPlaybackResponse>

}
