package dev.xacnio.kciktv.shared.data.repository

import dev.xacnio.kciktv.shared.data.api.RetrofitClient
import dev.xacnio.kciktv.shared.data.model.GithubRelease
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import dev.xacnio.kciktv.shared.data.repository.UpdateRepository

class UpdateRepository {
    private val githubService = RetrofitClient.githubService
    private val owner = "Xacnio"
    private val repo = "kcik-tv-app"

    /**
     * Android releases only. The desktop app and the extension release under tags of their own
     * (`desktop-v…`, `extension-v…`); Android keeps `v…` (or `android-v…`).
     */
    private fun isAndroid(release: GithubRelease): Boolean {
        val tag = release.tagName.trim().lowercase()
        return tag.startsWith("v") || tag.startsWith("android-")
    }

    suspend fun getLatestRelease(channel: String): Result<GithubRelease?> = withContext(Dispatchers.IO) {
        try {
            // Default page size (30) is enough to find the latest release.
            val response = githubService.getReleases(owner, repo)
            
            if (response.isSuccessful) {
                var releases = (response.body() ?: emptyList()).filter(::isAndroid)
                
                releases = releases.sortedByDescending { it.publishedAt }

                if (channel == "stable") {
                    val stableRelease = releases.firstOrNull { !it.prerelease }
                    Result.success(stableRelease)
                } else {
                    val newestRelease = releases.firstOrNull()
                    Result.success(newestRelease)
                }
            } else {
                Result.failure(Exception("API error: ${response.code()}"))
            }
        } catch (e: Exception) {
            Result.failure(e)
        }
    }
    
    suspend fun getAllReleases(): Result<List<GithubRelease>?> = withContext(Dispatchers.IO) {
        try {
            val response = githubService.getReleases(owner, repo)
            if (response.isSuccessful) {
                Result.success(response.body()?.filter(::isAndroid))
            } else {
                Result.failure(Exception("API error: ${response.code()}"))
            }
        } catch (e: Exception) {
            Result.failure(e)
        }
    }
}
