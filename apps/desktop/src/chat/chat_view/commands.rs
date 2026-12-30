//! Slash commands: suggestions while typing, and running them.

use super::{ChatPanel, Sheet};
use gpui::{Context, SharedString, Window};
use serde_json::json;

pub(super) struct Command {
    pub name: &'static str,
    pub params: &'static [Param],
    pub mod_only: bool,
}

/// What a command's argument holds: a user is completed from the chatters.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Kind {
    User,
    Number,
    Text,
}

/// One argument of a command, as the menu shows it.
#[derive(Debug)]
pub(super) struct Param {
    pub key: &'static str,
    pub required: bool,
    pub kind: Kind,
    /// Takes the rest of the line (a ban reason, a category's name).
    pub rest: bool,
}

const fn cmd(name: &'static str, params: &'static [Param], mod_only: bool) -> Command {
    Command {
        name,
        params,
        mod_only,
    }
}

const fn param(key: &'static str, required: bool, kind: Kind, rest: bool) -> Param {
    Param {
        key,
        required,
        kind,
        rest,
    }
}

const USER: Param = param("user", true, Kind::User, false);

impl Param {
    /// The argument's name, in the UI language.
    pub fn label(&self) -> SharedString {
        match self.key {
            "user" => tx!("chat_param_user", "user"),
            "seconds" => tx!("chat_param_seconds", "seconds"),
            "minutes" => tx!("chat_param_minutes", "minutes"),
            "reason" => tx!("chat_param_reason", "reason"),
            "category" => tx!("chat_param_category", "category"),
            other => other.into(),
        }
    }

    /// What goes in it, for `command`.
    pub fn help(&self, command: &str) -> SharedString {
        match (command, self.key) {
            (_, "user") => tx!("chat_param_user_help", "Who it's for"),
            ("slow", _) => tx!(
                "chat_param_slow_help",
                "Seconds between messages (default 5)"
            ),
            ("followers", _) => tx!(
                "chat_param_followers_help",
                "Minutes followed before chatting (default 0)"
            ),
            ("timeout", _) => tx!("chat_param_timeout_help", "How long, in minutes (default 5)"),
            (_, "reason") => tx!("chat_param_reason_help", "Why, shown to the user"),
            (_, "category") => tx!("chat_param_category_help", "The category to search for"),
            _ => SharedString::default(),
        }
    }
}

/// A command being given its arguments: the words so far and the argument being typed (`None` once all are in).
pub(super) struct Typing {
    pub command: &'static Command,
    pub args: Vec<String>,
    pub current: Option<usize>,
    /// The part of the current argument typed so far.
    pub partial: String,
}

/// `value` read as a known command with its arguments (after `/name `).
pub(super) fn typing(value: &str, can_moderate: bool) -> Option<Typing> {
    let rest = value.strip_prefix('/')?;
    let (name, args_text) = rest.split_once(' ')?;
    let name = name.to_lowercase();
    let command = COMMANDS
        .iter()
        .find(|c| c.name == name && (can_moderate || !c.mod_only))?;
    let args: Vec<String> = args_text.split_whitespace().map(str::to_string).collect();
    let open = !args_text.is_empty() && !args_text.ends_with(char::is_whitespace);
    let mut current = if open {
        args.len().saturating_sub(1)
    } else {
        args.len()
    };
    let partial = if open {
        args.last().cloned().unwrap_or_default()
    } else {
        String::new()
    };
    // A rest-of-line argument stays the one being typed.
    if let Some(i) = command.params.iter().position(|p| p.rest) {
        current = current.min(i);
    }
    let current = (current < command.params.len()).then_some(current);
    Some(Typing {
        command,
        args,
        current,
        partial,
    })
}

impl Command {
    /// What the command does, in the UI language.
    pub fn help(&self) -> SharedString {
        match self.name {
            "user" => tx!("chat_cmd_user", "Show a user's card"),
            "clear" => tx!("chat_cmd_clear", "Clear the chat"),
            "slow" => tx!("chat_cmd_slow", "Slow mode on"),
            "slowoff" => tx!("chat_cmd_slowoff", "Slow mode off"),
            "followers" => tx!("chat_cmd_followers", "Followers-only mode on"),
            "followersoff" => tx!("chat_cmd_followersoff", "Followers-only mode off"),
            "subscribers" => tx!("chat_cmd_subscribers", "Subscribers-only mode on"),
            "subscribersoff" => tx!("chat_cmd_subscribersoff", "Subscribers-only mode off"),
            "emoteonly" => tx!("chat_cmd_emoteonly", "Emotes-only mode on"),
            "emoteonlyoff" => tx!("chat_cmd_emoteonlyoff", "Emotes-only mode off"),
            "timeout" => tx!("chat_cmd_timeout", "Time a user out"),
            "ban" => tx!("chat_cmd_ban", "Ban a user"),
            "unban" => tx!("chat_cmd_unban", "Lift a ban or timeout"),
            "poll" => tx!("chat_cmd_poll", "Start a poll"),
            "prediction" => tx!("chat_cmd_prediction", "Start a prediction"),
            "category" => tx!("chat_cmd_category", "Change the stream category"),
            _ => SharedString::default(),
        }
    }
}

