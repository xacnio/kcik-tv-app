package dev.xacnio.kciktv.shared.data.model

import com.google.gson.annotations.SerializedName
import dev.xacnio.kciktv.shared.data.model.GithubRelease

data class GithubRelease(
    @SerializedName("tag_name") val tagName: String,
    @SerializedName("name") val name: String,
    @SerializedName("prerelease") val prerelease: Boolean,
    @SerializedName("published_at") val publishedAt: String,
    @SerializedName("assets") val assets: List<GithubAsset>,
    @SerializedName("body") val body: String
)

data class GithubAsset(
    @SerializedName("name") val name: String,
    @SerializedName("browser_download_url") val downloadUrl: String,
    @SerializedName("size") val size: Long
)

/** The ABIs a release's APKs are split by: `KCIKTV-<version>-<abi>.apk`. The one without an ABI is universal
 * (`KCIKTV-<version>-all.apk`). */
private val APK_ABIS = listOf("arm64-v8a", "armeabi-v7a", "x86_64", "x86")

/** This device's APK of a release: the one for its preferred ABI, else the universal one, else any. */
fun GithubRelease.apkForThisDevice(): GithubAsset? {
    val apks = assets.filter { it.name.endsWith(".apk", ignoreCase = true) }
    for (abi in android.os.Build.SUPPORTED_ABIS) {
        apks.firstOrNull { it.name.endsWith("-$abi.apk", ignoreCase = true) }?.let { return it }
    }
    return apks.firstOrNull { apk -> APK_ABIS.none { apk.name.endsWith("-$it.apk", ignoreCase = true) } } ?: apks.firstOrNull()
}

/** The download buttons of a release's notes, between two markers: the app downloads by itself. */
private val DOWNLOADS_PART = Regex("(?s)<!-- downloads -->.*?<!-- /downloads -->")

/** The release notes without their download buttons. */
val GithubRelease.notes: String get() = body.replace(DOWNLOADS_PART, "").trim()

/** The notes as plain text, for the update dialogs: what's new, without the commit list and markdown marks. */
fun GithubRelease.plainNotes(): String = notes
    .replace(Regex("(?s)<details>.*?</details>"), "")              // The commit list stays on GitHub
    .replace(Regex("^---\\s*$", RegexOption.MULTILINE), "")
    .replace(Regex("^\\*\\*Full Changelog\\*\\*.*$", RegexOption.MULTILINE), "")
    .replace(Regex("^#+\\s*(.+)$", RegexOption.MULTILINE), "$1")  // Remove markdown headers
    .replace(Regex("^[-*]\\s*", RegexOption.MULTILINE), "• ")     // Convert bullets
    .replace(Regex("\\*\\*(.+?)\\*\\*"), "$1")                     // Remove bold
    .replace(Regex("\\*(.+?)\\*"), "$1")                           // Remove italic
    .replace(Regex("\n{3,}"), "\n\n")
    .trim()
