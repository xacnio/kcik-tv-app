package dev.xacnio.kciktv.shared.ui.dialog

import android.app.Dialog
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.text.Editable
import android.text.TextWatcher
import android.view.LayoutInflater
import android.view.View
import android.view.ViewGroup
import android.widget.EditText
import android.widget.ImageView
import android.widget.ProgressBar
import android.widget.TextView
import android.widget.Toast
import androidx.lifecycle.lifecycleScope
import com.google.android.material.bottomsheet.BottomSheetBehavior
import com.google.android.material.bottomsheet.BottomSheetDialogFragment
import com.google.android.material.button.MaterialButton
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.mobile.ui.glass.GlassSheet
import dev.xacnio.kciktv.mobile.ui.glass.TierSlider
import dev.xacnio.kciktv.shared.data.model.GiftMetadata
import dev.xacnio.kciktv.shared.data.prefs.AppPreferences
import dev.xacnio.kciktv.shared.data.repository.AuthRepository
import dev.xacnio.kciktv.shared.data.repository.ChannelRepository
import kotlinx.coroutines.launch
import java.text.NumberFormat
import java.util.Locale

class GiftShopBottomSheet : BottomSheetDialogFragment() {

    private var channelId: Long = 0
    private var channelSlug: String? = null
    private var balance: Long? = null
    private var gifts: List<GiftMetadata> = emptyList()
    private var pick = 0
    private var busy = false

    companion object {
        private const val ARG_CHANNEL_ID = "channel_id"
        private const val ARG_SLUG = "channel_slug"

        /** Kick's gift list rarely changes: kept for the app's lifetime once loaded. */
        private var cachedGifts: List<GiftMetadata>? = null

        fun newInstance(channelId: Long, slug: String? = null): GiftShopBottomSheet {
            val fragment = GiftShopBottomSheet()
            fragment.arguments = Bundle().apply {
                putLong(ARG_CHANNEL_ID, channelId)
                putString(ARG_SLUG, slug)
            }
            return fragment
        }
    }

