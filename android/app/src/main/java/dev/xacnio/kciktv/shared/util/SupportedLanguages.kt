package dev.xacnio.kciktv.shared.util

import android.content.Context
import java.util.Locale

object SupportedLanguages {
    
    data class Language(
        val code: String,
        val displayName: String, // English name
        val nativeName: String
    )
    
    /** Add an entry here when adding a values-XX folder. */
    private val SUPPORTED_LANGUAGES = listOf(
        Language("en", "English", "English"),
        Language("tr", "Turkish", "Türkçe"),
        Language("es", "Spanish", "Español"),
        Language("fr", "French", "Français"),
        Language("ar", "Arabic", "العربية"),
        Language("de", "German", "Deutsch")
        // Language("ru", "Russian", "Русский"),
        // Language("ja", "Japanese", "日本語"),
        // Language("ko", "Korean", "한국어"),
        // Language("zh", "Chinese", "中文"),
        // Language("pt", "Portuguese", "Português"),
    )
    
    fun getAll(): List<Language> = SUPPORTED_LANGUAGES
    
    fun getByCode(code: String): Language? = SUPPORTED_LANGUAGES.find { it.code == code }
    
    /** Native name, e.g. "Türkçe" for "tr". */
    fun getDisplayName(code: String): String {
        return getByCode(code)?.nativeName ?: code.uppercase()
    }
    
    fun getDeviceLanguageCode(): String {
        return Locale.getDefault().language
    }
    
    fun isSupported(code: String): Boolean {
        return SUPPORTED_LANGUAGES.any { it.code == code }
    }
    
    /** "System Default" first, then each language's native name. */
    fun getDisplayNamesForDialog(@Suppress("UNUSED_PARAMETER") context: Context, systemDefaultLabel: String): Array<String> {
        val names = mutableListOf(systemDefaultLabel)
        names.addAll(SUPPORTED_LANGUAGES.map { it.nativeName })
        return names.toTypedArray()
    }
    
    /** "system" first, matching [getDisplayNamesForDialog]. */
    fun getCodesForDialog(): Array<String> {
        val codes = mutableListOf("system")
        codes.addAll(SUPPORTED_LANGUAGES.map { it.code })
        return codes.toTypedArray()
    }
    
    /** 0 (system default) if not found. */
    fun getDialogIndex(code: String?): Int {
        if (code == null || code == "system") return 0
        val index = SUPPORTED_LANGUAGES.indexOfFirst { it.code == code }
        return if (index >= 0) index + 1 else 0 // "system" is at index 0
    }
}
