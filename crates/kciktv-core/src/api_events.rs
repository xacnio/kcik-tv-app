//! Kick's rewards inventory (web.kick.com `api/v2/rewards`) and its events (`api/v1/events/*`).

use crate::api::KickApi;
use crate::api_gamification::data;
use crate::endpoints::Endpoint;
use crate::error::{Error, Result};
use crate::models::de;
use serde::{Deserialize, Serialize};

/// One thing the signed-in user owns: an emote, a badge, KICKs, a code, a skin, a streak recharge.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct InventoryReward {
    #[serde(deserialize_with = "de::string")]
    pub id: String,
    #[serde(deserialize_with = "de::string")]
    pub reward_id: String,
    #[serde(deserialize_with = "de::string")]
    pub display_label: String,
    /// `common` … `mythic`.
    #[serde(deserialize_with = "de::string")]
    pub rarity: String,
    /// `drops`, `gamification_reward_chest`, `daily_rewards`, `seasonal_rewards` or `manual`.
    #[serde(deserialize_with = "de::string")]
    pub source: String,
    /// The campaign or case it came from.
    #[serde(deserialize_with = "de::string")]
    pub source_label: String,
    #[serde(deserialize_with = "de::opt_string")]
    pub thumbnail_url: Option<String>,
    /// `badge`, `emote`, `kicks`, `redeemable_code`, `skin` or `streak_recharge`.
    #[serde(rename = "type", deserialize_with = "de::string")]
    pub kind: String,
    #[serde(deserialize_with = "de::opt_string")]
    pub obtained_at: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Rewards {
    #[serde(deserialize_with = "de::vec")]
    rewards: Vec<InventoryReward>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EventAssets {
    #[serde(deserialize_with = "de::opt_string")]
    pub background: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub banner: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub promo_banner: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub promo_poster: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub thumbnail: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EventCategory {
    #[serde(deserialize_with = "de::i64")]
    pub id: i64,
    #[serde(deserialize_with = "de::string")]
    pub name: String,
    #[serde(deserialize_with = "de::string")]
    pub slug: String,
    #[serde(deserialize_with = "de::opt_string")]
    pub image_url: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EventChannel {
    #[serde(deserialize_with = "de::i64")]
    pub id: i64,
    #[serde(deserialize_with = "de::string")]
    pub slug: String,
    #[serde(deserialize_with = "de::bool")]
    pub verified: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EventUser {
    #[serde(deserialize_with = "de::i64")]
    pub id: i64,
    #[serde(deserialize_with = "de::string")]
    pub username: String,
    #[serde(deserialize_with = "de::opt_string")]
    pub profile_picture_url: Option<String>,
}

/// The organiser or a participant.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EventMember {
    #[serde(deserialize_with = "de::opt")]
    pub channel: Option<EventChannel>,
    #[serde(deserialize_with = "de::opt")]
    pub user: Option<EventUser>,
    /// `organiser` or `participant`.
    #[serde(deserialize_with = "de::string")]
    pub role: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EventThumbnail {
    #[serde(deserialize_with = "de::opt_string")]
    pub src: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EventLivestream {
    #[serde(deserialize_with = "de::string")]
    pub id: String,
    #[serde(deserialize_with = "de::string")]
    pub title: String,
    #[serde(deserialize_with = "de::i64")]
    pub view_count: i64,
    #[serde(deserialize_with = "de::opt")]
    pub thumbnail: Option<EventThumbnail>,
    #[serde(deserialize_with = "de::opt_string")]
    pub language: Option<String>,
    #[serde(deserialize_with = "de::bool")]
    pub is_mature: bool,
}

/// One of the event's streams live now.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EventStream {
    #[serde(deserialize_with = "de::opt")]
    pub channel: Option<EventChannel>,
    #[serde(deserialize_with = "de::opt")]
    pub user: Option<EventUser>,
    #[serde(deserialize_with = "de::opt")]
    pub livestream: Option<EventLivestream>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EventPalette {
    #[serde(deserialize_with = "de::opt_string")]
    pub accent_promo_poster: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct KickEvent {
    #[serde(deserialize_with = "de::string")]
    pub id: String,
    #[serde(deserialize_with = "de::string")]
    pub slug: String,
    #[serde(deserialize_with = "de::string")]
    pub title: String,
    #[serde(deserialize_with = "de::string")]
    pub description: String,
    /// `pre` (upcoming), `live` or `post` (over).
    #[serde(deserialize_with = "de::string")]
    pub phase: String,
    #[serde(deserialize_with = "de::opt_string")]
    pub start_time: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub end_time: Option<String>,
    #[serde(deserialize_with = "de::i64")]
    pub view_count: i64,
    #[serde(deserialize_with = "de::i64")]
    pub num_livestreams: i64,
    #[serde(deserialize_with = "de::i64")]
    pub total_participants: i64,
    #[serde(deserialize_with = "de::bool")]
    pub is_single_channel: bool,
    #[serde(deserialize_with = "de::opt")]
    pub assets: Option<EventAssets>,
    #[serde(deserialize_with = "de::opt")]
    pub category: Option<EventCategory>,
    #[serde(deserialize_with = "de::opt")]
    pub organiser: Option<EventMember>,
    #[serde(deserialize_with = "de::opt")]
    pub palette: Option<EventPalette>,
    #[serde(deserialize_with = "de::vec")]
    pub streams: Vec<EventStream>,
    #[serde(deserialize_with = "de::strings")]
    pub languages: Vec<String>,
}

impl KickEvent {
    pub fn is_live(&self) -> bool {
        self.phase == "live"
    }
    pub fn is_upcoming(&self) -> bool {
        self.phase == "pre"
    }
}

/// One page of `api/v1/events/browse`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EventsPage {
    #[serde(deserialize_with = "de::vec")]
    pub events: Vec<KickEvent>,
    #[serde(deserialize_with = "de::opt_string")]
    pub next_cursor: Option<String>,
}

/// `live`, `upcoming` or `past`; or `featured`, the events Kick puts at the top of its page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventStatus {
    Featured,
    Live,
    Upcoming,
    Past,
}

impl EventStatus {
    fn query(self) -> &'static str {
        match self {
            EventStatus::Featured => "featured",
            EventStatus::Live => "live",
            EventStatus::Upcoming => "upcoming",
            EventStatus::Past => "past",
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Participants {
    #[serde(deserialize_with = "de::vec")]
    participants: Vec<EventMember>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EventClipChannel {
    #[serde(deserialize_with = "de::string")]
    pub slug: String,
    #[serde(deserialize_with = "de::string")]
    pub username: String,
    #[serde(deserialize_with = "de::opt_string")]
    pub profile_picture: Option<String>,
    #[serde(deserialize_with = "de::bool")]
    pub is_verified: bool,
}

/// A clip made during an event (`api/v1/events/clips`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EventClip {
    #[serde(deserialize_with = "de::string")]
    pub id: String,
    #[serde(deserialize_with = "de::string")]
    pub title: String,
    #[serde(deserialize_with = "de::i64")]
    pub duration: i64,
    #[serde(deserialize_with = "de::i64")]
    pub views_count: i64,
    #[serde(deserialize_with = "de::opt_string")]
    pub thumbnail_url: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub playback_url: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub created_at: Option<String>,
    #[serde(deserialize_with = "de::string")]
    pub event_slug: String,
    #[serde(deserialize_with = "de::string")]
    pub event_title: String,
    #[serde(deserialize_with = "de::opt")]
    pub channel: Option<EventClipChannel>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Clips {
    #[serde(deserialize_with = "de::vec")]
    clips: Vec<EventClip>,
}

impl KickApi {
    async fn envelope<T: serde::de::DeserializeOwned>(&self, endpoint: Endpoint) -> Result<T> {
        let reply = self.http().send(endpoint.request()).await?;
        if !reply.is_success() {
            return Err(Error::Status { status: reply.status, body: reply.body });
        }
        data(&reply.body)
    }

    /// Everything the signed-in user owns.
    pub async fn reward_inventory(&self) -> Result<Vec<InventoryReward>> {
        let token = self.require_bearer()?;
        Ok(self.envelope::<Rewards>(Endpoint::GetRewardInventory { token }).await?.rewards)
    }

    /// One page of events, in Kick's recommended order, titles in `language`.
    pub async fn events(&self, status: EventStatus, cursor: Option<String>, language: &str) -> Result<EventsPage> {
        let endpoint = Endpoint::GetEventsBrowse { status: status.query().into(), cursor, language: language.into(), token: self.bearer() };
        self.envelope(endpoint).await
    }

    pub async fn event(&self, event_id: &str) -> Result<KickEvent> {
        self.envelope(Endpoint::GetEvent { event_id: event_id.into(), token: self.bearer() }).await
    }

    pub async fn event_participants(&self, event_id: &str) -> Result<Vec<EventMember>> {
        Ok(self.envelope::<Participants>(Endpoint::GetEventParticipants { event_id: event_id.into() }).await?.participants)
    }

    /// Whether the signed-in user asked to be reminded of the event.
    pub async fn event_reminder(&self, event_id: &str) -> Result<bool> {
        let token = self.require_bearer()?;
        let v: serde_json::Value = self.envelope(Endpoint::GetEventFollower { event_id: event_id.into(), token }).await?;
        Ok(v.get("is_follower").and_then(|f| f.as_bool()).unwrap_or(false))
    }

    pub async fn set_event_reminder(&self, event_id: &str, on: bool) -> Result<()> {
        let token = self.require_bearer()?;
        self.http().send(Endpoint::FollowEvent { event_id: event_id.into(), follow: on, token }.request()).await?.into_ok()
    }

    /// The most watched event clips of the `day`, `week` or `month`.
    pub async fn event_clips(&self, time_range: &str) -> Result<Vec<EventClip>> {
        Ok(self.envelope::<Clips>(Endpoint::GetEventClips { time_range: time_range.into() }).await?.clips)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inventory_decodes() {
        let body = r#"{"data":{"rewards":[{"display_label":"Power Surge","id":"a","obtained_at":"2026-10-16T15:40:00Z","rarity":"rare","reward_id":"b","source":"drops","source_label":"Street Fighter","thumbnail_url":"https://x/y.webp","type":"emote"}]},"message":"success"}"#;
        let r: Rewards = data(body).unwrap();
        assert_eq!(r.rewards.len(), 1);
        assert_eq!(r.rewards[0].kind, "emote");
        assert_eq!(r.rewards[0].source_label, "Street Fighter");
    }

    #[test]
    fn events_decode() {
        let body = r#"{"data":{"events":[{"id":"e","slug":"s","title":"T","phase":"live","num_livestreams":2,"assets":{"banner":"b"},
            "organiser":{"channel":{"id":1,"slug":"o","verified":true},"user":{"id":2,"username":"O"},"role":"organiser"},
            "streams":[{"channel":{"id":3,"slug":"c"},"livestream":{"id":"l","title":"t","view_count":5,"thumbnail":{"src":"u"}}}]}],
            "next_cursor":"n"},"message":"success"}"#;
        let p: EventsPage = data(body).unwrap();
        assert_eq!(p.next_cursor.as_deref(), Some("n"));
        let e = &p.events[0];
        assert!(e.is_live());
        assert_eq!(e.organiser.as_ref().unwrap().user.as_ref().unwrap().username, "O");
        assert_eq!(e.streams[0].livestream.as_ref().unwrap().view_count, 5);
    }
}
