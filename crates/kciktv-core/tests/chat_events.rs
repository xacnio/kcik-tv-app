//! Decodes realtime pushes: `chat_events.json` was recorded from live chatrooms with
//! `examples/chat_capture.rs`; `chat_events_synthetic.json` covers the events that didn't
//! happen while recording (shapes from the Android models).

use kciktv_core::chat::events::{ChatEvent, ChatMode, short_event_name};
use kciktv_core::chat::ContentPart;
use kciktv_core::models::MessageKind;
use serde::Deserialize;

#[derive(Deserialize)]
struct Sample {
    event: String,
    data: String,
}

fn samples(json: &str) -> Vec<Sample> {
    serde_json::from_str(json).unwrap()
}

fn tag(e: &ChatEvent) -> &'static str {
    match e {
        ChatEvent::Message(_) => "Message",
        ChatEvent::MessageDeleted(_) => "MessageDeleted",
        ChatEvent::UserBanned(_) => "UserBanned",
        ChatEvent::UserUnbanned(_) => "UserUnbanned",
        ChatEvent::ChatroomClear(_) => "ChatroomClear",
        ChatEvent::PinnedMessageCreated(_) => "PinnedMessageCreated",
        ChatEvent::PinnedMessageDeleted => "PinnedMessageDeleted",
        ChatEvent::Subscription(_) => "Subscription",
        ChatEvent::GiftedSubscriptions(_) => "GiftedSubscriptions",
        ChatEvent::StreamerIsLive(_) => "StreamerIsLive",
        ChatEvent::StopStreamBroadcast(_) => "StopStreamBroadcast",
        ChatEvent::ChatroomUpdated(_) => "ChatroomUpdated",
        ChatEvent::ChatModeChanged(_) => "ChatModeChanged",
        ChatEvent::StreamHosted(_) => "StreamHosted",
        ChatEvent::LivestreamUpdated(_) => "LivestreamUpdated",
        ChatEvent::Unknown { .. } => "Unknown",
    }
}

/// What each event name must decode to.
fn expected(event: &str) -> &'static str {
    match short_event_name(event) {
        "ChatMessageEvent" => "Message",
        "MessageDeletedEvent" => "MessageDeleted",
        "UserBannedEvent" => "UserBanned",
        "UserUnbannedEvent" => "UserUnbanned",
        "ChatroomClearEvent" => "ChatroomClear",
        "PinnedMessageCreatedEvent" => "PinnedMessageCreated",
        "PinnedMessageDeletedEvent" => "PinnedMessageDeleted",
        "SubscriptionEvent" => "Subscription",
        "GiftedSubscriptionsEvent" => "GiftedSubscriptions",
        "StreamerIsLive" => "StreamerIsLive",
        "StopStreamBroadcast" => "StopStreamBroadcast",
        "ChatroomUpdatedEvent" => "ChatroomUpdated",
        "StreamHostedEvent" => "StreamHosted",
        "LivestreamUpdated" => "LivestreamUpdated",
        n if n.ends_with("ModeActivated") || n.ends_with("ModeDeactivated") => "ChatModeChanged",
        _ => "Unknown",
    }
}

#[test]
fn every_recorded_event_decodes_to_its_variant() {
    let all = samples(include_str!("fixtures/chat_events.json"));
    assert!(all.len() >= 10);
    for s in &all {
        let e = ChatEvent::parse(&s.event, &s.data);
        assert_eq!(tag(&e), expected(&s.event), "{}: {}", s.event, s.data);
    }
}

#[test]
fn every_synthetic_event_decodes_to_its_variant() {
    for s in samples(include_str!("fixtures/chat_events_synthetic.json")) {
        let e = ChatEvent::parse(&s.event, &s.data);
        assert_eq!(tag(&e), expected(&s.event), "{}: {}", s.event, s.data);
    }
}

fn first(event: &str) -> ChatEvent {
    let all = samples(include_str!("fixtures/chat_events.json"));
    let s = all.iter().find(|s| short_event_name(&s.event) == event).unwrap_or_else(|| panic!("no {event} sample"));
    ChatEvent::parse(&s.event, &s.data)
}

