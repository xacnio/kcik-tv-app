//! kick.com `emotes/{slug}`: a list of categories (the channel's own, followed channels' when
//! signed in, `Global`, `Emojis`, ...), each with its emotes.

use super::common::FlexId;
use super::de;
use serde::{Deserialize, Serialize};

pub fn emote_url(id: i64) -> String {
    format!("https://files.kick.com/emotes/{id}/fullsize")
}

/// A channel category is the channel object itself (numeric `id`, `slug`, `user`); others have a string `id`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EmoteCategory {
    #[serde(deserialize_with = "de::opt")]
    pub id: Option<FlexId>,
    #[serde(deserialize_with = "de::opt_string")]
    pub slug: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub name: Option<String>,
    #[serde(deserialize_with = "de::vec")]
    pub emotes: Vec<Emote>,
    #[serde(deserialize_with = "de::opt")]
    pub user: Option<EmoteUser>,
}

impl EmoteCategory {
    pub fn is_channel_emotes(&self) -> bool {
        self.slug.is_some()
    }
    pub fn is_global(&self) -> bool {
        self.name.as_deref() == Some("Global")
    }
    pub fn is_emoji(&self) -> bool {
        self.name.as_deref() == Some("Emojis")
    }
    /// Prefix, not exact: Kick ships variants of "Collectibles".
    pub fn is_collectibles(&self) -> bool {
        self.name.as_deref().and_then(|n| n.get(..12)).is_some_and(|p| p.eq_ignore_ascii_case("collectibles"))
    }
    /// The owner's name for a channel category, else the category name.
    pub fn display_name(&self) -> &str {
        if let Some(slug) = &self.slug {
            return self.user.as_ref().and_then(|u| u.username.as_deref()).unwrap_or(slug);
        }
        self.name.as_deref().unwrap_or("Unknown")
    }
    pub fn profile_pic(&self) -> Option<&str> {
        self.user.as_ref().and_then(|u| u.profile_pic.as_deref())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Emote {
    #[serde(deserialize_with = "de::i64")]
    pub id: i64,
    #[serde(deserialize_with = "de::opt_i64")]
    pub channel_id: Option<i64>,
    #[serde(deserialize_with = "de::string")]
    pub name: String,
    #[serde(deserialize_with = "de::bool")]
    pub subscribers_only: bool,
}

impl Emote {
    pub fn image_url(&self) -> String {
        emote_url(self.id)
    }
    /// How the emote is written in a chat message.
    pub fn tag(&self) -> String {
        format!("[emote:{}:{}]", self.id, self.name)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EmoteUser {
    #[serde(deserialize_with = "de::opt_i64")]
    pub id: Option<i64>,
    #[serde(deserialize_with = "de::opt_string")]
    pub username: Option<String>,
    #[serde(alias = "profile_picture", alias = "profilepic", deserialize_with = "de::opt_string")]
    pub profile_pic: Option<String>,
}
