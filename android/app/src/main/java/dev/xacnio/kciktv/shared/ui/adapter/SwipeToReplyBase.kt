package dev.xacnio.kciktv.shared.ui.adapter

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import androidx.recyclerview.widget.ItemTouchHelper
import androidx.recyclerview.widget.RecyclerView
import dev.xacnio.kciktv.R

/** Swipe right to reply. The swipe never completes (that leaves the row displaced): it arms past [armAt] and springs back. */
abstract class SwipeToReplyBase(context: Context) : ItemTouchHelper.SimpleCallback(0, ItemTouchHelper.RIGHT) {

    private val icon = androidx.core.content.ContextCompat.getDrawable(context, R.drawable.ic_reply)?.mutate()
    private val density = context.resources.displayMetrics.density
    private val maxDx = 56f * density
    private val armAt = 44f * density
    /** The line pulled far enough (it answers when let go). */
    private var armed: RecyclerView.ViewHolder? = null

    abstract fun canReply(vh: RecyclerView.ViewHolder): Boolean
    abstract fun reply(position: Int)

    override fun getMovementFlags(rv: RecyclerView, vh: RecyclerView.ViewHolder): Int =
        if (canReply(vh)) super.getMovementFlags(rv, vh) else 0

    override fun onMove(rv: RecyclerView, vh: RecyclerView.ViewHolder, target: RecyclerView.ViewHolder) = false

    // Never called: the swipe can't complete.
    override fun onSwiped(vh: RecyclerView.ViewHolder, direction: Int) {}
    override fun getSwipeThreshold(vh: RecyclerView.ViewHolder) = Float.MAX_VALUE
    override fun getSwipeEscapeVelocity(defaultValue: Float) = Float.MAX_VALUE
    override fun getSwipeVelocityThreshold(defaultValue: Float) = 0f

    override fun onChildDraw(
        c: Canvas, rv: RecyclerView, vh: RecyclerView.ViewHolder,
        dX: Float, dY: Float, actionState: Int, isCurrentlyActive: Boolean,
    ) {
        if (actionState == ItemTouchHelper.ACTION_STATE_SWIPE) {
            if (isCurrentlyActive) {
                val reach = dX >= armAt
                if (reach && armed !== vh) {
                    armed = vh
                    dev.xacnio.kciktv.shared.util.VibrationUtils.lightTick(rv.context)
                } else if (!reach && armed === vh) {
                    armed = null
                }
            } else if (armed === vh) {
                // Let go armed: answer it (once), while it springs back.
                armed = null
                val pos = vh.adapterPosition
                if (pos != RecyclerView.NO_POSITION) rv.post { reply(pos) }
            }
        }
        val dx = dX.coerceIn(0f, maxDx)
        val item = vh.itemView
        if (dx > 6f * density) icon?.let {
            val p = (dx / armAt).coerceIn(0f, 1f)
            val s = (20f * density).toInt()
            val left = item.left + (14f * density).toInt()
            val top = item.top + item.paddingTop + ((item.height - item.paddingTop - item.paddingBottom) - s) / 2
            it.setBounds(left, top, left + s, top + s)
            it.setTint(Color.WHITE)
            it.alpha = (255 * p).toInt()
            c.save()
            val sc = 0.5f + 0.5f * p
            c.scale(sc, sc, left + s / 2f, top + s / 2f)
            it.draw(c)
            c.restore()
        }
        super.onChildDraw(c, rv, vh, dx, dY, actionState, isCurrentlyActive)
    }

    override fun clearView(rv: RecyclerView, vh: RecyclerView.ViewHolder) {
        super.clearView(rv, vh)
        vh.itemView.translationX = 0f
        if (armed === vh) armed = null
    }
}
