package dev.xacnio.kciktv.shared.ui.adapter

import android.graphics.drawable.GradientDrawable
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.TextUtils
import android.text.style.ForegroundColorSpan
import android.util.TypedValue
import android.view.LayoutInflater
import android.view.View
import android.view.ViewGroup
import android.widget.ImageView
import android.widget.TextView
import androidx.core.graphics.ColorUtils
import androidx.recyclerview.widget.RecyclerView
import com.google.android.flexbox.FlexboxLayout
import dev.xacnio.kciktv.R
import dev.xacnio.kciktv.shared.data.model.ChatCommand
import dev.xacnio.kciktv.shared.data.model.CommandParam
import dev.xacnio.kciktv.shared.data.model.CommandTyping

class CommandSuggestionsAdapter(
    private val onCommandClick: (ChatCommand) -> Unit,
    private val onUserClick: (String) -> Unit = {},
    private val accent: () -> Int = { 0xFF53FC18.toInt() }
) : RecyclerView.Adapter<RecyclerView.ViewHolder>() {

    private sealed class Row {
        object Header : Row()
        data class Command(val command: ChatCommand) : Row()
        data class Signature(val typing: CommandTyping, val more: Boolean) : Row()
        data class User(val name: String) : Row()
    }

    private var rows: List<Row> = emptyList()

    /** The commands matching what's typed after `/`. */
    fun updateCommands(newCommands: List<ChatCommand>) {
        rows = listOf(Row.Header) + newCommands.map { Row.Command(it) }
        notifyDataSetChanged()
    }

    /** The command being given its arguments, and names for its current (user) argument. */
    fun updateTyping(typing: CommandTyping, users: List<String>) {
        rows = listOf(Row.Signature(typing, users.isNotEmpty())) + users.map { Row.User(it) }
        notifyDataSetChanged()
    }

    override fun getItemViewType(position: Int): Int = when (rows[position]) {
        Row.Header -> 0
        is Row.Command -> 1
        is Row.Signature -> 2
        is Row.User -> 3
    }

    override fun onCreateViewHolder(parent: ViewGroup, viewType: Int): RecyclerView.ViewHolder {
        val inflater = LayoutInflater.from(parent.context)
        val layout = when (viewType) {
            0 -> R.layout.item_chat_suggest_header
            1 -> R.layout.item_chat_command
            2 -> R.layout.item_chat_command_signature
            else -> R.layout.item_chat_suggest_user
        }
        return object : RecyclerView.ViewHolder(inflater.inflate(layout, parent, false)) {}
    }

    override fun onBindViewHolder(holder: RecyclerView.ViewHolder, position: Int) {
        val view = holder.itemView
        when (val row = rows[position]) {
            Row.Header -> (view as TextView).setText(R.string.chat_suggest_commands)
            is Row.Command -> bindCommand(view, row.command)
            is Row.Signature -> bindSignature(view, row.typing, row.more)
            is Row.User -> {
                view.findViewById<TextView>(R.id.commandName).text = "@${row.name}"
                view.setOnClickListener { onUserClick(row.name) }
            }
        }
    }

    override fun getItemCount(): Int = rows.size

    private fun bindCommand(view: View, command: ChatCommand) {
        val context = view.context
        view.findViewById<TextView>(R.id.commandName).text = "/${command.name}"
        view.findViewById<TextView>(R.id.commandDescription).text = command.describe(context)
        view.findViewById<ImageView>(R.id.commandIcon)
            .setImageResource(if (command.modOnly) R.drawable.ic_shield else R.drawable.ic_terminal)
        view.findViewById<View>(R.id.commandModTag).visibility =
            if (command.modOnly) View.VISIBLE else View.GONE
        val head = view.findViewById<FlexboxLayout>(R.id.commandHead)
        setChips(head, command, null)
        view.setOnClickListener { onCommandClick(command) }
    }

    private fun bindSignature(view: View, typing: CommandTyping, more: Boolean) {
        val context = view.context
        val command = typing.command
        view.findViewById<TextView>(R.id.signatureName).text = "/${command.name}"
        setChips(view.findViewById(R.id.signatureHead), command, typing)
        val label = view.findViewById<TextView>(R.id.paramLabel)
        val kind = view.findViewById<TextView>(R.id.paramKind)
        val help = view.findViewById<TextView>(R.id.paramHelp)
        val param = typing.current?.let { command.params[it] }
        if (param != null) {
            label.visibility = View.VISIBLE
            kind.visibility = View.VISIBLE
            label.text = param.label(context)
            label.setTextColor(accent())
            kind.setText(if (param.required) R.string.chat_param_required else R.string.chat_param_optional)
            help.text = param.help(context, command.name)
        } else {
            label.visibility = View.GONE
            kind.visibility = View.GONE
            help.setText(R.string.chat_cmd_tap_send)
        }
        view.findViewById<View>(R.id.signatureDivider).visibility =
            if (more) View.VISIBLE else View.INVISIBLE
    }

    /** The command's arguments as chips after its name (the head's first child). */
    private fun setChips(head: FlexboxLayout, command: ChatCommand, typing: CommandTyping?) {
        while (head.childCount > 1) head.removeViewAt(head.childCount - 1)
        command.params.forEachIndexed { i, param ->
            head.addView(chip(head, param, i, command, typing))
        }
    }

    private fun chip(
        head: FlexboxLayout,
        param: CommandParam,
        index: Int,
        command: ChatCommand,
        typing: CommandTyping?
    ): TextView {
        val context = head.context
        val dp = { v: Float -> TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, v, context.resources.displayMetrics).toInt() }
        val active = typing?.current == index
        val given = if (typing != null && !active && (typing.current == null || index < typing.current)) {
            if (param.rest) {
                typing.args.drop(index).takeIf { it.isNotEmpty() }?.joinToString(" ")
            } else {
                typing.args.getOrNull(index)
            }
        } else null
        val label = param.label(context)
        return TextView(context).apply {
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
            setPadding(dp(7f), dp(2f), dp(7f), dp(2f))
            isSingleLine = true
            ellipsize = TextUtils.TruncateAt.END
            maxWidth = dp(170f)
            layoutParams = FlexboxLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT,
                ViewGroup.LayoutParams.WRAP_CONTENT
            ).apply {
                marginStart = dp(6f)
                topMargin = dp(2f)
                bottomMargin = dp(2f)
            }
            when {
                active -> {
                    val color = accent()
                    background = GradientDrawable().apply {
                        cornerRadius = dp(6f).toFloat()
                        setColor(ColorUtils.setAlphaComponent(color, 0x24))
                        setStroke(dp(1f), color)
                    }
                    setTextColor(color)
                    text = label
                }
                given != null -> {
                    setBackgroundResource(R.drawable.bg_cmd_chip_required)
                    setTextColor(0xE6FFFFFF.toInt())
                    text = SpannableStringBuilder("$label: $given").apply {
                        setSpan(
                            ForegroundColorSpan(0xFF8A8A8A.toInt()),
                            0, label.length + 1, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE
                        )
                    }
                }
                param.required -> {
                    setBackgroundResource(R.drawable.bg_cmd_chip_required)
                    setTextColor(0xE6FFFFFF.toInt())
                    text = label
                }
                else -> {
                    setBackgroundResource(R.drawable.bg_cmd_chip_optional)
                    setTextColor(0xFF8A8A8A.toInt())
                    text = label
                }
            }
            contentDescription = "${command.name} $label"
        }
    }
}
