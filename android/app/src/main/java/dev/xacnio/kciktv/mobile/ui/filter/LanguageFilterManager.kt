package dev.xacnio.kciktv.mobile.ui.filter

import android.os.Build
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.R

class LanguageFilterManager(private val activity: MobilePlayerActivity) {

    private val prefs get() = activity.prefs
    private val binding get() = activity.binding

    fun showLanguageFilterDialog() {
        StreamLanguagePicker.show(activity)
    }

    /** The API sends either an ISO code ("tr") or an English name ("Turkish"). */
    fun getLocalizedLanguageName(languageInput: String?): String {
        if (languageInput.isNullOrBlank()) return ""
        
        return try {
            val codes = activity.resources.getStringArray(R.array.stream_language_codes)
            val localizedNames = activity.resources.getStringArray(R.array.stream_language_names)
            
            val lowerInput = languageInput.lowercase()
            var index = codes.indexOf(lowerInput)
            
            if (index < 0) {
                val englishNames = getEnglishLanguageNames()
                
                index = englishNames.indexOfFirst { it.equals(languageInput, ignoreCase = true) }
            }
            
            if (index >= 0 && index < localizedNames.size) {
                localizedNames[index]
            } else {
                val locale = java.util.Locale(languageInput)
                val appLang = prefs.languageRaw
                val currentLocale = if (!appLang.isNullOrEmpty() && appLang != "system") {
                    java.util.Locale(appLang)
                } else if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.N) {
                    @Suppress("NewApi")
                    activity.resources.configuration.locales[0]
                } else {
                    @Suppress("DEPRECATION")
                    activity.resources.configuration.locale
                }
                locale.getDisplayLanguage(currentLocale).replaceFirstChar {
                    if (it.isLowerCase()) it.titlecase(currentLocale) else it.toString()
                }
            }
        } catch (_: Exception) {
            languageInput.uppercase()
        }
    }
    
    /** For mapping the API's English language names to codes. */
    private fun getEnglishLanguageNames(): Array<String> {
        // Same order as stream_language_codes.
        return arrayOf(
            "Turkish", "English", "Afrikaans", "German", "Arabic", "Albanian", "Azerbaijani", "Belarusian",
            "Bengali", "Bosnian", "Bulgarian", "Czech", "Chinese", "Danish", "Indonesian", "Esperanto",
            "Estonian", "Faroese", "Persian", "Dutch", "Filipino", "Finnish", "French", "Georgian",
            "Hawaiian", "Croatian", "Hindi", "Hebrew", "Interlingua", "Spanish", "Swedish", "Italian",
            "Japanese", "Catalan", "Korean", "Latin", "Polish", "Latvian", "Lithuanian", "Hungarian",
            "Macedonian", "Malayalam", "Malay", "Mongolian", "Norwegian", "Norwegian Bokmål", "Portuguese", "Romanian",
            "Moldavian", "Russian", "Serbian", "Slovak", "Slovenian", "Somali", "Sundanese", "Tatar",
            "Thai", "Ukrainian", "Urdu", "Vietnamese", "Greek", "Zulu"
        )
    }

    fun getLanguageName(code: String?): String {
        if (code.isNullOrEmpty()) return ""
        return getLocalizedLanguageName(code)
    }
}