pub(super) const COMMANDS: &[Command] = &[
    cmd("user", &[USER], false),
    cmd("clear", &[], true),
    cmd(
        "slow",
        &[param("seconds", false, Kind::Number, false)],
        true,
    ),
    cmd("slowoff", &[], true),
    cmd(
        "followers",
        &[param("minutes", false, Kind::Number, false)],
        true,
    ),
    cmd("followersoff", &[], true),
    cmd("subscribers", &[], true),
    cmd("subscribersoff", &[], true),
    cmd("emoteonly", &[], true),
    cmd("emoteonlyoff", &[], true),
    cmd(
        "timeout",
        &[USER, param("minutes", false, Kind::Number, false)],
        true,
    ),
    cmd(
        "ban",
        &[USER, param("reason", false, Kind::Text, true)],
        true,
    ),
    cmd("unban", &[USER], true),
    cmd("poll", &[], true),
    cmd("prediction", &[], true),
    cmd(
        "category",
        &[param("category", false, Kind::Text, true)],
        true,
    ),
];

/// Commands starting with what's typed after `/`.
pub(super) fn suggestions(value: &str, can_moderate: bool) -> Vec<&'static Command> {
    let typed = value.trim_start_matches('/').to_lowercase();
    COMMANDS
        .iter()
        .filter(|c| (can_moderate || !c.mod_only) && c.name.starts_with(&typed))
        .collect()
}

/// The `@name` being typed at the end of `value`: where it starts, and the name so far.
pub(super) fn mention_prefix(value: &str) -> Option<(usize, String)> {
    let start = value.rfind(char::is_whitespace).map(|i| i + 1).unwrap_or(0);
    let word = &value[start..];
    let name = word.strip_prefix('@')?;
    (!name.is_empty()).then(|| (start, name.to_lowercase()))
}

/// Whether `text` names `name` without `@` as its own word, `_`s optional or spaces (`(?i)(?<![\w])part(_| )?part(?![\w])`).
pub(super) fn nick_in(text: &str, name: &str) -> bool {
    let parts: Vec<String> = name
        .split('_')
        .filter(|p| !p.is_empty())
        .map(str::to_lowercase)
        .collect();
    if parts.is_empty() {
        return false;
    }
    let text = text.to_lowercase();
    let word = |c: char| c.is_alphanumeric() || c == '_';
    'starts: for (i, _) in text.char_indices() {
        if text[..i].chars().next_back().is_some_and(word) {
            continue;
        }
        let mut rest = &text[i..];
        for (k, part) in parts.iter().enumerate() {
            if k > 0 {
                rest = rest.strip_prefix(['_', ' ']).unwrap_or(rest);
            }
            match rest.strip_prefix(part.as_str()) {
                Some(r) => rest = r,
                None => continue 'starts,
            }
        }
        if !rest.chars().next().is_some_and(word) {
            return true;
        }
    }
    false
}

fn user_arg(arg: Option<&str>) -> Option<String> {
    arg.map(|a| a.trim_start_matches('@').to_string())
        .filter(|a| !a.is_empty())
}

