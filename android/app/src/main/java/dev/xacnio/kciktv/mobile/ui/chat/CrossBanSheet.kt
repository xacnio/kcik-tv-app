package dev.xacnio.kciktv.mobile.ui.chat

import android.content.res.ColorStateList
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.TextView
import android.widget.Toast
import androidx.core.widget.NestedScrollView
import androidx.lifecycle.lifecycleScope
import com.bumptech.glide.Glide
import com.bumptech.glide.request.RequestOptions
import com.google.gson.annotations.SerializedName
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.mobile.ui.chats.SecureSheet
import dev.xacnio.kciktv.shared.data.api.RustCore
import kotlinx.coroutines.launch

/** Bans one user in every channel the viewer moderates (Kick's list via the core's `crossban_channels`),
 *  each ban carrying the core's reason and showing its outcome on its row. */
object CrossBanSheet {

    /** A channel the viewer may ban in (kciktv_core::crossban::ModChannel). */
    data class ModChannel(
        val slug: String = "",
        val name: String = "",
        @SerializedName("profile_picture") val profilePicture: String? = null,
        val owner: Boolean = false,
    )

    /** How one ban went (kciktv_core::crossban::BanOutcome): `banned`, `already` or `failed`. */
    data class Outcome(val kind: String = "", val error: String? = null)

    /** Kick's list for one account, kept a few minutes: the ban sheet counts it, the cross-ban sheet shows it. */
    private var cache: Triple<String, Long, List<ModChannel>>? = null
    private const val FRESH_MS = 5 * 60_000L

    /** Whether the origin's chat is told when the bans are done (kept while the app runs). */
    private var notifyOrigin = true

    suspend fun channels(token: String, own: String, fresh: Boolean = false): Result<List<ModChannel>> {
        val now = System.currentTimeMillis()
        cache?.let { (who, at, list) -> if (!fresh && who == own && now - at < FRESH_MS) return Result.success(list) }
        return runCatching {
            RustCore.call<List<ModChannel>>("crossban_channels", mapOf("own" to own), token = token)
        }.onSuccess { cache = Triple(own, now, it) }
    }

    /** How many channels a cross-ban from [originSlug] offers: the list, and the origin if it is not on it. */
    fun count(list: List<ModChannel>, originSlug: String): Int =
        list.size + if (list.none { it.slug.equals(originSlug, true) }) 1 else 0

    private class Row(val channel: ModChannel, val view: View, val mark: ImageView, val spin: ProgressBar, val note: TextView) {
        var on = true
    }

