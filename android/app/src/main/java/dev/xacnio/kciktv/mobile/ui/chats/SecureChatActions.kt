package dev.xacnio.kciktv.mobile.ui.chats

import android.content.res.ColorStateList
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.text.format.DateUtils
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import androidx.core.content.ContextCompat
import com.bumptech.glide.Glide
import com.google.android.material.button.MaterialButton
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.mobile.ui.glass.GlassSheet
import dev.xacnio.kciktv.shared.messenger.SecureMessaging
import uniffi.kciktv_mobile.SecureChatPrefs
import uniffi.kciktv_mobile.SecureContact

/** An encrypted conversation's options, from the Chats list (long press) and the conversation's ⋮; stored on this phone only. */
object SecureChatActions {

    private const val RED = 0xFFFF6B6B.toInt()

    fun prefs(activity: MobilePlayerActivity, peer: String): SecureChatPrefs =
        runCatching { SecureMessaging.get(activity)?.chatPrefs(peer) }.getOrNull() ?: SecureChatPrefs(0uL, 0uL, false, false, false, false)

    private fun save(activity: MobilePlayerActivity, peer: String, p: SecureChatPrefs) {
        SecureMessaging.get(activity)?.setChatPrefs(peer, p)
    }

    /** `mutedUntil` = [ULong.MAX_VALUE] means always. */
    fun isMuted(p: SecureChatPrefs) = p.mutedUntil > (System.currentTimeMillis() / 1000).toULong()

    fun mutedText(activity: MobilePlayerActivity, p: SecureChatPrefs): String? {
        if (!isMuted(p)) return null
        if (p.mutedUntil == ULong.MAX_VALUE) return activity.getString(R.string.secure_muted_always)
        val at = p.mutedUntil.toLong() * 1000
        val flags = DateUtils.FORMAT_SHOW_TIME or (if (at - System.currentTimeMillis() > 20 * 3600_000L) DateUtils.FORMAT_SHOW_DATE or DateUtils.FORMAT_ABBREV_MONTH else 0)
        return activity.getString(R.string.secure_muted_until, DateUtils.formatDateTime(activity, at, flags))
    }

    /** [inChat]: opened from the conversation itself (no "mark unread" there). */
    fun show(
        activity: MobilePlayerActivity,
        c: SecureContact,
        inChat: Boolean,
        changed: () -> Unit,
        cleared: () -> Unit = {},
        deleted: () -> Unit = {},
    ) {
        val d = activity.resources.displayMetrics.density
        fun dp(v: Float) = (v * d).toInt()
        val dialog = GlassSheet.dialog(activity)
        val root = LinearLayout(activity).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundResource(R.drawable.bg_bottom_sheet)
            setPadding(0, 0, 0, dp(14f))
        }
        root.addView(View(activity).apply { setBackgroundResource(R.drawable.bg_handle_bar) },
            LinearLayout.LayoutParams(dp(40f), dp(4f)).apply { gravity = Gravity.CENTER_HORIZONTAL; topMargin = dp(12f) })

