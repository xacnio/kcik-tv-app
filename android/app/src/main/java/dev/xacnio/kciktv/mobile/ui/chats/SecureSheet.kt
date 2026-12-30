package dev.xacnio.kciktv.mobile.ui.chats

import android.content.Context
import android.content.res.ColorStateList
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.text.Editable
import android.text.InputType
import android.text.TextWatcher
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import androidx.core.widget.TextViewCompat
import com.google.android.material.bottomsheet.BottomSheetBehavior
import com.google.android.material.bottomsheet.BottomSheetDialog
import com.google.android.material.button.MaterialButton
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.mobile.ui.glass.GlassSheet

/** The encrypted chats' glass sheets, used in place of plain alert dialogs. */
object SecureSheet {

    const val GREEN = 0xFF53FC18.toInt()
    const val RED = 0xFFE5484D.toInt()
    private const val MUTED = 0xFFA6ABB3.toInt()

    private fun dp(ctx: Context, v: Float) = (v * ctx.resources.displayMetrics.density).toInt()

    /** An open sheet: add rows to [body], then [show] it. */
    class Sheet(val dialog: BottomSheetDialog, val root: LinearLayout, val body: LinearLayout) {
        fun show() {
            dialog.setContentView(root)
            dialog.behavior.state = BottomSheetBehavior.STATE_EXPANDED
            dialog.behavior.skipCollapsed = true
            dialog.show()
        }
        fun dismiss() = dialog.dismiss()
    }

