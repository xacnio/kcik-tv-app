package dev.xacnio.kciktv.shared.data.api

import dev.xacnio.kciktv.shared.data.model.BanItem
import dev.xacnio.kciktv.shared.data.model.BrowseClipsResponse
import dev.xacnio.kciktv.shared.data.model.ChannelClipsResponse
import dev.xacnio.kciktv.shared.data.model.ChannelDetailResponse
import dev.xacnio.kciktv.shared.data.model.ChannelEventsResponse
import dev.xacnio.kciktv.shared.data.model.ChannelLink
import dev.xacnio.kciktv.shared.data.model.ChannelPointsResponse
import dev.xacnio.kciktv.shared.data.model.ChannelRewardsResponse
import dev.xacnio.kciktv.shared.data.model.ChannelUserMeResponse
import dev.xacnio.kciktv.shared.data.model.ChannelUserResponse
import dev.xacnio.kciktv.shared.data.model.ChannelVideo
import dev.xacnio.kciktv.shared.data.model.ChatHistoryResponse
import dev.xacnio.kciktv.shared.data.model.ChatIdentityResponse
import dev.xacnio.kciktv.shared.data.model.ChatroomEventsResponse
import dev.xacnio.kciktv.shared.data.model.ChatRulesResponse
import dev.xacnio.kciktv.shared.data.model.ClipDownloadResponse
import dev.xacnio.kciktv.shared.data.model.ClipPlayResponse
import dev.xacnio.kciktv.shared.data.model.ClipResponse
import dev.xacnio.kciktv.shared.data.model.CreatePollRequest
import dev.xacnio.kciktv.shared.data.model.CreatePredictionRequest
import dev.xacnio.kciktv.shared.data.model.EmoteCategory
import dev.xacnio.kciktv.shared.data.model.FinalizeClipRequest
import dev.xacnio.kciktv.shared.data.model.FollowedChannelsResponse
import dev.xacnio.kciktv.shared.data.model.LatestPredictionResponse
import dev.xacnio.kciktv.shared.data.model.ListChannelVideo
import dev.xacnio.kciktv.shared.data.model.LiveStreamItem
import dev.xacnio.kciktv.shared.data.model.LivestreamResponseWrapper
import dev.xacnio.kciktv.shared.data.model.LoyaltyRewardsResponse
import dev.xacnio.kciktv.shared.data.model.PredictionVoteRequest
import dev.xacnio.kciktv.shared.data.model.PredictionVoteResponse
import dev.xacnio.kciktv.shared.data.model.RecentPredictionsResponse
import dev.xacnio.kciktv.shared.data.model.RedeemRewardResponse
import dev.xacnio.kciktv.shared.data.model.RedemptionBatchRequest
import dev.xacnio.kciktv.shared.data.model.RedemptionMetadataResponse
import dev.xacnio.kciktv.shared.data.model.RedemptionsListResponse
import dev.xacnio.kciktv.shared.data.model.RewardPatchRequest
import dev.xacnio.kciktv.shared.data.model.StreamInfoResponse
import dev.xacnio.kciktv.shared.data.model.SubcategoriesResponse
import dev.xacnio.kciktv.shared.data.model.ToggleFollowResponse
import dev.xacnio.kciktv.shared.data.model.TopCategory
import dev.xacnio.kciktv.shared.data.model.UpdatePredictionRequest
import dev.xacnio.kciktv.shared.data.model.ViewerCountItem
import okhttp3.RequestBody
import okhttp3.ResponseBody
import retrofit2.Response
import uniffi.kciktv_core.Endpoint

