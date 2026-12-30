package dev.xacnio.kciktv.mobile.ui.chats

import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.graphics.Typeface
import android.os.Build
import android.os.PersistableBundle
import android.util.TypedValue
import android.view.Gravity
import android.view.ViewGroup
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import android.widget.Toast
import androidx.lifecycle.lifecycleScope
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.mobile.MobilePlayerActivity
import dev.xacnio.kciktv.shared.messenger.SecureMessaging
import dev.xacnio.kciktv.shared.util.QRUtils
import kotlinx.coroutines.launch
import uniffi.kciktv_mobile.SecureException

/** Identity transfer between devices: sealed under a password (NIP-49), as a QR and as text. */
object SecureKeyTransfer {

    const val PREFIX = "kciktv-key:1:"
    private const val MIN_PASSWORD = 10

    private fun dp(ctx: Context, v: Int) = (v * ctx.resources.displayMetrics.density).toInt()

    /** Copied as sensitive: the keyboard's clipboard preview hides it. */
    private fun copySensitive(ctx: Context, text: String) {
        val cm = ctx.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
        val clip = ClipData.newPlainText("key", text)
        if (Build.VERSION.SDK_INT >= 24) {
            clip.description.extras = PersistableBundle().apply {
                putBoolean(if (Build.VERSION.SDK_INT >= 33) ClipDescription.EXTRA_IS_SENSITIVE else "android.content.extra.IS_SENSITIVE", true)
            }
        }
        cm.setPrimaryClip(clip)
        Toast.makeText(ctx, R.string.secure_bio_copied, Toast.LENGTH_SHORT).show()
    }

    fun showExport(activity: MobilePlayerActivity) {
        val ctx: Context = activity
        val m = SecureMessaging.get(ctx) ?: return
        val sheet = SecureSheet.open(ctx, ctx.getString(R.string.secure_key_export), ctx.getString(R.string.secure_key_export_desc), R.drawable.ic_lock, secure = true)
        val p1 = SecureSheet.field(ctx, ctx.getString(R.string.secure_key_password), ctx.getString(R.string.secure_key_password_short), R.drawable.ic_lock, password = true)
        val p2 = SecureSheet.field(ctx, ctx.getString(R.string.secure_key_password_again), ctx.getString(R.string.secure_key_password_again), R.drawable.ic_lock, password = true)
        SecureSheet.add(sheet, p1.view, 18f)
        SecureSheet.add(sheet, p2.view, 12f)
        fun check() {
            val a = p1.text
            val b = p2.text
            when {
                a.isEmpty() -> p1.say(ctx.getString(R.string.secure_key_password_short))
                a.length < MIN_PASSWORD -> p1.say(ctx.getString(R.string.secure_key_password_short) + "  ·  ${a.length}/$MIN_PASSWORD")
                else -> p1.say("✓ " + ctx.getString(R.string.secure_key_password_short), 1)
            }
            if (b.isNotEmpty() && b != a) p2.say(ctx.getString(R.string.secure_key_password_mismatch), 2) else p2.say(null)
        }
        p1.onChange { check() }
        p2.onChange { check() }
        check()
        SecureSheet.actions(sheet, ctx.getString(R.string.cancel), ctx.getString(R.string.secure_key_continue)) { ok ->
            val a = p1.text
            val b = p2.text
            when {
                a.length < MIN_PASSWORD -> p1.say(ctx.getString(R.string.secure_key_password_short), 2)
                a != b -> p2.say(ctx.getString(R.string.secure_key_password_mismatch), 2)
                else -> {
                    ok.isEnabled = false
                    ok.text = ctx.getString(R.string.secure_key_working)
                    activity.lifecycleScope.launch {
                        val text = runCatching { m.exportIdentity(a) }.getOrNull()
                        sheet.dismiss()
                        if (text == null) Toast.makeText(ctx, R.string.secure_key_failed, Toast.LENGTH_SHORT).show()
                        else showExported(activity, text)
                    }
                }
            }
        }
        sheet.show()
    }

