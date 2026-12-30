//! The signed-in user's daily reward streak with its recharges, and profile themes (Kick calls them skins):
//! web.kick.com `api/v1/gamification/streak*` and `api/v1/user/profile/skin*`, as Kick's own web app reads them.
//! An extra `impl KickApi` next to [`crate::api`].

use crate::api::KickApi;
use crate::endpoints::Endpoint;
use crate::error::{Error, Result};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// One day of the streak: `claimed`, `recharged`, `pending` (today, to claim), `future` or `missing`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StreakCell {
    pub status: String,
    pub streak_number: i64,
}

/// The days missed, as streak numbers (both ends counted).
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StreakGap {
    pub start: i64,
    pub end: i64,
}

/// Recharges: how many the user has, the days they'd fill, and why one can't be used (`no_gap`; none when it can).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StreakRecharge {
    pub balance: i64,
    pub gap: Option<StreakGap>,
    pub unavailable_reason: Option<String>,
    pub top_percentage_after_recharge: Option<f64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StreakWindow {
    pub cells: Vec<StreakCell>,
    pub previous_cells: Vec<StreakCell>,
    pub start: i64,
    pub end: i64,
}

/// `api/v1/gamification/streak?window_size=N`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StreakDetails {
    pub current_streak: i64,
    pub recharge: StreakRecharge,
    pub window: StreakWindow,
}

impl StreakDetails {
    /// A recharge can be used: there is a gap to fill and one to fill it with (Kick's `canRecharge`).
    pub fn can_recharge(&self) -> bool {
        self.recharge.unavailable_reason.is_none() && self.recharge.balance > 0
    }

    /// Days a recharge would fill.
    pub fn missed_days(&self) -> Option<i64> {
        self.recharge.gap.map(|g| g.end - g.start + 1)
    }

    /// The streak is about to break: the day before today was missed (Kick's `isStreakBreaking`).
    pub fn is_breaking(&self) -> bool {
        let all: Vec<&StreakCell> = self.window.previous_cells.iter().chain(self.window.cells.iter()).collect();
        match all.iter().position(|c| c.status == "pending") {
            Some(i) if i > 0 => all[i - 1].status == "missing",
            _ => false,
        }
    }

    /// The window's cells, the empty days after them filled in as `future`, `size` in all (as Kick shows them).
    pub fn cells(&self, size: usize) -> Vec<StreakCell> {
        let mut cells = self.window.cells.clone();
        let last = cells.last().map(|c| c.streak_number).unwrap_or(self.current_streak);
        for k in 0..size.saturating_sub(cells.len()) {
            cells.push(StreakCell { status: "future".into(), streak_number: last + k as i64 + 1 });
        }
        cells
    }
}

/// A profile theme: a short looping video put behind the user's profile card.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProfileSkin {
    pub id: String,
    /// Without its extension: `.webm` (VP9) or `.mov` (HEVC, for Safari) after it.
    pub animation_url: String,
}

impl ProfileSkin {
    pub fn webm(&self) -> String {
        format!("{}.webm", self.animation_url)
    }
}

/// `api/v1/user/profile/skins`: the themes the user owns and the one worn (none: no theme).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MyProfileSkins {
    pub equipped_skin_id: Option<String>,
    pub skins: Vec<ProfileSkin>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct UserSkin {
    skin: Option<ProfileSkin>,
}

impl KickApi {
    async fn profile_data<T: DeserializeOwned>(&self, endpoint: Endpoint) -> Result<T> {
        let reply = self.http().send(endpoint.request()).await?;
        if !reply.is_success() {
            return Err(Error::Status { status: reply.status, body: reply.body });
        }
        crate::api_gamification::data(&reply.body)
    }

    /// The signed-in user's streak, `window_size` days of it.
    pub async fn self_streak(&self, window_size: i32) -> Result<StreakDetails> {
        let token = self.require_bearer()?;
        self.profile_data(Endpoint::GetSelfStreak { window_size, token }).await
    }

    /// Uses a recharge to fill the days missed.
    pub async fn recharge_streak(&self) -> Result<()> {
        let token = self.require_bearer()?;
        let reply = self.http().send(Endpoint::RechargeStreak { token }.request()).await?;
        if !reply.is_success() {
            return Err(Error::Status { status: reply.status, body: reply.body });
        }
        Ok(())
    }

    pub async fn my_profile_skins(&self) -> Result<MyProfileSkins> {
        let token = self.require_bearer()?;
        self.profile_data(Endpoint::GetMyProfileSkins { token }).await
    }

    /// The theme a user wears, if any.
    pub async fn user_profile_skin(&self, user_id: i64) -> Result<Option<ProfileSkin>> {
        let token = self.bearer();
        let skin: UserSkin = self.profile_data(Endpoint::GetUserProfileSkin { user_id, token }).await?;
        Ok(skin.skin.filter(|s| !s.animation_url.is_empty()))
    }

    /// Wears a theme (none: takes it off).
    pub async fn set_profile_skin(&self, skin_id: Option<&str>) -> Result<()> {
        let token = self.require_bearer()?;
        let body = serde_json::json!({ "skin_id": skin_id }).to_string();
        let reply = self.http().send(Endpoint::SetMyProfileSkin { body, token }.request()).await?;
        if !reply.is_success() {
            return Err(Error::Status { status: reply.status, body: reply.body });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streak_and_skins_decode() {
        let body = r#"{"data":{"current_streak":178,"recharge":{"balance":1,"gap":null,"unavailable_reason":"no_gap"},"window":{"cells":[{"status":"claimed","streak_number":176},{"status":"claimed","streak_number":177},{"status":"claimed","streak_number":178},{"status":"pending","streak_number":179}],"end":182,"previous_cells":[],"start":176}},"message":"success"}"#;
        let s: StreakDetails = crate::api_gamification::data(body).unwrap();
        assert_eq!(s.current_streak, 178);
        assert!(!s.can_recharge());
        assert!(!s.is_breaking());
        let cells = s.cells(7);
        assert_eq!(cells.len(), 7);
        assert_eq!((cells[6].streak_number, cells[6].status.as_str()), (182, "future"));

        let gap = r#"{"data":{"current_streak":5,"recharge":{"balance":2,"gap":{"start":6,"end":7},"unavailable_reason":null},"window":{"cells":[{"status":"claimed","streak_number":5},{"status":"missing","streak_number":6},{"status":"missing","streak_number":7},{"status":"pending","streak_number":8}],"previous_cells":[]}}}"#;
        let s: StreakDetails = crate::api_gamification::data(gap).unwrap();
        assert!(s.can_recharge());
        assert_eq!(s.missed_days(), Some(2));
        assert!(s.is_breaking());

        let mine = r#"{"data":{"equipped_skin_id":"01a2","skins":[{"animation_url":"https://static.kick.com/gamification/skins/teal-mint/skin","id":"01a2"}]},"message":"success"}"#;
        let m: MyProfileSkins = crate::api_gamification::data(mine).unwrap();
        assert_eq!(m.equipped_skin_id.as_deref(), Some("01a2"));
        assert_eq!(m.skins[0].webm(), "https://static.kick.com/gamification/skins/teal-mint/skin.webm");
        let none: UserSkin = crate::api_gamification::data(r#"{"data":{"skin":null}}"#).unwrap();
        assert!(none.skin.is_none());
    }
}
