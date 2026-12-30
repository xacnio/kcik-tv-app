package dev.xacnio.kciktv.shared.util


object DateParseUtils {
    
    /** Epoch millis truncated to whole seconds; 0 if unparseable. */
    fun parseIsoDate(isoString: String?): Long {
        if (isoString.isNullOrEmpty()) return 0
        val millis = uniffi.kciktv_mobile.parseIsoMillis(isoString) ?: return 0
        return Math.floorDiv(millis, 1000L) * 1000L
    }
    
    /** Like [parseIsoDate] but keeps milliseconds. */
    fun parseIsoDateWithMs(isoString: String?): Long {
        if (isoString.isNullOrEmpty()) return 0
        return uniffi.kciktv_mobile.parseIsoMillis(isoString) ?: 0
    }
    
    fun toIsoString(dateMillis: Long): String = uniffi.kciktv_mobile.toIsoString(dateMillis)
    
    fun isWithinSeconds(isoString: String?, seconds: Int): Boolean {
        val dateMillis = parseIsoDate(isoString)
        if (dateMillis <= 0) return false
        
        val diff = System.currentTimeMillis() - dateMillis
        return diff <= seconds * 1000L
    }
}