    private fun showExported(activity: MobilePlayerActivity, text: String) {
        val ctx: Context = activity
        val sheet = SecureSheet.open(ctx, ctx.getString(R.string.secure_key_export), ctx.getString(R.string.secure_key_ready), secure = true)
        val size = dp(ctx, 232)
        QRUtils.generateQRCode(text, size)?.let { bmp ->
            val tile = android.widget.FrameLayout(ctx).apply {
                background = android.graphics.drawable.GradientDrawable().apply {
                    cornerRadius = dp(ctx, 18).toFloat()
                    setColor(0xFFFFFFFF.toInt())
                }
                setPadding(dp(ctx, 12), dp(ctx, 12), dp(ctx, 12), dp(ctx, 12))
                addView(ImageView(ctx).apply { setImageBitmap(bmp) }, android.widget.FrameLayout.LayoutParams(size, size))
            }
            val holder = LinearLayout(ctx).apply {
                gravity = Gravity.CENTER_HORIZONTAL
                addView(tile, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            }
            SecureSheet.add(sheet, holder, 18f)
        }
        SecureSheet.add(sheet, TextView(ctx).apply {
            this.text = text
            typeface = Typeface.MONOSPACE
            setTextColor(0xB3FFFFFF.toInt())
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 11f)
            maxLines = 3
            ellipsize = android.text.TextUtils.TruncateAt.MIDDLE
            setPadding(dp(ctx, 12), dp(ctx, 10), dp(ctx, 12), dp(ctx, 10))
            background = android.graphics.drawable.GradientDrawable().apply {
                cornerRadius = dp(ctx, 12).toFloat()
                setColor(0x0FFFFFFF)
            }
        }, 14f)
        SecureSheet.actions(sheet, ctx.getString(R.string.close), ctx.getString(R.string.secure_bio_copy)) {
            copySensitive(ctx, text)
        }
        sheet.show()
    }

    fun showImport(activity: MobilePlayerActivity) {
        val ctx: Context = activity
        val sheet = SecureSheet.open(ctx, ctx.getString(R.string.secure_key_import), ctx.getString(R.string.secure_key_import_desc), R.drawable.ic_set_key)
        SecureSheet.add(sheet, SecureSheet.button(ctx, ctx.getString(R.string.secure_key_scan), icon = R.drawable.ic_qr_scan).apply {
            setOnClickListener {
                sheet.dismiss()
                activity.secureLinkScanner.launch(
                    android.content.Intent(activity, dev.xacnio.kciktv.mobile.ui.settings.qr.QRScannerActivity::class.java)
                        .putExtra(dev.xacnio.kciktv.mobile.ui.settings.qr.QRScannerActivity.EXTRA_LINK_MODE, true)
                )
            }
            layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(ctx, 46))
        }, 18f)
        val field = SecureSheet.field(ctx, null, ctx.getString(R.string.secure_key_paste_hint), R.drawable.ic_copy, mono = true)
        SecureSheet.add(sheet, field.view, 12f)
        field.onChange { field.say(null) }
        SecureSheet.actions(sheet, ctx.getString(R.string.cancel), ctx.getString(R.string.secure_key_continue)) {
            val text = field.text.trim()
            if (!looksLikeKey(text)) {
                field.say(ctx.getString(R.string.secure_key_not_a_key), 2)
                return@actions
            }
            sheet.dismiss()
            askPassword(activity, text)
        }
        sheet.show()
    }

    fun looksLikeKey(text: String) = text.startsWith(PREFIX) || text.startsWith("ncryptsec1")

    fun onKeyScanned(activity: MobilePlayerActivity, code: String) = askPassword(activity, code)

    private fun askPassword(activity: MobilePlayerActivity, text: String) {
        val ctx: Context = activity
        val sheet = SecureSheet.open(ctx, ctx.getString(R.string.secure_key_import), ctx.getString(R.string.secure_key_import_warn), R.drawable.ic_lock, 0xFFFFC857.toInt(), secure = true)
        val p = SecureSheet.field(ctx, ctx.getString(R.string.secure_key_password), ctx.getString(R.string.secure_key_password), R.drawable.ic_lock, password = true)
        SecureSheet.add(sheet, p.view, 18f)
        p.onChange { p.say(null) }
        SecureSheet.actions(sheet, ctx.getString(R.string.cancel), ctx.getString(R.string.secure_key_import)) { ok ->
            val pw = p.text
            if (pw.isEmpty()) return@actions
            ok.isEnabled = false
            p.edit.isEnabled = false
            ok.text = ctx.getString(R.string.secure_key_working)
            activity.lifecycleScope.launch {
                val error = try {
                    SecureMessaging.importIdentity(activity, text, pw)
                    null
                } catch (e: SecureException.WrongPassword) {
                    R.string.secure_key_wrong_password
                } catch (e: SecureException.NotAKey) {
                    R.string.secure_key_not_a_key
                } catch (e: SecureException.OtherKickAccount) {
                    R.string.secure_key_other_account
                } catch (e: SecureException.TooManyDevices) {
                    R.string.secure_too_many_devices
                } catch (e: Exception) {
                    R.string.secure_key_failed
                }
                if (error == null) {
                    sheet.dismiss()
                    Toast.makeText(ctx, R.string.secure_key_imported, Toast.LENGTH_LONG).show()
                    activity.chatsScreenManager.refreshSecure()
                } else {
                    ok.isEnabled = true
                    ok.text = ctx.getString(R.string.secure_key_import)
                    p.edit.isEnabled = true
                    p.say(ctx.getString(error), 2)
                }
            }
        }
        sheet.show()
    }
}
