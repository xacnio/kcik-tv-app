package dev.xacnio.kciktv.shared.data.api

import retrofit2.Response
import uniffi.kciktv_core.Endpoint

class RustBlerpApiService : BlerpApiService {

    override suspend fun getBlerpUsername(authorization: String?, cookie: String?, body: BlerpGraphQLRequest): Response<BlerpGraphQLResponse> =
        RustApi.call(Endpoint.GetBlerpUsername(authorization = authorization, cookie = cookie, body = RustApi.toJson(body)))

    override suspend fun earnSnoots(authorization: String?, cookie: String?, body: BlerpEarnRequest): Response<BlerpEarnResponse> =
        RustApi.call(Endpoint.EarnSnoots(authorization = authorization, cookie = cookie, body = RustApi.toJson(body)))
}
