package dev.xacnio.kciktv.shared.data.model

import android.content.Context
import dev.xacnio.kciktv.R

/** A command argument; the suggestions menu fills required ones and outlines optional ones. */
data class CommandParam(
    val key: String,
    val required: Boolean,
    val kind: Kind = Kind.TEXT,
    /** Takes the rest of the line (a ban reason). */
    val rest: Boolean = false
) {
    enum class Kind { USER, NUMBER, TEXT }

    fun label(context: Context): String = context.getString(
        when (key) {
            "user" -> R.string.chat_param_user
            "seconds" -> R.string.chat_param_seconds
            "minutes" -> R.string.chat_param_minutes
            "reason" -> R.string.chat_param_reason
            else -> R.string.chat_param_category
        }
    )

    /** What goes in it, for [command]. */
    fun help(context: Context, command: String): String = context.getString(
        when {
            key == "user" -> R.string.chat_param_user_help
            command == "slow" -> R.string.chat_param_slow_help
            command == "followers" -> R.string.chat_param_followers_help
            command == "timeout" -> R.string.chat_param_timeout_help
            key == "reason" -> R.string.chat_param_reason_help
            else -> R.string.chat_param_category_help
        }
    )
}

data class ChatCommand(
    val name: String, // without the leading /
    val description: String, // English; see [describe]
    val requiresArg: Boolean = false,
    val argHint: String? = null,
    val params: List<CommandParam> = emptyList(),
    val modOnly: Boolean = true
) {
    /** What the command does, in the app's language. */
    fun describe(context: Context): String {
        val res = when (name) {
            "user" -> R.string.chat_cmd_user
            "clear" -> R.string.chat_cmd_clear
            "slow" -> R.string.chat_cmd_slow
            "slowoff" -> R.string.chat_cmd_slowoff
            "followers" -> R.string.chat_cmd_followers
            "followersoff" -> R.string.chat_cmd_followersoff
            "subscribers" -> R.string.chat_cmd_subscribers
            "subscribersoff" -> R.string.chat_cmd_subscribersoff
            "emoteonly" -> R.string.chat_cmd_emoteonly
            "emoteonlyoff" -> R.string.chat_cmd_emoteonlyoff
            "timeout" -> R.string.chat_cmd_timeout
            "ban" -> R.string.chat_cmd_ban
            "unban" -> R.string.chat_cmd_unban
            "poll" -> R.string.chat_cmd_poll
            "prediction" -> R.string.chat_cmd_prediction
            "category" -> R.string.chat_cmd_category
            else -> return description
        }
        return context.getString(res)
    }
}

/** [current] is the index of the argument being typed, null once all are in; [partial] is its text so far. */
data class CommandTyping(
    val command: ChatCommand,
    val args: List<String>,
    val current: Int?,
    val partial: String
)

object ChatCommands {
    private val USER = CommandParam("user", true, CommandParam.Kind.USER)

    val MODERATOR_COMMANDS = listOf(
        ChatCommand("clear", "Clear the chat", false),
        ChatCommand("slow", "Enable slow mode", true, "seconds",
            listOf(CommandParam("seconds", false, CommandParam.Kind.NUMBER))),
        ChatCommand("slowoff", "Disable slow mode", false),
        ChatCommand("subscribers", "Enable subscribers-only mode", false),
        ChatCommand("subscribersoff", "Disable subscribers-only mode", false),
        ChatCommand("followers", "Enable followers-only mode", true, "minutes (0 = any)",
            listOf(CommandParam("minutes", false, CommandParam.Kind.NUMBER))),
        ChatCommand("followersoff", "Disable followers-only mode", false),
        ChatCommand("emoteonly", "Enable emote-only mode", false),
        ChatCommand("emoteonlyoff", "Disable emote-only mode", false),
        ChatCommand("poll", "Create a poll", false),
        ChatCommand("prediction", "Create or manage prediction", false),
        ChatCommand("ban", "Permanently ban a user", true, "username [reason]",
            listOf(USER, CommandParam("reason", false, CommandParam.Kind.TEXT, rest = true))),
        ChatCommand("unban", "Unban a user", true, "username", listOf(USER)),
        ChatCommand("timeout", "Temporary timeout a user", true, "username [minutes]",
            listOf(USER, CommandParam("minutes", false, CommandParam.Kind.NUMBER))),
        ChatCommand("category", "Change stream category", false)
    )

    val USER_COMMANDS = listOf(
        ChatCommand("user", "Show user actions", true, "username", listOf(USER), modOnly = false),
    )

    fun getCommandsForUser(isModerator: Boolean): List<ChatCommand> {
        return if (isModerator) {
            MODERATOR_COMMANDS + USER_COMMANDS
        } else {
            USER_COMMANDS
        }
    }

    fun findMatchingCommands(input: String, isModerator: Boolean): List<ChatCommand> {
        if (!input.startsWith("/")) return emptyList()

        val query = input.drop(1).lowercase()
        val commands = getCommandsForUser(isModerator)

        return if (query.isEmpty()) {
            commands
        } else {
            commands.filter { it.name.startsWith(query) }
        }
    }

    /** [input] read as a known command with its arguments (after `/name `). */
    fun typing(input: String, isModerator: Boolean): CommandTyping? {
        if (!input.startsWith("/")) return null
        val space = input.indexOfFirst { it.isWhitespace() }
        if (space < 0) return null
        val name = input.substring(1, space).lowercase()
        val command = getCommandsForUser(isModerator).firstOrNull { it.name == name } ?: return null
        val argsText = input.substring(space + 1)
        val args = argsText.split(Regex("\\s+")).filter { it.isNotEmpty() }
        val open = argsText.isNotEmpty() && !argsText.last().isWhitespace()
        var current = if (open) (args.size - 1).coerceAtLeast(0) else args.size
        val partial = if (open) args.lastOrNull().orEmpty() else ""
        // A rest-of-line argument stays the one being typed.
        val restAt = command.params.indexOfFirst { it.rest }
        if (restAt >= 0) current = minOf(current, restAt)
        return CommandTyping(
            command = command,
            args = args,
            current = current.takeIf { it < command.params.size },
            partial = partial
        )
    }
}
