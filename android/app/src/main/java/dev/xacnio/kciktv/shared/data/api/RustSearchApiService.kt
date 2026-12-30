package dev.xacnio.kciktv.shared.data.api

import dev.xacnio.kciktv.shared.data.model.CategorySearchResponse
import dev.xacnio.kciktv.shared.data.model.MultiSearchResponse
import okhttp3.RequestBody
import retrofit2.Response
import uniffi.kciktv_core.Endpoint

class RustSearchApiService : SearchApiService {

    override suspend fun searchCategories(query: String, queryBy: String): Response<CategorySearchResponse> =
        RustApi.call(Endpoint.SearchCategories(query = query, queryBy = queryBy))

    override suspend fun multiSearch(body: RequestBody): Response<MultiSearchResponse> =
        RustApi.call(Endpoint.MultiSearch(body = RustApi.bodyString(body)))
}
