//! Small shapes many responses share: images, categories, pagination.

use super::de;
use serde::{Deserialize, Serialize};

/// An image as Kick sends it: `url` on banners, `src`/`srcset` on thumbnails (`srcSet` in the web video list).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ImageInfo {
    #[serde(deserialize_with = "de::opt_string")]
    pub url: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub src: Option<String>,
    #[serde(alias = "srcSet", alias = "responsive", deserialize_with = "de::opt_string")]
    pub srcset: Option<String>,
}

impl ImageInfo {
    /// The last `srcset` entry, else `src`, else `url` (see [`crate::format::best_image_url`]).
    pub fn best(&self) -> Option<String> {
        crate::format::best_image_url(self.src.as_deref().or(self.url.as_deref()), self.srcset.as_deref())
    }

    /// The widest `srcset` entry by `w` descriptor (the live list runs 1080p down to 160p), else [`Self::best`].
    pub fn largest(&self) -> Option<String> {
        self.srcset
            .as_deref()
            .into_iter()
            .flat_map(|set| set.split(','))
            .filter_map(|entry| {
                let mut parts = entry.split_whitespace();
                let url = parts.next()?;
                let width = parts.next().and_then(|w| w.strip_suffix('w')).and_then(|w| w.parse::<u32>().ok()).unwrap_or(0);
                Some((width, url))
            })
            .max_by_key(|(width, _)| *width)
            .filter(|(width, _)| *width > 0)
            .map(|(_, url)| url.to_string())
            .or_else(|| self.best())
    }
}

#[cfg(test)]
mod tests {
    use super::ImageInfo;

    #[test]
    fn largest_picks_the_widest_entry() {
        let info = ImageInfo {
            url: None,
            src: Some("a?height=720".into()),
            srcset: Some("a?height=1080 1920w, a?height=720 1280w, a?height=160 284w".into()),
        };
        assert_eq!(info.largest().as_deref(), Some("a?height=1080"));
        let plain = ImageInfo { url: None, src: Some("b".into()), srcset: None };
        assert_eq!(plain.largest().as_deref(), Some("b"));
    }
}

/// The top-level category a subcategory belongs to (IRL, Games, ...).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ParentCategory {
    #[serde(deserialize_with = "de::i64")]
    pub id: i64,
    #[serde(deserialize_with = "de::string")]
    pub name: String,
    #[serde(deserialize_with = "de::string")]
    pub slug: String,
    #[serde(deserialize_with = "de::opt_string")]
    pub icon: Option<String>,
}

/// A (sub)category as embedded in streams, channels and videos; the browse entry is [`super::TopCategory`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CategoryInfo {
    #[serde(deserialize_with = "de::i64")]
    pub id: i64,
    #[serde(deserialize_with = "de::opt_i64")]
    pub category_id: Option<i64>,
    #[serde(deserialize_with = "de::string")]
    pub name: String,
    #[serde(deserialize_with = "de::string")]
    pub slug: String,
    #[serde(deserialize_with = "de::opt")]
    pub banner: Option<ImageInfo>,
    #[serde(deserialize_with = "de::strings")]
    pub tags: Vec<String>,
    #[serde(deserialize_with = "de::opt_i64")]
    pub viewers: Option<i64>,
    #[serde(deserialize_with = "de::opt_bool")]
    pub is_mature: Option<bool>,
    /// `category` on most endpoints, `parent_category` on the channel livestream.
    #[serde(alias = "parent_category", deserialize_with = "de::opt")]
    pub category: Option<ParentCategory>,
}

/// `{"next_cursor": ...}` on web.kick.com lists.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pagination {
    #[serde(deserialize_with = "de::opt_string")]
    pub next_cursor: Option<String>,
}

/// An id sent as a number or a string (emote categories: the channel's id, or `"Global"` / `"Emoji"`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum FlexId {
    Num(i64),
    Str(String),
}

impl Default for FlexId {
    fn default() -> Self {
        FlexId::Str(String::new())
    }
}

impl FlexId {
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            FlexId::Num(n) => Some(*n),
            FlexId::Str(s) => s.parse().ok(),
        }
    }
}

impl std::fmt::Display for FlexId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FlexId::Num(n) => write!(f, "{n}"),
            FlexId::Str(s) => f.write_str(s),
        }
    }
}