    /** [secure]: kept out of screenshots and the recent apps' preview (keys, passwords). */
    fun open(
        ctx: Context,
        title: String,
        message: String? = null,
        icon: Int? = null,
        tint: Int = GREEN,
        secure: Boolean = false,
    ): Sheet {
        val dialog = GlassSheet.dialog(ctx)
        if (secure) dialog.window?.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        val root = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundResource(R.drawable.bg_bottom_sheet)
            setPadding(dp(ctx, 22f), 0, dp(ctx, 22f), dp(ctx, 20f))
        }
        root.addView(View(ctx).apply { setBackgroundResource(R.drawable.bg_handle_bar) },
            LinearLayout.LayoutParams(dp(ctx, 40f), dp(ctx, 4f)).apply { gravity = Gravity.CENTER_HORIZONTAL; topMargin = dp(ctx, 12f) })
        if (icon != null) {
            root.addView(FrameLayout(ctx).apply {
                background = GradientDrawable().apply {
                    shape = GradientDrawable.OVAL
                    setColor((tint and 0x00FFFFFF) or 0x1F000000)
                }
                addView(ImageView(ctx).apply {
                    setImageResource(icon)
                    imageTintList = ColorStateList.valueOf(tint)
                }, FrameLayout.LayoutParams(dp(ctx, 26f), dp(ctx, 26f), Gravity.CENTER))
            }, LinearLayout.LayoutParams(dp(ctx, 52f), dp(ctx, 52f)).apply { topMargin = dp(ctx, 18f) })
        }
        root.addView(TextView(ctx).apply {
            text = title
            setTextColor(0xFFFFFFFF.toInt())
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 19f)
            typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
        }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
            topMargin = dp(ctx, if (icon != null) 14f else 18f)
        })
        if (!message.isNullOrBlank()) {
            root.addView(TextView(ctx).apply {
                text = message
                setTextColor(MUTED)
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f)
                setLineSpacing(0f, 1.18f)
            }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = dp(ctx, 6f) })
        }
        val body = LinearLayout(ctx).apply { orientation = LinearLayout.VERTICAL }
        root.addView(body, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        return Sheet(dialog, root, body)
    }

    /** A pill button: filled ([fill]) or a quiet glass one; its label shrinks to fit rather than being cut. */
    fun button(ctx: Context, label: String, fill: Int? = null, textColor: Int? = null, icon: Int? = null): MaterialButton =
        MaterialButton(ctx).apply {
            text = label
            isAllCaps = false
            maxLines = 1
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f)
            setTextColor(textColor ?: if (fill == null) 0xE6FFFFFF.toInt() else if (fill == GREEN) 0xFF0B0C0E.toInt() else 0xFFFFFFFF.toInt())
            backgroundTintList = ColorStateList.valueOf(fill ?: 0x1AFFFFFF)
            rippleColor = ColorStateList.valueOf(0x22FFFFFF)
            cornerRadius = dp(ctx, 23f)
            insetTop = 0; insetBottom = 0
            minWidth = 0; minimumWidth = 0
            setPadding(dp(ctx, 12f), 0, dp(ctx, 12f), 0)
            elevation = 0f; stateListAnimator = null
            if (icon != null) {
                setIconResource(icon)
                iconSize = dp(ctx, 18f)
                iconPadding = dp(ctx, 6f)
                iconTint = ColorStateList.valueOf(currentTextColor)
                iconGravity = MaterialButton.ICON_GRAVITY_TEXT_START
            }
            TextViewCompat.setAutoSizeTextTypeUniformWithConfiguration(this, 10, 14, 1, TypedValue.COMPLEX_UNIT_SP)
        }

    fun actions(sheet: Sheet, cancel: String, action: String, fill: Int = GREEN, onAction: (MaterialButton) -> Unit): Pair<MaterialButton, MaterialButton> {
        val ctx = sheet.root.context
        val row = LinearLayout(ctx).apply { orientation = LinearLayout.HORIZONTAL }
        val no = button(ctx, cancel).apply { setOnClickListener { sheet.dismiss() } }
        val yes = button(ctx, action, fill).apply { setOnClickListener { onAction(this) } }
        row.addView(no, LinearLayout.LayoutParams(0, dp(ctx, 46f), 1f).apply { marginEnd = dp(ctx, 6f) })
        row.addView(yes, LinearLayout.LayoutParams(0, dp(ctx, 46f), 1f).apply { marginStart = dp(ctx, 6f) })
        sheet.root.addView(row, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = dp(ctx, 22f) })
        return no to yes
    }

    class Field(val view: View, val edit: EditText, private val box: View, private val line: TextView) {
        val text: String get() = edit.text?.toString().orEmpty()

        /** The line under the box: muted, good (green) or an error (red, and the box's edge too). */
        fun say(text: String?, kind: Int = 0) {
            line.text = text.orEmpty()
            line.visibility = if (text.isNullOrEmpty()) View.GONE else View.VISIBLE
            line.setTextColor(when (kind) { 1 -> GREEN; 2 -> 0xFFFF6B6B.toInt(); else -> 0xFF8C9099.toInt() })
            (box.background as? GradientDrawable)?.setStroke(dp(box.context, 1f), if (kind == 2) 0x99FF6B6B.toInt() else 0x1FFFFFFF)
        }

        fun onChange(f: (String) -> Unit) {
            edit.addTextChangedListener(object : TextWatcher {
                override fun beforeTextChanged(s: CharSequence?, a: Int, b: Int, c: Int) {}
                override fun onTextChanged(s: CharSequence?, a: Int, b: Int, c: Int) {}
                override fun afterTextChanged(s: Editable?) = f(s?.toString().orEmpty())
            })
        }
    }

    fun field(ctx: Context, label: String?, hint: String, icon: Int, password: Boolean = false, mono: Boolean = false): Field {
        val col = LinearLayout(ctx).apply { orientation = LinearLayout.VERTICAL }
        if (label != null) {
            col.addView(TextView(ctx).apply {
                text = label
                setTextColor(0xCCFFFFFF.toInt())
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
                typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
            }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
                bottomMargin = dp(ctx, 6f); marginStart = dp(ctx, 4f)
            })
        }
        val box = LinearLayout(ctx).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(ctx, 14f), 0, dp(ctx, 6f), 0)
            background = GradientDrawable().apply {
                cornerRadius = dp(ctx, 14f).toFloat()
                setColor(0x0FFFFFFF)
                setStroke(dp(ctx, 1f), 0x1FFFFFFF)
            }
        }
        box.addView(ImageView(ctx).apply {
            setImageResource(icon)
            imageTintList = ColorStateList.valueOf(0x99FFFFFF.toInt())
        }, LinearLayout.LayoutParams(dp(ctx, 18f), dp(ctx, 18f)))
        val edit = EditText(ctx).apply {
            this.hint = hint
            background = null
            setSingleLine()
            setTextColor(0xFFFFFFFF.toInt())
            setHintTextColor(0x59FFFFFF)
            setTextSize(TypedValue.COMPLEX_UNIT_SP, if (mono) 13f else 15f)
            if (mono) typeface = Typeface.MONOSPACE
            setPadding(dp(ctx, 10f), 0, dp(ctx, 6f), 0)
            inputType = if (password) InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
            else InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
        }
        box.addView(edit, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.MATCH_PARENT, 1f))
        if (password) {
            box.addView(ImageView(ctx).apply {
                setImageResource(R.drawable.ic_eye)
                imageTintList = ColorStateList.valueOf(0x80FFFFFF.toInt())
                setPadding(dp(ctx, 9f), dp(ctx, 9f), dp(ctx, 9f), dp(ctx, 9f))
                val tv = TypedValue()
                ctx.theme.resolveAttribute(android.R.attr.selectableItemBackgroundBorderless, tv, true)
                setBackgroundResource(tv.resourceId)
                var shown = false
                setOnClickListener {
                    shown = !shown
                    val at = edit.selectionEnd
                    edit.inputType = InputType.TYPE_CLASS_TEXT or
                        if (shown) InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD else InputType.TYPE_TEXT_VARIATION_PASSWORD
                    edit.setSelection(at.coerceIn(0, edit.text.length))
                    setImageResource(if (shown) R.drawable.ic_eye_off else R.drawable.ic_eye)
                }
            }, LinearLayout.LayoutParams(dp(ctx, 38f), dp(ctx, 38f)))
        }
        col.addView(box, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(ctx, 50f)))
        val line = TextView(ctx).apply {
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
            visibility = View.GONE
        }
        col.addView(line, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
            topMargin = dp(ctx, 5f); marginStart = dp(ctx, 4f)
        })
        return Field(col, edit, box, line)
    }

    /** [top] is in dp. */
    fun add(sheet: Sheet, v: View, top: Float = 14f) {
        sheet.body.addView(v, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply {
            topMargin = dp(sheet.root.context, top)
        })
    }

    /** [danger]: red action button, otherwise green. */
    fun confirm(ctx: Context, title: String, message: String, action: String, icon: Int? = null, danger: Boolean = true, ok: () -> Unit) {
        val sheet = open(ctx, title, message, icon, if (danger) RED else GREEN)
        actions(sheet, ctx.getString(R.string.cancel), action, if (danger) RED else GREEN) {
            sheet.dismiss()
            ok()
        }
        sheet.show()
    }

    fun pick(ctx: Context, title: String, items: List<String>, onDismissUnpicked: () -> Unit = {}, picked: (Int) -> Unit) {
        val sheet = open(ctx, title)
        var chose = false
        items.forEachIndexed { i, label ->
            add(sheet, TextView(ctx).apply {
                text = label
                setTextColor(0xFFFFFFFF.toInt())
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 15f)
                setPadding(dp(ctx, 16f), dp(ctx, 14f), dp(ctx, 16f), dp(ctx, 14f))
                background = android.graphics.drawable.RippleDrawable(
                    ColorStateList.valueOf(0x22FFFFFF),
                    GradientDrawable().apply { cornerRadius = dp(ctx, 14f).toFloat(); setColor(0x0DFFFFFF) },
                    null,
                )
                setOnClickListener {
                    chose = true
                    sheet.dismiss()
                    picked(i)
                }
            }, if (i == 0) 16f else 8f)
        }
        sheet.dialog.setOnDismissListener { if (!chose) onDismissUnpicked() }
        sheet.show()
    }
}
