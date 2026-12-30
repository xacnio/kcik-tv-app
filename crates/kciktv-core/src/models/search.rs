//! search.kick.com `multi_search` (Typesense): channels, categories and tags in one call.

use super::de;
use serde::{Deserialize, Serialize};

/// The `multi_search` body the app sends: 10 channels (not banned), 5 categories, 5 tags.
pub fn multi_search_body(query: &str) -> String {
    serde_json::json!({
        "searches": [
            { "collection": "channel", "q": query, "query_by": "username", "per_page": 10, "filter_by": "is_banned:false" },
            { "collection": "subcategory_index", "q": query, "query_by": "name", "per_page": 5 },
            { "collection": "tags", "q": query, "query_by": "label", "per_page": 5 },
        ]
    })
    .to_string()
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MultiSearchResponse {
    #[serde(deserialize_with = "de::vec")]
    pub results: Vec<SearchResult>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchResult {
    #[serde(deserialize_with = "de::vec")]
    pub hits: Vec<SearchHit>,
    #[serde(deserialize_with = "de::i64")]
    pub found: i64,
    #[serde(deserialize_with = "de::opt")]
    pub request_params: Option<RequestParams>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RequestParams {
    /// `channel`, `subcategory_index` or `tags`.
    #[serde(deserialize_with = "de::string")]
    pub collection_name: String,
    #[serde(deserialize_with = "de::i64")]
    pub per_page: i64,
    #[serde(rename = "q", deserialize_with = "de::string")]
    pub query: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchHit {
    #[serde(deserialize_with = "de::opt")]
    pub document: Option<SearchDocument>,
}

/// A hit from any collection; which fields are set depends on it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchDocument {
    #[serde(deserialize_with = "de::string")]
    pub id: String,
    #[serde(deserialize_with = "de::opt_string")]
    pub slug: Option<String>,
    // Channel.
    #[serde(deserialize_with = "de::opt_string")]
    pub username: Option<String>,
    #[serde(deserialize_with = "de::bool")]
    pub is_live: bool,
    #[serde(deserialize_with = "de::bool")]
    pub is_banned: bool,
    #[serde(deserialize_with = "de::bool")]
    pub verified: bool,
    #[serde(deserialize_with = "de::i64")]
    pub followers_count: i64,
    #[serde(alias = "profile_picture", alias = "profilepic", deserialize_with = "de::opt_string")]
    pub profile_pic: Option<String>,
    // Category.
    #[serde(deserialize_with = "de::opt_i64")]
    pub category_id: Option<i64>,
    #[serde(deserialize_with = "de::opt_string")]
    pub name: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub description: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub parent: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub src: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pub srcset: Option<String>,
    #[serde(deserialize_with = "de::bool")]
    pub is_mature: bool,
    // Tag.
    #[serde(deserialize_with = "de::opt_string")]
    pub label: Option<String>,
}

/// A search hit, flattened to what the results list shows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum SearchResultItem {
    Channel {
        id: String,
        slug: String,
        username: String,
        is_live: bool,
        verified: bool,
        followers_count: i64,
        profile_pic: Option<String>,
    },
    Category {
        id: String,
        slug: String,
        name: String,
        image_url: Option<String>,
        parent: Option<String>,
    },
    Tag {
        id: String,
        label: String,
    },
}

/// Channel pictures by lowercase slug from kick.com's `api/search?searched_word=` (Typesense hits carry none).
pub fn legacy_search_pictures(answer: &serde_json::Value) -> std::collections::HashMap<String, String> {
    let mut out = std::collections::HashMap::new();
    for channel in answer.get("channels").and_then(|c| c.as_array()).into_iter().flatten() {
        let slug = channel.get("slug").and_then(|s| s.as_str());
        let user = channel.get("user");
        let pic = user.and_then(|u| u.get("profilePic").or_else(|| u.get("profile_pic"))).and_then(|p| p.as_str());
        if let (Some(slug), Some(pic)) = (slug, pic.filter(|p| !p.is_empty())) {
            out.insert(slug.to_ascii_lowercase(), pic.to_string());
        }
    }
    out
}

/// `items` with each channel lacking a picture given the one in `pictures` (by slug).
pub fn with_pictures(mut items: Vec<SearchResultItem>, pictures: &std::collections::HashMap<String, String>) -> Vec<SearchResultItem> {
    for item in &mut items {
        if let SearchResultItem::Channel { slug, profile_pic, .. } = item {
            if profile_pic.as_deref().is_none_or(str::is_empty) {
                if let Some(pic) = pictures.get(&slug.to_ascii_lowercase()) {
                    *profile_pic = Some(pic.clone());
                }
            }
        }
    }
    items
}

impl MultiSearchResponse {
    /// Channels, then categories, then tags, skipping hits without the fields the list needs.
    pub fn items(&self) -> Vec<SearchResultItem> {
        let mut out = Vec::new();
        for result in &self.results {
            let collection = result.request_params.as_ref().map(|p| p.collection_name.as_str()).unwrap_or("");
            for doc in result.hits.iter().filter_map(|h| h.document.as_ref()) {
                let item = match collection {
                    "channel" => match (&doc.username, &doc.slug) {
                        (Some(username), Some(slug)) => Some(SearchResultItem::Channel {
                            id: doc.id.clone(),
                            slug: slug.clone(),
                            username: username.clone(),
                            is_live: doc.is_live,
                            verified: doc.verified,
                            followers_count: doc.followers_count,
                            profile_pic: doc.profile_pic.clone(),
                        }),
                        _ => None,
                    },
                    "subcategory_index" => match (&doc.name, &doc.slug) {
                        (Some(name), Some(slug)) => Some(SearchResultItem::Category {
                            id: doc.id.clone(),
                            slug: slug.clone(),
                            name: name.clone(),
                            image_url: doc.src.clone().filter(|s| !s.is_empty()),
                            parent: doc.parent.clone().filter(|s| !s.is_empty()),
                        }),
                        _ => None,
                    },
                    "tags" => doc.label.as_ref().map(|label| SearchResultItem::Tag { id: doc.id.clone(), label: label.clone() }),
                    _ => None,
                };
                out.extend(item);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_search_gives_channel_pictures() {
        let answer = serde_json::json!({"channels": [
            {"slug": "AtaDogann", "user": {"profilePic": "https://files.kick.com/a.webp"}},
            {"slug": "nopic", "user": {"profilePic": null}},
        ]});
        let pictures = legacy_search_pictures(&answer);
        let channel = |slug: &str, pic: Option<&str>| SearchResultItem::Channel {
            id: "1".into(),
            slug: slug.into(),
            username: slug.into(),
            is_live: false,
            verified: false,
            followers_count: 0,
            profile_pic: pic.map(str::to_string),
        };
        let items = with_pictures(vec![channel("atadogann", None), channel("nopic", None), channel("own", Some("x"))], &pictures);
        assert_eq!(items[0], channel("atadogann", Some("https://files.kick.com/a.webp")));
        assert_eq!(items[1], channel("nopic", None));
        assert_eq!(items[2], channel("own", Some("x")));
    }
}
