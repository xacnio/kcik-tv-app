package dev.xacnio.kciktv.mobile.ui.chats

import android.content.Context
import android.content.res.ColorStateList
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.view.inputmethod.EditorInfo
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import androidx.lifecycle.lifecycleScope
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.shared.messenger.SecureMessaging
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.kciktv_mobile.secureDefaultRelays
import uniffi.kciktv_mobile.secureRelayUrlOk

/** The Nostr relays the encrypted messages go through: which are up, the user's own list, adding and removing. */
object SecureRelays {

    private const val MAX = 12
    private const val AMBER = 0xFFFFC857.toInt()

    /** How a relay reads in a row: no wss:// (a plain ws:// keeps its prefix, it stands out), no trailing slash. */
    fun host(url: String) = url.removePrefix("wss://").trimEnd('/')

    private fun same(a: String, b: String) = a.trimEnd('/').equals(b.trimEnd('/'), ignoreCase = true)

    fun show(activity: MobilePlayerActivity) {
        val ctx: Context = activity
        if (SecureMessaging.get(ctx) == null) return
        val d = ctx.resources.displayMetrics.density
        fun dp(v: Float) = (v * d).toInt()

        val sheet = SecureSheet.open(ctx, ctx.getString(R.string.secure_relays_title), ctx.getString(R.string.secure_relays_desc))
        sheet.dialog.window?.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE)
        val count = TextView(ctx).apply {
            setTextColor(0xFF8C9099.toInt())
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12.5f)
        }
        sheet.body.addView(count, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
            topMargin = dp(8f)
        })
        // Up to 12 of the user's and the backups: it scrolls inside the sheet.
        val content = LinearLayout(ctx).apply { orientation = LinearLayout.VERTICAL }
        sheet.body.addView(androidx.core.widget.NestedScrollView(ctx).apply {
            overScrollMode = View.OVER_SCROLL_NEVER
            addView(content, ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))

        val notice = TextView(ctx).apply {
            text = ctx.getString(R.string.secure_relays_backup_on)
            setTextColor(AMBER)
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
            setLineSpacing(0f, 1.12f)
            setPadding(dp(14f), dp(10f), dp(14f), dp(10f))
            background = GradientDrawable().apply {
                cornerRadius = dp(14f).toFloat()
                setColor(0x14FFC857)
                setStroke(dp(1f).coerceAtLeast(1), 0x66FFC857)
            }
            visibility = View.GONE
        }
        content.addView(notice, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
            topMargin = dp(12f)
        })
        val list = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(0, dp(4f), 0, dp(4f))
            background = GradientDrawable().apply {
                cornerRadius = dp(14f).toFloat()
                setColor(0x0DFFFFFF)
            }
        }
        content.addView(list, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
            topMargin = dp(12f)
        })

        // Adding one: a bare host gets wss:// in front.
        val field = SecureSheet.field(ctx, null, "wss://", R.drawable.ic_globe, mono = true)
        field.edit.apply {
            imeOptions = EditorInfo.IME_ACTION_DONE or EditorInfo.IME_FLAG_NO_EXTRACT_UI
            inputType = android.text.InputType.TYPE_CLASS_TEXT or android.text.InputType.TYPE_TEXT_VARIATION_URI or
                android.text.InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
            importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO
        }
        val add = SecureSheet.button(ctx, ctx.getString(R.string.secure_relays_add), fill = SecureSheet.GREEN)
        val addRow = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.TOP
            addView(field.view, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
            // A fixed width: the label shrinks to fit (auto-size), never wrap_content with it.
            addView(add, LinearLayout.LayoutParams(dp(92f), dp(50f)).apply { marginStart = dp(8f) })
        }
        content.addView(addRow, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
            topMargin = dp(14f)
        })
        content.addView(TextView(ctx).apply {
            text = ctx.getString(R.string.secure_relays_hint)
            setTextColor(0x80FFFFFF.toInt())
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
            setLineSpacing(0f, 1.15f)
        }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
            topMargin = dp(10f)
            marginStart = dp(4f)
            marginEnd = dp(4f)
        })
        val reset = TextView(ctx).apply {
            text = ctx.getString(R.string.secure_relays_reset)
            setTextColor(0xD9FFFFFF.toInt())
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
            setPadding(dp(14f), dp(8f), dp(14f), dp(8f))
            setBackgroundResource(R.drawable.bg_popup_tile)
            visibility = View.GONE
        }
        content.addView(reset, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
            topMargin = dp(12f)
            gravity = Gravity.CENTER_HORIZONTAL
        })

        var busy = false

        fun setBusy(on: Boolean) {
            busy = on
            add.isEnabled = !on
            add.alpha = if (on) 0.5f else 1f
            reset.isEnabled = !on
            field.edit.isEnabled = !on
        }

        lateinit var render: () -> Unit

        /** A list change (sockets start again, a small file is written): off the main thread, then drawn again. */
        fun change(work: (uniffi.kciktv_mobile.SecureMessenger) -> Boolean, done: (Boolean) -> Unit = {}) {
            val m = SecureMessaging.get(ctx) ?: run { sheet.dismiss(); return }
            if (busy) return
            setBusy(true)
            activity.lifecycleScope.launch {
                val ok = withContext(Dispatchers.IO) { runCatching { work(m) }.getOrDefault(false) }
                setBusy(false)
                if (!sheet.dialog.isShowing) return@launch
                done(ok)
                render()
            }
        }

        fun row(url: String, up: Boolean, backup: Boolean, removable: Boolean): View {
            val r = LinearLayout(ctx).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                minimumHeight = dp(44f)
                setPadding(dp(14f), 0, dp(if (removable) 4f else 14f), 0)
            }
            r.addView(View(ctx).apply {
                background = GradientDrawable().apply {
                    shape = GradientDrawable.OVAL
                    setColor(if (up) SecureSheet.GREEN else 0xFF4A4E55.toInt())
                }
            }, LinearLayout.LayoutParams(dp(8f), dp(8f)).apply { marginEnd = dp(12f) })
            r.addView(TextView(ctx).apply {
                text = host(url)
                typeface = Typeface.MONOSPACE
                setTextColor(if (up) 0xF2FFFFFF.toInt() else 0x99FFFFFF.toInt())
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
                maxLines = 1
                ellipsize = android.text.TextUtils.TruncateAt.MIDDLE
            }, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
            if (backup) {
                r.addView(TextView(ctx).apply {
                    text = ctx.getString(R.string.secure_relays_backup)
                    setTextColor(AMBER)
                    setTextSize(TypedValue.COMPLEX_UNIT_SP, 11f)
                    setPadding(dp(8f), dp(2f), dp(8f), dp(2f))
                    background = GradientDrawable().apply {
                        cornerRadius = dp(10f).toFloat()
                        setColor(0x1FFFC857)
                    }
                }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                    marginStart = dp(8f)
                })
            }
            if (removable) {
                r.addView(ImageView(ctx).apply {
                    setImageResource(R.drawable.ic_close)
                    setColorFilter(0x99FFFFFF.toInt())
                    setPadding(dp(10f), dp(10f), dp(10f), dp(10f))
                    val tv = TypedValue()
                    ctx.theme.resolveAttribute(android.R.attr.selectableItemBackgroundBorderless, tv, true)
                    setBackgroundResource(tv.resourceId)
                    contentDescription = ctx.getString(R.string.secure_relays_remove)
                    setOnClickListener {
                        change({ m -> m.setRelays(m.relays().filterNot { same(it, url) }) })
                    }
                }, LinearLayout.LayoutParams(dp(38f), dp(38f)).apply { marginStart = dp(4f) })
            }
            return r
        }

        render = render@{
            val m = SecureMessaging.get(ctx) ?: run { sheet.dismiss(); return@render }
            val status = runCatching { m.relayStatus() }.getOrDefault(emptyList())
            val own = runCatching { m.relays() }.getOrDefault(emptyList())
            count.text = ctx.getString(R.string.secure_relays, status.count { it.up }, status.size)
            notice.visibility = if (status.any { it.backup }) View.VISIBLE else View.GONE
            list.removeAllViews()
            for (s in status) {
                list.addView(row(s.url, s.up, s.backup, removable = !s.backup && own.size > 1))
            }
            list.visibility = if (status.isEmpty()) View.GONE else View.VISIBLE
            val defaults = runCatching { secureDefaultRelays() }.getOrDefault(emptyList())
            reset.visibility = if (own.map { it.trimEnd('/') } != defaults.map { it.trimEnd('/') }) View.VISIBLE else View.GONE
        }

        fun submit() {
            if (busy) return
            val m = SecureMessaging.get(ctx) ?: run { sheet.dismiss(); return }
            val typed = field.text.trim()
            if (typed.isEmpty()) return
            val url = (if (typed.contains("://")) typed else "wss://$typed").trimEnd('/')
            val own = runCatching { m.relays() }.getOrDefault(emptyList())
            when {
                !runCatching { secureRelayUrlOk(url) }.getOrDefault(false) -> field.say(ctx.getString(R.string.secure_relays_bad), 2)
                own.any { same(it, url) } -> field.say(ctx.getString(R.string.secure_relays_have), 2)
                own.size >= MAX -> field.say(ctx.getString(R.string.secure_relays_full), 2)
                else -> {
                    field.say(null)
                    change({ x -> x.setRelays(own + url) }) { ok ->
                        if (ok) field.edit.setText("") else field.say(ctx.getString(R.string.secure_relays_bad), 2)
                    }
                }
            }
        }

        add.setOnClickListener { submit() }
        field.edit.setOnEditorActionListener { _, id, _ -> if (id == EditorInfo.IME_ACTION_DONE) { submit(); true } else false }
        field.onChange { field.say(null) }
        reset.setOnClickListener {
            field.say(null)
            change({ m -> m.resetRelays() })
        }

        // Connected or dropped while open: drawn again.
        val listener = object : SecureMessaging.Listener {
            override fun onRelays(connected: Int, total: Int) = render()
        }
        SecureMessaging.addListener(listener)
        sheet.dialog.setOnDismissListener { SecureMessaging.removeListener(listener) }
        render()
        sheet.show()
    }
}
