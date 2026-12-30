//! kick.com `api/v1/categories/top`, `api/v1/subcategories` and `api/v1/subcategories/{slug}`.

use super::common::{ImageInfo, ParentCategory};
use super::de;
use serde::{Deserialize, Serialize};

/// A browsable (sub)category: Just Chatting, Counter-Strike 2, ...
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TopCategory {
    #[serde(deserialize_with = "de::i64")]
    pub id: i64,
    /// The parent category's id.
    #[serde(deserialize_with = "de::i64")]
    pub category_id: i64,
    #[serde(deserialize_with = "de::string")]
    pub name: String,
    #[serde(deserialize_with = "de::string")]
    pub slug: String,
    #[serde(deserialize_with = "de::strings")]
    pub tags: Vec<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub description: Option<String>,
    #[serde(deserialize_with = "de::i64")]
    pub viewers: i64,
    /// Only on the single-subcategory endpoint.
    #[serde(deserialize_with = "de::opt_i64")]
    pub followers_count: Option<i64>,
    /// Only on the single-subcategory endpoint, with a token.
    #[serde(deserialize_with = "de::opt_bool")]
    pub followed: Option<bool>,
    #[serde(deserialize_with = "de::opt_bool")]
    pub is_mature: Option<bool>,
    /// `src`/`srcset` on `categories/top`, `url`/`responsive` on `subcategories`.
    #[serde(deserialize_with = "de::opt")]
    pub banner: Option<ImageInfo>,
    #[serde(rename = "category", deserialize_with = "de::opt")]
    pub parent_category: Option<ParentCategory>,
}

impl TopCategory {
    /// The banner: `src` or `url` (the full-size image; `srcset` lists the smaller ones).
    pub fn banner_url(&self) -> Option<&str> {
        let b = self.banner.as_ref()?;
        b.src.as_deref().or(b.url.as_deref()).filter(|u| !u.is_empty())
    }
}

/// A Laravel page of subcategories.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SubcategoriesResponse {
    #[serde(deserialize_with = "de::i64")]
    pub current_page: i64,
    #[serde(deserialize_with = "de::vec")]
    pub data: Vec<TopCategory>,
    #[serde(deserialize_with = "de::opt_i64")]
    pub last_page: Option<i64>,
    /// A string here (`"8"`).
    #[serde(deserialize_with = "de::opt_i64")]
    pub per_page: Option<i64>,
    #[serde(deserialize_with = "de::opt_i64")]
    pub total: Option<i64>,
    #[serde(deserialize_with = "de::opt_string")]
    pub next_page_url: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub prev_page_url: Option<String>,
}

impl SubcategoriesResponse {
    pub fn has_next_page(&self) -> bool {
        self.next_page_url.as_deref().is_some_and(|u| !u.is_empty())
    }
}

/// search.kick.com `collections/subcategory_index/documents/search`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CategorySearchResponse {
    #[serde(deserialize_with = "de::vec")]
    pub hits: Vec<CategorySearchHit>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CategorySearchHit {
    #[serde(deserialize_with = "de::opt")]
    pub document: Option<CategorySearchDocument>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CategorySearchDocument {
    #[serde(deserialize_with = "de::opt_i64")]
    pub category_id: Option<i64>,
    #[serde(deserialize_with = "de::opt_string")]
    pub id: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub name: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub slug: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub src: Option<String>,
}
