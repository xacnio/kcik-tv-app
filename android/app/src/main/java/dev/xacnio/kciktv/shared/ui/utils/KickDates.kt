package dev.xacnio.kciktv.shared.ui.utils

import java.text.SimpleDateFormat
import java.util.Locale
import java.util.TimeZone

/** Kick UTC timestamp ("2024-02-07T12:06:01.000000Z") as local "dd.MM.yyyy", or null if missing/unparseable. */
fun kickDate(iso: String?): String? {
    val raw = iso?.trim()?.takeIf { it.isNotEmpty() } ?: return null
    return runCatching {
        val parser = SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss", Locale.US).apply {
            timeZone = TimeZone.getTimeZone("UTC")
        }
        val date = parser.parse(raw.substringBefore(".").removeSuffix("Z")) ?: return null
        SimpleDateFormat("dd.MM.yyyy", Locale.getDefault()).format(date)
    }.getOrNull()
}