class RustChannelApiService(
    private val okHttpFallback: ChannelApiService
) : ChannelApiService {

    private fun json(body: RequestBody) = RustApi.bodyString(body)

    override suspend fun getChannel(slug: String, token: String?): Response<ChannelDetailResponse> =
        RustApi.call(Endpoint.GetChannel(slug = slug, token = token))

    override suspend fun getChannelLivestream(slug: String): Response<LivestreamResponseWrapper> =
        RustApi.call(Endpoint.GetChannelLivestream(slug = slug))

    override suspend fun getFollowingLiveStreams(token: String, cursor: Int?): Response<FollowedChannelsResponse> =
        RustApi.call(Endpoint.GetFollowingLiveStreams(token = token, cursor = cursor))

    override suspend fun getFollowingLiveStreamsV1(token: String): Response<List<LiveStreamItem>> =
        RustApi.call(Endpoint.GetFollowingLiveStreamsV1(token = token))

    override suspend fun getEmotes(slug: String, token: String?): Response<List<EmoteCategory>> =
        RustApi.call(Endpoint.GetEmotes(slug = slug, token = token))

    override suspend fun checkUrl(url: String): Response<ResponseBody> = okHttpFallback.checkUrl(url)

    override suspend fun getChatMessages(chatroomId: Long, cursor: String?): Response<ChatHistoryResponse> =
        RustApi.call(Endpoint.GetChatMessages(chatroomId = chatroomId, cursor = cursor))

    override suspend fun getChannelUserInfo(channelSlug: String, userSlug: String, token: String?): Response<ChannelUserResponse> =
        RustApi.call(Endpoint.GetChannelUserInfo(channelSlug = channelSlug, userSlug = userSlug, token = token))

    override suspend fun getChannelUserMe(slug: String, token: String): Response<ChannelUserMeResponse> =
        RustApi.call(Endpoint.GetChannelUserMe(slug = slug, token = token))

    override suspend fun postChannelCelebrationAction(
        chatroomId: Long,
        celebrationId: String,
        token: String,
        body: RequestBody
    ): Response<ResponseBody> = RustApi.callRaw(
        Endpoint.PostChannelCelebrationAction(chatroomId = chatroomId, celebrationId = celebrationId, token = token, body = json(body))
    )

    override suspend fun followChannel(slug: String, token: String): Response<Void> =
        RustApi.callUnit(Endpoint.FollowChannel(slug = slug, token = token))

    override suspend fun unfollowChannel(slug: String, token: String): Response<Void> =
        RustApi.callUnit(Endpoint.UnfollowChannel(slug = slug, token = token))

    override suspend fun getChatIdentity(channelId: Long, userId: Long, token: String?): Response<ChatIdentityResponse> =
        RustApi.call(Endpoint.GetChatIdentity(channelId = channelId, userId = userId, token = token))

    override suspend fun updateChatIdentity(channelId: Long, userId: Long, token: String, body: RequestBody): Response<Void> =
        RustApi.callUnit(Endpoint.UpdateChatIdentity(channelId = channelId, userId = userId, token = token, body = json(body)))

    override suspend fun getCurrentViewers(livestreamId: Long): Response<List<ViewerCountItem>> =
        RustApi.call(Endpoint.GetCurrentViewers(livestreamId = livestreamId))

    override suspend fun unpinMessage(slug: String, token: String): Response<Void> =
        RustApi.callUnit(Endpoint.UnpinMessage(slug = slug, token = token))

    override suspend fun pinMessage(slug: String, token: String, body: RequestBody): Response<Void> =
        RustApi.callUnit(Endpoint.PinMessage(slug = slug, token = token, body = json(body)))

    override suspend fun deleteMessage(chatroomId: Long, messageId: String, token: String): Response<Void> =
        RustApi.callUnit(Endpoint.DeleteMessage(chatroomId = chatroomId, messageId = messageId, token = token))

    override suspend fun timeoutUser(slug: String, token: String, body: RequestBody): Response<Void> =
        RustApi.callUnit(Endpoint.TimeoutUser(slug = slug, token = token, body = json(body)))

    override suspend fun banUser(slug: String, token: String, body: RequestBody): Response<Void> =
        RustApi.callUnit(Endpoint.BanUser(slug = slug, token = token, body = json(body)))

    override suspend fun unbanUser(slug: String, username: String, token: String): Response<Void> =
        RustApi.callUnit(Endpoint.UnbanUser(slug = slug, username = username, token = token))

    override suspend fun getBans(slug: String, token: String): Response<List<BanItem>> =
        RustApi.call(Endpoint.GetBans(slug = slug, token = token))

    override suspend fun updateChatroomSettings(slug: String, token: String, body: RequestBody): Response<Void> =
        RustApi.callUnit(Endpoint.UpdateChatroomSettings(slug = slug, token = token, body = json(body)))

    override suspend fun updateChannelInfo(slug: String, token: String, body: RequestBody): Response<Void> =
        RustApi.callUnit(Endpoint.UpdateChannelInfo(slug = slug, token = token, body = json(body)))

    override suspend fun getStreamInfo(slug: String, token: String?): Response<StreamInfoResponse> =
        RustApi.call(Endpoint.GetStreamInfo(slug = slug, token = token))

    override suspend fun getUserChatHistory(
        channelId: Long,
        userId: Long,
        token: String,
        referer: String,
        cursor: String?
    ): Response<ChatHistoryResponse> = RustApi.call(
        Endpoint.GetUserChatHistory(channelId = channelId, userId = userId, token = token, referer = referer, cursor = cursor)
    )

    override suspend fun executeChatCommand(slug: String, token: String, body: RequestBody): Response<Void> =
        RustApi.callUnit(Endpoint.ExecuteChatCommand(slug = slug, token = token, body = json(body)))

    override suspend fun getChannelRewards(slug: String, isEnabled: Boolean): Response<LoyaltyRewardsResponse> =
        RustApi.call(Endpoint.GetChannelRewards(slug = slug, isEnabled = isEnabled))

    override suspend fun getCustomChannelRewards(slug: String, token: String): Response<ChannelRewardsResponse> =
        RustApi.call(Endpoint.GetCustomChannelRewards(slug = slug, token = token))

    override suspend fun getChannelRedemptions(
        slug: String,
        token: String,
        status: String,
        rewardId: String?,
        nextPageToken: String?
    ): Response<RedemptionsListResponse> = RustApi.call(
        Endpoint.GetChannelRedemptions(slug = slug, token = token, status = status, rewardId = rewardId, nextPageToken = nextPageToken)
    )

    override suspend fun getRedemptionMetadata(slug: String, token: String): Response<RedemptionMetadataResponse> =
        RustApi.call(Endpoint.GetRedemptionMetadata(slug = slug, token = token))

    override suspend fun patchReward(slug: String, rewardId: String, token: String, body: RewardPatchRequest): Response<ResponseBody> =
        RustApi.callRaw(Endpoint.PatchReward(slug = slug, rewardId = rewardId, token = token, body = RustApi.toJson(body)))

    override suspend fun acceptRedemptions(slug: String, token: String, body: RedemptionBatchRequest): Response<ResponseBody> =
        RustApi.callRaw(Endpoint.AcceptRedemptions(slug = slug, token = token, body = RustApi.toJson(body)))

    override suspend fun rejectRedemptions(slug: String, token: String, body: RedemptionBatchRequest): Response<ResponseBody> =
        RustApi.callRaw(Endpoint.RejectRedemptions(slug = slug, token = token, body = RustApi.toJson(body)))

    override suspend fun redeemReward(
        slug: String,
        rewardId: String,
        token: String,
        body: Map<String, String>
    ): Response<RedeemRewardResponse> =
        RustApi.call(Endpoint.RedeemReward(slug = slug, rewardId = rewardId, token = token, body = RustApi.toJson(body)))

    override suspend fun getChannelPoints(slug: String, token: String): Response<ChannelPointsResponse> =
        RustApi.call(Endpoint.GetChannelPoints(slug = slug, token = token))

    override suspend fun voteInPoll(slug: String, token: String, body: Map<String, Int>): Response<Void> =
        RustApi.callUnit(Endpoint.VoteInPoll(slug = slug, token = token, body = RustApi.toJson(body)))

    override suspend fun voteInPrediction(slug: String, token: String, body: PredictionVoteRequest): Response<PredictionVoteResponse> =
        RustApi.call(Endpoint.VoteInPrediction(slug = slug, token = token, body = RustApi.toJson(body)))

    override suspend fun updatePrediction(
        slug: String,
        predictionId: String,
        token: String,
        body: UpdatePredictionRequest
    ): Response<Void> = RustApi.callUnit(
        Endpoint.UpdatePrediction(slug = slug, predictionId = predictionId, token = token, body = RustApi.toJson(body))
    )

    override suspend fun createPrediction(slug: String, token: String, body: CreatePredictionRequest): Response<Void> =
        RustApi.callUnit(Endpoint.CreatePrediction(slug = slug, token = token, body = RustApi.toJson(body)))

    override suspend fun getLatestPrediction(slug: String, token: String?): Response<LatestPredictionResponse> =
        RustApi.call(Endpoint.GetLatestPrediction(slug = slug, token = token))

    override suspend fun getRecentPredictions(slug: String, token: String): Response<RecentPredictionsResponse> =
        RustApi.call(Endpoint.GetRecentPredictions(slug = slug, token = token))

    override suspend fun getViewerToken(url: String): Response<ResponseBody> =
        RustApi.callRaw(Endpoint.GetViewerToken(url = url))

    override suspend fun createPoll(slug: String, token: String, body: CreatePollRequest): Response<Void> =
        RustApi.callUnit(Endpoint.CreatePoll(slug = slug, token = token, body = RustApi.toJson(body)))

    override suspend fun deletePoll(slug: String, token: String): Response<Void> =
        RustApi.callUnit(Endpoint.DeletePoll(slug = slug, token = token))

    override suspend fun getTopCategories(): Response<List<TopCategory>> =
        RustApi.call(Endpoint.GetTopCategories)

    override suspend fun getSubcategories(limit: Int, page: Int): Response<SubcategoriesResponse> =
        RustApi.call(Endpoint.GetSubcategories(limit = limit, page = page))

    override suspend fun getSubcategoryDetails(slug: String): Response<TopCategory> =
        RustApi.call(Endpoint.GetSubcategoryDetails(slug = slug))

    override suspend fun getChannelVideos(slug: String): Response<List<ListChannelVideo>> =
        RustApi.call(Endpoint.GetChannelVideos(slug = slug))

    override suspend fun createClipDraft(slug: String, token: String, body: Map<String, String>): Response<ClipResponse> =
        RustApi.call(Endpoint.CreateClipDraft(slug = slug, token = token, body = RustApi.toJson(body)))

    override suspend fun finalizeClip(slug: String, clipId: String, token: String, body: FinalizeClipRequest): Response<Void> =
        RustApi.callUnit(Endpoint.FinalizeClip(slug = slug, clipId = clipId, token = token, body = RustApi.toJson(body)))

    // web.kick.com's lists (api/v2 returns empty pages), shared with the desktop app.
    override suspend fun getChannelClips(slug: String, cursor: String?, sort: String, time: String): Response<ChannelClipsResponse> =
        RustCore.respond("channel_clips", mapOf("slug" to slug, "cursor" to cursor, "sort" to sort, "time" to time))

    override suspend fun getChannelLinks(slug: String): Response<List<ChannelLink>> =
        RustApi.call(Endpoint.GetChannelLinks(slug = slug))

    // web.kick.com first (new clips only exist there), else api/v2's play details.
    override suspend fun getClipPlayDetails(clipId: String): Response<ClipPlayResponse> {
        val clip = RustCore.respond<dev.xacnio.kciktv.shared.data.model.ClipPlayDetails>("clip_play", mapOf("clip_id" to clipId))
        return if (clip.isSuccessful) Response.success(ClipPlayResponse(clip.body()), clip.raw())
        else Response.error(clip.errorBody()!!, clip.raw())
    }

    override suspend fun getChatHistoryFromTime(channelId: Long, startTime: String, cursor: String?): Response<ChatHistoryResponse> =
        RustApi.call(Endpoint.GetChatHistoryFromTime(channelId = channelId, startTime = startTime, cursor = cursor))

    override suspend fun getVideo(id: String): Response<ChannelVideo> =
        RustApi.call(Endpoint.GetVideo(id = id))

    override suspend fun getChatRules(slug: String): Response<ChatRulesResponse> =
        RustApi.call(Endpoint.GetChatRules(slug = slug))

    override suspend fun getBrowseClips(sort: String, time: String, cursor: String?): Response<BrowseClipsResponse> =
        RustCore.respond("browse_clips", mapOf("sort" to sort, "time" to time, "cursor" to cursor))

    override suspend fun getCategoryClips(slug: String, sort: String, time: String, cursor: String?): Response<BrowseClipsResponse> =
        RustCore.respond("category_clips", mapOf("slug" to slug, "sort" to sort, "time" to time, "cursor" to cursor))

    override suspend fun getClipDownload(clipId: String, token: String?): Response<ClipDownloadResponse> {
        val url = RustCore.respond<String>("clip_download_url", mapOf("clip_id" to clipId), token = token)
        return if (url.isSuccessful) Response.success(ClipDownloadResponse(url.body()), url.raw())
        else Response.error(url.errorBody()!!, url.raw())
    }

    override suspend fun toggleCategoryFollow(slug: String, token: String): Response<ToggleFollowResponse> =
        RustApi.call(Endpoint.ToggleCategoryFollow(slug = slug, token = token))

    override suspend fun getFollowedCategories(token: String): Response<List<TopCategory>> =
        RustApi.call(Endpoint.GetFollowedCategories(token = token))

    override suspend fun getChannelEvents(slug: String, token: String): Response<ChannelEventsResponse> =
        RustApi.call(Endpoint.GetChannelEvents(slug = slug, token = token))

    override suspend fun getChatroomEvents(chatroomId: Long, token: String): Response<ChatroomEventsResponse> =
        RustApi.call(Endpoint.GetChatroomEvents(chatroomId = chatroomId, token = token))
}
