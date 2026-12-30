package dev.xacnio.kciktv.shared.util

object EmoteTags {

    data class Tag(val start: Int, val end: Int, val id: Long, val name: String) {
        /** The id as the image cache and adapters key it. */
        val idText: String get() = id.toString()
    }

    private const val OPEN = "[emote:"

    /** The well-formed emote tags in [content], in order. */
    fun find(content: CharSequence?): List<Tag> {
        if (content.isNullOrEmpty() || !content.contains(OPEN)) return emptyList()
        return uniffi.kciktv_mobile.emoteTags(content.toString())
            .map { Tag(it.start.toInt(), it.end.toInt(), it.id, it.name) }
    }

    /** [content] with every tag replaced by [replace]'s text. */
    inline fun replace(content: String, replace: (Tag) -> CharSequence): String {
        val tags = find(content)
        if (tags.isEmpty()) return content
        val out = StringBuilder(content.length)
        var last = 0
        for (tag in tags) {
            out.append(content, last, tag.start).append(replace(tag))
            last = tag.end
        }
        return out.append(content, last, content.length).toString()
    }
}