impl ChatPanel {
    pub(super) fn run_command(&mut self, text: &str, _window: &mut Window, cx: &mut Context<Self>) {
        let mut words = text.trim_start_matches('/').split_whitespace();
        let name = words.next().unwrap_or("").to_lowercase();
        let args: Vec<&str> = words.collect();
        let Some(command) = COMMANDS.iter().find(|c| c.name == name) else {
            self.flash(txf!("chat_cmd_unknown", "Unknown command /%s", name), true);
            return;
        };
        if command.mod_only && !self.can_moderate() {
            self.flash(
                txf!("chat_cmd_mod_only", "/%s is for moderators.", name),
                true,
            );
            return;
        }
        let Some(slug) = self.slug() else { return };
        let number = |i: usize| {
            args.get(i)
                .and_then(|a| a.trim_end_matches(['s', 'm']).parse::<i64>().ok())
        };
        match name.as_str() {
            "user" => match user_arg(args.first().copied()) {
                Some(user) => self.open_user(&user, &user.to_lowercase(), None, None, cx),
                None => self.flash(txf!("chat_cmd_usage", "Usage: %s", "/user <name>"), true),
            },
            "clear" => self.call(
                tx!("chat_cleared_ok", "Chat cleared"),
                async move { crate::system::rt::api().clear_chat(&slug).await },
                cx,
            ),
            "slow" => {
                let secs = number(0).unwrap_or(5).clamp(1, 300);
                self.set_modes(json!({ "slow_mode": true, "message_interval": secs }), cx);
            }
            "slowoff" => self.set_modes(json!({ "slow_mode": false }), cx),
            "followers" => {
                let minutes = number(0).unwrap_or(0).max(0);
                self.set_modes(
                    json!({ "followers_mode": true, "following_min_duration": minutes }),
                    cx,
                );
            }
            "followersoff" => self.set_modes(json!({ "followers_mode": false }), cx),
            "subscribers" => self.set_modes(json!({ "subscribers_mode": true }), cx),
            "subscribersoff" => self.set_modes(json!({ "subscribers_mode": false }), cx),
            "emoteonly" => self.set_modes(json!({ "emotes_mode": true }), cx),
            "emoteonlyoff" => self.set_modes(json!({ "emotes_mode": false }), cx),
            "timeout" => match user_arg(args.first().copied()) {
                Some(user) => self.timeout(&user, number(1).unwrap_or(5).max(1), cx),
                None => self.flash(
                    txf!("chat_cmd_usage", "Usage: %s", "/timeout <name> [minutes]"),
                    true,
                ),
            },
            "ban" => match user_arg(args.first().copied()) {
                Some(user) => {
                    let reason = args[1..].join(" ");
                    self.ban(&user, (!reason.is_empty()).then_some(reason), cx);
                }
                None => self.flash(
                    txf!("chat_cmd_usage", "Usage: %s", "/ban <name> [reason]"),
                    true,
                ),
            },
            "unban" => match user_arg(args.first().copied()) {
                Some(user) => self.unban(&user, cx),
                None => self.flash(txf!("chat_cmd_usage", "Usage: %s", "/unban <name>"), true),
            },
            "poll" => self.open_sheet(Sheet::CreatePoll, cx),
            "prediction" => self.open_sheet(Sheet::CreatePrediction, cx),
            "category" => {
                self.open_sheet(Sheet::Mod, cx);
                let query = args.join(" ");
                if !query.is_empty() {
                    let field = self.forms.category.clone();
                    self.set_input(&field, query.clone());
                    self.search_category_query(query, cx);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggests_and_completes() {
        assert_eq!(
            suggestions("/sl", true)
                .iter()
                .map(|c| c.name)
                .collect::<Vec<_>>(),
            vec!["slow", "slowoff"]
        );
        assert_eq!(suggestions("/", false).len(), 1);
        assert_eq!(mention_prefix("hi @Bo"), Some((3, "bo".into())));
        assert_eq!(mention_prefix("hi @"), None);
        assert_eq!(mention_prefix("hi bob"), None);
    }

    #[test]
    fn reads_the_argument_being_typed() {
        assert!(typing("/timeout", true).is_none());
        assert!(typing("/timeout bob", false).is_none());
        let t = typing("/timeout ", true).unwrap();
        assert_eq!((t.current, t.partial.as_str()), (Some(0), ""));
        let t = typing("/timeout bo", true).unwrap();
        assert_eq!((t.current, t.partial.as_str()), (Some(0), "bo"));
        let t = typing("/timeout bob ", true).unwrap();
        assert_eq!(t.current, Some(1));
        assert_eq!(typing("/timeout bob 5 ", true).unwrap().current, None);
        assert_eq!(typing("/ban bob being rude ", true).unwrap().current, Some(1));
        assert_eq!(typing("/user ", false).unwrap().current, Some(0));
    }

    #[test]
    fn finds_nick_without_at() {
        assert!(nick_in("hey Cool_Guy how are you", "cool_guy"));
        assert!(nick_in("hey cool guy!", "cool_guy"));
        assert!(nick_in("coolguy?", "cool_guy"));
        assert!(!nick_in("supercool_guy", "cool_guy"));
        assert!(!nick_in("cool_guys", "cool_guy"));
        assert!(nick_in("Bob", "bob"));
        assert!(!nick_in("bobby", "bob"));
    }
}
