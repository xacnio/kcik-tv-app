package dev.xacnio.kciktv.mobile.ui.chats

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.graphics.Typeface
import android.text.format.DateUtils
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.view.inputmethod.EditorInfo
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.TextView
import android.widget.Toast
import androidx.lifecycle.lifecycleScope
import com.bumptech.glide.Glide
import com.google.android.material.bottomsheet.BottomSheetBehavior
import com.google.android.material.bottomsheet.BottomSheetDialog
import com.google.android.material.button.MaterialButton
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.mobile.ui.glass.GlassSheet
import dev.xacnio.kciktv.shared.data.repository.ChannelRepository
import dev.xacnio.kciktv.shared.messenger.SecureMessaging
import kotlinx.coroutines.launch
import uniffi.kciktv_mobile.SecureContact
import uniffi.kciktv_mobile.SecureLookup
import uniffi.kciktv_mobile.SecureMessage
import uniffi.kciktv_mobile.SecureRequest
import uniffi.kciktv_mobile.SecureStatus

/** Encrypted messaging sheet from the Chats tab: turning it on, starting a conversation by Kick username, the safety code. */
object SecureInbox {

    fun show(activity: MobilePlayerActivity) {
        val ctx: Context = activity
        val d = ctx.resources.displayMetrics.density
        fun dp(v: Int) = (v * d).toInt()

        val dialog = GlassSheet.dialog(activity)
        dialog.window?.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE)
        val root = sheetRoot(ctx)
        val status = TextView(ctx).apply {
            setTextColor(0xFF8C9099.toInt())
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12.5f)
        }
        root.addView(titleRow(ctx, ctx.getString(R.string.secure_title), status))
        root.addView(hairline(ctx))
        val body = LinearLayout(ctx).apply { orientation = LinearLayout.VERTICAL }
        // Long (settings, requests, push): it scrolls inside the sheet, never cut at the bottom.
        root.addView(androidx.core.widget.NestedScrollView(ctx).apply {
            isFillViewport = false
            overScrollMode = View.OVER_SCROLL_NEVER
            addView(body, ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        dialog.setContentView(root)
        dialog.behavior.state = BottomSheetBehavior.STATE_EXPANDED
        dialog.behavior.skipCollapsed = true

        val listener = object : SecureMessaging.Listener {
            override fun onMessage(peer: String, message: SecureMessage) = render()
            override fun onContact(contact: SecureContact) = render()
            override fun onRelays(connected: Int, total: Int) = renderStatus()
            override fun onStatus(peer: String, id: String, status: SecureStatus) = render()
            override fun onRequest(contact: SecureContact) = render()
            override fun onPushChanged() = render()
            /** The own proof as last drawn (null: not drawn). */
            var shownProven: Boolean? = null

            // Drawn again when it changed, or while the "not proven" card shows (its check state).
            override fun onOwnProof() {
                val now = if (SecureMessaging.isEnabled(ctx)) SecureMessaging.get(ctx)?.ownProven() else null
                if (now != shownProven || now == false) render()
            }

            /** Instant push: a push app (ntfy) wakes this phone when a message comes. */
            fun renderPush() {
                val dists = SecureMessaging.pushDistributors(ctx)
                val row = LinearLayout(ctx).apply {
                    orientation = LinearLayout.HORIZONTAL
                    gravity = Gravity.CENTER_VERTICAL
                    setPadding(dp(20), dp(12), dp(14), 0)
                }
                val texts = LinearLayout(ctx).apply { orientation = LinearLayout.VERTICAL }
                texts.addView(TextView(ctx).apply {
                    text = ctx.getString(R.string.secure_push)
                    setTextColor(0xFFFFFFFF.toInt())
                    setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f)
                })
                val desc = TextView(ctx).apply {
                    setTextColor(0xFF8C9099.toInt())
                    setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
                    setLineSpacing(0f, 1.12f)
                }
                texts.addView(desc)
                row.addView(texts, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
                if (dists.isEmpty()) {
                    desc.text = ctx.getString(R.string.secure_push_need)
                    row.addView(MaterialButton(ctx, null, com.google.android.material.R.attr.materialButtonOutlinedStyle).apply {
                        text = ctx.getString(R.string.secure_push_install)
                        setTextColor(0xE6FFFFFF.toInt())
                        strokeColor = android.content.res.ColorStateList.valueOf(0x33FFFFFF)
                        cornerRadius = dp(18)
                        setOnClickListener {
                            val market = android.content.Intent(android.content.Intent.ACTION_VIEW, android.net.Uri.parse("market://details?id=io.heckel.ntfy"))
                            val web = android.content.Intent(android.content.Intent.ACTION_VIEW, android.net.Uri.parse("https://f-droid.org/packages/io.heckel.ntfy/"))
                            runCatching { activity.startActivity(market) }.onFailure { runCatching { activity.startActivity(web) } }
                        }
                    }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, dp(40)).apply { marginStart = dp(8) })
                    body.addView(row)
                    return
                }
                val dist = SecureMessaging.pushDistributor(ctx)
                val label = dist?.let { dev.xacnio.kciktv.shared.messenger.SecurePush.label(ctx, it) }
                val err = SecureMessaging.pushError
                desc.text = when {
                    err == "ACTION_REQUIRED" -> ctx.getString(R.string.secure_push_action, label ?: "ntfy")
                    err == "VAPID_REQUIRED" -> ctx.getString(R.string.secure_push_unsupported)
                    err != null -> ctx.getString(R.string.secure_push_failed)
                    dist != null && SecureMessaging.pushReady() -> ctx.getString(R.string.secure_push_on, label ?: dist)
                    dist != null -> ctx.getString(R.string.secure_push_waiting)
                    else -> ctx.getString(R.string.secure_push_desc)
                }
                if (err != null) desc.setTextColor(0xFFFFC857.toInt())
                else if (dist != null && SecureMessaging.pushReady()) desc.setTextColor(0xFF53FC18.toInt())
                row.addView(androidx.appcompat.widget.SwitchCompat(ctx).apply {
                    isChecked = dist != null
                    setOnCheckedChangeListener { _, on ->
                        if (!on) { SecureMessaging.disablePush(ctx); return@setOnCheckedChangeListener }
                        if (dists.size == 1) { SecureMessaging.enablePush(ctx, dists[0]); return@setOnCheckedChangeListener }
                        val names = dists.map { dev.xacnio.kciktv.shared.messenger.SecurePush.label(ctx, it) }.toTypedArray()
                        var picked = false
                        SecureSheet.pick(ctx, ctx.getString(R.string.secure_push), names.toList(), onDismissUnpicked = { if (!picked) render() }) { i ->
                            picked = true
                            SecureMessaging.enablePush(ctx, dists[i])
                        }
                    }
                })
                body.addView(row)
            }

            /** The "Relays" row's count line (none: the row isn't drawn). */
            var relaysLine: TextView? = null

            fun renderStatus() {
                status.text = when {
                    !SecureMessaging.isEnabled(ctx) -> ctx.getString(R.string.secure_sub_off)
                    SecureMessaging.relaysTotal == 0 || SecureMessaging.relaysUp == 0 -> ctx.getString(R.string.secure_connecting)
                    else -> ctx.getString(R.string.secure_relays, SecureMessaging.relaysUp, SecureMessaging.relaysTotal)
                }
                relaysLine?.text = if (SecureMessaging.relaysTotal == 0) ctx.getString(R.string.secure_connecting)
                else ctx.getString(R.string.secure_relays, SecureMessaging.relaysUp, SecureMessaging.relaysTotal)
            }

            /** Which relays the messages go through: opens [SecureRelays] over this sheet. */
            fun renderRelaysRow() {
                val row = LinearLayout(ctx).apply {
                    orientation = LinearLayout.HORIZONTAL
                    gravity = Gravity.CENTER_VERTICAL
                    setPadding(dp(20), dp(10), dp(14), dp(10))
                    setBackgroundResource(R.drawable.bg_item_ripple)
                    setOnClickListener { SecureRelays.show(activity) }
                }
                val texts = LinearLayout(ctx).apply { orientation = LinearLayout.VERTICAL }
                texts.addView(TextView(ctx).apply {
                    text = ctx.getString(R.string.secure_relays_title)
                    setTextColor(0xFFFFFFFF.toInt())
                    setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f)
                })
                val line = TextView(ctx).apply {
                    setTextColor(0xFF8C9099.toInt())
                    setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
                }
                texts.addView(line)
                row.addView(texts, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
                row.addView(ImageView(ctx).apply {
                    setImageResource(R.drawable.ic_chevron_right)
                    setColorFilter(0x80FFFFFF.toInt())
                }, LinearLayout.LayoutParams(dp(20), dp(20)))
                relaysLine = line
                renderStatus()
                body.addView(row, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    topMargin = dp(4)
                })
            }

            fun render() {
                relaysLine = null
                renderStatus()
                body.removeAllViews()
                when {
                    !SecureMessaging.canEnable(ctx) -> body.addView(paragraph(ctx, ctx.getString(R.string.secure_login_needed)))
                    !SecureMessaging.isEnabled(ctx) -> renderIntro()
                    else -> renderList()
                }
            }

            fun renderIntro() {
                body.addView(paragraph(ctx, ctx.getString(R.string.secure_about_lead)).apply {
                    setTextColor(0xE6FFFFFF.toInt())
                    setTextSize(TypedValue.COMPLEX_UNIT_SP, 14.5f)
                    setPadding(dp(20), dp(12), dp(20), dp(6))
                })
                fun section(icon: Int, title: Int, text: Int, extra: View? = null) {
                    val row = LinearLayout(ctx).apply {
                        orientation = LinearLayout.HORIZONTAL
                        setPadding(dp(20), dp(9), dp(20), dp(9))
                    }
                    row.addView(ImageView(ctx).apply {
                        setImageResource(icon)
                        imageTintList = android.content.res.ColorStateList.valueOf(0xFF53FC18.toInt())
                        background = android.graphics.drawable.GradientDrawable().apply {
                            shape = android.graphics.drawable.GradientDrawable.OVAL
                            setColor(0x1F53FC18)
                        }
                        setPadding(dp(8), dp(8), dp(8), dp(8))
                    }, LinearLayout.LayoutParams(dp(34), dp(34)).apply { marginEnd = dp(14) })
                    val col = LinearLayout(ctx).apply { orientation = LinearLayout.VERTICAL }
                    col.addView(TextView(ctx).apply {
                        this.text = ctx.getString(title)
                        setTextColor(0xFFFFFFFF.toInt())
                        setTextSize(TypedValue.COMPLEX_UNIT_SP, 14.5f)
                        typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
                    })
                    col.addView(TextView(ctx).apply {
                        this.text = ctx.getString(text)
                        setTextColor(0xA6FFFFFF.toInt())
                        setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
                        setLineSpacing(0f, 1.15f)
                        setPadding(0, dp(3), 0, 0)
                    })
                    extra?.let { col.addView(it) }
                    row.addView(col, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
                    body.addView(row)
                }
                val relays = LinearLayout(ctx).apply {
                    orientation = LinearLayout.VERTICAL
                    setPadding(0, dp(6), 0, 0)
                }
                for (r in uniffi.kciktv_mobile.secureDefaultRelays()) {
                    val host = r.removePrefix("wss://").removePrefix("ws://").trimEnd('/')
                    relays.addView(TextView(ctx).apply {
                        this.text = host
                        setTextColor(0xFF53FC18.toInt())
                        setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
                        typeface = Typeface.MONOSPACE
                        setPadding(dp(10), dp(5), dp(10), dp(5))
                        background = android.graphics.drawable.GradientDrawable().apply {
                            cornerRadius = dp(8).toFloat()
                            setColor(0x0FFFFFFF)
                        }
                        setOnClickListener {
                            runCatching {
                                ctx.startActivity(android.content.Intent(android.content.Intent.ACTION_VIEW, android.net.Uri.parse("https://$host")))
                            }
                        }
                    }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = dp(4) })
                }
                section(R.drawable.ic_lock, R.string.secure_about_e2e_title, R.string.secure_about_e2e)
                section(R.drawable.ic_globe, R.string.secure_about_relays_title, R.string.secure_about_relays, relays)
                section(R.drawable.ic_timer, R.string.secure_about_keep_title, R.string.secure_about_keep)
                section(R.drawable.ic_eye, R.string.secure_about_public_title, R.string.secure_about_public)
                section(R.drawable.ic_people, R.string.secure_about_who_title, R.string.secure_about_who)
                section(R.drawable.ic_history, R.string.secure_about_off_title, R.string.secure_about_off)
                body.addView(paragraph(ctx, ctx.getString(R.string.secure_bio_intro)).apply {
                    setTextColor(0x80FFFFFF.toInt())
                    setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
                })
                body.addView(MaterialButton(ctx).apply {
                    text = ctx.getString(R.string.secure_about_enable)
                    setIconResource(R.drawable.ic_lock)
                    iconSize = dp(17)
                    setOnClickListener {
                        if (SecureMessaging.enable(activity) == null) {
                            Toast.makeText(ctx, R.string.secure_open_failed, Toast.LENGTH_SHORT).show()
                        } else {
                            SecureMessaging.onForeground(activity)
                        }
                        activity.chatsScreenManager.refreshSecure()
                        render()
                    }
                }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(48)).apply {
                    setMargins(dp(20), dp(6), dp(20), dp(4))
                })
            }

            fun renderList() {
                val m = SecureMessaging.get(ctx) ?: return
                // Not proven: nothing goes out or comes in, and nobody finds this user. Said first.
                val myCode = m.myKickCode()
                val proven = m.ownProven()
                shownProven = proven
                if (myCode != null && !proven) body.addView(bioCard(activity, myCode, proven = false))
                val field = LinearLayout(ctx).apply {
                    orientation = LinearLayout.HORIZONTAL
                    gravity = Gravity.CENTER_VERTICAL
                    setBackgroundResource(R.drawable.bg_chats_field)
                    setPadding(dp(14), 0, dp(4), 0)
                }
                val input = EditText(ctx).apply {
                    background = null
                    hint = ctx.getString(R.string.secure_new_hint)
                    setHintTextColor(0x66FFFFFF)
                    setTextColor(0xFFFFFFFF.toInt())
                    setTextSize(TypedValue.COMPLEX_UNIT_SP, 15f)
                    isSingleLine = true
                    imeOptions = EditorInfo.IME_ACTION_GO or EditorInfo.IME_FLAG_NO_EXTRACT_UI
                    inputType = android.text.InputType.TYPE_CLASS_TEXT or android.text.InputType.TYPE_TEXT_VARIATION_FILTER
                    importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO
                }
                val progress = ProgressBar(ctx).apply {
                    visibility = View.GONE
                    indeterminateTintList = android.content.res.ColorStateList.valueOf(0xFF8C9099.toInt())
                }
                val go = ImageView(ctx).apply {
                    setImageResource(R.drawable.ic_send)
                    setColorFilter(0xFF0B0C0E.toInt())
                    setBackgroundResource(R.drawable.bg_chats_count)
                    backgroundTintList = android.content.res.ColorStateList.valueOf(0xFF53FC18.toInt())
                    setPadding(dp(9), dp(9), dp(9), dp(9))
                    contentDescription = ctx.getString(R.string.secure_new_chat)
                }
                field.addView(input, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.MATCH_PARENT, 1f))
                field.addView(progress, LinearLayout.LayoutParams(dp(22), dp(22)).apply { marginEnd = dp(8) })
                field.addView(go, LinearLayout.LayoutParams(dp(36), dp(36)))
                body.addView(label(ctx, ctx.getString(R.string.secure_new_chat)))
                body.addView(field, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(46)).apply {
                    setMargins(dp(16), 0, dp(16), 0)
                })
                val error = TextView(ctx).apply {
                    setTextColor(0xFFFF8A80.toInt())
                    setTextSize(TypedValue.COMPLEX_UNIT_SP, 12.5f)
                    setPadding(dp(20), dp(6), dp(20), 0)
                    visibility = View.GONE
                }
                body.addView(error)

                var busy = false
                fun submit() {
                    val name = input.text?.toString()?.trim()?.removePrefix("@").orEmpty()
                    if (name.isEmpty() || busy) return
                    busy = true
                    error.visibility = View.GONE
                    progress.visibility = View.VISIBLE
                    go.isEnabled = false
                    activity.lifecycleScope.launch {
                        val found = findUser(activity, name)
                        busy = false
                        progress.visibility = View.GONE
                        go.isEnabled = true
                        when (found) {
                            is Lookup.Found -> {
                                dialog.dismiss()
                                activity.secureChatScreen.open(found.contact)
                            }
                            is Lookup.NoKcik -> {
                                error.text = ctx.getString(R.string.secure_not_found, found.name)
                                error.visibility = View.VISIBLE
                            }
                            is Lookup.Unproven -> {
                                error.text = ctx.getString(R.string.secure_kick_unproven_found, found.name)
                                error.visibility = View.VISIBLE
                            }
                            Lookup.NoUser -> {
                                error.text = ctx.getString(R.string.secure_user_not_found)
                                error.visibility = View.VISIBLE
                            }
                            Lookup.Off -> dialog.dismiss()
                        }
                    }
                }
                go.setOnClickListener { submit() }
                input.setOnEditorActionListener { _, id, _ -> if (id == EditorInfo.IME_ACTION_GO) { submit(); true } else false }

                // Message requests: people not proven yet.
                val requests = m.requests()
                if (requests.isNotEmpty()) {
                    body.addView(label(ctx, ctx.getString(R.string.secure_requests) + "  " + requests.size))
                    body.addView(TextView(ctx).apply {
                        text = ctx.getString(R.string.secure_requests_desc)
                        setTextColor(0xFF8C9099.toInt())
                        setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
                        setLineSpacing(0f, 1.12f)
                        setPadding(dp(20), 0, dp(20), dp(4))
                    })
                    requests.take(10).forEach { r ->
                        body.addView(requestRow(activity, r, accept = {
                            m.acceptRequest(r.contact.identity)
                            activity.chatsScreenManager.refreshSecure()
                            dialog.dismiss()
                            activity.secureChatScreen.open(m.contact(r.contact.identity) ?: r.contact)
                        }, delete = {
                            m.deleteRequest(r.contact.identity)
                            render()
                        }))
                    }
                }

                // Proving this user's own Kick account: their code in their Kick bio (kept there).
                if (myCode != null && proven) body.addView(bioCard(activity, myCode, proven = true))

                // Presence and read receipts: off works both ways.
                fun switchRow(title: Int, desc: Int, on: Boolean, set: (Boolean) -> Unit) {
                    val row = LinearLayout(ctx).apply {
                        orientation = LinearLayout.HORIZONTAL
                        gravity = Gravity.CENTER_VERTICAL
                        setPadding(dp(20), dp(12), dp(14), 0)
                    }
                    val texts = LinearLayout(ctx).apply { orientation = LinearLayout.VERTICAL }
                    texts.addView(TextView(ctx).apply {
                        text = ctx.getString(title)
                        setTextColor(0xFFFFFFFF.toInt())
                        setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f)
                    })
                    texts.addView(TextView(ctx).apply {
                        text = ctx.getString(desc)
                        setTextColor(0xFF8C9099.toInt())
                        setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
                        setLineSpacing(0f, 1.12f)
                    })
                    row.addView(texts, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
                    row.addView(androidx.appcompat.widget.SwitchCompat(ctx).apply {
                        isChecked = on
                        setOnCheckedChangeListener { _, v -> set(v) }
                    })
                    body.addView(row)
                }
                switchRow(R.string.secure_presence, R.string.secure_presence_desc, m.sharePresence()) { m.setSharePresence(it) }
                switchRow(R.string.secure_read_receipts, R.string.secure_read_receipts_desc, m.shareReadReceipts()) { m.setShareReadReceipts(it) }
                // Who may write to me: strangers as requests, or nobody new (no stranger writes straight in).
                body.addView(TextView(ctx).apply {
                    text = ctx.getString(R.string.secure_who_can_write)
                    setTextColor(0xFFFFFFFF.toInt())
                    setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f)
                    setPadding(dp(20), dp(16), dp(20), dp(2))
                })
                val policy = m.writePolicy()
                listOf(
                    Triple(uniffi.kciktv_mobile.SecureWritePolicy.CONTACTS, R.string.secure_write_contacts, R.string.secure_write_contacts_desc),
                    Triple(uniffi.kciktv_mobile.SecureWritePolicy.NOBODY, R.string.secure_write_nobody, R.string.secure_write_nobody_desc),
                ).forEach { (p, title, desc) ->
                    val on = p == policy
                    body.addView(LinearLayout(ctx).apply {
                        orientation = LinearLayout.HORIZONTAL
                        gravity = Gravity.CENTER_VERTICAL
                        setPadding(dp(20), dp(8), dp(16), dp(8))
                        setBackgroundResource(R.drawable.bg_item_ripple)
                        setOnClickListener {
                            if (on) return@setOnClickListener
                            m.setWritePolicy(p)
                            body.post { render(); activity.chatsScreenManager.refreshSecure() }
                        }
                        addView(android.widget.RadioButton(ctx).apply {
                            isChecked = on
                            isClickable = false
                            isFocusable = false
                            buttonTintList = android.content.res.ColorStateList.valueOf(if (on) 0xFF53FC18.toInt() else 0x66FFFFFF)
                        })
                        addView(LinearLayout(ctx).apply {
                            orientation = LinearLayout.VERTICAL
                            addView(TextView(ctx).apply {
                                text = ctx.getString(title)
                                setTextColor(if (on) 0xFFFFFFFF.toInt() else 0xD9FFFFFF.toInt())
                                setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f)
                            })
                            addView(TextView(ctx).apply {
                                text = ctx.getString(desc)
                                setTextColor(0xFF8C9099.toInt())
                                setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
                                setLineSpacing(0f, 1.1f)
                            })
                        }, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginStart = dp(6) })
                    })
                }

                // A message key: strangers who don't know it can't write at all.
                val key = m.writeKey()
                switchRow(R.string.secure_key_title, R.string.secure_key_desc, key != null) { on ->
                    m.setWriteKey(if (on) m.newWriteKey() else null)
                    body.post { render() }
                }
                if (key != null) {
                    body.addView(LinearLayout(ctx).apply {
                        orientation = LinearLayout.HORIZONTAL
                        gravity = Gravity.CENTER_VERTICAL
                        setPadding(dp(20), dp(10), dp(14), dp(4))
                        addView(TextView(ctx).apply {
                            text = key.chunked(1).joinToString(" ")
                            setTextColor(0xFF53FC18.toInt())
                            setTextSize(TypedValue.COMPLEX_UNIT_SP, 26f)
                            typeface = Typeface.create("monospace", Typeface.BOLD)
                            letterSpacing = 0.08f
                            setPadding(dp(16), dp(6), dp(16), dp(6))
                            setBackgroundResource(R.drawable.bg_popup_tile)
                            setOnClickListener {
                                val cm = ctx.getSystemService(Context.CLIPBOARD_SERVICE) as android.content.ClipboardManager
                                cm.setPrimaryClip(android.content.ClipData.newPlainText("key", key))
                                android.widget.Toast.makeText(ctx, R.string.secure_key_copied, android.widget.Toast.LENGTH_SHORT).show()
                            }
                        })
                        addView(View(ctx), LinearLayout.LayoutParams(0, 1, 1f))
                        addView(TextView(ctx).apply {
                            text = ctx.getString(R.string.secure_key_new)
                            setTextColor(0xD9FFFFFF.toInt())
                            setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
                            setPadding(dp(14), dp(8), dp(14), dp(8))
                            setBackgroundResource(R.drawable.bg_popup_tile)
                            setOnClickListener {
                                m.setWriteKey(m.newWriteKey())
                                body.post { render() }
                            }
                        })
                    })
                }
                renderPush()
                renderRelaysRow()

                val foot = LinearLayout(ctx).apply {
                    orientation = LinearLayout.HORIZONTAL
                    gravity = Gravity.CENTER
                    setPadding(dp(12), dp(12), dp(12), 0)
                }
                fun footLink(text: String, onClick: () -> Unit) = TextView(ctx).apply {
                    this.text = text
                    setTextColor(0xB3FFFFFF.toInt())
                    setTextSize(TypedValue.COMPLEX_UNIT_SP, 12.5f)
                    setPadding(dp(14), dp(8), dp(14), dp(8))
                    setBackgroundResource(R.drawable.bg_popup_tile)
                    setOnClickListener { onClick() }
                }
                val devices = m.me().devices.size
                foot.addView(footLink(ctx.getString(R.string.secure_devices) + if (devices > 1) "  $devices" else "") {
                    dialog.dismiss()
                    showDevices(activity)
                })
                foot.addView(View(ctx), LinearLayout.LayoutParams(dp(8), 1))
                foot.addView(footLink(ctx.getString(R.string.secure_disable)) {
                    SecureSheet.confirm(ctx, ctx.getString(R.string.secure_disable), ctx.getString(R.string.secure_disable_desc), ctx.getString(R.string.secure_disable), R.drawable.ic_lock) {
                        SecureMessaging.disable(ctx)
                        activity.chatsScreenManager.refreshSecure()
                        render()
                    }
                })
                body.addView(foot)
            }
        }
        SecureMessaging.addListener(listener)
        dialog.setOnDismissListener { SecureMessaging.removeListener(listener) }
        listener.render()
        // The own Kick bio read again (it has to keep the code), at most every ten minutes.
        if (SecureMessaging.isEnabled(ctx)) SecureMessaging.checkOwnBio(SecureMessaging.OWN_BIO_RECHECK)
        dialog.show()
    }

    /** The code for this user's Kick bio. Not [proven]: in amber, with why it matters and "check again". */
    private fun bioCard(activity: MobilePlayerActivity, code: String, proven: Boolean): View {
        val ctx: Context = activity
        val d = ctx.resources.displayMetrics.density
        fun dp(v: Int) = (v * d).toInt()
        val card = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(16), dp(14), dp(16), dp(12))
            if (proven) setBackgroundResource(R.drawable.bg_popup_tile)
            else background = android.graphics.drawable.GradientDrawable().apply {
                cornerRadius = dp(14).toFloat()
                setColor(0x14FFC857)
                setStroke(dp(1).coerceAtLeast(1), 0x66FFC857)
            }
        }
        val head = LinearLayout(ctx).apply { orientation = LinearLayout.HORIZONTAL; gravity = Gravity.CENTER_VERTICAL }
        head.addView(TextView(ctx).apply {
            text = ctx.getString(R.string.secure_bio_title)
            setTextColor(0xFFFFFFFF.toInt())
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f)
        }, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
        val state = TextView(ctx).apply {
            setTextColor(0xFF8C9099.toInt())
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
        }
        head.addView(state)
        card.addView(head)
        if (!proven) card.addView(TextView(ctx).apply {
            text = ctx.getString(R.string.secure_own_unproven_desc)
            setTextColor(0xFFFFC857.toInt())
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
            setLineSpacing(0f, 1.12f)
            setPadding(0, dp(6), 0, 0)
        })
        card.addView(TextView(ctx).apply {
            text = ctx.getString(R.string.secure_bio_desc)
            setTextColor(0xFF8C9099.toInt())
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
            setLineSpacing(0f, 1.12f)
            setPadding(0, dp(4), 0, dp(10))
        })
        fun copy() {
            val cm = ctx.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
            cm.setPrimaryClip(ClipData.newPlainText("code", code))
            Toast.makeText(ctx, R.string.secure_bio_copied, Toast.LENGTH_SHORT).show()
        }
        card.addView(TextView(ctx).apply {
            text = code
            typeface = Typeface.MONOSPACE
            setTextColor(0xFF53FC18.toInt())
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 18f)
            letterSpacing = 0.06f
            gravity = Gravity.CENTER
            setPadding(0, dp(8), 0, dp(8))
            setBackgroundColor(0x0DFFFFFF)
            setTextIsSelectable(true)
            setOnClickListener { copy() }
        }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        val buttons = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            setPadding(0, dp(8), 0, 0)
        }
        fun button(textRes: Int, onClick: () -> Unit) = SecureSheet.button(ctx, ctx.getString(textRes)).apply {
            setOnClickListener { onClick() }
        }
        buttons.addView(button(R.string.secure_bio_copy) { copy() }, LinearLayout.LayoutParams(0, dp(44), 1f).apply { marginEnd = dp(6) })
        buttons.addView(button(R.string.secure_bio_edit) {
            copy()
            runCatching {
                activity.startActivity(android.content.Intent(android.content.Intent.ACTION_VIEW, android.net.Uri.parse("https://kick.com/settings/profile")))
            }
        }, LinearLayout.LayoutParams(0, dp(44), 1f).apply { marginStart = dp(6) })
        card.addView(buttons)
        val checkingNow = SecureMessaging.isCheckingOwn()
        when {
            proven -> { state.text = ctx.getString(R.string.secure_bio_present); state.setTextColor(0xFF53FC18.toInt()) }
            checkingNow -> state.text = ctx.getString(R.string.secure_kick_checking)
            else -> { state.text = ctx.getString(R.string.secure_bio_missing); state.setTextColor(0xFFFFC857.toInt()) }
        }
        if (!proven) {
            // Read again now (the inbox shows the outcome as it comes).
            card.addView(SecureSheet.button(ctx, ctx.getString(R.string.secure_bio_check), fill = SecureSheet.GREEN).apply {
                isEnabled = !checkingNow
                alpha = if (checkingNow) 0.5f else 1f
                setOnClickListener {
                    SecureMessaging.checkOwnBio(SecureMessaging.OWN_BIO_RECHECK, force = true) { ok ->
                        val msg = when (ok) {
                            true -> R.string.secure_bio_present
                            false -> R.string.secure_bio_missing
                            null -> R.string.secure_bio_check_failed
                        }
                        Toast.makeText(ctx, msg, Toast.LENGTH_SHORT).show()
                    }
                }
            }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(44)).apply { topMargin = dp(8) })
        }
        return LinearLayout(ctx).apply {
            setPadding(dp(16), dp(14), dp(16), 0)
            addView(card, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        }
    }

    sealed class Lookup {
        class Found(val contact: SecureContact) : Lookup()
        class NoKcik(val name: String) : Lookup()
        /** Someone claims the account on KCIKTV, but its Kick bio carries no code: nobody to write to. */
        class Unproven(val name: String) : Lookup()
        object NoUser : Lookup()
        object Off : Lookup()
    }

    /** A Kick username → their KCIKTV identity, if they turned encrypted messages on. */
    suspend fun findUser(activity: MobilePlayerActivity, name: String): Lookup {
        val m = SecureMessaging.get(activity) ?: return Lookup.Off
        val details = ChannelRepository().getChannelDetails(name.lowercase()).getOrNull()
        val userId = details?.userId ?: details?.user?.id ?: return Lookup.NoUser
        val shown = details?.user?.username ?: name
        if (userId == activity.prefs.userId) return Lookup.NoUser
        // Only the identity whose code is in the account's Kick bio counts.
        return when (val r = runCatching { m.findKickUser(userId, details?.user?.bio) }.getOrNull()) {
            is SecureLookup.Found -> Lookup.Found(r.contact)
            SecureLookup.Unproven -> Lookup.Unproven(shown)
            SecureLookup.Missing, null -> Lookup.NoKcik(shown)
        }
    }

    /** The channel profile's "encrypted message": the inbox when it is off, else straight to them. */
    fun startWith(activity: MobilePlayerActivity, name: String) {
        if (!SecureMessaging.isEnabled(activity)) { show(activity); return }
        Toast.makeText(activity, R.string.secure_searching, Toast.LENGTH_SHORT).show()
        activity.lifecycleScope.launch {
            when (val r = findUser(activity, name)) {
                is Lookup.Found -> activity.secureChatScreen.open(r.contact)
                is Lookup.NoKcik -> Toast.makeText(activity, activity.getString(R.string.secure_not_found, r.name), Toast.LENGTH_LONG).show()
                is Lookup.Unproven -> Toast.makeText(activity, activity.getString(R.string.secure_kick_unproven_found, r.name), Toast.LENGTH_LONG).show()
                Lookup.NoUser -> Toast.makeText(activity, R.string.secure_user_not_found, Toast.LENGTH_SHORT).show()
                Lookup.Off -> show(activity)
            }
        }
    }

    fun showSafety(activity: MobilePlayerActivity, contact: SecureContact, onChange: (SecureContact) -> Unit) {
        val ctx: Context = activity
        val m = SecureMessaging.get(ctx) ?: return
        val d = ctx.resources.displayMetrics.density
        fun dp(v: Int) = (v * d).toInt()
        val code = m.safetyCode(contact.identity) ?: return
        val dialog = GlassSheet.dialog(activity)
        val root = sheetRoot(ctx)
        root.addView(titleRow(ctx, ctx.getString(R.string.secure_safety_title), TextView(ctx).apply {
            text = ctx.getString(if (contact.verified) R.string.secure_verified else R.string.secure_not_verified)
            setTextColor(if (contact.verified) 0xFF53FC18.toInt() else 0xFF8C9099.toInt())
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12.5f)
        }))
        root.addView(hairline(ctx))
        root.addView(paragraph(ctx, ctx.getString(R.string.secure_safety_body, contact.kickName)))

        // 12 groups of 5, three to a row.
        val groups = code.split(" ").filter { it.isNotBlank() }
        val grid = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundResource(R.drawable.bg_chats_card)
            setPadding(dp(12), dp(12), dp(12), dp(12))
        }
        groups.chunked(3).forEach { row ->
            val line = LinearLayout(ctx).apply { orientation = LinearLayout.HORIZONTAL }
            row.forEach { g ->
                line.addView(TextView(ctx).apply {
                    text = g
                    typeface = Typeface.MONOSPACE
                    setTextColor(0xFFFFFFFF.toInt())
                    setTextSize(TypedValue.COMPLEX_UNIT_SP, 19f)
                    letterSpacing = 0.08f
                    gravity = Gravity.CENTER
                    setPadding(0, dp(5), 0, dp(5))
                }, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
            }
            grid.addView(line)
        }
        grid.setOnLongClickListener {
            val cm = ctx.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
            cm.setPrimaryClip(ClipData.newPlainText("safety", groups.joinToString(" ")))
            Toast.makeText(ctx, R.string.secure_code_copied, Toast.LENGTH_SHORT).show()
            true
        }
        root.addView(grid, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
            setMargins(dp(16), dp(4), dp(16), dp(8))
        })
        root.addView(TextView(ctx).apply {
            text = ctx.getString(if (contact.kickVerified) R.string.secure_kick_verified_bio else R.string.secure_kick_unproven, contact.kickName)
            setTextColor(if (contact.kickVerified) 0xFF53FC18.toInt() else 0xFF8C9099.toInt())
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12.5f)
            setPadding(dp(20), dp(2), dp(20), dp(6))
        })
        root.addView(MaterialButton(ctx, null, com.google.android.material.R.attr.materialButtonOutlinedStyle).apply {
            text = ctx.getString(R.string.secure_kick_check_again)
            setTextColor(0xE6FFFFFF.toInt())
            strokeColor = android.content.res.ColorStateList.valueOf(0x33FFFFFF)
            cornerRadius = dp(24)
            setOnClickListener {
                Toast.makeText(ctx, R.string.secure_kick_checking, Toast.LENGTH_SHORT).show()
                dialog.dismiss()
                SecureMessaging.checkBio(contact.identity, true) { ok ->
                    m.contact(contact.identity)?.let(onChange)
                    Toast.makeText(
                        ctx,
                        if (ok) ctx.getString(R.string.secure_kick_verified) else ctx.getString(R.string.secure_bio_not_found, contact.kickName),
                        Toast.LENGTH_LONG
                    ).show()
                }
            }
        }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(48)).apply {
            setMargins(dp(20), dp(2), dp(20), 0)
        })
        root.addView(MaterialButton(ctx).apply {
            text = ctx.getString(if (contact.verified) R.string.secure_unmark_verified else R.string.secure_mark_verified)
            setOnClickListener {
                m.setVerified(contact.identity, !contact.verified)
                m.contact(contact.identity)?.let(onChange)
                activity.chatsScreenManager.refreshSecure()
                dialog.dismiss()
            }
        }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(48)).apply {
            setMargins(dp(20), dp(6), dp(20), dp(4))
        })
        dialog.setContentView(root)
        dialog.behavior.state = BottomSheetBehavior.STATE_EXPANDED
        dialog.behavior.skipCollapsed = true
        dialog.show()
    }

    /** This user's devices (the phone and what it linked: the browser extension, a desktop). */
    fun showDevices(activity: MobilePlayerActivity) {
        val ctx: Context = activity
        val m = SecureMessaging.get(ctx) ?: return
        val d = ctx.resources.displayMetrics.density
        fun dp(v: Int) = (v * d).toInt()
        val dialog = GlassSheet.dialog(activity)
        val root = sheetRoot(ctx)
        val me = m.me()
        root.addView(titleRow(ctx, ctx.getString(R.string.secure_devices), TextView(ctx).apply {
            text = ctx.getString(R.string.secure_e2e)
            setTextColor(0xFF8C9099.toInt())
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12.5f)
        }))
        root.addView(hairline(ctx))
        for (dev in me.devices.sortedBy { it.added }) {
            val self = dev.key == me.device
            val row = LinearLayout(ctx).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                setPadding(dp(20), dp(10), dp(12), dp(10))
            }
            row.addView(ImageView(ctx).apply {
                setImageResource(if (self) R.drawable.ic_lock else R.drawable.ic_link)
                setColorFilter(0xFF53FC18.toInt())
                setBackgroundResource(R.drawable.bg_settings_icon_tile)
                backgroundTintList = android.content.res.ColorStateList.valueOf(0x2E53FC18)
                setPadding(dp(8), dp(8), dp(8), dp(8))
            }, LinearLayout.LayoutParams(dp(34), dp(34)))
            val col = LinearLayout(ctx).apply { orientation = LinearLayout.VERTICAL }
            col.addView(TextView(ctx).apply {
                text = dev.name
                setTextColor(0xFFFFFFFF.toInt())
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 15f)
            })
            col.addView(TextView(ctx).apply {
                text = if (self) ctx.getString(R.string.secure_this_device_short)
                else DateUtils.formatDateTime(ctx, dev.added.toLong() * 1000, DateUtils.FORMAT_SHOW_DATE or DateUtils.FORMAT_ABBREV_MONTH)
                setTextColor(0xFF8C9099.toInt())
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
            })
            row.addView(col, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginStart = dp(12) })
            if (!self) {
                row.addView(ImageView(ctx).apply {
                    setImageResource(R.drawable.ic_close)
                    setColorFilter(0xB3FFFFFF.toInt())
                    setPadding(dp(9), dp(9), dp(9), dp(9))
                    val tv = TypedValue()
                    ctx.theme.resolveAttribute(android.R.attr.selectableItemBackgroundBorderless, tv, true)
                    setBackgroundResource(tv.resourceId)
                    contentDescription = ctx.getString(R.string.secure_remove_device)
                    setOnClickListener {
                        SecureSheet.confirm(ctx, ctx.getString(R.string.secure_remove_device), ctx.getString(R.string.secure_remove_device_desc, dev.name), ctx.getString(R.string.delete), R.drawable.ic_laptop) {
                            m.removeDevice(dev.key)
                            dialog.dismiss()
                            showDevices(activity)
                        }
                    }
                }, LinearLayout.LayoutParams(dp(38), dp(38)))
            }
            root.addView(row)
        }
        root.addView(paragraph(ctx, ctx.getString(R.string.secure_link_desc)))
        root.addView(MaterialButton(ctx).apply {
            text = ctx.getString(R.string.secure_link_device)
            setIconResource(R.drawable.ic_link)
            iconSize = dp(17)
            setOnClickListener {
                dialog.dismiss()
                activity.secureLinkScanner.launch(
                    android.content.Intent(activity, dev.xacnio.kciktv.mobile.ui.settings.qr.QRScannerActivity::class.java)
                        .putExtra(dev.xacnio.kciktv.mobile.ui.settings.qr.QRScannerActivity.EXTRA_LINK_MODE, true)
                )
            }
        }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(48)).apply {
            setMargins(dp(20), dp(2), dp(20), dp(4))
        })
        val keys = LinearLayout(ctx).apply { orientation = LinearLayout.HORIZONTAL }
        fun keyButton(text: Int, onClick: () -> Unit) = SecureSheet.button(ctx, ctx.getString(text)).apply {
            setOnClickListener { dialog.dismiss(); onClick() }
        }
        keys.addView(keyButton(R.string.secure_key_export) { SecureKeyTransfer.showExport(activity) }, LinearLayout.LayoutParams(0, dp(46), 1f).apply { marginEnd = dp(6) })
        keys.addView(keyButton(R.string.secure_key_import) { SecureKeyTransfer.showImport(activity) }, LinearLayout.LayoutParams(0, dp(46), 1f).apply { marginStart = dp(6) })
        root.addView(keys, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
            setMargins(dp(20), dp(4), dp(20), dp(4))
        })
        dialog.setContentView(root)
        dialog.behavior.state = BottomSheetBehavior.STATE_EXPANDED
        dialog.behavior.skipCollapsed = true
        dialog.show()
    }

    fun onLinkScanned(activity: MobilePlayerActivity, code: String) {
        val m = SecureMessaging.get(activity) ?: return
        val name = code.removePrefix("kciktv-link:1:").split(":", limit = 3).getOrNull(2)?.trim().orEmpty().ifEmpty { "?" }
        SecureSheet.confirm(
            activity,
            activity.getString(R.string.secure_link_confirm, name),
            activity.getString(R.string.secure_link_confirm_desc),
            activity.getString(R.string.secure_link_device),
            R.drawable.ic_laptop,
            danger = false,
        ) {
                try {
                    val dev = m.linkDevice(code)
                    Toast.makeText(activity, activity.getString(R.string.secure_linked, dev.name), Toast.LENGTH_LONG).show()
                    showDevices(activity)
                } catch (e: uniffi.kciktv_mobile.SecureException) {
                    val msg = when {
                        e.message?.contains("too many", true) == true -> R.string.secure_too_many_devices
                        e.message?.contains("link code", true) == true -> R.string.secure_link_invalid
                        else -> R.string.secure_link_failed
                    }
                    Toast.makeText(activity, msg, Toast.LENGTH_LONG).show()
                }
        }
    }

    private fun requestRow(activity: MobilePlayerActivity, r: SecureRequest, accept: () -> Unit, delete: () -> Unit): View {
        val ctx: Context = activity
        val d = ctx.resources.displayMetrics.density
        fun dp(v: Int) = (v * d).toInt()
        val card = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(14), dp(12), dp(14), dp(10))
            setBackgroundResource(R.drawable.bg_popup_tile)
        }
        val top = LinearLayout(ctx).apply { orientation = LinearLayout.HORIZONTAL; gravity = Gravity.CENTER_VERTICAL }
        val avatar = ImageView(ctx)
        val name = r.contact.kickName
        Glide.with(activity)
            .load(ChatAvatars.get(name.lowercase(), name) ?: uniffi.kciktv_mobile.defaultAvatarUrl(name.lowercase()))
            .circleCrop().into(avatar)
        top.addView(avatar, LinearLayout.LayoutParams(dp(36), dp(36)))
        val col = LinearLayout(ctx).apply { orientation = LinearLayout.VERTICAL }
        col.addView(TextView(ctx).apply {
            text = name
            setTextColor(0xFFFFFFFF.toInt())
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 14.5f)
            typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
            maxLines = 1
            ellipsize = android.text.TextUtils.TruncateAt.END
        })
        col.addView(TextView(ctx).apply {
            // Proven on Kick (their bio carries their code), being checked, or not: a stranger either way.
            text = ctx.getString(
                when {
                    r.contact.kickVerified -> R.string.secure_kick_verified
                    SecureMessaging.isChecking(r.contact.identity) -> R.string.secure_kick_checking
                    else -> R.string.secure_request_unproven
                }
            )
            setTextColor(if (r.contact.kickVerified) 0xFF53FC18.toInt() else 0xFFFFC857.toInt())
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 11.5f)
        })
        top.addView(col, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginStart = dp(10) })
        r.messages.lastOrNull()?.let { last ->
            top.addView(TextView(ctx).apply {
                text = DateUtils.getRelativeTimeSpanString(last.at.toLong() * 1000, System.currentTimeMillis(), DateUtils.MINUTE_IN_MILLIS, DateUtils.FORMAT_ABBREV_RELATIVE)
                setTextColor(0xFF8C9099.toInt())
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 11.5f)
            })
        }
        card.addView(top)
        // Their messages, as plain text (nothing in them is opened or loaded).
        card.addView(TextView(ctx).apply {
            text = r.messages.takeLast(3).joinToString("\n") { it.text }
            setTextColor(0xE6FFFFFF.toInt())
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
            setLineSpacing(0f, 1.1f)
            maxLines = 4
            ellipsize = android.text.TextUtils.TruncateAt.END
            setPadding(0, dp(8), 0, dp(8))
            autoLinkMask = 0
        })
        val buttons = LinearLayout(ctx).apply { orientation = LinearLayout.HORIZONTAL }
        buttons.addView(MaterialButton(ctx, null, com.google.android.material.R.attr.materialButtonOutlinedStyle).apply {
            text = ctx.getString(R.string.delete)
            setTextColor(0xE6FFFFFF.toInt())
            strokeColor = android.content.res.ColorStateList.valueOf(0x33FFFFFF)
            cornerRadius = dp(20)
            setOnClickListener { delete() }
        }, LinearLayout.LayoutParams(0, dp(42), 1f).apply { marginEnd = dp(6) })
        buttons.addView(MaterialButton(ctx).apply {
            text = ctx.getString(R.string.secure_request_accept)
            setTextColor(0xFF0B0C0E.toInt())
            backgroundTintList = android.content.res.ColorStateList.valueOf(0xFF53FC18.toInt())
            cornerRadius = dp(20)
            setOnClickListener { accept() }
        }, LinearLayout.LayoutParams(0, dp(42), 1f).apply { marginStart = dp(6) })
        card.addView(buttons)
        return LinearLayout(ctx).apply {
            setPadding(dp(16), dp(4), dp(16), dp(4))
            addView(card, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        }
    }

    fun confirmDelete(activity: MobilePlayerActivity, c: SecureContact, done: () -> Unit) =
        SecureChatActions.confirmDelete(activity, c, done)

    private fun sheetRoot(ctx: Context): LinearLayout {
        val d = ctx.resources.displayMetrics.density
        return LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundResource(R.drawable.bg_bottom_sheet)
            setPadding(0, 0, 0, (20 * d).toInt())
            addView(View(ctx).apply { setBackgroundResource(R.drawable.bg_handle_bar) },
                LinearLayout.LayoutParams((40 * d).toInt(), (4 * d).toInt()).apply {
                    gravity = Gravity.CENTER_HORIZONTAL
                    topMargin = (12 * d).toInt()
                })
        }
    }

    private fun titleRow(ctx: Context, title: String, sub: TextView): View {
        val d = ctx.resources.displayMetrics.density
        return LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            setPadding((20 * d).toInt(), (14 * d).toInt(), (20 * d).toInt(), (10 * d).toInt())
            addView(TextView(ctx).apply {
                text = title
                setTextColor(0xFFFFFFFF.toInt())
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 18f)
                setTypeface(typeface, Typeface.BOLD)
            })
            addView(sub, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                topMargin = (2 * d).toInt()
            })
        }
    }

    private fun hairline(ctx: Context): View {
        val d = ctx.resources.displayMetrics.density
        return View(ctx).apply {
            setBackgroundColor(androidx.core.content.ContextCompat.getColor(ctx, R.color.glass_hairline))
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, (1 * d).toInt().coerceAtLeast(1)).apply {
                marginStart = (16 * d).toInt()
                marginEnd = (16 * d).toInt()
                bottomMargin = (4 * d).toInt()
            }
        }
    }

    private fun paragraph(ctx: Context, text: String): TextView {
        val d = ctx.resources.displayMetrics.density
        return TextView(ctx).apply {
            this.text = text
            setTextColor(0xB3FFFFFF.toInt())
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 13.5f)
            setLineSpacing(0f, 1.18f)
            setPadding((20 * d).toInt(), (10 * d).toInt(), (20 * d).toInt(), (10 * d).toInt())
        }
    }

    private fun label(ctx: Context, text: String): TextView {
        val d = ctx.resources.displayMetrics.density
        return TextView(ctx).apply {
            this.text = text.uppercase()
            setTextColor(0xFF8C9099.toInt())
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 11.5f)
            letterSpacing = 0.06f
            setPadding((20 * d).toInt(), (14 * d).toInt(), (20 * d).toInt(), (8 * d).toInt())
        }
    }
}
