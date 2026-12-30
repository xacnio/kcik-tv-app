package dev.xacnio.kciktv.shared.data.repository

import com.google.gson.Gson
import com.google.gson.annotations.SerializedName
import dev.xacnio.kciktv.shared.data.api.RetrofitClient
import dev.xacnio.kciktv.shared.data.model.GithubRelease
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

class UpdateRepository {
    private val githubService = RetrofitClient.githubService
    private val owner = "Xacnio"
    private val repo = "kcik-tv-app"

    /** updates/android.json on the site, made from the releases by scripts/release/update_manifests.py. */
    private class Manifest(@SerializedName("releases") val releases: List<GithubRelease>?)

    /**
     * Android releases only. The desktop app and the extension release under tags of their own
     * (`desktop-v…`, `extension-v…`); Android keeps `v…` (or `android-v…`).
     */
    private fun isAndroid(release: GithubRelease): Boolean {
        val tag = release.tagName.trim().lowercase()
        return (tag.startsWith("v") && tag.getOrNull(1)?.isDigit() == true) || tag.startsWith("android-")
    }

    /** From the manifest, or, when the site can't be reached, from GitHub's release list. Newest first. */
    private suspend fun releases(): List<GithubRelease> {
        val fromManifest = runCatching {
            val reply = uniffi.kciktv_mobile.fetchBytes(MANIFEST_URL)
            if (reply.status.toInt() in 200..299) {
                Gson().fromJson(String(reply.bytes, Charsets.UTF_8), Manifest::class.java)?.releases
            } else {
                null
            }
        }.getOrNull()
        val all = fromManifest ?: run {
            val response = githubService.getReleases(owner, repo)
            if (!response.isSuccessful) throw Exception("API error: ${response.code()}")
            response.body() ?: emptyList()
        }
        return all.filter(::isAndroid).sortedByDescending { it.publishedAt }
    }

    suspend fun getLatestRelease(channel: String): Result<GithubRelease?> = withContext(Dispatchers.IO) {
        try {
            val releases = releases()
            if (channel == "stable") {
                Result.success(releases.firstOrNull { !it.prerelease })
            } else {
                Result.success(releases.firstOrNull())
            }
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

    private companion object {
        const val MANIFEST_URL = "https://xacnio.github.io/kcik-tv-app/updates/android.json"
    }
}
