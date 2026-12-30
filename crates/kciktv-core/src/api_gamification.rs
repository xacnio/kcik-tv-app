//! Kick's gamification and drops (web.kick.com `api/v1/gamification/*`, `api/v1/drops/*`) and
//! the viewer presence socket's token: level, streak, daily reward, collectibles, drop progress.

use crate::api::KickApi;
use crate::endpoints::Endpoint;
use crate::error::{Error, Result};
use crate::models::de;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// `{"data": …, "message": …}`, web.kick.com's envelope.
#[derive(Debug, Clone, Deserialize)]
#[serde(default, bound = "T: DeserializeOwned")]
struct Envelope<T> {
    #[serde(deserialize_with = "de::opt")]
    data: Option<T>,
}

impl<T> Default for Envelope<T> {
    fn default() -> Self {
        Envelope { data: None }
    }
}

/// `api/v1/gamification/user/level`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UserLevel {
    #[serde(deserialize_with = "de::opt")]
    pub badge: Option<LevelBadge>,
    #[serde(deserialize_with = "de::i64")]
    pub level: i64,
    #[serde(deserialize_with = "de::i64")]
    pub progress_xp: i64,
    #[serde(deserialize_with = "de::i64")]
    pub total_xp: i64,
    #[serde(deserialize_with = "de::i64")]
    pub user_id: i64,
    #[serde(deserialize_with = "de::i64")]
    pub xp_to_next_level: i64,
}

