/**
 * File: UpdateRepository.kt
 *
 * Description: Implementation of Update Repository functionality.
 *
 * Author: Xacnio
 *
 */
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
        return (tag.startsWith("v") && tag.getOrNull(1)?.isDigit() == true) || tag.startsWith("android-")
    }

    /** The Android releases, newest first. */
    private suspend fun releases(): List<GithubRelease> {
        val response = githubService.getReleases(owner, repo)
        if (!response.isSuccessful) throw Exception("API error: ${response.code()}")
        return (response.body() ?: emptyList()).filter(::isAndroid).sortedByDescending { it.publishedAt }
    }

    /** The newest Android release. There is one update channel: every release is for everyone. */
    suspend fun getLatestRelease(): Result<GithubRelease?> = withContext(Dispatchers.IO) {
        try {
            Result.success(releases().firstOrNull())
        } catch (e: Exception) {
            Result.failure(e)
        }
    }

    suspend fun getAllReleases(): Result<List<GithubRelease>?> = withContext(Dispatchers.IO) {
        try {
            Result.success(releases())
        } catch (e: Exception) {
            Result.failure(e)
        }
    }
}