    private val numbers = NumberFormat.getNumberInstance(Locale.getDefault())

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        channelId = arguments?.getLong(ARG_CHANNEL_ID) ?: 0
        channelSlug = arguments?.getString(ARG_SLUG)
    }

    override fun onCreateDialog(savedInstanceState: Bundle?): Dialog = GlassSheet.dialog(requireContext())

    override fun onCreateView(inflater: LayoutInflater, container: ViewGroup?, savedInstanceState: Bundle?): View? =
        inflater.inflate(R.layout.bottom_sheet_gift_shop, container, false)

    override fun onStart() {
        super.onStart()
        dialog?.findViewById<View>(com.google.android.material.R.id.design_bottom_sheet)?.let {
            val behavior = BottomSheetBehavior.from(it)
            behavior.skipCollapsed = true
            behavior.state = BottomSheetBehavior.STATE_EXPANDED
        }
    }

    override fun onViewCreated(view: View, savedInstanceState: Bundle?) {
        super.onViewCreated(view, savedInstanceState)
        view.findViewById<View>(R.id.btnClose).setOnClickListener { dismiss() }

        val slider = view.findViewById<TierSlider>(R.id.giftSlider)
        slider.onChange = { i ->
            pick = i
            bindPick(view, animate = true)
        }

        val message = view.findViewById<EditText>(R.id.edtGiftMessage)
        message.addTextChangedListener(object : TextWatcher {
            override fun beforeTextChanged(s: CharSequence?, start: Int, count: Int, after: Int) {}
            override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {}
            override fun afterTextChanged(s: Editable?) = bindCounter(view)
        })

        view.findViewById<View>(R.id.btnSendGift).setOnClickListener { send(view) }
        view.findViewById<View>(R.id.btnGetKicks).setOnClickListener { openOnKick() }
        view.findViewById<View>(R.id.giftShopRetry).setOnClickListener { loadGifts(view) }

        val token = AppPreferences(requireContext()).authToken
        if (token.isNullOrEmpty()) {
            showState(view, getString(R.string.kicks_sign_in), retry = false)
            return
        }
        refreshBalance(view, token)
        loadGifts(view)
    }

    private fun refreshBalance(view: View, token: String) {
        lifecycleScope.launch {
            val data = AuthRepository().fetchKicksBalance(token)
            data?.balance?.available?.let {
                balance = it
                if (isAdded) {
                    view.findViewById<TextView>(R.id.txtBalance).text = numbers.format(it)
                    if (gifts.isNotEmpty()) bindPick(view, animate = false)
                }
            }
        }
    }

    private fun loadGifts(view: View) {
        cachedGifts?.takeIf { it.isNotEmpty() }?.let {
            showGifts(view, it)
            return
        }
        showState(view, null, retry = false)
        lifecycleScope.launch {
            val result = ChannelRepository().getGifts()
            if (!isAdded) return@launch
            val list = result.getOrNull()
                ?.filter { !it.giftId.isNullOrEmpty() && (it.amount ?: 0) > 0 }
                ?.sortedBy { it.amount ?: 0 }
                .orEmpty()
            if (list.isEmpty()) {
                showState(view, getString(R.string.kicks_load_failed), retry = true)
            } else {
                cachedGifts = list
                showGifts(view, list)
            }
        }
    }

    private fun showState(view: View, text: String?, retry: Boolean) {
        view.findViewById<View>(R.id.giftShopState).visibility = View.VISIBLE
        view.findViewById<View>(R.id.giftPicker).visibility = View.GONE
        view.findViewById<ProgressBar>(R.id.giftShopProgress).visibility = if (text == null) View.VISIBLE else View.GONE
        view.findViewById<TextView>(R.id.giftShopStateText).apply {
            visibility = if (text == null) View.GONE else View.VISIBLE
            this.text = text
        }
        view.findViewById<View>(R.id.giftShopRetry).visibility = if (retry) View.VISIBLE else View.GONE
    }

    private fun showGifts(view: View, list: List<GiftMetadata>) {
        gifts = list
        pick = pick.coerceIn(0, list.size - 1)
        view.findViewById<View>(R.id.giftShopState).visibility = View.GONE
        val picker = view.findViewById<View>(R.id.giftPicker)
        if (picker.visibility != View.VISIBLE) {
            picker.alpha = 0f
            picker.visibility = View.VISIBLE
            picker.animate().alpha(1f).setDuration(180).start()
        }
        val slider = view.findViewById<TierSlider>(R.id.giftSlider)
        slider.stops = list.size
        slider.setIndex(pick)
        bindPick(view, animate = false)
    }

    private fun bindPick(view: View, animate: Boolean) {
        val gift = gifts.getOrNull(pick) ?: return
        val amount = (gift.amount ?: 0).toLong()

        // KICKs coins pour onto the stage (real physics), more the bigger the gift.
        val pile = view.findViewById<dev.xacnio.kciktv.mobile.ui.glass.KicksPileView>(R.id.giftPile)
        pile.setAmount(amount)
        view.findViewById<TextView>(R.id.giftAmount).text = numbers.format(amount)
        val pinned = gift.pinnedTime?.takeIf { it > 0 }?.let { formatPin(it) }
        view.findViewById<TextView>(R.id.giftName).text = listOfNotNull(
            gift.name?.takeIf { it.isNotBlank() },
            pinned?.let { getString(R.string.kicks_pinned_for, it) },
        ).joinToString(" · ")

        val limit = gift.characterLimit?.takeIf { it > 0 }
        val row = view.findViewById<View>(R.id.giftMessageRow)
        row.visibility = if (limit != null) View.VISIBLE else View.GONE
        bindCounter(view)

        val missing = balance?.let { amount - it }?.takeIf { it > 0 }
        view.findViewById<View>(R.id.giftNeedMore).visibility = if (missing != null) View.VISIBLE else View.GONE
        view.findViewById<View>(R.id.btnGetKicks).visibility =
            if (missing != null && !channelSlug.isNullOrEmpty()) View.VISIBLE else View.GONE
        if (missing != null) {
            view.findViewById<TextView>(R.id.giftNeedMoreText).text =
                getString(R.string.kicks_need_more, numbers.format(missing))
        }
        val send = view.findViewById<MaterialButton>(R.id.btnSendGift)
        send.isEnabled = missing == null && !busy
        send.alpha = if (missing == null) 1f else 0.45f
    }

    private fun bindCounter(view: View) {
        val gift = gifts.getOrNull(pick) ?: return
        val limit = gift.characterLimit?.takeIf { it > 0 } ?: return
        val typed = view.findViewById<EditText>(R.id.edtGiftMessage).text?.length ?: 0
        view.findViewById<TextView>(R.id.giftMessageCounter).apply {
            text = "$typed/$limit"
            setTextColor(if (typed > limit) 0xFFFF5A5A.toInt() else 0xFF8C9099.toInt())
        }
    }

    private fun formatPin(seconds: Long): String {
        val minutes = (seconds / 60).toInt()
        return if (minutes >= 60 && minutes % 60 == 0) getString(R.string.kicks_hours, minutes / 60)
        else getString(R.string.kicks_minutes, minutes.coerceAtLeast(1))
    }

    private fun send(view: View) {
        if (busy) return
        val gift = gifts.getOrNull(pick) ?: return
        val amount = (gift.amount ?: 0).toLong()
        val token = AppPreferences(requireContext()).authToken ?: return
        if (balance != null && balance!! < amount) {
            Toast.makeText(requireContext(), R.string.kicks_not_enough, Toast.LENGTH_SHORT).show()
            return
        }
        val limit = gift.characterLimit?.takeIf { it > 0 }
        val input = view.findViewById<EditText>(R.id.edtGiftMessage)
        val message = if (limit != null) input.text.toString().trim() else ""
        if (limit != null && message.length > limit) {
            Toast.makeText(requireContext(), R.string.kicks_message_too_long, Toast.LENGTH_SHORT).show()
            return
        }

        busy = true
        val button = view.findViewById<MaterialButton>(R.id.btnSendGift)
        val progress = view.findViewById<View>(R.id.giftSendProgress)
        val label = button.text
        button.isEnabled = false
        button.text = ""
        button.icon = null
        progress.visibility = View.VISIBLE

        lifecycleScope.launch {
            val response = AuthRepository().sendGift(token, channelId, gift.giftId!!, message)
            if (!isAdded) return@launch
            busy = false
            progress.visibility = View.GONE
            button.text = label
            button.setIconResource(R.drawable.ic_send)
            val ok = response?.message == "Success"
            if (ok) {
                balance = response?.data?.balance?.available ?: balance?.minus(amount)
                balance?.let { view.findViewById<TextView>(R.id.txtBalance).text = numbers.format(it) }
                input.setText("")
                Toast.makeText(requireContext(), getString(R.string.kicks_gift_sent, gift.name ?: ""), Toast.LENGTH_SHORT).show()
                bindPick(view, animate = false)
            } else {
                val err = response?.data?.details ?: response?.message ?: getString(R.string.gift_unknown_error)
                Toast.makeText(requireContext(), getString(R.string.gift_send_failed, err), Toast.LENGTH_SHORT).show()
                bindPick(view, animate = false)
            }
        }
    }

    /** Buying KICKs stays on Kick: the channel's page in the browser. */
    private fun openOnKick() {
        val slug = channelSlug ?: return
        try {
            startActivity(Intent(Intent.ACTION_VIEW, Uri.parse("https://kick.com/$slug")))
        } catch (_: Exception) {
        }
    }
}