impl UserLevel {
    /// 0..=1 through the current level.
    pub fn progress(&self) -> f32 {
        let total = self.progress_xp + self.xp_to_next_level;
        if total > 0 { (self.progress_xp as f32 / total as f32).clamp(0., 1.) } else { 0. }
    }
    /// Kick gives 2 XP a minute watched.
    pub fn watched_minutes(&self) -> i64 {
        self.total_xp / 2
    }
    pub fn minutes_to_next_level(&self) -> i64 {
        self.xp_to_next_level / 2
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LevelBadge {
    #[serde(deserialize_with = "de::opt_string")]
    pub badge_type: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub image_url: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub name: Option<String>,
}

/// One of `api/v1/gamification/challenges` (the daily reward is the `daily` one).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DailyChallenge {
    #[serde(deserialize_with = "de::opt_string")]
    pub claimed_at: Option<String>,
    #[serde(deserialize_with = "de::opt")]
    pub condition: Option<ChallengeCondition>,
    #[serde(deserialize_with = "de::opt")]
    pub consolation: Option<ChallengeConsolation>,
    #[serde(deserialize_with = "de::vec")]
    pub drop_table: Vec<DropTableEntry>,
    #[serde(deserialize_with = "de::string")]
    pub id: String,
    /// "Daily Reward", "Weekly Reward", "Christmas Reward Case", …
    #[serde(deserialize_with = "de::string")]
    pub name: String,
    #[serde(deserialize_with = "de::string")]
    pub description: String,
    /// A seasonal case Kick puts forward.
    #[serde(deserialize_with = "de::bool")]
    pub featured: bool,
    #[serde(deserialize_with = "de::opt_string")]
    pub recurrence: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub status: Option<String>,
    #[serde(deserialize_with = "de::opt")]
    pub window: Option<ChallengeWindow>,
    #[serde(deserialize_with = "de::opt")]
    pub winner: Option<ChallengeWinner>,
}

impl DailyChallenge {
    pub fn is_claimed(&self) -> bool {
        self.winner.is_some()
    }
    /// Watched enough to claim.
    pub fn is_unlocked(&self) -> bool {
        self.condition.as_ref().is_some_and(|c| c.progress >= c.threshold)
    }
    /// (minutes watched, minutes needed).
    pub fn minutes(&self) -> (i64, i64) {
        self.condition.as_ref().map(|c| (c.progress.clamp(0, c.threshold.max(1)), c.threshold.max(1))).unwrap_or((0, 1))
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChallengeCondition {
    /// Minutes watched today.
    #[serde(deserialize_with = "de::i64")]
    pub progress: i64,
    #[serde(deserialize_with = "de::i64")]
    pub threshold: i64,
    #[serde(rename = "type", deserialize_with = "de::opt_string")]
    pub kind: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChallengeConsolation {
    #[serde(deserialize_with = "de::opt")]
    pub next_level_badge: Option<LevelBadge>,
    #[serde(deserialize_with = "de::i64")]
    pub watch_time_minutes: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DropTableEntry {
    #[serde(deserialize_with = "de::string")]
    pub rarity: String,
    /// Basis points ×100: 10 000 is 1 %.
    #[serde(deserialize_with = "de::i64")]
    pub weighting: i64,
}

impl DropTableEntry {
    /// The chance in % when the table's weights add up to a million (the daily reward's).
    pub fn percent(&self) -> f64 {
        self.weighting as f64 / 10_000.0
    }

    /// The chance in % among `total`, the table's weights added up (each case weighs on its own scale: the
    /// daily reward out of a million, the weekly one out of 100, a seasonal one out of 1000).
    pub fn percent_of(&self, total: i64) -> f64 {
        if total > 0 { self.weighting as f64 * 100.0 / total as f64 } else { self.percent() }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChallengeWindow {
    #[serde(deserialize_with = "de::opt_string")]
    pub ends_at: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub starts_at: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChallengeWinner {
    #[serde(deserialize_with = "de::opt_string")]
    pub card_url: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub id: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub rarity: Option<String>,
}

/// The answer to a claim: the card won and the roulette reel.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClaimedChallenge {
    #[serde(deserialize_with = "de::string")]
    pub challenge_id: String,
    #[serde(deserialize_with = "de::opt")]
    pub consolation: Option<ChallengeConsolation>,
    #[serde(deserialize_with = "de::opt")]
    pub winner: Option<ChallengeWinner>,
    /// The candidate cards the reel spins through before it lands on the winner.
    #[serde(deserialize_with = "de::vec")]
    pub roulette: Vec<RouletteItem>,
}

/// One card of a claim's roulette reel.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RouletteItem {
    #[serde(deserialize_with = "de::string")]
    pub id: String,
    #[serde(deserialize_with = "de::opt_string")]
    pub item_url: Option<String>,
}

/// `api/v1/gamification/collectibles`: every card, owned or not.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CollectibleCard {
    #[serde(deserialize_with = "de::opt_string")]
    pub card_url: Option<String>,
    #[serde(deserialize_with = "de::string")]
    pub id: String,
    #[serde(deserialize_with = "de::bool")]
    pub owned: bool,
    #[serde(deserialize_with = "de::opt_string")]
    pub rarity: Option<String>,
    #[serde(rename = "type", deserialize_with = "de::opt_string")]
    pub kind: Option<String>,
}

// Campaigns themselves: [`crate::api_discovery::DropCampaign`] / `KickApi::drop_campaigns`.

/// `api/v1/drops/progress`: the signed-in user's progress in one campaign.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DropCampaignProgress {
    #[serde(deserialize_with = "de::string")]
    pub id: String,
    /// `in progress`, `claimed` or `expired`.
    #[serde(deserialize_with = "de::opt_string")]
    pub status: Option<String>,
    /// Minutes watched toward the campaign.
    #[serde(deserialize_with = "de::opt_i64")]
    pub progress_units: Option<i64>,
    #[serde(deserialize_with = "de::vec")]
    pub rewards: Vec<DropRewardProgress>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DropRewardProgress {
    #[serde(deserialize_with = "de::string")]
    pub id: String,
    #[serde(deserialize_with = "de::opt_bool")]
    pub claimed: Option<bool>,
    /// 0..=1.
    #[serde(deserialize_with = "de::opt_f64")]
    pub progress: Option<f64>,
    #[serde(deserialize_with = "de::opt_i64")]
    pub required_units: Option<i64>,
}

/// The viewer socket's token endpoint and the static client token Kick's web player sends.
pub const VIEWER_TOKEN_URL: &str = "https://websockets.kick.com/viewer/v1/token";
const VIEWER_CLIENT_TOKEN: &str = "e1393935a959b4020a4491574f6490129f678acdaa92760471263db43487f823";

pub(crate) fn data<T: DeserializeOwned>(body: &str) -> Result<T> {
    serde_json::from_str::<Envelope<T>>(body)
        .map_err(|e| Error::Decode(e.to_string()))?
        .data
        .ok_or_else(|| Error::Decode("no data".into()))
}

impl KickApi {
    fn gamification_bearer(&self) -> Result<String> {
        self.token().map(|t| format!("Bearer {t}")).ok_or_else(|| Error::Config("not signed in".into()))
    }

    async fn web_data<T: DeserializeOwned>(&self, endpoint: Endpoint) -> Result<T> {
        let reply = self.http().send(endpoint.request()).await?;
        if !reply.is_success() {
            return Err(Error::Status { status: reply.status, body: reply.body });
        }
        data(&reply.body)
    }

    /// The signed-in user's level, XP and badge.
    pub async fn user_level(&self) -> Result<UserLevel> {
        let token = self.gamification_bearer()?;
        self.web_data(Endpoint::GetUserLevel { token }).await
    }

    /// Days in a row the daily reward was claimed.
    pub async fn user_streak(&self, user_id: i64) -> Result<i64> {
        let token = self.gamification_bearer()?;
        let v: serde_json::Value = self.web_data(Endpoint::GetUserStreak { user_id, token }).await?;
        Ok(v.get("length_days").and_then(|d| d.as_i64()).unwrap_or(0))
    }

    pub async fn challenges(&self) -> Result<Vec<DailyChallenge>> {
        let token = self.gamification_bearer()?;
        self.web_data(Endpoint::GetChallenges { token }).await
    }

    /// Claims an unlocked challenge; answers with the card won.
    pub async fn claim_challenge(&self, challenge_id: &str) -> Result<ClaimedChallenge> {
        let token = self.gamification_bearer()?;
        self.web_data(Endpoint::ClaimChallenge { challenge_id: challenge_id.to_string(), token }).await
    }

    pub async fn collectibles(&self) -> Result<Vec<CollectibleCard>> {
        let token = self.gamification_bearer()?;
        self.web_data(Endpoint::GetCollectibles { token }).await
    }

    pub async fn drop_progress(&self) -> Result<Vec<DropCampaignProgress>> {
        let token = self.gamification_bearer()?;
        self.web_data(Endpoint::GetDropProgress { token }).await
    }

    pub async fn claim_drop_reward(&self, campaign_id: &str, reward_id: &str) -> Result<()> {
        let token = self.gamification_bearer()?;
        let body = serde_json::json!({ "reward_id": reward_id, "campaign_id": campaign_id }).to_string();
        self.http().send(Endpoint::ClaimDropReward { token, body }.request()).await?.into_ok()
    }

    /// A token for the viewer presence socket, bound to the signed-in user (anonymous without
    /// a sign-in).
    pub async fn viewer_token(&self) -> Result<String> {
        let request_id = format!(
            "{}.{}",
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0),
            &uuid_like()[..6]
        );
        let req = Endpoint::GetViewerToken { url: VIEWER_TOKEN_URL.into() }
            .request()
            .auth(self.gamification_bearer().ok().as_deref())
            .header("Origin", "https://kick.com")
            .header("Referer", "https://kick.com/")
            .header("x-client-token", VIEWER_CLIENT_TOKEN)
            .header("x-request-id", request_id);
        let reply = self.http().send(req).await?;
        if !reply.is_success() {
            return Err(Error::Status { status: reply.status, body: reply.body });
        }
        let v: serde_json::Value = data(&reply.body)?;
        v.get("token")
            .and_then(|t| t.as_str())
            .filter(|t| !t.is_empty())
            .map(str::to_string)
            .ok_or_else(|| Error::Decode("no viewer token".into()))
    }
}

/// Six letters for the request id (as the web client's `Date.now() + "." + random`).
fn uuid_like() -> String {
    let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(7);
    let mut x = n as u64 ^ 0x9e37_79b9_7f4a_7c15;
    (0..6)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (b'a' + (x % 26) as u8) as char
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_level_challenges_and_drops() {
        let l: UserLevel =
            data(r#"{"data":{"badge":{"image_url":"u"},"level":"7","progress_xp":30,"total_xp":600,"user_id":1,"xp_to_next_level":90},"message":"ok"}"#)
                .unwrap();
        assert_eq!(l.level, 7);
        assert_eq!(l.watched_minutes(), 300);
        assert!((l.progress() - 0.25).abs() < 1e-6);

        let c: Vec<DailyChallenge> = data(
            r#"{"data":[{"id":"c1","recurrence":"daily","condition":{"progress":20,"threshold":30,"type":"watch"},"drop_table":[{"rarity":"rare","weighting":150000}],"winner":null,"window":{"ends_at":"2026-12-26T00:00:00Z"}}]}"#,
        )
        .unwrap();
        assert!(!c[0].is_claimed());
        assert!(!c[0].is_unlocked());
        assert_eq!(c[0].minutes(), (20, 30));
        assert_eq!(c[0].drop_table[0].percent(), 15.0);

        let p: Vec<DropCampaignProgress> =
            data(r#"{"data":[{"id":"x","status":"in progress","progress_units":12,"rewards":[{"id":"r","claimed":false,"progress":0.4,"required_units":30}]}]}"#)
                .unwrap();
        assert_eq!(p[0].rewards[0].progress, Some(0.4));
        assert_eq!(uuid_like().len(), 6);
    }
}
