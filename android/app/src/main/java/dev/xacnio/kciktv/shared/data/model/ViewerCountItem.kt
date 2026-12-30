package dev.xacnio.kciktv.shared.data.model

import com.google.gson.annotations.SerializedName
import dev.xacnio.kciktv.shared.data.model.ViewerCountItem

/** Item of the current-viewers API response. */
data class ViewerCountItem(
    @SerializedName("id")
    val id: Long,
    
    @SerializedName("viewers")
    val viewers: Int
)