    /** [note]: the moderator's own words, put before the reason (the ban sheet's reason, if typed). */
    fun show(activity: MobilePlayerActivity, username: String, originSlug: String, note: String = "") {
        val ctx = activity
        val d = ctx.resources.displayMetrics.density
        fun dp(v: Float) = (v * d).toInt()
        val token = activity.prefs.authToken ?: return
        val me = activity.prefs.username.orEmpty()
        val sheet = SecureSheet.open(
            ctx,
            ctx.getString(R.string.xban_title),
            ctx.getString(R.string.xban_desc, username),
            R.drawable.ic_shield,
            SecureSheet.RED,
        )
        // The moderator's own words first, and "Automated by KCIKTV" last unless left out.
        val noteField = SecureSheet.field(ctx, ctx.getString(R.string.xban_note), ctx.getString(R.string.xban_note_hint), R.drawable.ic_chat_write).apply {
            edit.inputType = android.text.InputType.TYPE_CLASS_TEXT or android.text.InputType.TYPE_TEXT_FLAG_CAP_SENTENCES
            edit.setText(note.trim())
        }
        SecureSheet.add(sheet, noteField.view, 16f)
        var credit = true
        fun checkRow(label: String, on: Boolean): Pair<LinearLayout, ImageView> {
            val mark = ImageView(ctx).apply { setImageResource(if (on) R.drawable.ic_checkbox_on else R.drawable.ic_checkbox_off) }
            val row = LinearLayout(ctx).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                setPadding(dp(4f), dp(8f), dp(4f), dp(8f))
                val tv = TypedValue()
                ctx.theme.resolveAttribute(android.R.attr.selectableItemBackground, tv, true)
                setBackgroundResource(tv.resourceId)
                addView(mark, LinearLayout.LayoutParams(dp(22f), dp(22f)))
                addView(TextView(ctx).apply {
                    text = label
                    setTextColor(0xE6FFFFFF.toInt())
                    setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f)
                }, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginStart = dp(10f) })
            }
            return row to mark
        }
        val (creditRow, creditMark) = checkRow(ctx.getString(R.string.xban_no_credit), false)
        SecureSheet.add(sheet, creditRow, 6f)
        // When done, the origin's chat hears how many channels the user is banned in.
        val (notifyRow, notifyMark) = checkRow(ctx.getString(R.string.xban_notify), notifyOrigin)
        notifyRow.setOnClickListener {
            notifyOrigin = !notifyOrigin
            notifyMark.setImageResource(if (notifyOrigin) R.drawable.ic_checkbox_on else R.drawable.ic_checkbox_off)
        }
        SecureSheet.add(sheet, notifyRow, 0f)
        SecureSheet.add(sheet, TextView(ctx).apply {
            text = ctx.getString(R.string.xban_reason)
            setTextColor(0xCCFFFFFF.toInt())
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
            typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
        }, 16f)
        val reasonView = TextView(ctx).apply {
            typeface = Typeface.MONOSPACE
            setTextColor(0xE6FFFFFF.toInt())
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
            setPadding(dp(12f), dp(10f), dp(12f), dp(10f))
            background = GradientDrawable().apply {
                cornerRadius = dp(12f).toFloat()
                setColor(0x0FFFFFFF)
                setStroke(dp(1f), 0x1FFFFFFF)
            }
        }
        SecureSheet.add(sheet, reasonView, 6f)
        val status = TextView(ctx).apply {
            setTextColor(0xFF8C9099.toInt())
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12.5f)
            text = ctx.getString(R.string.xban_loading)
        }
        SecureSheet.add(sheet, status, 14f)
        val progress = com.google.android.material.progressindicator.LinearProgressIndicator(ctx).apply {
            visibility = View.GONE
            isIndeterminate = false
            trackCornerRadius = dp(3f)
            trackThickness = dp(6f)
            trackColor = 0x1AFFFFFF
            setIndicatorColor(SecureSheet.RED)
        }
        SecureSheet.add(sheet, progress, 8f)
        val list = LinearLayout(ctx).apply { orientation = LinearLayout.VERTICAL }
        val scroll = NestedScrollView(ctx).apply {
            overScrollMode = View.OVER_SCROLL_NEVER
            addView(list, ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        }
        // At most about half the screen: the buttons stay in sight.
        val maxList = (ctx.resources.displayMetrics.heightPixels * 0.45f).toInt()
        sheet.body.addView(scroll, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = dp(8f) })
        scroll.addOnLayoutChangeListener { v, _, _, _, _, _, _, _, _ ->
            if (v.height > maxList) v.layoutParams = v.layoutParams.apply { height = maxList }
        }

        val rows = mutableListOf<Row>()
        var running = false
        var reason = ""
        var originName = ""
        lateinit var go: com.google.android.material.button.MaterialButton
        lateinit var renderCountRef: () -> Unit
        // The reason as the core writes it, again after each change (none before Kick's list names the origin).
        fun recompute() {
            if (originName.isEmpty() || running) return
            activity.lifecycleScope.launch {
                reason = runCatching {
                    RustCore.call<String>(
                        "crossban_reason",
                        mapOf("origin" to originName, "by" to me, "note" to noteField.text, "credit" to credit),
                    )
                }.getOrDefault("")
                reasonView.text = reason
                renderCountRef()
            }
        }
        noteField.onChange { recompute() }
        creditRow.setOnClickListener {
            if (running) return@setOnClickListener
            credit = !credit
            creditMark.setImageResource(if (credit) R.drawable.ic_checkbox_off else R.drawable.ic_checkbox_on)
            recompute()
        }
        fun picked() = rows.filter { it.on }
        fun renderCount() {
            if (running) return
            val n = picked().size
            go.text = ctx.getString(R.string.xban_go, n)
            go.isEnabled = n > 0 && reason.isNotEmpty()
            go.alpha = if (go.isEnabled) 1f else 0.5f
            if (rows.isNotEmpty()) status.text = ctx.getString(R.string.xban_count, n, rows.size)
        }
        renderCountRef = ::renderCount

        fun row(c: ModChannel, origin: Boolean): Row {
            val v = LinearLayout(ctx).apply {
                orientation = LinearLayout.HORIZONTAL
                gravity = Gravity.CENTER_VERTICAL
                setPadding(dp(10f), dp(9f), dp(10f), dp(9f))
                val tv = TypedValue()
                ctx.theme.resolveAttribute(android.R.attr.selectableItemBackground, tv, true)
                setBackgroundResource(tv.resourceId)
            }
            val mark = ImageView(ctx).apply {
                setImageResource(R.drawable.ic_checkbox_on)
            }
            v.addView(mark, LinearLayout.LayoutParams(dp(22f), dp(22f)))
            val spin = ProgressBar(ctx).apply {
                visibility = View.GONE
                indeterminateTintList = ColorStateList.valueOf(0x99FFFFFF.toInt())
            }
            v.addView(spin, LinearLayout.LayoutParams(dp(20f), dp(20f)).apply { marginStart = -dp(21f) })
            val avatar = ImageView(ctx)
            v.addView(avatar, LinearLayout.LayoutParams(dp(30f), dp(30f)).apply { marginStart = dp(12f) })
            Glide.with(ctx).load(c.profilePicture ?: "https://kick.com/img/default-profile-pictures/default-avatar-1.webp")
                .apply(RequestOptions.circleCropTransform()).into(avatar)
            val texts = LinearLayout(ctx).apply { orientation = LinearLayout.VERTICAL }
            val top = LinearLayout(ctx).apply { orientation = LinearLayout.HORIZONTAL; gravity = Gravity.CENTER_VERTICAL }
            top.addView(TextView(ctx).apply {
                text = c.name
                setTextColor(0xFFFFFFFF.toInt())
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 15f)
                typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
                maxLines = 1
                ellipsize = android.text.TextUtils.TruncateAt.END
                maxWidth = dp(190f)
            })
            val tags = listOfNotNull(
                if (origin) ctx.getString(R.string.xban_origin) else null,
                if (c.owner) ctx.getString(R.string.xban_owner) else null,
            )
            for (t in tags) top.addView(TextView(ctx).apply {
                text = t
                setTextColor(0xFFA6ABB3.toInt())
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 10.5f)
                setPadding(dp(6f), dp(1f), dp(6f), dp(1f))
                background = GradientDrawable().apply { cornerRadius = dp(8f).toFloat(); setColor(0x14FFFFFF) }
            }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { marginStart = dp(6f) })
            texts.addView(top)
            val note = TextView(ctx).apply {
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
                visibility = View.GONE
                maxLines = 2
                ellipsize = android.text.TextUtils.TruncateAt.END
            }
            texts.addView(note)
            v.addView(texts, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { marginStart = dp(10f) })
            val r = Row(c, v, mark, spin, note)
            v.setOnClickListener {
                if (running) return@setOnClickListener
                r.on = !r.on
                mark.setImageResource(if (r.on) R.drawable.ic_checkbox_on else R.drawable.ic_checkbox_off)
                renderCount()
            }
            return r
        }

        val (_, goButton) = SecureSheet.actions(sheet, ctx.getString(R.string.cancel), ctx.getString(R.string.xban_go, 0), SecureSheet.RED) { button ->
            val chosen = picked()
            if (chosen.isEmpty() || running || reason.isEmpty()) return@actions
            SecureSheet.confirm(
                ctx,
                ctx.getString(R.string.xban_title),
                ctx.getString(R.string.xban_confirm, username, chosen.size),
                ctx.getString(R.string.xban_go, chosen.size),
                R.drawable.ic_shield,
            ) {
                running = true
                noteField.edit.isEnabled = false
                creditRow.isEnabled = false
                notifyRow.isEnabled = false
                button.isEnabled = false
                button.alpha = 0.5f
                sheet.dialog.setCancelable(false)
                progress.max = chosen.size
                progress.progress = 0
                progress.visibility = View.VISIBLE
                status.setTextColor(0xE6FFFFFF.toInt())
                activity.lifecycleScope.launch {
                    var ok = 0
                    for ((i, r) in chosen.withIndex()) {
                        status.text = ctx.getString(R.string.xban_progress, i + 1, chosen.size) + "  ·  " + r.channel.name
                        button.text = ctx.getString(R.string.xban_progress, i + 1, chosen.size)
                        scroll.smoothScrollTo(0, (r.view.top - dp(40f)).coerceAtLeast(0))
                        r.mark.visibility = View.INVISIBLE
                        r.spin.visibility = View.VISIBLE
                        val outcome = runCatching {
                            RustCore.call<Outcome>(
                                "crossban_ban",
                                mapOf("slug" to r.channel.slug, "username" to username, "reason" to reason),
                                token = token,
                            )
                        }.getOrElse { Outcome("failed", it.message) }
                        r.spin.visibility = View.GONE
                        r.mark.visibility = View.VISIBLE
                        r.note.visibility = View.VISIBLE
                        when (outcome.kind) {
                            "banned" -> {
                                ok++
                                r.mark.setImageResource(R.drawable.ic_check_accent)
                                r.note.text = ctx.getString(R.string.xban_banned)
                                r.note.setTextColor(SecureSheet.GREEN)
                            }
                            "already" -> {
                                ok++
                                r.mark.setImageResource(R.drawable.ic_check_accent)
                                r.note.text = ctx.getString(R.string.xban_already)
                                r.note.setTextColor(0xFF8C9099.toInt())
                            }
                            else -> {
                                r.mark.setImageResource(R.drawable.ic_close)
                                r.mark.imageTintList = ColorStateList.valueOf(0xFFFF6B6B.toInt())
                                r.note.text = outcome.error ?: ctx.getString(R.string.xban_title)
                                r.note.setTextColor(0xFFFF6B6B.toInt())
                            }
                        }
                        progress.setProgressCompat(i + 1, true)
                    }
                    progress.setIndicatorColor(if (ok == chosen.size) SecureSheet.GREEN else 0xFFFFC857.toInt())
                    if (notifyOrigin && ok > 0) {
                        runCatching {
                            RustCore.call<Any?>(
                                "crossban_notice",
                                mapOf("slug" to originSlug, "text" to ctx.getString(R.string.xban_notice, username, ok)),
                                token = token,
                            )
                        }.onFailure {
                            Toast.makeText(ctx, it.message ?: ctx.getString(R.string.xban_notify), Toast.LENGTH_SHORT).show()
                        }
                    }
                    sheet.dialog.setCancelable(true)
                    status.text = ctx.getString(R.string.xban_done, ok, chosen.size)
                    status.setTextColor(if (ok == chosen.size) SecureSheet.GREEN else 0xFFFFC857.toInt())
                    button.text = ctx.getString(R.string.xban_done, ok, chosen.size)
                    Toast.makeText(ctx, ctx.getString(R.string.xban_done, ok, chosen.size), Toast.LENGTH_SHORT).show()
                }
            }
        }
        go = goButton
        renderCount()
        sheet.show()

        // Kick's list, then the reason with the origin's name as Kick writes it.
        activity.lifecycleScope.launch {
            val own = me.lowercase()
            val found = channels(token, own)
            val channels = found.getOrNull()
            if (channels == null) {
                status.text = ctx.getString(R.string.xban_load_failed, found.exceptionOrNull()?.message ?: "")
                status.setTextColor(0xFFFF6B6B.toInt())
                return@launch
            }
            val origin = channels.firstOrNull { it.slug.equals(originSlug, true) }
                ?: ModChannel(originSlug.lowercase(), originSlug, null, originSlug.equals(own, true))
            val ordered = listOf(origin) + channels.filter { !it.slug.equals(originSlug, true) }
            originName = origin.name
            reason = runCatching {
                RustCore.call<String>(
                    "crossban_reason",
                    mapOf("origin" to origin.name, "by" to me, "note" to noteField.text, "credit" to credit),
                )
            }.getOrDefault("")
            reasonView.text = reason
            for ((i, c) in ordered.withIndex()) {
                val r = row(c, i == 0)
                rows += r
                list.addView(r.view)
            }
            if (ordered.size <= 1) {
                list.addView(TextView(ctx).apply {
                    text = ctx.getString(R.string.xban_none)
                    setTextColor(0xFF8C9099.toInt())
                    setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
                    setPadding(dp(10f), dp(10f), dp(10f), dp(4f))
                })
            }
            renderCount()
        }
    }
}
