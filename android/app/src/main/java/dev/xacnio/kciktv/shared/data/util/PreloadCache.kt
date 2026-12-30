package dev.xacnio.kciktv.shared.data.util

import dev.xacnio.kciktv.shared.data.model.TopCategory
import dev.xacnio.kciktv.shared.data.model.ChannelItem
import dev.xacnio.kciktv.shared.data.repository.ChannelListData

/** Data preloaded during the splash screen so the main activity opens without shimmer. */
object PreloadCache {
    var categories: List<TopCategory>? = null
    var featuredStreams: ChannelListData? = null
    var followingStreams: List<ChannelItem>? = null
    var isAuthValid: Boolean? = null

    /** Followed live channels for the Following tab's warm start; unlike [followingStreams], [clear] keeps it. */
    @Volatile var followingStreamsForTab: List<ChannelItem>? = null

    fun clear() {
        categories = null
        featuredStreams = null
        followingStreams = null
        isAuthValid = null
        // followingStreamsForTab stays for the whole session.
    }
}