        val sub = TextView(activity).apply {
            setTextColor(0xFF8C9099.toInt())
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12.5f)
        }
        root.addView(LinearLayout(activity).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(20f), dp(14f), dp(20f), dp(10f))
            addView(ImageView(activity).also { iv ->
                Glide.with(activity)
                    .load(ChatAvatars.get(c.kickName.lowercase(), c.kickName) ?: uniffi.kciktv_mobile.defaultAvatarUrl(c.kickName.lowercase()))
                    .circleCrop().into(iv)
            }, LinearLayout.LayoutParams(dp(42f), dp(42f)))
            addView(LinearLayout(activity).apply {
                orientation = LinearLayout.VERTICAL
                addView(TextView(activity).apply {
                    text = c.kickName
                    setTextColor(0xFFFFFFFF.toInt())
                    setTextSize(TypedValue.COMPLEX_UNIT_SP, 17f)
                    typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
                })
                addView(sub)
            }, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginStart = dp(12f) })
        })
        root.addView(View(activity).apply { setBackgroundResource(R.color.glass_hairline) },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 1).apply { bottomMargin = dp(4f) })

        val body = LinearLayout(activity).apply { orientation = LinearLayout.VERTICAL }
        root.addView(androidx.core.widget.NestedScrollView(activity).apply { addView(body) },
            LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))

        fun row(icon: Int, label: String, color: Int = 0xF2FFFFFF.toInt(), hint: String? = null, end: View? = null, onClick: () -> Unit): View {
            return LinearLayout(activity).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                minimumHeight = dp(52f)
                setPadding(dp(20f), dp(6f), dp(16f), dp(6f))
                background = ContextCompat.getDrawable(activity, R.drawable.bg_item_ripple)
                setOnClickListener { onClick() }
                addView(ImageView(activity).apply {
                    setImageResource(icon)
                    imageTintList = ColorStateList.valueOf(if (color == RED) RED else 0xB3FFFFFF.toInt())
                }, LinearLayout.LayoutParams(dp(22f), dp(22f)))
                addView(LinearLayout(activity).apply {
                    orientation = LinearLayout.VERTICAL
                    addView(TextView(activity).apply {
                        text = label
                        setTextColor(color)
                        setTextSize(TypedValue.COMPLEX_UNIT_SP, 15f)
                    })
                    if (hint != null) addView(TextView(activity).apply {
                        text = hint
                        setTextColor(0xFF8C9099.toInt())
                        setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
                    })
                }, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginStart = dp(18f) })
                if (end != null) addView(end)
            }
        }

        lateinit var render: () -> Unit
        var muteOpen = false
        render = {
            val p = prefs(activity, c.identity)
            val muted = isMuted(p)
            sub.text = listOfNotNull(
                mutedText(activity, p),
                if (p.blocked) activity.getString(R.string.secure_blocked) else null,
                if (p.pinnedAt > 0uL) activity.getString(R.string.secure_pinned) else null,
            ).ifEmpty { listOf(activity.getString(R.string.secure_e2e)) }.joinToString(" · ")
            body.removeAllViews()

            body.addView(row(R.drawable.ic_pin, activity.getString(if (p.pinnedAt > 0uL) R.string.secure_unpin else R.string.secure_pin)) {
                save(activity, c.identity, p.copy(pinnedAt = if (p.pinnedAt > 0uL) 0uL else (System.currentTimeMillis() / 1000).toULong()))
                changed(); dialog.dismiss()
            })
            if (!inChat) {
                val conv = SecureMessaging.get(activity)?.conversations()?.firstOrNull { it.contact.identity == c.identity }
                val unread = (conv?.unread ?: 0u) > 0u || p.markedUnread
                body.addView(row(R.drawable.ic_check, activity.getString(if (unread) R.string.secure_mark_read else R.string.secure_mark_unread)) {
                    val m = SecureMessaging.get(activity)
                    if (unread) {
                        m?.markRead(c.identity)
                        SecureMessaging.clearNotification(c.identity)
                    } else save(activity, c.identity, p.copy(markedUnread = true))
                    changed(); dialog.dismiss()
                })
            }

            body.addView(row(
                if (muted) R.drawable.ic_notifications else R.drawable.ic_volume_off,
                activity.getString(if (muted) R.string.secure_unmute else R.string.secure_mute),
                hint = mutedText(activity, p),
            ) {
                if (muted) {
                    save(activity, c.identity, p.copy(mutedUntil = 0uL)); changed(); render()
                } else {
                    muteOpen = !muteOpen; render()
                }
            })
            if (muteOpen && !muted) {
                val chips = LinearLayout(activity).apply {
                    orientation = LinearLayout.HORIZONTAL
                    setPadding(dp(60f), 0, dp(16f), dp(8f))
                }
                val now = System.currentTimeMillis() / 1000
                listOf(
                    R.string.secure_mute_8h to (now + 8 * 3600).toULong(),
                    R.string.secure_mute_1w to (now + 7 * 24 * 3600).toULong(),
                    R.string.secure_mute_always to ULong.MAX_VALUE,
                ).forEach { (label, until) ->
                    chips.addView(TextView(activity).apply {
                        text = activity.getString(label)
                        setTextColor(0xF2FFFFFF.toInt())
                        setTextSize(TypedValue.COMPLEX_UNIT_SP, 13.5f)
                        gravity = Gravity.CENTER
                        setPadding(dp(14f), dp(8f), dp(14f), dp(8f))
                        background = GradientDrawable().apply {
                            cornerRadius = dp(18f).toFloat()
                            setColor(0x14FFFFFF)
                            setStroke(1, 0x26FFFFFF)
                        }
                        foreground = ContextCompat.getDrawable(activity, R.drawable.bg_item_ripple)
                        setOnClickListener {
                            muteOpen = false
                            save(activity, c.identity, p.copy(mutedUntil = until))
                            SecureMessaging.clearNotification(c.identity)
                            changed(); render()
                        }
                    }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { marginEnd = dp(8f) })
                }
                body.addView(chips)
            }

            // The row toggles it (the switch only shows it).
            fun toggle(on: Boolean) = androidx.appcompat.widget.SwitchCompat(activity).apply {
                isChecked = on
                isClickable = false
                isFocusable = false
            }
            val sound = toggle(!p.noSound)
            body.addView(row(R.drawable.ic_volume, activity.getString(R.string.secure_notif_sound), end = sound) {
                save(activity, c.identity, prefs(activity, c.identity).let { it.copy(noSound = !it.noSound) }); changed(); render()
            })
            val vib = toggle(!p.noVibrate)
            body.addView(row(R.drawable.ic_vibrate, activity.getString(R.string.secure_notif_vibrate), end = vib) {
                save(activity, c.identity, prefs(activity, c.identity).let { it.copy(noVibrate = !it.noVibrate) }); changed(); render()
            })

            if (c.keyRequired) {
                body.addView(row(R.drawable.ic_lock, activity.getString(R.string.secure_key_title),
                    hint = activity.getString(if (c.hasKey) R.string.secure_key_set else R.string.secure_key_missing)) {
                    dialog.dismiss()
                    askKey(activity, c) { changed() }
                })
            }
            body.addView(row(R.drawable.ic_lock, activity.getString(R.string.secure_safety_title)) {
                dialog.dismiss()
                SecureInbox.showSafety(activity, c) { changed() }
            })
            body.addView(row(R.drawable.ic_info, activity.getString(R.string.secure_kick_profile)) {
                dialog.dismiss()
                if (activity.secureChatScreen.isOpen) activity.secureChatScreen.close()
                activity.channelProfileManager.openChannelProfile(c.kickName.lowercase())
            })

            body.addView(View(activity).apply { setBackgroundResource(R.color.glass_hairline) },
                LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 1).apply { topMargin = dp(4f); bottomMargin = dp(4f) })

            body.addView(row(R.drawable.ic_close, activity.getString(R.string.secure_clear_chat), RED) {
                dialog.dismiss()
                confirm(activity, activity.getString(R.string.secure_clear_chat), activity.getString(R.string.secure_clear_desc, c.kickName), activity.getString(R.string.secure_clear)) {
                    SecureMessaging.get(activity)?.clearConversation(c.identity)
                    SecureMessaging.clearNotification(c.identity)
                    cleared(); changed()
                }
            })
            body.addView(row(R.drawable.ic_block, activity.getString(if (p.blocked) R.string.secure_unblock else R.string.secure_block), RED) {
                dialog.dismiss()
                if (p.blocked) {
                    save(activity, c.identity, prefs(activity, c.identity).copy(blocked = false)); changed()
                } else confirm(activity, activity.getString(R.string.secure_block_title, c.kickName), activity.getString(R.string.secure_block_desc, c.kickName), activity.getString(R.string.secure_block)) {
                    save(activity, c.identity, prefs(activity, c.identity).copy(blocked = true))
                    SecureMessaging.clearNotification(c.identity)
                    changed()
                }
            })
            body.addView(row(R.drawable.ic_delete, activity.getString(R.string.secure_delete_chat), RED) {
                dialog.dismiss()
                confirmDelete(activity, c) { deleted(); changed() }
            })
        }
        render()
        dialog.setContentView(root)
        dialog.show()
    }

    /** Their 4-digit message key; it goes, encrypted, with our messages to them. */
    fun askKey(activity: MobilePlayerActivity, c: SecureContact, done: () -> Unit) {
        val d = activity.resources.displayMetrics.density
        fun dp(v: Float) = (v * d).toInt()
        val dialog = GlassSheet.dialog(activity)
        val root = LinearLayout(activity).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundResource(R.drawable.bg_bottom_sheet)
            setPadding(dp(22f), 0, dp(22f), dp(20f))
        }
        root.addView(View(activity).apply { setBackgroundResource(R.drawable.bg_handle_bar) },
            LinearLayout.LayoutParams(dp(40f), dp(4f)).apply { gravity = Gravity.CENTER_HORIZONTAL; topMargin = dp(12f) })
        root.addView(TextView(activity).apply {
            text = activity.getString(R.string.secure_key_title)
            setTextColor(0xFFFFFFFF.toInt())
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 18f)
            typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
        }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = dp(18f) })
        root.addView(TextView(activity).apply {
            text = activity.getString(R.string.secure_key_enter_desc, c.kickName)
            setTextColor(0xFFA6ABB3.toInt())
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f)
            setLineSpacing(0f, 1.15f)
        }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = dp(6f) })
        val input = android.widget.EditText(activity).apply {
            inputType = android.text.InputType.TYPE_CLASS_NUMBER or android.text.InputType.TYPE_NUMBER_VARIATION_PASSWORD
            filters = arrayOf(android.text.InputFilter.LengthFilter(4))
            hint = "• • • •"
            gravity = Gravity.CENTER
            setTextColor(0xFFFFFFFF.toInt())
            setHintTextColor(0x55FFFFFF)
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 26f)
            letterSpacing = 0.5f
            typeface = Typeface.create("monospace", Typeface.BOLD)
            setBackgroundResource(R.drawable.bg_chats_field)
            setPadding(dp(16f), dp(10f), dp(16f), dp(10f))
            importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO
        }
        root.addView(input, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(58f)).apply { topMargin = dp(18f) })
        val buttons = LinearLayout(activity).apply { orientation = LinearLayout.HORIZONTAL }
        buttons.addView(MaterialButton(activity).apply {
            text = activity.getString(if (c.hasKey) R.string.secure_key_forget else R.string.cancel)
            isAllCaps = false
            setTextColor(0xE6FFFFFF.toInt())
            backgroundTintList = ColorStateList.valueOf(0x1AFFFFFF)
            cornerRadius = dp(22f)
            insetTop = 0; insetBottom = 0
            elevation = 0f; stateListAnimator = null
            setOnClickListener {
                if (c.hasKey) SecureMessaging.get(activity)?.setContactKey(c.identity, null)
                dialog.dismiss()
                if (c.hasKey) done()
            }
        }, LinearLayout.LayoutParams(0, dp(46f), 1f).apply { marginEnd = dp(6f) })
        val save = MaterialButton(activity).apply {
            text = activity.getString(R.string.secure_key_save)
            isAllCaps = false
            setTextColor(0xFF0B0C0E.toInt())
            backgroundTintList = ColorStateList.valueOf(0xFF53FC18.toInt())
            cornerRadius = dp(22f)
            insetTop = 0; insetBottom = 0
            elevation = 0f; stateListAnimator = null
            isEnabled = false
            alpha = 0.5f
            setOnClickListener {
                SecureMessaging.get(activity)?.setContactKey(c.identity, input.text.toString())
                dialog.dismiss()
                done()
            }
        }
        input.addTextChangedListener(object : android.text.TextWatcher {
            override fun beforeTextChanged(s: CharSequence?, a: Int, b: Int, n: Int) {}
            override fun onTextChanged(s: CharSequence?, a: Int, b: Int, n: Int) {}
            override fun afterTextChanged(s: android.text.Editable?) {
                val ok = s?.length == 4
                save.isEnabled = ok
                save.alpha = if (ok) 1f else 0.5f
            }
        })
        buttons.addView(save, LinearLayout.LayoutParams(0, dp(46f), 1f).apply { marginStart = dp(6f) })
        root.addView(buttons, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = dp(22f) })
        dialog.setContentView(root)
        dialog.setOnShowListener {
            input.requestFocus()
            input.postDelayed({
                (activity.getSystemService(android.content.Context.INPUT_METHOD_SERVICE) as android.view.inputmethod.InputMethodManager)
                    .showSoftInput(input, android.view.inputmethod.InputMethodManager.SHOW_IMPLICIT)
            }, 150)
        }
        dialog.show()
    }

    fun confirmDelete(activity: MobilePlayerActivity, c: SecureContact, done: () -> Unit) {
        confirm(activity, activity.getString(R.string.secure_delete_chat), activity.getString(R.string.secure_delete_desc, c.kickName), activity.getString(R.string.delete)) {
            SecureMessaging.get(activity)?.deleteConversation(c.identity)
            SecureMessaging.clearNotification(c.identity)
            done()
        }
    }

    fun confirm(activity: MobilePlayerActivity, title: String, message: String, action: String, ok: () -> Unit) {
        val d = activity.resources.displayMetrics.density
        fun dp(v: Float) = (v * d).toInt()
        val dialog = GlassSheet.dialog(activity)
        val root = LinearLayout(activity).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundResource(R.drawable.bg_bottom_sheet)
            setPadding(dp(22f), 0, dp(22f), dp(20f))
        }
        root.addView(View(activity).apply { setBackgroundResource(R.drawable.bg_handle_bar) },
            LinearLayout.LayoutParams(dp(40f), dp(4f)).apply { gravity = Gravity.CENTER_HORIZONTAL; topMargin = dp(12f) })
        root.addView(TextView(activity).apply {
            text = title
            setTextColor(0xFFFFFFFF.toInt())
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 18f)
            typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
        }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = dp(18f) })
        root.addView(TextView(activity).apply {
            text = message
            setTextColor(0xFFA6ABB3.toInt())
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f)
            setLineSpacing(0f, 1.15f)
        }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = dp(6f) })
        val buttons = LinearLayout(activity).apply { orientation = LinearLayout.HORIZONTAL }
        buttons.addView(MaterialButton(activity).apply {
            text = activity.getString(R.string.cancel)
            isAllCaps = false
            setTextColor(0xE6FFFFFF.toInt())
            backgroundTintList = ColorStateList.valueOf(0x1AFFFFFF)
            rippleColor = ColorStateList.valueOf(0x22FFFFFF)
            cornerRadius = dp(22f)
            insetTop = 0; insetBottom = 0
            elevation = 0f; stateListAnimator = null
            setOnClickListener { dialog.dismiss() }
        }, LinearLayout.LayoutParams(0, dp(46f), 1f).apply { marginEnd = dp(6f) })
        buttons.addView(MaterialButton(activity).apply {
            text = action
            isAllCaps = false
            setTextColor(0xFFFFFFFF.toInt())
            backgroundTintList = ColorStateList.valueOf(0xFFE5484D.toInt())
            cornerRadius = dp(22f)
            insetTop = 0; insetBottom = 0
            elevation = 0f; stateListAnimator = null
            setOnClickListener { dialog.dismiss(); ok() }
        }, LinearLayout.LayoutParams(0, dp(46f), 1f).apply { marginStart = dp(6f) })
        root.addView(buttons, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = dp(22f) })
        dialog.setContentView(root)
        dialog.show()
    }
}
