//! Names of Kick's realtime channels, per feature.

/// The chatroom: messages (`.v2`), chatroom meta events and rewards.
pub fn chat_channels(chatroom_id: i64) -> Vec<String> {
    vec![chat_v2_channel(chatroom_id), format!("chatrooms.{chatroom_id}"), format!("chatroom_{chatroom_id}")]
}

/// Only the chat messages of a chatroom (what low-battery mode drops and resubscribes).
pub fn chat_v2_channel(chatroom_id: i64) -> String {
    format!("chatrooms.{chatroom_id}.v2")
}

/// Channel events (live, host, subscriptions), dot and underscore spellings.
pub fn channel_event_channels(channel_id: i64) -> Vec<String> {
    vec![format!("channel.{channel_id}"), format!("channel_{channel_id}")]
}

pub fn prediction_channels(channel_id: i64) -> Vec<String> {
    vec![format!("predictions-channel-{channel_id}")]
}

/// Private: needs a login and a channel token.
pub fn private_chatroom_channel(chatroom_id: i64) -> String {
    format!("private-chatroom_{chatroom_id}")
}

/// Private, for the channel's moderators: the activity feed's events (follows, subs, goals…).
pub fn private_channel_channel(channel_id: i64) -> String {
    format!("private-channel_{channel_id}")
}

/// Private: the signed-in user's channel points.
pub fn channel_points_channel(user_id: i64) -> String {
    format!("private-channelpoints-{user_id}")
}

/// Private: the signed-in user's feed (`NotifyFollowersStreamHasStarted` when a followed channel goes live).
pub fn userfeed_channel(user_id: i64) -> String {
    format!("private-userfeed.{user_id}")
}

/// Private: LivestreamUpdated events.
pub fn private_livestream_channel(livestream_id: i64) -> String {
    format!("private-livestream.{livestream_id}")
}

/// The TV login flow's setup channel.
pub fn tv_setup_channel(uuid: &str) -> String {
    format!("tv-setup-{uuid}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_names_match_kick() {
        assert_eq!(chat_channels(42), ["chatrooms.42.v2", "chatrooms.42", "chatroom_42"]);
        assert_eq!(chat_v2_channel(7), "chatrooms.7.v2");
        assert_eq!(channel_event_channels(9), ["channel.9", "channel_9"]);
        assert_eq!(prediction_channels(9), ["predictions-channel-9"]);
        assert_eq!(private_chatroom_channel(42), "private-chatroom_42");
        assert_eq!(channel_points_channel(5), "private-channelpoints-5");
        assert_eq!(private_livestream_channel(77), "private-livestream.77");
        assert_eq!(userfeed_channel(1000004), "private-userfeed.1000004");
        assert_eq!(tv_setup_channel("ab-c"), "tv-setup-ab-c");
    }
}
