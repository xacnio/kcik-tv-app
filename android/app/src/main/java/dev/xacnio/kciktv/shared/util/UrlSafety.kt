package dev.xacnio.kciktv.shared.util

import android.content.Context
import android.content.Intent
import android.net.Uri

/** Host-based URL checks: substring checks let https://evil.tld/blerp.com/x/ pass as Blerp. */
object UrlSafety {

    fun hostOf(url: String?): String? {
        if (url.isNullOrBlank()) return null
        return try {
            Uri.parse(url.trim()).host?.lowercase()?.trimEnd('.')
        } catch (e: Exception) {
            null
        }
    }

    /** True when [host] is [domain] itself or one of its subdomains. */
    fun hostMatches(host: String?, domain: String): Boolean {
        if (host.isNullOrEmpty()) return false
        val d = domain.lowercase().trim().removePrefix("*.").removePrefix(".").trimEnd('.')
        if (d.isEmpty()) return false
        return host == d || host.endsWith(".$d")
    }

    fun isUrlOnDomain(url: String?, domain: String): Boolean = hostMatches(hostOf(url), domain)

    fun isUrlOnAnyDomain(url: String?, domains: Collection<String>): Boolean {
        val host = hostOf(url) ?: return false
        return domains.any { hostMatches(host, it) }
    }

    fun isHttpUrl(url: String?): Boolean {
        if (url.isNullOrBlank()) return false
        val uri = try { Uri.parse(url.trim()) } catch (e: Exception) { return false }
        val scheme = uri.scheme?.lowercase()
        return (scheme == "http" || scheme == "https") && !uri.host.isNullOrEmpty()
    }

    fun isHttpsUrl(url: String?): Boolean {
        if (url.isNullOrBlank()) return false
        val uri = try { Uri.parse(url.trim()) } catch (e: Exception) { return false }
        return uri.scheme.equals("https", ignoreCase = true) && !uri.host.isNullOrEmpty()
    }

    /** [url] as an http(s) link (scheme-less ones get https://), or null for any other scheme. */
    fun normalizeWebUrl(url: String?): String? {
        val trimmed = url?.trim().orEmpty()
        if (trimmed.isEmpty()) return null
        val scheme = try { Uri.parse(trimmed).scheme } catch (e: Exception) { null }
        val candidate = if (scheme == null) "https://$trimmed" else trimmed
        return candidate.takeIf { isHttpUrl(it) }
    }

    /** Any https page on blerp.com or a subdomain (where Blerp cookies may be read and saved). */
    fun isBlerpSite(url: String?): Boolean = isHttpsUrl(url) && isUrlOnDomain(url, "blerp.com")

    /** A Blerp extension page (https://blerp.com/x/...) that opens in the Blerp sheet. */
    fun isBlerpUrl(url: String?): Boolean {
        if (!isBlerpSite(url)) return false
        val path = (try { Uri.parse(url!!.trim()).path } catch (e: Exception) { null }) ?: return false
        return path.startsWith("/x/")
    }

    fun isKickUrl(url: String?): Boolean = isUrlOnDomain(url, "kick.com")

    /**
     * Makes an intent parsed from web content safe to launch: browsable only, no explicit
     * component, no URI grants. Returns null when it would open this app itself.
     */
    fun sanitizeWebIntent(context: Context, intent: Intent): Intent? {
        fun clean(i: Intent) {
            i.addCategory(Intent.CATEGORY_BROWSABLE)
            i.component = null
            i.flags = i.flags and (
                Intent.FLAG_GRANT_READ_URI_PERMISSION or
                    Intent.FLAG_GRANT_WRITE_URI_PERMISSION or
                    Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION or
                    Intent.FLAG_GRANT_PREFIX_URI_PERMISSION
                ).inv()
        }
        clean(intent)
        intent.selector?.let { clean(it) }
        intent.clipData = null
        val own = context.packageName
        if (intent.`package` == own || intent.selector?.`package` == own) return null
        val resolved = try {
            context.packageManager.resolveActivity(intent, 0)?.activityInfo?.packageName
        } catch (e: Exception) {
            null
        }
        if (resolved == own) return null
        return intent
    }
}