#[test]
fn recorded_chat_messages() {
    let all = samples(include_str!("fixtures/chat_events.json"));
    let msgs: Vec<_> = all
        .iter()
        .filter_map(|s| match ChatEvent::parse(&s.event, &s.data) {
            ChatEvent::Message(m) => Some(m),
            _ => None,
        })
        .collect();
    assert!(msgs.len() >= 4);
    for m in &msgs {
        assert!(m.chatroom_id.is_some() && m.created_at_ms().is_some(), "{m:?}");
        assert!(m.sender.as_ref().is_some_and(|s| s.id.is_some() && s.username.is_some()));
    }
    let with_emote = msgs.iter().find(|m| m.content.contains("[emote:")).expect("an emote message");
    assert!(with_emote.parts().iter().any(|p| matches!(p, ContentPart::Emote { url, .. } if url.starts_with("https://files.kick.com/emotes/"))));
    let reply = msgs.iter().find(|m| m.message_type == "reply").expect("a reply");
    assert_eq!(reply.kind(), MessageKind::Reply);
    let to = reply.reply().expect("reply metadata");
    assert!(to.message_id.is_some() && to.content.is_some());
    assert!(to.sender.as_ref().and_then(|s| s.username.as_deref()).is_some());
    assert!(msgs.iter().any(|m| m.sender.as_ref().is_some_and(|s| s.color().is_some())));
    let celebration = msgs.iter().find(|m| m.message_type == "celebration").expect("a celebration");
    assert_eq!(celebration.kind(), MessageKind::Celebration);
    let c = celebration.celebration().expect("celebration metadata");
    assert_eq!((c.celebration_type.as_deref(), c.total_months), (Some("subscription_renewed"), Some(2)));
}

#[test]
fn recorded_pins_subs_and_stream_updates() {
    let ChatEvent::PinnedMessageCreated(p) = first("PinnedMessageCreatedEvent") else { panic!() };
    assert_eq!(p.duration, Some(1200));
    assert!(p.pinned_by.is_some() && p.message.as_ref().is_some_and(|m| !m.content.is_empty()));
    assert!(matches!(first("PinnedMessageDeletedEvent"), ChatEvent::PinnedMessageDeleted));
    let ChatEvent::Subscription(s) = first("SubscriptionEvent") else { panic!() };
    assert!(!s.username.is_empty() && !s.is_resub());
    // On the public channel the update has no id or viewer count.
    let ChatEvent::LivestreamUpdated(u) = first("LivestreamUpdated") else { panic!() };
    let ls = u.livestream.unwrap();
    assert!(ls.session_title.is_some() && !ls.categories.is_empty() && ls.id.is_none());
}

#[test]
fn recorded_moderation_and_room_events() {
    let ChatEvent::MessageDeleted(d) = first("MessageDeletedEvent") else { panic!() };
    assert!(d.message_id().is_some() && !d.ai_moderated);

    let ChatEvent::UserBanned(b) = first("UserBannedEvent") else { panic!() };
    assert!(!b.permanent && b.duration.unwrap_or(0) > 0 && b.expires_at.is_some());
    assert_ne!(b.username(), "Unknown");

    let ChatEvent::ChatroomUpdated(u) = first("ChatroomUpdatedEvent") else { panic!() };
    assert!(u.slow_mode.is_some() && u.followers_mode.is_some());
    let mut room = kciktv_core::models::ChatroomInfo::default();
    assert!(u.apply_to(&mut room));
    assert_eq!(room.slow_mode, u.slow_mode.as_ref().map(|s| s.enabled));

    let ChatEvent::StreamHosted(h) = first("StreamHostedEvent") else { panic!() };
    assert!(h.host_username().is_some() && h.viewers() > 0);
}

#[test]
fn synthetic_details() {
    let all = samples(include_str!("fixtures/chat_events_synthetic.json"));
    let get = |name: &str| {
        let s = all.iter().find(|s| short_event_name(&s.event) == name).unwrap();
        ChatEvent::parse(&s.event, &s.data)
    };
    let ChatEvent::StreamerIsLive(l) = get("StreamerIsLive") else { panic!() };
    assert_eq!(l.livestream.as_ref().and_then(|l| l.channel_id()), Some(668));
    let ChatEvent::StopStreamBroadcast(s) = get("StopStreamBroadcast") else { panic!() };
    assert_eq!(s.livestream.as_ref().and_then(|l| l.channel_id()), Some(668));
    let ChatEvent::Subscription(s) = get("SubscriptionEvent") else { panic!() };
    assert!(s.is_resub() && s.months() == 3);
    let ChatEvent::GiftedSubscriptions(g) = get("GiftedSubscriptionsEvent") else { panic!() };
    assert_eq!((g.gifter(), g.gifted_usernames.len(), g.gifter_total()), ("gifter", 3, 10));
    let ChatEvent::PinnedMessageCreated(p) = get("PinnedMessageCreatedEvent") else { panic!() };
    assert_eq!(p.duration, Some(1200));
    assert_eq!(p.pinned_by.as_ref().and_then(|s| s.username.as_deref()), Some("mod"));
    assert_eq!(p.message.as_ref().unwrap().parts().len(), 2);
    let ChatEvent::ChatModeChanged(m) = get("SlowModeActivated") else { panic!() };
    assert_eq!((m.mode, m.enabled, m.message_interval), (ChatMode::Slow, true, Some(5)));
    let ChatEvent::ChatModeChanged(m) = get("FollowersModeDeactivated") else { panic!() };
    assert_eq!((m.mode, m.enabled), (ChatMode::Followers, false));
    let ChatEvent::LivestreamUpdated(u) = get("LivestreamUpdated") else { panic!() };
    let ls = u.livestream.unwrap();
    assert_eq!((ls.viewer_count, ls.categories[0].id), (Some(1000), 15));
}
