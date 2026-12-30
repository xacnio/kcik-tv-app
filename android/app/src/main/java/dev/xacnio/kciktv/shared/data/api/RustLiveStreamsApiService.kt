package dev.xacnio.kciktv.shared.data.api

import dev.xacnio.kciktv.shared.data.model.ChallengesResponse
import dev.xacnio.kciktv.shared.data.model.ChatHistoryResponse
import dev.xacnio.kciktv.shared.data.model.ChatSettingsResponse
import dev.xacnio.kciktv.shared.data.model.ClaimChallengeResponse
import dev.xacnio.kciktv.shared.data.model.CollectiblesResponse
import dev.xacnio.kciktv.shared.data.model.DropCampaignsResponse
import dev.xacnio.kciktv.shared.data.model.DropClaimRequest
import dev.xacnio.kciktv.shared.data.model.DropLivestreamsResponse
import dev.xacnio.kciktv.shared.data.model.DropProgressResponse
import dev.xacnio.kciktv.shared.data.model.GiftsListResponse
import dev.xacnio.kciktv.shared.data.model.LiveStreamsResponse
import dev.xacnio.kciktv.shared.data.model.PinnedGiftsResponse
import dev.xacnio.kciktv.shared.data.model.StreamPlaybackRequest
import dev.xacnio.kciktv.shared.data.model.StreamPlaybackResponse
import dev.xacnio.kciktv.shared.data.model.UserLevelResponse
import dev.xacnio.kciktv.shared.data.model.UserStreakResponse
import dev.xacnio.kciktv.shared.data.model.WebChannelVideosResponse
import okhttp3.ResponseBody
import retrofit2.Response
import uniffi.kciktv_core.Endpoint

class RustLiveStreamsApiService : LiveStreamsApiService {

    override suspend fun getLiveStreams(
        languages: List<String>?,
        sort: String,
        after: String?,
        limit: Int,
        categoryId: Long?
    ): Response<LiveStreamsResponse> = RustApi.call(
        Endpoint.GetLivestreams(languages = languages, sort = sort, after = after, limit = limit, categoryId = categoryId)
    )

    override suspend fun getChatHistory(chatroomId: Long, cursor: String?, startTime: String?): Response<ChatHistoryResponse> =
        RustApi.call(Endpoint.GetChatHistory(chatroomId = chatroomId, cursor = cursor, startTime = startTime))

    override suspend fun getPinnedGifts(channelId: Long): Response<PinnedGiftsResponse> =
        RustApi.call(Endpoint.GetPinnedGifts(channelId = channelId))

    override suspend fun getGifts(): Response<GiftsListResponse> =
        RustApi.call(Endpoint.GetGifts)

    override suspend fun getChatSettings(channelId: Long): Response<ChatSettingsResponse> =
        RustApi.call(Endpoint.GetChatSettings(channelId = channelId))

    override suspend fun getUserLevel(token: String): Response<UserLevelResponse> =
        RustApi.call(Endpoint.GetUserLevel(token = token))

    override suspend fun getUserStreak(userId: Long, token: String): Response<UserStreakResponse> =
        RustApi.call(Endpoint.GetUserStreak(userId = userId, token = token))

    override suspend fun getChallenges(token: String): Response<ChallengesResponse> =
        RustApi.call(Endpoint.GetChallenges(token = token))

    override suspend fun claimChallenge(challengeId: String, token: String): Response<ClaimChallengeResponse> =
        RustApi.call(Endpoint.ClaimChallenge(challengeId = challengeId, token = token))

    override suspend fun getCollectibles(token: String): Response<CollectiblesResponse> =
        RustApi.call(Endpoint.GetCollectibles(token = token))

    override suspend fun getDropCampaigns(token: String?): Response<DropCampaignsResponse> =
        RustApi.call(Endpoint.GetDropCampaigns(token = token))

    override suspend fun getDropProgress(token: String): Response<DropProgressResponse> =
        RustApi.call(Endpoint.GetDropProgress(token = token))

    override suspend fun claimDropReward(token: String, request: DropClaimRequest): Response<ResponseBody> =
        RustApi.callRaw(Endpoint.ClaimDropReward(token = token, body = RustApi.toJson(request)))

    override suspend fun getDropCampaignLivestreams(campaignId: String, langCode: String): Response<DropLivestreamsResponse> =
        RustApi.call(Endpoint.GetDropCampaignLivestreams(campaignId = campaignId, langCode = langCode))

    override suspend fun getChannelVideoIds(channelId: Long): Response<WebChannelVideosResponse> =
        RustApi.call(Endpoint.GetChannelVideoIds(channelId = channelId))

    override suspend fun getStreamPlayback(videoId: String, request: StreamPlaybackRequest): Response<StreamPlaybackResponse> =
        RustApi.call(Endpoint.GetStreamPlayback(videoId = videoId, body = RustApi.toJson(request)))
}
