package dev.xacnio.kciktv.shared.util

object CardImageUrl {

    /** Card art is served at 128x169; anything wider than that is upscaling for nothing. */
    const val NATIVE_WIDTH = 128
    const val NATIVE_HEIGHT = 169

    /** Adds the CDN's inline resize params (small webp, not full png); urls with a query string are left alone. */
    fun sized(url: String, width: Int = NATIVE_WIDTH, quality: Int = 75): String =
        uniffi.kciktv_mobile.cdnSized(url, width.toUInt(), quality.toUInt())
}
