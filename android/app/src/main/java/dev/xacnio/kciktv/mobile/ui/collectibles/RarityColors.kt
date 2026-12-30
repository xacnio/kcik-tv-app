package dev.xacnio.kciktv.mobile.ui.collectibles

import android.graphics.Color
import java.util.Locale

object RarityColors {
    fun of(rarity: String?): Int = when (rarity?.lowercase(Locale.US)) {
        "uncommon" -> Color.parseColor("#53FC18")
        "rare" -> Color.parseColor("#3B9CFF")
        "epic" -> Color.parseColor("#B469FF")
        "legendary" -> Color.parseColor("#FFA41B")
        "mythic", "mythical" -> Color.parseColor("#FF4D6D")
        else -> Color.parseColor("#8C9099")
    }
}
