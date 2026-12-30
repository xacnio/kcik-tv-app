package dev.xacnio.kciktv.shared.ui.adapter

import android.view.LayoutInflater
import android.view.View
import android.view.ViewGroup
import android.widget.ImageView
import android.widget.TextView
import androidx.recyclerview.widget.RecyclerView
import com.bumptech.glide.Glide
import com.bumptech.glide.load.resource.bitmap.CircleCrop
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.shared.data.model.ChannelItem

class LiveStoryAdapter(
    private val onStoryClick: (ChannelItem) -> Unit
) : RecyclerView.Adapter<LiveStoryAdapter.ViewHolder>() {

    private val items = mutableListOf<ChannelItem>()

    fun submitList(list: List<ChannelItem>) {
        items.clear()
        items.addAll(list)
        notifyDataSetChanged()
    }

    override fun onCreateViewHolder(parent: ViewGroup, viewType: Int): ViewHolder {
        val view = LayoutInflater.from(parent.context)
            .inflate(R.layout.item_live_story, parent, false)
        return ViewHolder(view)
    }

    override fun onBindViewHolder(holder: ViewHolder, position: Int) {
        holder.bind(items[position])
    }

    override fun getItemCount(): Int = items.size

    inner class ViewHolder(itemView: View) : RecyclerView.ViewHolder(itemView) {
        private val profilePic: ImageView = itemView.findViewById(R.id.liveStoryProfilePic)
        private val username: TextView = itemView.findViewById(R.id.liveStoryUsername)
        private val circle: View = itemView.findViewById(R.id.liveStoryCircle)
        private val ring: View = itemView.findViewById(R.id.liveStoryRing)
        private var opening = false

        /** Finger down: the circle sinks in and its ring glows brighter; up: it eases back. */
        private fun press(down: Boolean) {
            circle.animate().cancel()
            ring.animate().cancel()
            if (down) {
                circle.animate().scaleX(0.9f).scaleY(0.9f).setDuration(140L)
                    .setInterpolator(android.view.animation.DecelerateInterpolator(2f)).start()
                ring.animate().alpha(0.55f).setDuration(140L).start()
                username.animate().alpha(0.6f).setDuration(140L).start()
            } else {
                circle.animate().scaleX(1f).scaleY(1f).setDuration(320L)
                    .setInterpolator(android.view.animation.OvershootInterpolator(3f)).start()
                ring.animate().alpha(1f).setDuration(260L).start()
                username.animate().alpha(1f).setDuration(260L).start()
            }
        }

        /** A tap: the ring pulses out once around the circle. */
        private fun pop() {
            ring.animate().cancel()
            ring.scaleX = 1f
            ring.scaleY = 1f
            ring.animate().scaleX(1.12f).scaleY(1.12f).alpha(0.35f).setDuration(160L)
                .setInterpolator(android.view.animation.DecelerateInterpolator())
                .withEndAction {
                    ring.animate().scaleX(1f).scaleY(1f).alpha(1f).setDuration(220L)
                        .setInterpolator(android.view.animation.OvershootInterpolator(2f)).start()
                }.start()
        }

        fun bind(channel: ChannelItem) {
            username.text = channel.username
            Glide.with(profilePic)
                .load(channel.getEffectiveProfilePicUrl())
                .transform(CircleCrop())
                .placeholder(R.drawable.bg_rounded_circle)
                .into(profilePic)
            itemView.setOnClickListener {
                // Opens once the circle has sprung back: the tap is seen before the player comes up.
                if (opening) return@setOnClickListener
                opening = true
                pop()
                itemView.postDelayed({
                    opening = false
                    // Its avatar flies to the player's avatar as a drop of glass.
                    dev.xacnio.kciktv.mobile.ui.player.PlayerTransition.fromAvatar(profilePic)
                    onStoryClick(channel)
                }, 140L)
            }
            itemView.setOnTouchListener { _, ev ->
                when (ev.actionMasked) {
                    android.view.MotionEvent.ACTION_DOWN -> press(true)
                    android.view.MotionEvent.ACTION_UP, android.view.MotionEvent.ACTION_CANCEL -> press(false)
                }
                false
            }
        }
    }
}
