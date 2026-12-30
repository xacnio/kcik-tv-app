package dev.xacnio.kciktv.shared.data.api

import dev.xacnio.kciktv.shared.data.model.GithubRelease
import retrofit2.Response
import uniffi.kciktv_core.Endpoint

class RustGithubApiService : GithubApiService {

    override suspend fun getReleases(owner: String, repo: String): Response<List<GithubRelease>> =
        RustApi.call(Endpoint.GetReleases(owner = owner, repo = repo))

    override suspend fun getLatestRelease(owner: String, repo: String): Response<GithubRelease> =
        RustApi.call(Endpoint.GetLatestRelease(owner = owner, repo = repo))
}
