package dev.xacnio.kciktv.shared.data.api

import okhttp3.ResponseBody
import retrofit2.Response
import uniffi.kciktv_core.Endpoint

class RustAuthApiService : AuthApiService {

    override suspend fun mobileLogin(kpsdkCd: String?, kpsdkCt: String?, request: MobileLoginRequest): Response<ResponseBody> =
        RustApi.callRaw(Endpoint.MobileLogin(kpsdkCd = kpsdkCd, kpsdkCt = kpsdkCt, body = RustApi.toJson(request)))

    override suspend fun getUser(token: String): Response<UserResponse> =
        RustApi.call(Endpoint.GetUser(token = token))

    override suspend fun getBaseUrl(): Response<ResponseBody> =
        RustApi.callRaw(Endpoint.GetBaseUrl)

    override suspend fun sendChatMessage(token: String, chatroomId: Long, request: SendMessageRequest): Response<ResponseBody> =
        RustApi.callRaw(Endpoint.SendChatMessage(token = token, chatroomId = chatroomId, body = RustApi.toJson(request)))

    override suspend fun getRealtimeConnection(token: String?, request: RealtimeConnectionRequest): Response<RealtimeConnectionResponse> =
        RustApi.call(Endpoint.GetRealtimeConnection(token = token, body = RustApi.toJson(request)))

    override suspend fun getRealtimeConnectionToken(token: String?, request: RealtimeConnectionAuthRequest): Response<RealtimeTokenResponse> =
        RustApi.call(Endpoint.GetRealtimeConnectionToken(token = token, body = RustApi.toJson(request)))

    override suspend fun getRealtimeChannelToken(token: String, request: RealtimeChannelAuthRequest): Response<RealtimeTokenResponse> =
        RustApi.call(Endpoint.GetRealtimeChannelToken(token = token, body = RustApi.toJson(request)))

    override suspend fun getKicksBalance(token: String): Response<KicksBalanceResponse> =
        RustApi.call(Endpoint.GetKicksBalance(token = token))

    override suspend fun sendGift(token: String, channelId: Long, request: SendGiftRequest): Response<SendGiftResponse> =
        RustApi.call(Endpoint.SendGift(token = token, channelId = channelId, body = RustApi.toJson(request)))

    override suspend fun linkTvDevice(token: String, request: TvLinkSetupRequest): Response<ResponseBody> =
        RustApi.callRaw(Endpoint.LinkTvDevice(token = token, body = RustApi.toJson(request)))
}
