//! Blerp soundboard and channel points (api.blerp.com GraphQL), mirroring the Blerp browser extension's calls.
//! The session is a set of `blerp.com` cookies; the JWT among them is also sent as `Authorization: Bearer`.
//! Only channel points are ever spent here: no path pays with Beets, Bits or money.

use crate::api::KickApi;
use crate::endpoints::Endpoint;
use crate::error::{Error, Result};
use crate::format::parse_iso_millis;
use crate::models::de;
use serde::Deserialize;
use serde_json::json;

/// Fallback cadence of the automatic watch-time reward when the page has no `standardMS`.
pub const EARN_INTERVAL_MS: u64 = 600_000;
/// Added to the cooldown Blerp reports, so a retry doesn't land on the boundary again.
pub const EARN_RETRY_MARGIN_MS: u64 = 2_000;
/// Failed ticks in a row before the ticker gives up (an expired session won't fix itself).
pub const EARN_MAX_FAILURES: u32 = 3;
pub const SOUNDBOARD_BASE: &str = "https://blerp.com/x/";

const PAGE_QUERY: &str = "query viewerBrowserExtension($kickUsername: String) {
  soundEmotes {
    currentStreamerPage(kickUsername: $kickUsername) {
      streamerBlerpUser {
        _id
        username
        blerpPointsName
        activatedProfileId
        browserOnline
        universalIsPaused
        userCooldown
        channelCooldown
        mostRecentShareChannelCooldown
        betaAccessOlmegaNewBlerp
        migratedNewButtonsContentAt
        soundEmotesObject {
          urlKey
          channelPointsDisabled
          beetsDisabled
          extensionPaused
          extensionDisabled
          channelCurrencyPool
          channelCurrencyGiftingEnabled
          extensionPallette
        }
        activatedConfigProfile {
          _id
          pinnedToBottomLibrary
          gifting {
            isEnabled
          }
          blerpChannelPoints {
            isEnabled
            watchEarnEnabled
          }
          settingsSource {
            features {
              purposeType
            }
          }
          viewerSettingsSource {
            features {
              name
              section
            }
            chips {
              key
              label
              features
              purposeTypes
              showWhenOn
            }
          }
          soundSettings {
            isEnabled
            baseLibrary {
              isLibraryEnabled
            }
          }
          textToSpeech {
            isEnabled
            baseLibrary {
              isLibraryEnabled
            }
          }
          visualAudio {
            isEnabled
            baseLibrary {
              isLibraryEnabled
            }
          }
        }
      }
      channelViewerEdge {
        points
        channelCurrency
        mostRecentShareOnChannel
        showManualButton
        standardMS
        manualMS
      }
    }
    userSignedIn {
      _id
      username
      profileImage {
        original {
          url
        }
      }
      userWallet {
        _id
        beetBalance
      }
    }
  }
}";

const EARN_QUERY: &str = "mutation earnSomeSnoots($channelOwnerId: MongoID!, $manualEarn: Boolean) {
  soundEmotes {
    earningSnoots(channelOwnerId: $channelOwnerId, manualEarn: $manualEarn) {
      pointsIncremented
      channelViewerEdge {
        _id
        points
        lastIncrementedAt
        showManualButton
        standardMS
        manualMS
      }
    }
  }
}";

/// Soundboard grid query; an item is a sound (`bite`), a TTS voice, a video or a custom button.
const SOUNDS_QUERY: &str = "query webExtensionGetFeaturedBites($page: Int, $perPage: Int, $streamerId: MongoID!, $showSaved: Boolean, $sortOverride: String, $searchTerm: String, $purposeTypes: [String], $addedTypes: [String], $configProfileId: MongoID, $useReplacementPurposeTypes: Boolean, $viewerChip: String, $excludeChipKeys: [String]) {
  soundEmotes {
    soundEmotesFeaturedContentPagination(page: $page, perPage: $perPage, userId: $streamerId, showSavedOnly: $showSaved, sortOverride: $sortOverride, searchQuery: $searchTerm, isDashboard: true, purposeTypes: $purposeTypes, useReplacementPurposeTypes: $useReplacementPurposeTypes, addedTypes: $addedTypes, configProfileId: $configProfileId, viewerChip: $viewerChip, excludeChipKeys: $excludeChipKeys) {
      items {
        _id
        biteId
        beetAmount
        channelPointsAmount
        purposeType
        positionType
        cachedActionFeatures
        status
        title
        imageUrlCached
        audioDuration
        beetsDisabled
        channelPointsDisabled
        accessPolicy
        cooldownSeconds
        lastTriggeredAt
        maxUses
        useCount
        streamProfileItemContext(record: { configProfileIdOverride: $configProfileId }) {
          streamProfileProductInfo {
            _id
            canPlayOnStream
            buttonThumbnailUrl
            backendComputedChannelPoints
            backendBlerpChannelPointsEnabled
            backendComputedPrice
            backendComputedPriceList
          }
        }
        bite {
          _id
          title
          saved
          totalSaveCount
          redactionType
          owned
          image {
            original {
              url
            }
          }
          audio {
            mp3 {
              url
            }
          }
          audioDuration
          streamProfileItemContext {
            streamProfileProductInfo {
              _id
              canPlayOnStream
              backendComputedChannelPoints
              backendBlerpChannelPointsEnabled
              backendComputedPrice
              backendComputedPriceList
            }
          }
          soundEmotesContext(ownerId: $streamerId) {
            _id
            beetAmount
            channelPointsAmount
            channelPointsDisabled
            beetsDisabled
            canPlay
            imageUrlCached
            title
          }
        }
        ttsBlerpVoice {
          _id
          title
          imageUrlCached
          previewCachedAudioUrl
        }
        visualVideoAsset {
          _id
          title
          imageUrl
          overlayUrl
          duration
        }
      }
      pageInfo {
        currentPage
        hasNextPage
      }
    }
  }
}";

/// Play mutation: despite its name it pays in `record.currencyType`, which [`play_points_body`]
/// always sets to channel points.
const PLAY_QUERY: &str =
    "mutation soundEmotesBeetsTradeToCreator($record: PlaySoundEmotesBeetsInput!, $platformOverride: PlatformEnum, $extensionPlatform: String) {
  soundEmotes {
    beetsTradeToCreatorPlaySoundEmotes(record: $record, platformOverride: $platformOverride, extensionPlatform: $extensionPlatform) {
      transactionSuccessful
      refundReturnRecord
      blerpPointsReturn {
        channelPointsBasket {
          _id
          points
        }
      }
      channelViewerEdge {
        _id
        points
      }
      metaDataPreTransaction {
        _id
        transactionState
        transactionMessage
      }
    }
  }
}";

/// "All Sounds" section, shuffled by `randomSeed`.
const CURATED_SOUNDS_QUERY: &str = "query soundEmotesGetCuratedBites($page: Int, $perPage: Int, $streamerId: MongoID, $channelOwnerId: MongoID, $configProfileId: MongoID, $showSaved: Boolean, $sortOverride: String, $randomSeed: Int) {
  browserExtension {
    soundEmotesCuratedContentPagination(page: $page, perPage: $perPage, streamerId: $streamerId, channelOwnerId: $channelOwnerId, configProfileId: $configProfileId, showSavedOnly: $showSaved, sortOverride: $sortOverride, randomSeed: $randomSeed) {
      items {
        _id
        title
        saved
        totalSaveCount
        redactionType
        owned
        image {
          original {
            url
          }
        }
        audio {
          mp3 {
            url
          }
        }
        audioDuration
        streamProfileItemContext {
          streamProfileProductInfo {
            _id
            canPlayOnStream
            buttonThumbnailUrl
            backendComputedChannelPoints
            backendBlerpChannelPointsEnabled
            backendComputedPrice
            backendComputedPriceList
          }
        }
        soundEmotesContext(ownerId: $streamerId) {
          _id
          beetAmount
          channelPointsAmount
          channelPointsDisabled
          beetsDisabled
          canPlay
          imageUrlCached
          title
        }
      }
      pageInfo {
        currentPage
        hasNextPage
      }
    }
  }
}";

/// "All TTS" section.
const CURATED_TTS_QUERY: &str = "query voicesOnStream($page: Int, $perPage: Int, $random: Boolean, $sortingType: String, $searchTerm: String, $channelOwnerId: MongoID, $configProfileId: MongoID, $record: StreamProfileItemInput) {
  web {
    ttsLibraryVoices(page: $page, perPage: $perPage, random: $random, sortingType: $sortingType, searchTerm: $searchTerm, channelOwnerId: $channelOwnerId, configProfileId: $configProfileId) {
      voices {
        _id
        title
        speakerName
        imageUrlCached
        previewCachedAudioUrl
        image {
          original {
            url
          }
        }
        streamProfileItemContext(record: $record) {
          streamProfileProductInfo {
            _id
            canPlayOnStream
            buttonThumbnailUrl
            backendComputedChannelPoints
            backendBlerpChannelPointsEnabled
            backendComputedPrice
            backendComputedPriceList
          }
        }
      }
      hasNextPage
      pageCount
    }
  }
}";

/// "All Video" section.
const CURATED_VIDEO_QUERY: &str = "query visualAudioLibraryQuery($page: Int, $perPage: Int, $random: Boolean, $sortingType: String, $searchTerm: String, $channelOwnerId: MongoID, $configProfileId: MongoID, $useGlobalMode: Boolean, $record: StreamProfileItemInput) {
  web {
    visualAudioLibrary(useGlobalMode: $useGlobalMode, page: $page, perPage: $perPage, random: $random, sortingType: $sortingType, searchTerm: $searchTerm, channelOwnerId: $channelOwnerId, configProfileId: $configProfileId) {
      visualAudioVideos {
        _id
        title
        duration
        imageUrl
        overlayUrl
        visualAlertTypes
        streamProfileItemContext(record: $record) {
          streamProfileProductInfo {
            _id
            canPlayOnStream
            buttonThumbnailUrl
            backendComputedChannelPoints
            backendBlerpChannelPointsEnabled
            backendComputedPrice
            backendComputedPriceList
          }
        }
      }
      hasNextPage
      pageCount
    }
  }
}";

/// My Library sounds and collections: a bite edge carries its bite, a group edge its collection.
const LIBRARY_QUERY: &str =
    "query webGetUserLibrary($page: Int, $perPage: Int, $ownerId: MongoID, $types: [LibraryTypeEnumType], $streamerId: MongoID, $query: String) {
  web {
    searchLibraryPaginated(page: $page, perPage: $perPage, ownerId: $ownerId, types: $types, channelOwnerId: $streamerId, query: $query) {
      paginationInfo {
        currentPage
        hasNextPage
      }
      values {
        ... on SavedBiteEdge {
          _id
          bite {
            ...LibraryBite
          }
        }
        ... on CreatedBiteEdge {
          _id
          bite {
            ...LibraryBite
          }
        }
        ... on OwnedBiteEdge {
          _id
          bite {
            ...LibraryBite
          }
        }
        ... on CreatedGroupEdge {
          _id
          title
          groupId
          group {
            ... on OrganizationalGroup {
              _id
              title
              image {
                original {
                  url
                }
              }
              isPremium
              owned
            }
          }
        }
        ... on SavedGroupEdge {
          _id
          title
          groupId
          group {
            ... on OrganizationalGroup {
              _id
              title
              image {
                original {
                  url
                }
              }
              isPremium
              owned
            }
          }
        }
      }
    }
  }
}

fragment LibraryBite on Bite {
  _id
  title
  saved
  totalSaveCount
  redactionType
  owned
  image {
    original {
      url
    }
  }
  audio {
    mp3 {
      url
    }
  }
  audioDuration
  streamProfileItemContext {
    streamProfileProductInfo {
      _id
      canPlayOnStream
      buttonThumbnailUrl
      backendComputedChannelPoints
      backendBlerpChannelPointsEnabled
      backendComputedPrice
      backendComputedPriceList
    }
  }
}";

const LIBRARY_VIDEOS_QUERY: &str = "query extensionCreatedVideosLibrary($ownerId: MongoID!, $limit: Int, $skip: Int, $searchQuery: String, $configProfileId: MongoID, $channelOwnerId: MongoID) {
  web {
    getCreatedVideosByOwner(ownerId: $ownerId, limit: $limit, skip: $skip, searchQuery: $searchQuery, channelOwnerId: $channelOwnerId) {
      _id
      title
      duration
      imageUrl
      overlayUrl
      visualAlertTypes
      streamProfileItemContext(record: { configProfileIdOverride: $configProfileId }) {
        streamProfileProductInfo {
          _id
          canPlayOnStream
          buttonThumbnailUrl
          backendComputedChannelPoints
          backendBlerpChannelPointsEnabled
          backendComputedPrice
          backendComputedPriceList
        }
      }
    }
  }
}";

const LIBRARY_VOICES_QUERY: &str = "query extensionCreatedVoicesLibrary($ownerId: MongoID, $page: Int, $perPage: Int, $searchTerm: String, $configProfileId: MongoID, $channelOwnerId: MongoID) {
  web {
    featuredVoicesOrOwner(streamerBlerpId: $ownerId, page: $page, perPage: $perPage, searchTerm: $searchTerm, channelOwnerId: $channelOwnerId) {
      voices {
        _id
        title
        speakerName
        imageUrlCached
        previewCachedAudioUrl
        image {
          original {
            url
          }
        }
        streamProfileItemContext(record: { configProfileIdOverride: $configProfileId }) {
          streamProfileProductInfo {
            _id
            canPlayOnStream
            buttonThumbnailUrl
            backendComputedChannelPoints
            backendBlerpChannelPointsEnabled
            backendComputedPrice
            backendComputedPriceList
          }
        }
      }
      hasNextPage
    }
  }
}";

/// Favorite toggle; it only bookmarks the sound, spends nothing.
const SAVE_QUERY: &str = "mutation webSaveBite($biteId: MongoID!, $data: JSON) {
  web {
    saveBite(biteId: $biteId, analytics: { data: $data }) {
      _id
      bite {
        _id
        saved
        totalSaveCount
      }
    }
  }
}";

/// The extension names the unsave mutation `webSaveBite` too.
const UNSAVE_QUERY: &str = "mutation webSaveBite($biteId: MongoID!, $data: JSON) {
  web {
    unsaveBite(biteId: $biteId, analytics: { data: $data }) {
      _id
      bite {
        _id
        saved
        totalSaveCount
      }
    }
  }
}";

/// Base of the extension's "Copy Product Link".
pub const WEB_HOST: &str = "https://blerp.com";

/// The only currency this module ever pays with.
pub const POINTS_CURRENCY: &str = "BLERP_POINTS";
const PLAY_PLATFORM: &str = "BROWSER_EXTENSION";
const PLAY_EXTENSION_PLATFORM: &str = "KICK";
/// Shown when a play neither succeeded nor failed with a reason.
const UNCONFIRMED_PLAY: &str = "We couldn't confirm this play. Check your balance and recent plays before trying again.";

pub fn page_body(kick_username: &str) -> String {
    json!({ "operationName": "viewerBrowserExtension", "variables": { "kickUsername": kick_username }, "query": PAGE_QUERY }).to_string()
}

/// The automatic (not manual) points tick.
pub fn earn_body(channel_owner_id: &str) -> String {
    earn_body_with(channel_owner_id, false)
}

/// `manual`: the bonus the viewer claims with the extension's gift button.
pub fn earn_body_with(channel_owner_id: &str, manual: bool) -> String {
    json!({
        "operationName": "earnSomeSnoots",
        "variables": { "channelOwnerId": channel_owner_id, "manualEarn": manual },
        "query": EARN_QUERY,
    })
    .to_string()
}

/// A soundboard tab's keys (the extension's sections): everything, sounds, TTS voices, videos, the rest.
pub const TAB_ALL: &str = "ALL";
pub const TAB_SOUND: &str = "SOUND";
pub const TAB_TTS: &str = "TTS";
pub const TAB_VIDEO: &str = "VISUAL_AUDIO";
pub const TAB_OTHER: &str = "OTHER";
const BUILT_IN_TABS: [&str; 5] = [TAB_ALL, TAB_SOUND, TAB_TTS, TAB_VIDEO, TAB_OTHER];

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SoundQuery {
    /// The streamer's Blerp id ([`BlerpChannel::owner_id`]).
    pub streamer_id: String,
    /// The streamer's active profile ([`BlerpChannel::profile_id`]): its prices and buttons.
    pub profile_id: Option<String>,
    /// 1-based.
    pub page: u32,
    pub per_page: u32,
    pub search: Option<String>,
    /// The tab: one of the `TAB_*` keys or a chip's key ([`BlerpChip::key`]).
    pub tab: String,
    /// The chips the tab row shows: the "Other" tab leaves their content out.
    pub visible_chips: Vec<String>,
    /// Only the viewer's saved sounds.
    pub saved: bool,
}

/// Soundboard query with the variables the extension sends for the tab (`buildChipQueryVariables`).
pub fn sounds_body(q: &SoundQuery) -> String {
    let tab = q.tab.as_str();
    let all = tab.is_empty() || tab == TAB_ALL;
    let mut variables = json!({
        "page": q.page,
        "perPage": q.per_page,
        "streamerId": q.streamer_id,
        "channelOwnerId": q.streamer_id,
        "showSaved": q.saved,
        "sortOverride": "LEX_DESC_REAL",
        "useReplacementPurposeTypes": true,
        "addedTypes": if all { json!(["FEATURED"]) } else { json!(["FEATURED", "ADDED"]) },
        "purposeTypes": [],
    });
    if let Some(profile) = q.profile_id.as_deref().filter(|p| !p.is_empty()) {
        variables["configProfileId"] = json!(profile);
    }
    if let Some(term) = q.search.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        variables["searchTerm"] = json!(term);
    }
    if !all {
        if BUILT_IN_TABS.contains(&tab) {
            variables["purposeTypes"] = json!([tab]);
            if tab == TAB_OTHER && !q.visible_chips.is_empty() {
                variables["viewerChip"] = json!(TAB_OTHER);
                variables["excludeChipKeys"] = json!(q.visible_chips);
            }
        } else {
            variables["viewerChip"] = json!(tab);
        }
    }
    json!({ "operationName": "webExtensionGetFeaturedBites", "variables": variables, "query": SOUNDS_QUERY }).to_string()
}

/// A plain-sound `record` (`shareType: "BLERP"`) with `currencyType` fixed to [`POINTS_CURRENCY`].
/// `cost` is sent as a string, like the extension's `biteCost`.
pub fn play_points_body(streamer_id: &str, sound_id: &str, cost: i64) -> String {
    json!({
        "operationName": "soundEmotesBeetsTradeToCreator",
        "variables": {
            "platformOverride": PLAY_PLATFORM,
            "extensionPlatform": PLAY_EXTENSION_PLATFORM,
            "record": {
                "blerpIdToPlay": sound_id,
                "soundEmotesStreamerId": streamer_id,
                "biteCost": cost.to_string(),
                "currencyType": POINTS_CURRENCY,
                "shareType": "BLERP",
                "blast": {},
            },
        },
        "query": PLAY_QUERY,
    })
    .to_string()
}

/// A curated section under the grid: Blerp library content the streamer allows beyond their buttons.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum CuratedKind {
    /// "All Sounds" (`soundEmotesCuratedContentPagination`).
    #[default]
    Sounds,
    /// "All TTS" (`ttsLibraryVoices`).
    Tts,
    /// "All Video" (`visualAudioLibrary`).
    Video,
}

impl CuratedKind {
    /// Every section, in the extension's order.
    pub const ALL: [CuratedKind; 3] = [CuratedKind::Sounds, CuratedKind::Tts, CuratedKind::Video];

    /// The section's header ("All Sounds", "All TTS", "All Video"); a search adds " Results".
    pub fn title(self) -> &'static str {
        match self {
            CuratedKind::Sounds => "All Sounds",
            CuratedKind::Tts => "All TTS",
            CuratedKind::Video => "All Video",
        }
    }

    pub fn tab(self) -> &'static str {
        match self {
            CuratedKind::Sounds => TAB_SOUND,
            CuratedKind::Tts => TAB_TTS,
            CuratedKind::Video => TAB_VIDEO,
        }
    }

    /// Its key in the profile (`pinnedToBottomLibrary`): `SOUND_LIBRARY`, `TTS_LIBRARY`, `VISUAL_AUDIO_LIBRARY`.
    pub fn library_key(self) -> &'static str {
        match self {
            CuratedKind::Sounds => "SOUND_LIBRARY",
            CuratedKind::Tts => "TTS_LIBRARY",
            CuratedKind::Video => "VISUAL_AUDIO_LIBRARY",
        }
    }

    fn from_library_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.library_key() == key)
    }

    /// The first page the extension asks for: the sounds section counts from 0, the others from 1.
    pub fn first_page(self) -> u32 {
        match self {
            CuratedKind::Sounds => 0,
            _ => 1,
        }
    }

    /// The extension's page size: 12 sounds, 12 voices, 9 videos.
    pub fn per_page(self) -> u32 {
        match self {
            CuratedKind::Video => 9,
            _ => 12,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct CuratedQuery {
    pub kind: CuratedKind,
    /// The streamer's Blerp id ([`BlerpChannel::owner_id`]).
    pub streamer_id: String,
    /// The streamer's active profile ([`BlerpChannel::profile_id`]).
    pub profile_id: Option<String>,
    /// From [`CuratedKind::first_page`]; the next one is the answer's page + 1.
    pub page: u32,
    /// 0 means [`CuratedKind::per_page`].
    pub per_page: u32,
    /// TTS and video only: the sounds section's query has no search.
    pub search: Option<String>,
    /// The sounds section's shuffle (`randomSeed`): one random number per section, kept for its pages.
    pub seed: u32,
}

pub fn curated_body(q: &CuratedQuery) -> String {
    let per_page = if q.per_page == 0 { q.kind.per_page() } else { q.per_page };
    let profile = q.profile_id.as_deref().filter(|p| !p.is_empty());
    let search = q.search.as_deref().map(str::trim).filter(|t| !t.is_empty());
    let (operation, query, variables) = match q.kind {
        CuratedKind::Sounds => (
            "soundEmotesGetCuratedBites",
            CURATED_SOUNDS_QUERY,
            json!({
                "page": q.page,
                "perPage": per_page,
                "channelOwnerId": q.streamer_id,
                "configProfileId": profile,
                "streamerId": q.streamer_id,
                "randomSeed": q.seed.min(i32::MAX as u32),
            }),
        ),
        CuratedKind::Tts => (
            "voicesOnStream",
            CURATED_TTS_QUERY,
            json!({
                "searchTerm": search,
                "page": q.page,
                "perPage": per_page,
                "channelOwnerId": q.streamer_id,
                "configProfileId": profile,
                "random": false,
                "record": { "channelOwnerId": q.streamer_id, "configProfileIdOverride": profile },
            }),
        ),
        CuratedKind::Video => (
            "visualAudioLibraryQuery",
            CURATED_VIDEO_QUERY,
            json!({
                "searchTerm": search,
                "page": q.page,
                "perPage": per_page,
                "channelOwnerId": q.streamer_id,
                "configProfileId": profile,
                "random": false,
                "record": { "channelOwnerId": q.streamer_id, "configProfileIdOverride": profile, "purposeType": "VISUAL_AUDIO" },
                "useGlobalMode": false,
            }),
        ),
    };
    json!({ "operationName": operation, "variables": variables, "query": query }).to_string()
}

/// My Library's filter chips (the extension's `selectedLibraryTypes`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum LibraryFilter {
    /// Favorites, creations and collections together.
    #[default]
    All,
    /// The sounds the viewer saved (the heart).
    Favorites,
    /// The sounds the viewer made or owns.
    Creations,
    /// The viewer's own and saved collections.
    Collections,
    /// The videos the viewer made.
    Videos,
    /// The TTS voices the viewer made.
    Voices,
}

impl LibraryFilter {
    /// Every chip, in the extension's order.
    pub const ALL: [LibraryFilter; 6] =
        [LibraryFilter::All, LibraryFilter::Favorites, LibraryFilter::Creations, LibraryFilter::Collections, LibraryFilter::Videos, LibraryFilter::Voices];

    pub fn label(self) -> &'static str {
        match self {
            LibraryFilter::All => "All",
            LibraryFilter::Favorites => "Favorites",
            LibraryFilter::Creations => "Creations",
            LibraryFilter::Collections => "Collections",
            LibraryFilter::Videos => "Videos",
            LibraryFilter::Voices => "Voices",
        }
    }

    /// The edge types `searchLibraryPaginated` is asked for; empty for videos and voices (their own queries).
    pub fn edge_types(self) -> &'static [&'static str] {
        match self {
            LibraryFilter::All => &["SavedBiteEdge", "CreatedBiteEdge", "OwnedBiteEdge", "CreatedGroupEdge", "SavedGroupEdge"],
            LibraryFilter::Favorites => &["SavedBiteEdge"],
            LibraryFilter::Collections => &["CreatedGroupEdge", "SavedGroupEdge"],
            LibraryFilter::Creations => &["OwnedBiteEdge", "CreatedBiteEdge"],
            LibraryFilter::Videos | LibraryFilter::Voices => &[],
        }
    }
}

pub const LIBRARY_PER_PAGE: u32 = 15;

/// One library page request (signed in only).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LibraryQuery {
    pub filter: LibraryFilter,
    /// The signed-in viewer's Blerp id ([`BlerpChannel::viewer_id`]).
    pub owner_id: String,
    /// The channel's Blerp id ([`BlerpChannel::owner_id`]): prices and availability are this channel's.
    pub streamer_id: String,
    /// The streamer's active profile ([`BlerpChannel::profile_id`]).
    pub profile_id: Option<String>,
    /// From 0 for every filter (sent as the extension does: a skip for videos, from 1 for voices).
    pub page: u32,
    /// 0 means [`LIBRARY_PER_PAGE`].
    pub per_page: u32,
    pub search: Option<String>,
}

impl LibraryQuery {
    fn size(&self) -> u32 {
        if self.per_page == 0 { LIBRARY_PER_PAGE } else { self.per_page }
    }
}

pub fn library_body(q: &LibraryQuery) -> String {
    let per_page = q.size();
    let profile = q.profile_id.as_deref().filter(|p| !p.is_empty());
    let search = q.search.as_deref().map(str::trim).filter(|t| !t.is_empty());
    let (operation, query, variables) = match q.filter {
        LibraryFilter::Videos => (
            "extensionCreatedVideosLibrary",
            LIBRARY_VIDEOS_QUERY,
            json!({
                "ownerId": q.owner_id,
                "limit": per_page,
                "skip": q.page.saturating_mul(per_page),
                "searchQuery": search,
                "configProfileId": profile,
                "channelOwnerId": q.streamer_id,
            }),
        ),
        LibraryFilter::Voices => (
            "extensionCreatedVoicesLibrary",
            LIBRARY_VOICES_QUERY,
            json!({
                "ownerId": q.owner_id,
                "page": q.page.saturating_add(1),
                "perPage": per_page,
                "searchTerm": search,
                "configProfileId": profile,
                "channelOwnerId": q.streamer_id,
            }),
        ),
        filter => (
            "webGetUserLibrary",
            LIBRARY_QUERY,
            json!({
                "perPage": per_page,
                "page": q.page,
                "ownerId": q.owner_id,
                "streamerId": q.streamer_id,
                "query": search,
                "channelOwnerId": q.streamer_id,
                "types": filter.edge_types(),
            }),
        ),
    };
    json!({ "operationName": operation, "variables": variables, "query": query }).to_string()
}

pub fn save_body(bite_id: &str, save: bool) -> String {
    json!({
        "operationName": "webSaveBite",
        "variables": { "biteId": bite_id },
        "query": if save { SAVE_QUERY } else { UNSAVE_QUERY },
    })
    .to_string()
}


#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, bound = "T: serde::de::DeserializeOwned + Default")]
struct Reply<T> {
    #[serde(deserialize_with = "de::opt")]
    data: Option<T>,
    #[serde(deserialize_with = "de::opt")]
    errors: Option<Vec<GraphQlError>>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct GraphQlError {
    #[serde(deserialize_with = "de::opt_string")]
    message: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct PageData {
    #[serde(deserialize_with = "de::opt")]
    sound_emotes: Option<PageSoundEmotes>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct PageSoundEmotes {
    #[serde(deserialize_with = "de::opt")]
    current_streamer_page: Option<StreamerPage>,
    #[serde(deserialize_with = "de::opt")]
    user_signed_in: Option<SignedIn>,
}

/// The viewer signed in to Blerp (`userSignedIn`).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct SignedIn {
    #[serde(rename = "_id", deserialize_with = "de::opt_string")]
    id: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    username: Option<String>,
    #[serde(rename = "profileImage", deserialize_with = "de::opt")]
    profile_image: Option<ImageSet>,
    #[serde(rename = "userWallet", deserialize_with = "de::opt")]
    user_wallet: Option<UserWallet>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct ImageSet {
    #[serde(deserialize_with = "de::opt")]
    original: Option<ImageUrl>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct ImageUrl {
    #[serde(deserialize_with = "de::opt_string")]
    url: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct UserWallet {
    #[serde(deserialize_with = "de::opt")]
    beet_balance: Option<f64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct StreamerPage {
    #[serde(deserialize_with = "de::opt")]
    streamer_blerp_user: Option<BlerpUser>,
    #[serde(deserialize_with = "de::opt")]
    channel_viewer_edge: Option<ViewerEdge>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct BlerpUser {
    #[serde(rename = "_id", deserialize_with = "de::opt_string")]
    id: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    username: Option<String>,
    /// The streamer's browser source is connected (the extension's "live").
    #[serde(deserialize_with = "de::opt_bool")]
    browser_online: Option<bool>,
    #[serde(deserialize_with = "de::opt_bool")]
    universal_is_paused: Option<bool>,
    /// Ms between one viewer's plays.
    #[serde(deserialize_with = "de::opt_i64")]
    user_cooldown: Option<i64>,
    /// Ms between any two plays on the channel.
    #[serde(deserialize_with = "de::opt_i64")]
    channel_cooldown: Option<i64>,
    /// When the channel's last play started its cooldown (ISO time).
    #[serde(deserialize_with = "de::opt_string")]
    most_recent_share_channel_cooldown: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    beta_access_olmega_new_blerp: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    migrated_new_buttons_content_at: Option<String>,
    #[serde(deserialize_with = "de::opt")]
    sound_emotes_object: Option<SoundEmotesObject>,
    #[serde(deserialize_with = "de::opt_string")]
    blerp_points_name: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    activated_profile_id: Option<String>,
    #[serde(deserialize_with = "de::opt")]
    activated_config_profile: Option<ConfigProfile>,
}

/// The streamer's active profile (`ConfigurationProfile`): which tabs the viewer sees.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct ConfigProfile {
    #[serde(rename = "_id", deserialize_with = "de::opt_string")]
    id: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    pinned_to_bottom_library: Option<String>,
    #[serde(deserialize_with = "de::opt")]
    blerp_channel_points: Option<ChannelPointsSettings>,
    #[serde(deserialize_with = "de::opt")]
    settings_source: Option<SettingsSource>,
    #[serde(deserialize_with = "de::opt")]
    viewer_settings_source: Option<SettingsSource>,
    #[serde(deserialize_with = "de::opt")]
    sound_settings: Option<Switch>,
    #[serde(deserialize_with = "de::opt")]
    text_to_speech: Option<Switch>,
    #[serde(deserialize_with = "de::opt")]
    visual_audio: Option<Switch>,
    #[serde(deserialize_with = "de::opt")]
    gifting: Option<Gifting>,
}

/// The profile's gifting settings (`gifting`).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Gifting {
    #[serde(deserialize_with = "de::opt_bool")]
    is_enabled: Option<bool>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct SettingsSource {
    #[serde(deserialize_with = "de::vec")]
    features: Vec<Feature>,
    #[serde(deserialize_with = "de::vec")]
    chips: Vec<Chip>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Feature {
    #[serde(deserialize_with = "de::opt_string")]
    name: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    section: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    purpose_type: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Chip {
    #[serde(deserialize_with = "de::opt_string")]
    key: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    label: Option<String>,
    #[serde(deserialize_with = "de::vec")]
    features: Vec<String>,
    #[serde(deserialize_with = "de::vec")]
    purpose_types: Vec<String>,
    #[serde(deserialize_with = "de::opt_bool")]
    show_when_on: Option<bool>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Switch {
    #[serde(deserialize_with = "de::opt_bool")]
    is_enabled: Option<bool>,
    #[serde(deserialize_with = "de::opt")]
    base_library: Option<BaseLibrary>,
}

impl Switch {
    fn library_on(&self) -> bool {
        self.is_enabled == Some(true) && self.base_library.as_ref().and_then(|l| l.is_library_enabled) == Some(true)
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct BaseLibrary {
    #[serde(deserialize_with = "de::opt_bool")]
    is_library_enabled: Option<bool>,
}

/// The profile's points settings (`blerpChannelPoints`), read as the extension's `profileWatchEarnOn`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct ChannelPointsSettings {
    #[serde(deserialize_with = "de::opt_bool")]
    is_enabled: Option<bool>,
    #[serde(deserialize_with = "de::opt_bool")]
    watch_earn_enabled: Option<bool>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct SoundEmotesObject {
    #[serde(deserialize_with = "de::opt_string")]
    url_key: Option<String>,
    #[serde(deserialize_with = "de::opt_bool")]
    channel_points_disabled: Option<bool>,
    #[serde(deserialize_with = "de::opt_bool")]
    beets_disabled: Option<bool>,
    #[serde(deserialize_with = "de::opt_bool")]
    extension_paused: Option<bool>,
    #[serde(deserialize_with = "de::opt_bool")]
    extension_disabled: Option<bool>,
    /// The channel's community wallet (credits viewers gifted, spent by everyone).
    #[serde(deserialize_with = "de::opt_i64")]
    channel_currency_pool: Option<i64>,
    /// Viewers may gift to the community wallet (read when the profile doesn't say).
    #[serde(deserialize_with = "de::opt_bool")]
    channel_currency_gifting_enabled: Option<bool>,
    /// A JSON scalar: `{ baseColor, inverted, pallette: { extensionColor0: { main }, … } }`.
    #[serde(deserialize_with = "de::json_or_string")]
    extension_pallette: Option<ExtensionPalette>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct ExtensionPalette {
    #[serde(deserialize_with = "de::opt")]
    pallette: Option<serde_json::Map<String, serde_json::Value>>,
}

/// The viewer's standing on a channel (`ChannelViewerEdge`).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct ViewerEdge {
    #[serde(deserialize_with = "de::opt_i64")]
    points: Option<i64>,
    /// The viewer's credits for this channel only.
    #[serde(rename = "channelCurrency", deserialize_with = "de::opt_i64")]
    channel_currency: Option<i64>,
    /// When the viewer last played a sound here (ISO time).
    #[serde(rename = "mostRecentShareOnChannel", deserialize_with = "de::opt_string")]
    most_recent_share_on_channel: Option<String>,
    /// A manual (click to claim) reward is waiting.
    #[serde(rename = "showManualButton", deserialize_with = "de::opt_bool")]
    show_manual_button: Option<bool>,
    /// About 10 minutes, ms.
    #[serde(rename = "standardMS", deserialize_with = "de::opt_i64")]
    standard_ms: Option<i64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct EarnData {
    #[serde(deserialize_with = "de::opt")]
    sound_emotes: Option<EarnSoundEmotes>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct EarnSoundEmotes {
    #[serde(deserialize_with = "de::opt")]
    earning_snoots: Option<EarningSnoots>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct EarningSnoots {
    #[serde(deserialize_with = "de::opt_i64")]
    points_incremented: Option<i64>,
    #[serde(deserialize_with = "de::opt")]
    channel_viewer_edge: Option<ViewerEdge>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct SoundsData {
    #[serde(deserialize_with = "de::opt")]
    sound_emotes: Option<SoundsSoundEmotes>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct SoundsSoundEmotes {
    #[serde(deserialize_with = "de::opt")]
    sound_emotes_featured_content_pagination: Option<FeaturedPage>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct FeaturedPage {
    #[serde(deserialize_with = "de::vec")]
    items: Vec<FeaturedItem>,
    #[serde(deserialize_with = "de::opt")]
    page_info: Option<PageInfo>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct PageInfo {
    #[serde(deserialize_with = "de::opt_i64")]
    current_page: Option<i64>,
    #[serde(deserialize_with = "de::opt_bool")]
    has_next_page: Option<bool>,
}

/// One button on the streamer's soundboard (a `SoundEmotesEdge`); a sound's is its `bite`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct FeaturedItem {
    #[serde(rename = "_id", deserialize_with = "de::opt_string")]
    id: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    bite_id: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    purpose_type: Option<String>,
    /// `BOTTOM_INFINITE_SCROLL` marks a placeholder the grid doesn't draw.
    #[serde(deserialize_with = "de::opt_string")]
    position_type: Option<String>,
    #[serde(deserialize_with = "de::vec")]
    cached_action_features: Vec<String>,
    /// Who may press it (a JSON scalar `{ rules: [{ kind, value }] }`).
    #[serde(deserialize_with = "de::json_or_string")]
    access_policy: Option<AccessPolicy>,
    #[serde(deserialize_with = "de::opt_f64")]
    cooldown_seconds: Option<f64>,
    #[serde(deserialize_with = "de::opt_string")]
    last_triggered_at: Option<String>,
    #[serde(deserialize_with = "de::opt_i64")]
    max_uses: Option<i64>,
    #[serde(deserialize_with = "de::opt_i64")]
    use_count: Option<i64>,
    #[serde(deserialize_with = "de::opt_f64")]
    audio_duration: Option<f64>,
    #[serde(deserialize_with = "de::opt_bool")]
    beets_disabled: Option<bool>,
    #[serde(deserialize_with = "de::opt")]
    tts_blerp_voice: Option<TtsVoice>,
    #[serde(deserialize_with = "de::opt")]
    visual_video_asset: Option<VideoAsset>,
    #[serde(deserialize_with = "de::opt_i64")]
    beet_amount: Option<i64>,
    #[serde(deserialize_with = "de::opt_i64")]
    channel_points_amount: Option<i64>,
    /// `"INACTIVE"` buttons are hidden by the extension.
    #[serde(deserialize_with = "de::opt_string")]
    status: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    title: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    image_url_cached: Option<String>,
    #[serde(deserialize_with = "de::opt")]
    stream_profile_item_context: Option<ItemContext>,
    #[serde(deserialize_with = "de::opt")]
    bite: Option<Bite>,
}

/// A TTS voice button (`TTSVoice`).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct TtsVoice {
    #[serde(rename = "_id", deserialize_with = "de::opt_string")]
    id: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    title: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    image_url_cached: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    preview_cached_audio_url: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    speaker_name: Option<String>,
    #[serde(deserialize_with = "de::opt")]
    image: Option<Media>,
    #[serde(deserialize_with = "de::opt")]
    stream_profile_item_context: Option<ItemContext>,
}

/// A video button (`VisualAudioVideoAsset`).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct VideoAsset {
    #[serde(rename = "_id", deserialize_with = "de::opt_string")]
    id: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    title: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    image_url: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    overlay_url: Option<String>,
    /// Seconds or ms (read as the extension: over 1000 is ms).
    #[serde(deserialize_with = "de::opt_f64")]
    duration: Option<f64>,
    #[serde(deserialize_with = "de::opt")]
    stream_profile_item_context: Option<ItemContext>,
}

/// A button's access rules (`accessPolicy`).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct AccessPolicy {
    #[serde(deserialize_with = "de::vec")]
    rules: Vec<AccessRule>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct AccessRule {
    kind: Option<serde_json::Value>,
    value: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct ItemContext {
    #[serde(deserialize_with = "de::opt")]
    stream_profile_product_info: Option<ProductInfo>,
}

/// The backend's prices and availability for one sound on this channel.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct ProductInfo {
    #[serde(deserialize_with = "de::opt_bool")]
    can_play_on_stream: Option<bool>,
    #[serde(deserialize_with = "de::opt_string")]
    button_thumbnail_url: Option<String>,
    #[serde(deserialize_with = "de::opt_i64")]
    backend_computed_channel_points: Option<i64>,
    #[serde(deserialize_with = "de::opt_bool")]
    backend_blerp_channel_points_enabled: Option<bool>,
    #[serde(deserialize_with = "de::opt_i64")]
    backend_computed_price: Option<i64>,
    #[serde(deserialize_with = "de::vec")]
    backend_computed_price_list: Vec<ListedPrice>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct ListedPrice {
    #[serde(deserialize_with = "de::opt_string")]
    currency_type: Option<String>,
    #[serde(deserialize_with = "de::opt_i64")]
    amount: Option<i64>,
}

/// A Blerp sound (`Bite`).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Bite {
    #[serde(rename = "_id", deserialize_with = "de::opt_string")]
    id: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    title: Option<String>,
    /// The viewer saved it (the heart).
    #[serde(deserialize_with = "de::opt_bool")]
    saved: Option<bool>,
    #[serde(deserialize_with = "de::opt_i64")]
    total_save_count: Option<i64>,
    /// `"PRIVATE"`: only its owner sees it.
    #[serde(deserialize_with = "de::opt_string")]
    redaction_type: Option<String>,
    #[serde(deserialize_with = "de::opt_bool")]
    owned: Option<bool>,
    #[serde(deserialize_with = "de::opt")]
    image: Option<Media>,
    #[serde(deserialize_with = "de::opt")]
    audio: Option<Media>,
    /// Milliseconds (the extension shows `audioDuration / 1e3` seconds).
    #[serde(deserialize_with = "de::opt_f64")]
    audio_duration: Option<f64>,
    #[serde(deserialize_with = "de::opt")]
    stream_profile_item_context: Option<ItemContext>,
    #[serde(deserialize_with = "de::opt")]
    sound_emotes_context: Option<SoundContext>,
}

/// `image { original { url } }` or `audio { mp3 { url } }`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Media {
    #[serde(deserialize_with = "de::opt")]
    original: Option<MediaUrl>,
    #[serde(deserialize_with = "de::opt")]
    mp3: Option<MediaUrl>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct MediaUrl {
    #[serde(deserialize_with = "de::opt_string")]
    url: Option<String>,
}

/// The sound as the streamer set it up (`soundEmotesContext(ownerId)`).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct SoundContext {
    #[serde(deserialize_with = "de::opt_i64")]
    beet_amount: Option<i64>,
    #[serde(deserialize_with = "de::opt_i64")]
    channel_points_amount: Option<i64>,
    #[serde(deserialize_with = "de::opt_bool")]
    channel_points_disabled: Option<bool>,
    #[serde(deserialize_with = "de::opt_bool")]
    beets_disabled: Option<bool>,
    #[serde(deserialize_with = "de::opt_bool")]
    can_play: Option<bool>,
    #[serde(deserialize_with = "de::opt_string")]
    image_url_cached: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    title: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct PlayData {
    #[serde(deserialize_with = "de::opt")]
    sound_emotes: Option<PlaySoundEmotes>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct PlaySoundEmotes {
    #[serde(deserialize_with = "de::opt")]
    beets_trade_to_creator_play_sound_emotes: Option<PlayReturn>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct PlayReturn {
    #[serde(deserialize_with = "de::opt_bool")]
    transaction_successful: Option<bool>,
    /// A JSON scalar; a `{ type: "GACHA", status: "SUCCESS" }` one also counts as played.
    refund_return_record: Option<serde_json::Value>,
    #[serde(deserialize_with = "de::opt")]
    blerp_points_return: Option<PointsReturn>,
    #[serde(deserialize_with = "de::opt")]
    channel_viewer_edge: Option<ViewerEdge>,
    #[serde(deserialize_with = "de::opt")]
    meta_data_pre_transaction: Option<PreTransaction>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct PointsReturn {
    #[serde(deserialize_with = "de::opt")]
    channel_points_basket: Option<ViewerEdge>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct PreTransaction {
    #[serde(deserialize_with = "de::opt_string")]
    transaction_message: Option<String>,
}

/// `{ data: { browserExtension | web: … } }`, for the curated sections, the library and the favorite toggle.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct WebData {
    #[serde(deserialize_with = "de::opt")]
    browser_extension: Option<BrowserExtensionData>,
    #[serde(deserialize_with = "de::opt")]
    web: Option<WebFields>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct BrowserExtensionData {
    #[serde(deserialize_with = "de::opt")]
    sound_emotes_curated_content_pagination: Option<CuratedPage>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct CuratedPage {
    #[serde(deserialize_with = "de::vec")]
    items: Vec<Bite>,
    #[serde(deserialize_with = "de::opt")]
    page_info: Option<PageInfo>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct WebFields {
    #[serde(deserialize_with = "de::opt")]
    tts_library_voices: Option<VoicePage>,
    #[serde(deserialize_with = "de::opt")]
    featured_voices_or_owner: Option<VoicePage>,
    #[serde(deserialize_with = "de::opt")]
    visual_audio_library: Option<VideoPage>,
    #[serde(deserialize_with = "de::opt")]
    get_created_videos_by_owner: Option<Vec<VideoAsset>>,
    #[serde(deserialize_with = "de::opt")]
    search_library_paginated: Option<LibraryPage>,
    #[serde(deserialize_with = "de::opt")]
    save_bite: Option<SavedEdge>,
    #[serde(deserialize_with = "de::opt")]
    unsave_bite: Option<SavedEdge>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct VoicePage {
    #[serde(deserialize_with = "de::vec")]
    voices: Vec<TtsVoice>,
    #[serde(deserialize_with = "de::opt_bool")]
    has_next_page: Option<bool>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct VideoPage {
    #[serde(deserialize_with = "de::vec")]
    visual_audio_videos: Vec<VideoAsset>,
    #[serde(deserialize_with = "de::opt_bool")]
    has_next_page: Option<bool>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct LibraryPage {
    #[serde(deserialize_with = "de::opt")]
    pagination_info: Option<PageInfo>,
    #[serde(deserialize_with = "de::vec")]
    values: Vec<LibraryEdge>,
}

/// One library entry: a bite edge (`bite`) or a collection edge (`group`).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct LibraryEdge {
    #[serde(rename = "_id", deserialize_with = "de::opt_string")]
    id: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    title: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    group_id: Option<String>,
    #[serde(deserialize_with = "de::opt")]
    bite: Option<Bite>,
    #[serde(deserialize_with = "de::opt")]
    group: Option<Group>,
}

/// A collection (`OrganizationalGroup`).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Group {
    #[serde(rename = "_id", deserialize_with = "de::opt_string")]
    id: Option<String>,
    #[serde(deserialize_with = "de::opt_string")]
    title: Option<String>,
    #[serde(deserialize_with = "de::opt")]
    image: Option<Media>,
    #[serde(deserialize_with = "de::opt_bool")]
    is_premium: Option<bool>,
    #[serde(deserialize_with = "de::opt_bool")]
    owned: Option<bool>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct SavedEdge {
    #[serde(deserialize_with = "de::opt")]
    bite: Option<Bite>,
}

/// One item of a channel's Blerp soundboard (`soundEmotesFeaturedContentPagination`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BlerpSound {
    /// The bite's `_id` for a sound (what a play names, `record.blerpIdToPlay`); the button's own else.
    pub id: String,
    /// Only [`BlerpKind::Sound`] plays with points here.
    pub kind: BlerpKind,
    /// Chip kinds (`contentKindsOfItem`): `cachedActionFeatures` lower-cased and `purpose:{purposeType}`.
    pub kinds: Vec<String>,
    /// The streamer's title for it, else the bite's.
    pub title: String,
    pub image_url: Option<String>,
    /// For a local preview: a sound's `audio.mp3.url`, a voice's sample, a video's file.
    pub audio_url: Option<String>,
    pub duration_ms: Option<u64>,
    /// Channel points price (`backendComputedChannelPoints`); `None` when points are off for it.
    pub points_cost: Option<i64>,
    /// Beets price, display only; `None` when Beets are off for it.
    pub beets_cost: Option<i64>,
    /// The backend lets it be played on stream now (`canPlayOnStream`, else `soundEmotesContext.canPlay`).
    pub can_play: bool,
    /// The soundboard button's own `_id`; `None` outside the grid.
    pub button_id: Option<String>,
    /// The content's own id: the bite's (same as [`Self::id`] for a sound), the TTS voice's or the video's.
    pub asset_id: Option<String>,
    /// The viewer saved it (sounds only, signed in).
    pub saved: bool,
    /// How many saved it (`totalSaveCount`).
    pub save_count: Option<i64>,
    /// Only its owner can see it (`redactionType: PRIVATE`); others never get such a sound here.
    pub private: bool,
    /// The streamer's limits on the button (use count, cooldown, who may press it), when it has any.
    pub rule: Option<BlerpRule>,
}

impl BlerpSound {
    /// The key the extension dedupes a list on (its item `_id`).
    fn dedupe_key(&self) -> &str {
        self.button_id.as_deref().unwrap_or(&self.id)
    }
}

/// A button's limits as the extension's `ButtonRulesOverlay` shows them ("3/5", "Used up", "Ready in 0:12").
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BlerpRule {
    /// Presses so far (`useCount`).
    pub used: i64,
    /// The most presses allowed (`maxUses`), when limited.
    pub limit: Option<i64>,
    /// The button's own cooldown (`cooldownSeconds`).
    pub cooldown_secs: Option<u64>,
    /// When that cooldown ends (`lastTriggeredAt` + cooldown), ms since the epoch.
    pub ready_at_ms: Option<i64>,
    /// Normalized `buttonAccessFor` keys, e.g. `platform_role:subscriber`, `subscriber_tier:tier2`, `blerp_role:editor`.
    pub access: Vec<String>,
}

/// The access keys the extension knows, with its tag and its sentence words.
const ACCESS_LABELS: [(&str, &str, &str); 4] = [
    ("platform_role:subscriber", "Subscribers", "subscribers"),
    ("subscriber_tier:tier2", "Tier 2+ subs", "tier 2 and 3 subscribers"),
    ("subscriber_tier:tier3", "Tier 3 subs", "tier 3 subscribers"),
    ("blerp_role:editor", "Editors", "editors"),
];

impl BlerpRule {
    /// Every allowed press is spent (`hasReachedUseLimit`): the tile says "Used up".
    pub fn used_up(&self) -> bool {
        self.limit.is_some_and(|limit| self.used >= limit)
    }

    /// The tile's count, `"3/5"`, when the button is limited.
    pub fn usage(&self) -> Option<String> {
        self.limit.map(|limit| format!("{}/{limit}", self.used))
    }

    /// Seconds until it can be pressed again (`cooldownSecondsLeft`): rounded up, never above the cooldown.
    pub fn ready_in_secs(&self, now_ms: i64) -> u64 {
        let (Some(at), Some(cooldown)) = (self.ready_at_ms, self.cooldown_secs) else {
            return 0;
        };
        let left = at - now_ms;
        if left <= 0 { 0 } else { ((left as u64).div_ceil(1000)).min(cooldown) }
    }

    /// The tag (`buttonAccessLabel`): "Subscribers, editors".
    pub fn access_label(&self) -> Option<String> {
        let labels: Vec<String> = self
            .access
            .iter()
            .filter_map(|key| ACCESS_LABELS.iter().find(|(k, ..)| k == key))
            .enumerate()
            .map(|(i, (_, tag, _))| if i == 0 { tag.to_string() } else { tag.to_lowercase() })
            .collect();
        (!labels.is_empty()).then(|| labels.join(", "))
    }

    /// The sentence (`buttonAccessLine`): "Only subscribers and editors can use this button".
    pub fn access_line(&self) -> Option<String> {
        let mut words: Vec<&str> = self.access.iter().filter_map(|key| ACCESS_LABELS.iter().find(|(k, ..)| k == key)).map(|(.., w)| *w).collect();
        let last = words.pop()?;
        let who = if words.is_empty() { last.to_string() } else { format!("{} and {last}", words.join(", ")) };
        Some(format!("Only {who} can use this button"))
    }
}

/// `"1:05"` / `"1:02:03"` for a cooldown's seconds, as the extension's `formatCooldownLeft`.
pub fn format_cooldown_left(secs: u64) -> String {
    let (h, m, s) = (secs / 3600, secs % 3600 / 60, secs % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

/// What a soundboard button is (its `purposeType`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum BlerpKind {
    #[default]
    Sound,
    /// A TTS voice: paid with Beets or money only (the extension hides points for it).
    Tts,
    /// A video alert.
    Video,
    /// A custom button or anything else.
    Other,
}

/// One page of a soundboard (or of a search on it, or of a curated section).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BlerpSoundPage {
    pub sounds: Vec<BlerpSound>,
    pub has_next_page: bool,
    /// `pageInfo.currentPage`, when sent; a curated section asks for this + 1 next.
    pub current_page: Option<u32>,
}

impl BlerpSoundPage {
    /// Adds the next page's sounds, leaving out the ones already listed (the extension's merge by `_id`).
    pub fn extend_unique(&mut self, next: BlerpSoundPage) {
        let mut seen: std::collections::HashSet<String> = self.sounds.iter().map(|s| s.dedupe_key().to_string()).collect();
        self.sounds.extend(next.sounds.into_iter().filter(|s| seen.insert(s.dedupe_key().to_string())));
        self.has_next_page = next.has_next_page;
        self.current_page = next.current_page.or(self.current_page);
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct BlerpLibraryPage {
    /// Sounds (or, for the Videos and Voices filters, videos and voices).
    pub sounds: Vec<BlerpSound>,
    /// Collections (All and Collections filters).
    pub collections: Vec<BlerpCollection>,
    /// Another page follows (for videos: this one was full).
    pub has_next_page: bool,
}

/// A collection in the viewer's library (an `OrganizationalGroup`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BlerpCollection {
    /// The group's id (`groupId`).
    pub id: String,
    /// The library entry's title, else the group's.
    pub title: String,
    /// The cover (`group.image.original.url`).
    pub image_url: Option<String>,
    /// A premium collection (`isPremium`).
    pub premium: bool,
    /// The viewer owns it (`owned`).
    pub owned: bool,
}

/// A sound's favorite state after the toggle.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BlerpSaved {
    pub saved: bool,
    /// How many saved it now (`totalSaveCount`).
    pub save_count: Option<i64>,
}

/// Outcome of a points play (the extension's `playOutcome`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BlerpPlayResult {
    /// `transactionSuccessful` (or a successful gacha refund record).
    pub success: bool,
    /// The viewer's points after the play (`channelViewerEdge.points`), when Blerp sent it.
    pub points: Option<i64>,
    /// Blerp's message (low balance, "Please wait 12 seconds", …; see [`parse_cooldown`]) or a transport error.
    pub error: Option<String>,
}

impl BlerpPlayResult {
    fn failed(message: impl Into<String>) -> Self {
        Self { success: false, points: None, error: Some(message.into()) }
    }
}

/// What the app needs from a channel's Blerp page (Android's `BlerpChannelInfo`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BlerpChannel {
    pub url: String,
    /// The streamer's Blerp id, which the points tick names.
    pub owner_id: Option<String>,
    /// The streamer turned channel points off: nothing to earn or show.
    pub points_disabled: bool,
    /// The viewer's balance (signed in to Blerp only).
    pub points: Option<i64>,
    /// A manual reward is waiting to be claimed on the soundboard.
    pub show_manual_button: bool,
    /// Automatic reward cadence, ms.
    pub standard_ms: Option<u64>,
    /// The streamer's active profile (`activatedProfileId`): the soundboard query names it.
    pub profile_id: Option<String>,
    /// What the channel calls its points (`blerpPointsName`), when it renamed them.
    pub points_name: Option<String>,
    /// The channel's community wallet (`channelCurrencyPool`), shown only.
    pub wallet: Option<i64>,
    /// Gifting to the community wallet is on (`gifting.isEnabled`, else `channelCurrencyGiftingEnabled`).
    pub gifting: bool,
    /// The tabs the viewer sees, in order (`TAB_*` keys; chips come in [`Self::chips`]).
    pub tabs: Vec<String>,
    /// The profile's extra tabs (`viewerSettingsSource.chips`).
    pub chips: Vec<BlerpChip>,
    /// The Blerp account signed in (`userSignedIn.username`).
    pub signed_in_as: Option<String>,
    /// Its picture (`userSignedIn.profileImage`).
    pub avatar: Option<String>,
    /// Its Beets (`userSignedIn.userWallet.beetBalance`), shown only.
    pub beets: Option<i64>,
    /// Its Blerp id (`userSignedIn._id`): the library ([`LibraryQuery::owner_id`]) is its.
    pub viewer_id: Option<String>,
    /// The soundboard's key (`soundEmotesObject.urlKey`), as in [`Self::url`].
    pub url_key: String,
    /// The streamer's Blerp username, for "{streamer} isn't live right now".
    pub streamer_name: Option<String>,
    /// Browser source connected (`browserOnline`); without it the play button shows [`Self::offline_text`].
    pub online: Option<bool>,
    /// The streamer paused the whole extension (`universalIsPaused`): "Extension is Paused".
    pub paused: bool,
    /// The soundboard is paused (`soundEmotesObject.extensionPaused`): the watch-time ticker stops.
    pub extension_paused: bool,
    /// The soundboard is off (`soundEmotesObject.extensionDisabled`).
    pub extension_disabled: bool,
    /// Ms between any two plays on the channel (`channelCooldown`).
    pub channel_cooldown_ms: Option<u64>,
    /// Ms between one viewer's plays (`userCooldown`).
    pub user_cooldown_ms: Option<u64>,
    /// When the channel's cooldown last started (`mostRecentShareChannelCooldown`), ms since the epoch.
    pub channel_share_at_ms: Option<i64>,
    /// When the viewer last played here (`channelViewerEdge.mostRecentShareOnChannel`), ms since the epoch.
    pub viewer_share_at_ms: Option<i64>,
    /// Watching earns points (`profileWatchEarnOn`); the claim button needs it.
    pub watch_earn_on: bool,
    /// The streamer turned Beets off (`soundEmotesObject.beetsDisabled`).
    pub beets_disabled: bool,
    /// The viewer's credits for this channel only (`channelViewerEdge.channelCurrency`), shown only.
    pub channel_credits: Option<i64>,
    /// The channel takes credits (`betaAccessOlmegaNewBlerp: ENABLED`): the wallet lists them even at 0.
    pub credits_enabled: bool,
    /// The streamer's colors (`soundEmotesObject.extensionPallette.pallette`); [`BlerpTheme::of`] reads them.
    pub palette: Option<BlerpPalette>,
    /// The streamer moved to the new buttons (`migratedNewButtonsContentAt`): tabs come from the chips row.
    pub migrated_chips: bool,
    /// The curated sections the streamer allows (feature on and `baseLibrary.isLibraryEnabled`), in order.
    pub libraries: Vec<CuratedKind>,
    /// The section shown under "All" with no search (`pinnedToBottomLibrary`).
    pub bottom_library: Option<CuratedKind>,
    /// Any curated section is on.
    pub library_enabled: bool,
}

/// Whole seconds left of `cooldown_ms` since `at_ms`, as the extension computes it.
fn cooldown_secs(at_ms: Option<i64>, cooldown_ms: Option<u64>, now_ms: i64) -> u64 {
    let (Some(at), Some(cooldown)) = (at_ms, cooldown_ms.filter(|c| *c > 0)) else {
        return 0;
    };
    let left = (cooldown as f64 / 1000. - (now_ms - at) as f64 / 1000.).round();
    if left > 0. { left as u64 } else { 0 }
}

impl BlerpChannel {
    /// The longer of the viewer's and the channel's cooldowns, in whole seconds (rounded).
    pub fn cooldown_left_secs(&self, now_ms: i64) -> u64 {
        if self.user_cooldown_ms.unwrap_or(0) == 0 && self.channel_cooldown_ms.unwrap_or(0) == 0 {
            return 0;
        }
        cooldown_secs(self.viewer_share_at_ms, self.user_cooldown_ms, now_ms).max(cooldown_secs(self.channel_share_at_ms, self.channel_cooldown_ms, now_ms))
    }

    /// `None` when [`Self::cooldown_left_secs`] is 0.
    pub fn cooldown_left_ms(&self, now_ms: i64) -> Option<u64> {
        if self.cooldown_left_secs(now_ms) == 0 {
            return None;
        }
        let left = |at: Option<i64>, cooldown: Option<u64>| match (at, cooldown) {
            (Some(at), Some(c)) => (c as i64 - (now_ms - at)).max(0) as u64,
            _ => 0,
        };
        Some(left(self.viewer_share_at_ms, self.user_cooldown_ms).max(left(self.channel_share_at_ms, self.channel_cooldown_ms)))
    }

    /// The cooldown tooltip ("This channel only allows sounds to be played every 20 sec and …").
    pub fn cooldown_text(&self) -> String {
        let secs = |ms: Option<u64>| ms.unwrap_or(0) as f64 / 1000.;
        format!(
            "This channel only allows sounds to be played every {} sec and individuals to play sounds every {} sec.",
            secs(self.channel_cooldown_ms),
            secs(self.user_cooldown_ms)
        )
    }

    /// `streamOfflineCopy`: "{streamer} isn't live right now", or for the streamer "Your browser source isn't connected".
    pub fn offline_text(&self) -> String {
        let own = self.viewer_id.is_some() && self.viewer_id == self.owner_id;
        if own {
            return "Your browser source isn\u{2019}t connected".into();
        }
        format!("{} isn\u{2019}t live right now", self.streamer_name.as_deref().unwrap_or("The streamer"))
    }

    /// Signed in, live, points on and watch-earn on.
    pub fn can_claim(&self) -> bool {
        self.viewer_id.is_some() && self.online == Some(true) && !self.points_disabled && self.watch_earn_on
    }

    /// No tab and no search: [`Self::bottom_library`]; searching "All": every allowed section;
    /// otherwise the tab's own.
    pub fn library_sections(&self, tab: &str, searching: bool) -> Vec<CuratedKind> {
        let all = tab.is_empty() || tab == TAB_ALL;
        self.libraries
            .iter()
            .copied()
            .filter(|kind| match (all, searching) {
                (true, false) => self.bottom_library == Some(*kind),
                (true, true) => true,
                (false, _) => kind.tab() == tab,
            })
            .collect()
    }
}

/// The streamer's extension colors (`extensionColor0` … `extensionColor10`, each its `main`, as hex).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BlerpPalette {
    /// `extensionColor0` … `extensionColor10` by index.
    pub colors: [Option<String>; 11],
}

impl BlerpPalette {
    pub fn color(&self, n: usize) -> Option<&str> {
        self.colors.get(n).and_then(|c| c.as_deref())
    }
}

/// Panel colors as `getExtensionThemeColors` picks them; `borderSubtle` is [`Self::border`] at 45%,
/// `scrim` [`Self::page`] at 72%.
#[derive(Debug, Clone, PartialEq)]
pub struct BlerpTheme {
    /// extensionColor2.
    pub action: String,
    /// extensionColor10.
    pub action_text: String,
    /// extensionColor6.
    pub border: String,
    /// extensionColor10.
    pub page: String,
    /// extensionColor9.
    pub surface: String,
    /// extensionColor7.
    pub surface_alt: String,
    /// extensionColor8.
    pub surface_raised: String,
    /// extensionColor5.
    pub text_muted: String,
    /// extensionColor0.
    pub text_primary: String,
    /// extensionColor3.
    pub text_secondary: String,
}

impl BlerpTheme {
    /// The theme of `palette` (the extension's defaults without one).
    pub fn of(palette: Option<&BlerpPalette>) -> Self {
        let pick = |n: usize, default: &str| palette.and_then(|p| p.color(n)).unwrap_or(default).to_string();
        let page = pick(10, "#141518");
        Self {
            action: pick(2, "#E8E9EC"),
            action_text: page.clone(),
            border: pick(6, "#5C616C"),
            surface: pick(9, "#1A1B1E"),
            surface_alt: pick(7, "#2C2E32"),
            surface_raised: pick(8, "#25272B"),
            text_muted: pick(5, "#9CA1AC"),
            text_primary: pick(0, "#ffffff"),
            text_secondary: pick(3, "#D1D4DA"),
            page,
        }
    }
}

impl Default for BlerpTheme {
    fn default() -> Self {
        Self::of(None)
    }
}

/// A soundboard tab the streamer made (`viewerSettingsSource.chips`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BlerpChip {
    pub key: String,
    pub label: String,
    /// Shown even before the content it's about was seen.
    pub always: bool,
    /// The content kinds it's about ([`BlerpSound::kinds`]).
    pub kinds: Vec<String>,
}

impl BlerpChip {
    /// Whether the tab row shows it (the extension's `getVisibleViewerChips`), given the content kinds seen.
    pub fn visible<'a>(&self, mut seen: impl Iterator<Item = &'a String>) -> bool {
        self.always || seen.any(|k| self.kinds.contains(k))
    }
}

/// How one points tick went (Android's `BlerpEarnResult`).
#[derive(Debug, Clone, PartialEq)]
pub enum EarnResult {
    Earned {
        points_incremented: Option<i64>,
        total_points: Option<i64>,
        interval_ms: Option<u64>,
        show_manual_button: bool,
    },
    /// Too soon after the last one: Blerp says how long is left (ms).
    TooEarly {
        retry_after_ms: u64,
    },
    Failed(String),
}

fn positive_ms(v: Option<i64>) -> Option<u64> {
    v.filter(|ms| *ms > 0).map(|ms| ms as u64)
}

/// The channel page's answer: `None` when the channel has no Blerp soundboard.
pub fn parse_page(body: &str) -> Result<Option<BlerpChannel>> {
    let reply: Reply<PageData> = serde_json::from_str(body).map_err(|e| Error::Decode(e.to_string()))?;
    let Some(emotes) = reply.data.and_then(|d| d.sound_emotes) else {
        return Ok(None);
    };
    let signed_in = emotes.user_signed_in;
    let Some(page) = emotes.current_streamer_page else {
        return Ok(None);
    };
    let Some(user) = page.streamer_blerp_user else {
        return Ok(None);
    };
    let object = user.sound_emotes_object.unwrap_or_default();
    let Some(key) = object.url_key.map(|k| k.trim().to_string()).filter(|k| !k.is_empty()) else {
        return Ok(None);
    };
    let edge = page.channel_viewer_edge.unwrap_or_default();
    let profile = user.activated_config_profile.unwrap_or_default();
    let tabs = profile_tabs(&profile);
    let chips = profile.viewer_settings_source.as_ref().map(|v| v.chips.iter().filter_map(chip).collect()).unwrap_or_default();
    let libraries: Vec<CuratedKind> =
        [(CuratedKind::Sounds, &profile.sound_settings), (CuratedKind::Tts, &profile.text_to_speech), (CuratedKind::Video, &profile.visual_audio)]
            .into_iter()
            .filter(|(_, switch)| switch.as_ref().is_some_and(Switch::library_on))
            .map(|(kind, _)| kind)
            .collect();
    Ok(Some(BlerpChannel {
        url: format!("{SOUNDBOARD_BASE}{}", urlencoding::encode(&key)),
        url_key: key,
        viewer_id: signed_in.as_ref().and_then(|u| non_empty(u.id.clone())),
        streamer_name: non_empty(user.username),
        online: user.browser_online,
        paused: user.universal_is_paused.unwrap_or(false),
        extension_paused: object.extension_paused.unwrap_or(false),
        extension_disabled: object.extension_disabled.unwrap_or(false),
        channel_cooldown_ms: user.channel_cooldown.filter(|c| *c > 0).map(|c| c as u64),
        user_cooldown_ms: user.user_cooldown.filter(|c| *c > 0).map(|c| c as u64),
        channel_share_at_ms: user.most_recent_share_channel_cooldown.as_deref().and_then(parse_iso_millis),
        viewer_share_at_ms: edge.most_recent_share_on_channel.as_deref().and_then(parse_iso_millis),
        watch_earn_on: watch_earn_on(profile.blerp_channel_points.as_ref()),
        beets_disabled: object.beets_disabled.unwrap_or(false),
        channel_credits: edge.channel_currency,
        credits_enabled: user.beta_access_olmega_new_blerp.as_deref() == Some("ENABLED"),
        palette: object.extension_pallette.as_ref().and_then(palette),
        migrated_chips: non_empty(user.migrated_new_buttons_content_at).is_some(),
        bottom_library: profile.pinned_to_bottom_library.as_deref().and_then(CuratedKind::from_library_key),
        library_enabled: !libraries.is_empty(),
        libraries,
        owner_id: user.id.filter(|id| !id.is_empty()),
        points_disabled: object.channel_points_disabled.unwrap_or(false),
        points: edge.points,
        show_manual_button: edge.show_manual_button.unwrap_or(false),
        standard_ms: positive_ms(edge.standard_ms),
        profile_id: non_empty(user.activated_profile_id).or_else(|| non_empty(profile.id)),
        points_name: non_empty(user.blerp_points_name),
        wallet: object.channel_currency_pool,
        gifting: profile
            .gifting
            .as_ref()
            .and_then(|g| g.is_enabled)
            .unwrap_or(object.channel_currency_gifting_enabled.unwrap_or(false)),
        tabs,
        chips,
        avatar: signed_in.as_ref().and_then(|u| u.profile_image.as_ref()).and_then(|i| i.original.as_ref()).and_then(|o| non_empty(o.url.clone())),
        beets: signed_in.as_ref().and_then(|u| u.user_wallet.as_ref()).and_then(|w| w.beet_balance).map(|b| b as i64),
        signed_in_as: signed_in.and_then(|u| non_empty(u.username).or(non_empty(u.id))),
    }))
}

/// `profileWatchEarnOn`: `watchEarnEnabled` when set, else on unless the settings exist without it.
fn watch_earn_on(settings: Option<&ChannelPointsSettings>) -> bool {
    match settings {
        Some(ChannelPointsSettings { watch_earn_enabled: Some(on), .. }) => *on,
        Some(ChannelPointsSettings { is_enabled: Some(_), .. }) => false,
        _ => true,
    }
}

/// The palette's `main` colors; `None` when it names none.
fn palette(p: &ExtensionPalette) -> Option<BlerpPalette> {
    let colors = p.pallette.as_ref()?;
    let mut palette = BlerpPalette::default();
    for (n, slot) in palette.colors.iter_mut().enumerate() {
        *slot = colors
            .get(&format!("extensionColor{n}"))
            .and_then(|c| c.get("main"))
            .and_then(|m| m.as_str())
            .map(str::trim)
            .filter(|m| !m.is_empty())
            .map(str::to_string);
    }
    palette.colors.iter().any(Option::is_some).then_some(palette)
}

/// The profile's viewer features (else All and Sound); Sound, TTS and Video only when enabled.
fn profile_tabs(profile: &ConfigProfile) -> Vec<String> {
    let on = |s: &Option<Switch>| s.as_ref().and_then(|s| s.is_enabled).unwrap_or(false);
    let has = |purpose: &str| profile.settings_source.as_ref().is_some_and(|s| s.features.iter().any(|f| f.purpose_type.as_deref() == Some(purpose)));
    let listed: Vec<String> = profile
        .viewer_settings_source
        .as_ref()
        .map(|v| v.features.iter().filter_map(|f| non_empty(f.section.clone()).or_else(|| non_empty(f.name.clone()))).collect())
        .filter(|l: &Vec<String>| !l.is_empty())
        .unwrap_or_else(|| vec![TAB_ALL.into(), TAB_SOUND.into()]);
    let mut tabs: Vec<String> = Vec::new();
    for tab in listed {
        let keep = match tab.as_str() {
            TAB_ALL | TAB_OTHER => true,
            TAB_SOUND => has(TAB_SOUND) && on(&profile.sound_settings),
            TAB_TTS => has(TAB_TTS) && on(&profile.text_to_speech),
            TAB_VIDEO => has(TAB_VIDEO) && on(&profile.visual_audio),
            _ => false,
        };
        if keep && !tabs.contains(&tab) {
            tabs.push(tab);
        }
    }
    if !tabs.iter().any(|t| t == TAB_ALL) {
        tabs.insert(0, TAB_ALL.into());
    }
    tabs
}

fn chip(c: &Chip) -> Option<BlerpChip> {
    let key = non_empty(c.key.clone()).filter(|k| !BUILT_IN_TABS.contains(&k.as_str()))?;
    let mut kinds: Vec<String> = c.features.iter().map(|f| f.trim().to_lowercase()).filter(|f| !f.is_empty()).collect();
    kinds.extend(c.purpose_types.iter().map(|p| format!("purpose:{p}")));
    Some(BlerpChip { label: non_empty(c.label.clone()).unwrap_or_else(|| key.clone()), key, always: c.show_when_on == Some(true), kinds })
}

/// The points tick's answer (`status` is the HTTP status).
pub fn parse_earn(status: u16, body: &str) -> EarnResult {
    let reply: Option<Reply<EarnData>> = serde_json::from_str(body).ok();
    let error = reply.as_ref().and_then(|r| r.errors.as_ref()).and_then(|e| e.first()).map(|e| e.message.clone().unwrap_or_default());
    if let Some(error) = error {
        return match parse_cooldown(&error) {
            Some(retry_after_ms) => EarnResult::TooEarly { retry_after_ms },
            None => EarnResult::Failed(error),
        };
    }
    if !(200..300).contains(&status) {
        return EarnResult::Failed(format!("HTTP {status}"));
    }
    let Some(reply) = reply else {
        return EarnResult::Failed("unreadable answer".into());
    };
    let result = reply.data.and_then(|d| d.sound_emotes).and_then(|s| s.earning_snoots).unwrap_or_default();
    let edge = result.channel_viewer_edge.unwrap_or_default();
    EarnResult::Earned {
        points_incremented: result.points_incremented,
        total_points: edge.points,
        interval_ms: positive_ms(edge.standard_ms),
        show_manual_button: edge.show_manual_button.unwrap_or(false),
    }
}

fn non_empty(s: Option<String>) -> Option<String> {
    s.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// The purpose types of the grid's library placeholders (the extension's `LIBRARY_TYPES`).
const LIBRARY_PURPOSES: [&str; 3] = ["SOUND_LIBRARY", "TTS_LIBRARY", "VISUAL_AUDIO_LIBRARY"];

/// `None` for what the extension hides: `INACTIVE`, `canPlayOnStream: false`, placeholders,
/// someone else's private sound.
fn sound_from_item(item: FeaturedItem) -> Option<BlerpSound> {
    let button = item.stream_profile_item_context.clone().and_then(|c| c.stream_profile_product_info).unwrap_or_default();
    if item.status.as_deref() == Some("INACTIVE") || button.can_play_on_stream == Some(false) {
        return None;
    }
    if item.position_type.as_deref() == Some("BOTTOM_INFINITE_SCROLL") || item.purpose_type.as_deref().is_some_and(|p| LIBRARY_PURPOSES.contains(&p)) {
        return None;
    }
    let private = item.bite.as_ref().is_some_and(|b| b.redaction_type.as_deref() == Some("PRIVATE"));
    if private && item.bite.as_ref().and_then(|b| b.owned) != Some(true) {
        return None;
    }
    let rule = rule_of(&item);
    let button_id = non_empty(item.id.clone());
    let mut kinds: Vec<String> = item.cached_action_features.iter().map(|f| f.trim().to_lowercase()).filter(|f| !f.is_empty()).collect();
    if let Some(purpose) = non_empty(item.purpose_type.clone()) {
        kinds.push(format!("purpose:{purpose}"));
    }
    let listed_beets = |p: &ProductInfo| p.backend_computed_price_list.iter().find(|p| p.currency_type.as_deref() == Some("BEETS")).and_then(|p| p.amount);
    let Some(bite) = item.bite.clone() else {
        return other_from_item(item, button, kinds).map(|s| BlerpSound { rule, button_id, ..s });
    };
    let id = non_empty(bite.id).or_else(|| non_empty(item.bite_id))?;
    let product = bite.stream_profile_item_context.and_then(|c| c.stream_profile_product_info).unwrap_or_default();
    let context = bite.sound_emotes_context.unwrap_or_default();
    // The extension's isBlerpPointsDisabledForBite: the backend's switch wins over the context's.
    let points_disabled = match product.backend_blerp_channel_points_enabled.or(button.backend_blerp_channel_points_enabled) {
        Some(enabled) => !enabled,
        None => context.channel_points_disabled.unwrap_or(false),
    };
    // Its resolveCustomButtonRawAmounts for "BLERP_POINTS": the first number of these.
    let points =
        product.backend_computed_channel_points.or(button.backend_computed_channel_points).or(item.channel_points_amount).or(context.channel_points_amount);
    let beets = listed_beets(&product)
        .or(listed_beets(&button))
        .or(product.backend_computed_price)
        .or(button.backend_computed_price)
        .or(context.beet_amount)
        .or(item.beet_amount);
    let can_play = match (product.can_play_on_stream.or(button.can_play_on_stream), context.can_play) {
        (None, None) => true,
        (a, b) => a == Some(true) || b == Some(true),
    };
    Some(BlerpSound {
        id: id.clone(),
        kind: BlerpKind::Sound,
        kinds,
        title: non_empty(item.title).or_else(|| non_empty(context.title)).or_else(|| non_empty(bite.title)).unwrap_or_default(),
        image_url: non_empty(item.image_url_cached)
            .or_else(|| non_empty(button.button_thumbnail_url))
            .or_else(|| non_empty(context.image_url_cached))
            .or_else(|| non_empty(bite.image.and_then(|m| m.original).and_then(|u| u.url))),
        audio_url: non_empty(bite.audio.and_then(|m| m.mp3).and_then(|u| u.url)),
        duration_ms: bite.audio_duration.or(item.audio_duration).filter(|ms| ms.is_finite() && *ms > 0.).map(|ms| ms.round() as u64),
        points_cost: if points_disabled { None } else { points.filter(|p| *p >= 0) },
        beets_cost: if context.beets_disabled.or(item.beets_disabled).unwrap_or(false) { None } else { beets.filter(|b| *b >= 0) },
        can_play,
        button_id,
        asset_id: Some(id),
        saved: bite.saved.unwrap_or(false),
        save_count: bite.total_save_count,
        private,
        rule,
    })
}

/// `None` when the button has no limits.
fn rule_of(item: &FeaturedItem) -> Option<BlerpRule> {
    let limit = item.max_uses.filter(|m| *m > 0);
    let cooldown_secs = item.cooldown_seconds.filter(|c| c.is_finite() && *c > 0.).map(|c| c.ceil() as u64);
    let access = access_keys(item.access_policy.as_ref());
    if limit.is_none() && cooldown_secs.is_none() && access.is_empty() {
        return None;
    }
    let triggered = item.last_triggered_at.as_deref().and_then(parse_iso_millis);
    let ready_at_ms = match (triggered, item.cooldown_seconds.filter(|c| c.is_finite() && *c > 0.)) {
        (Some(at), Some(c)) => Some(at + (c * 1000.).round() as i64),
        _ => None,
    };
    Some(BlerpRule { used: item.use_count.unwrap_or(0).max(0), limit, cooldown_secs, ready_at_ms, access })
}

/// `kind:value` lowered, known keys only; a broader subscriber rule hides the narrower tiers.
fn access_keys(policy: Option<&AccessPolicy>) -> Vec<String> {
    let text = |v: &Option<serde_json::Value>| match v {
        Some(serde_json::Value::String(s)) => s.trim().to_lowercase(),
        Some(serde_json::Value::Null) | None => String::new(),
        Some(other) => other.to_string().trim().to_lowercase(),
    };
    let mut keys: Vec<String> = policy.map(|p| p.rules.iter().map(|r| format!("{}:{}", text(&r.kind), text(&r.value))).collect()).unwrap_or_default();
    keys.retain(|k| ACCESS_LABELS.iter().any(|(known, ..)| known == k));
    let has = |keys: &[String], k: &str| keys.iter().any(|x| x == k);
    if has(&keys, "platform_role:subscriber") {
        keys.retain(|k| k != "subscriber_tier:tier2" && k != "subscriber_tier:tier3");
    }
    if has(&keys, "subscriber_tier:tier2") {
        keys.retain(|k| k != "subscriber_tier:tier3");
    }
    ACCESS_LABELS.iter().map(|(k, ..)| k.to_string()).filter(|k| has(&keys, k)).collect()
}

/// Shown with its Beets price, never played with points (TTS can't use points; a video needs
/// its display picked on Blerp).
fn other_from_item(item: FeaturedItem, button: ProductInfo, kinds: Vec<String>) -> Option<BlerpSound> {
    let purpose = item.purpose_type.as_deref().unwrap_or_default();
    let beets = button
        .backend_computed_price_list
        .iter()
        .find(|p| p.currency_type.as_deref() == Some("BEETS"))
        .and_then(|p| p.amount)
        .or(button.backend_computed_price)
        .or(item.beet_amount);
    let mut sound = BlerpSound {
        id: non_empty(item.id.clone())?,
        kind: BlerpKind::Other,
        kinds,
        title: non_empty(item.title.clone()).unwrap_or_default(),
        image_url: non_empty(item.image_url_cached.clone()).or_else(|| non_empty(button.button_thumbnail_url.clone())),
        audio_url: None,
        duration_ms: item.audio_duration.filter(|ms| ms.is_finite() && *ms > 0.).map(|ms| ms.round() as u64),
        points_cost: None,
        beets_cost: if item.beets_disabled.unwrap_or(false) { None } else { beets.filter(|b| *b >= 0) },
        can_play: button.can_play_on_stream != Some(false),
        button_id: non_empty(item.id.clone()),
        asset_id: None,
        saved: false,
        save_count: None,
        private: false,
        rule: None,
    };
    if let Some(voice) = item.tts_blerp_voice.filter(|_| purpose == "TTS" || item.visual_video_asset.is_none()) {
        sound.kind = BlerpKind::Tts;
        sound.asset_id = non_empty(voice.id.clone());
        if sound.title.is_empty() {
            sound.title = non_empty(voice.title).unwrap_or_default();
        }
        sound.image_url = sound.image_url.or_else(|| non_empty(voice.image_url_cached));
        sound.audio_url = non_empty(voice.preview_cached_audio_url);
        sound.duration_ms = None;
    } else if let Some(video) = item.visual_video_asset {
        sound.kind = BlerpKind::Video;
        sound.asset_id = non_empty(video.id.clone());
        if sound.title.is_empty() {
            sound.title = non_empty(video.title).unwrap_or_default();
        }
        sound.image_url = sound.image_url.or_else(|| non_empty(video.image_url));
        sound.audio_url = non_empty(video.overlay_url);
        if let Some(d) = video.duration.filter(|d| d.is_finite() && *d > 0.) {
            sound.duration_ms = Some(if d > 1000. { d.round() as u64 } else { (d * 1000.).round() as u64 });
        }
    } else if purpose == "TTS" {
        sound.kind = BlerpKind::Tts;
    } else if purpose == "VISUAL_AUDIO" {
        sound.kind = BlerpKind::Video;
    }
    Some(sound)
}

/// A GraphQL error is an error; a `null` soundboard is an empty page.
pub fn parse_sounds(body: &str) -> Result<BlerpSoundPage> {
    let reply: Reply<SoundsData> = serde_json::from_str(body).map_err(|e| Error::Decode(e.to_string()))?;
    let page = reply.data.and_then(|d| d.sound_emotes).and_then(|s| s.sound_emotes_featured_content_pagination);
    let Some(page) = page else {
        if let Some(message) = reply.errors.as_ref().and_then(|e| e.first()).and_then(|e| e.message.clone()) {
            return Err(Error::Other(format!("Blerp: {message}")));
        }
        return Ok(BlerpSoundPage::default());
    };
    let mut sounds = BlerpSoundPage::default();
    sounds.extend_unique(BlerpSoundPage {
        sounds: page.items.into_iter().filter_map(sound_from_item).collect(),
        has_next_page: page.page_info.as_ref().and_then(|p| p.has_next_page).unwrap_or(false),
        current_page: page.page_info.and_then(|p| p.current_page).and_then(|p| u32::try_from(p).ok()),
    });
    Ok(sounds)
}

/// A GraphQL answer's `data`, or its first error as an [`Error::Other`]; `None` without either.
fn web_data(body: &str) -> Result<Option<WebData>> {
    let reply: Reply<WebData> = serde_json::from_str(body).map_err(|e| Error::Decode(e.to_string()))?;
    match reply.data {
        Some(data) => Ok(Some(data)),
        None => match reply.errors.as_ref().and_then(|e| e.first()).and_then(|e| e.message.clone()) {
            Some(message) => Err(Error::Other(format!("Blerp: {message}"))),
            None => Ok(None),
        },
    }
}

/// A bite outside the grid (a curated or library one) as the extension draws it: a `SOUND` item of it.
fn sound_from_bite(bite: Bite) -> Option<BlerpSound> {
    let item = FeaturedItem {
        purpose_type: Some("SOUND".into()),
        stream_profile_item_context: bite.stream_profile_item_context.clone(),
        bite: Some(bite),
        ..Default::default()
    };
    sound_from_item(item).map(|s| BlerpSound { button_id: None, ..s })
}

/// A TTS voice (curated or the viewer's own): its sample to preview, a Beets price, never points.
fn sound_from_voice(voice: TtsVoice) -> Option<BlerpSound> {
    let item = FeaturedItem {
        id: voice.id.clone(),
        purpose_type: Some("TTS".into()),
        title: non_empty(voice.title.clone()).or_else(|| non_empty(voice.speaker_name.clone())),
        image_url_cached: non_empty(voice.image_url_cached.clone()).or_else(|| non_empty(voice.image.clone().and_then(|m| m.original).and_then(|u| u.url))),
        stream_profile_item_context: voice.stream_profile_item_context.clone(),
        tts_blerp_voice: Some(voice),
        ..Default::default()
    };
    sound_from_item(item).map(|s| BlerpSound { button_id: None, ..s })
}

fn sound_from_video(video: VideoAsset) -> Option<BlerpSound> {
    let item = FeaturedItem {
        id: video.id.clone(),
        purpose_type: Some("VISUAL_AUDIO".into()),
        stream_profile_item_context: video.stream_profile_item_context.clone(),
        visual_video_asset: Some(video),
        ..Default::default()
    };
    sound_from_item(item).map(|s| BlerpSound { button_id: None, ..s })
}

/// A GraphQL error is an error; no data is an empty page.
pub fn parse_curated(kind: CuratedKind, body: &str) -> Result<BlerpSoundPage> {
    let Some(data) = web_data(body)? else {
        return Ok(BlerpSoundPage::default());
    };
    let mut page = BlerpSoundPage::default();
    let next = match kind {
        CuratedKind::Sounds => {
            let Some(p) = data.browser_extension.and_then(|b| b.sound_emotes_curated_content_pagination) else {
                return Ok(page);
            };
            BlerpSoundPage {
                sounds: p.items.into_iter().filter_map(sound_from_bite).collect(),
                has_next_page: p.page_info.as_ref().and_then(|i| i.has_next_page).unwrap_or(false),
                current_page: p.page_info.and_then(|i| i.current_page).and_then(|c| u32::try_from(c).ok()),
            }
        }
        CuratedKind::Tts => {
            let Some(p) = data.web.and_then(|w| w.tts_library_voices) else {
                return Ok(page);
            };
            BlerpSoundPage {
                sounds: p.voices.into_iter().filter_map(sound_from_voice).collect(),
                has_next_page: p.has_next_page.unwrap_or(false),
                current_page: None,
            }
        }
        CuratedKind::Video => {
            let Some(p) = data.web.and_then(|w| w.visual_audio_library) else {
                return Ok(page);
            };
            BlerpSoundPage {
                sounds: p.visual_audio_videos.into_iter().filter_map(sound_from_video).collect(),
                has_next_page: p.has_next_page.unwrap_or(false),
                current_page: None,
            }
        }
    };
    page.extend_unique(next);
    Ok(page)
}

/// Videos have no next-page flag: a full page means there may be more.
pub fn parse_library(q: &LibraryQuery, body: &str) -> Result<BlerpLibraryPage> {
    let Some(web) = web_data(body)?.and_then(|d| d.web) else {
        return Ok(BlerpLibraryPage::default());
    };
    let mut page = BlerpLibraryPage::default();
    let mut sounds = BlerpSoundPage::default();
    match q.filter {
        LibraryFilter::Videos => {
            let videos = web.get_created_videos_by_owner.unwrap_or_default();
            page.has_next_page = videos.len() as u32 >= q.size();
            sounds.extend_unique(BlerpSoundPage { sounds: videos.into_iter().filter_map(sound_from_video).collect(), ..Default::default() });
        }
        LibraryFilter::Voices => {
            let voices = web.featured_voices_or_owner.unwrap_or_default();
            page.has_next_page = voices.has_next_page.unwrap_or(false);
            sounds.extend_unique(BlerpSoundPage { sounds: voices.voices.into_iter().filter_map(sound_from_voice).collect(), ..Default::default() });
        }
        _ => {
            let library = web.search_library_paginated.unwrap_or_default();
            page.has_next_page = library.pagination_info.and_then(|i| i.has_next_page).unwrap_or(false);
            let mut bites = Vec::new();
            for edge in library.values {
                if let Some(group) = edge.group {
                    let Some(id) = non_empty(edge.group_id).or_else(|| non_empty(group.id.clone())) else {
                        continue;
                    };
                    page.collections.push(BlerpCollection {
                        id,
                        title: non_empty(edge.title).or_else(|| non_empty(group.title)).unwrap_or_default(),
                        image_url: non_empty(group.image.and_then(|m| m.original).and_then(|u| u.url)),
                        premium: group.is_premium.unwrap_or(false),
                        owned: group.owned.unwrap_or(false),
                    });
                } else if let Some(bite) = edge.bite {
                    bites.extend(sound_from_bite(bite));
                }
            }
            sounds.extend_unique(BlerpSoundPage { sounds: bites, ..Default::default() });
        }
    }
    page.sounds = sounds.sounds;
    Ok(page)
}

/// The favorite toggle's answer; without the bite, Blerp's error ("User not signed in!", …).
pub fn parse_save(body: &str) -> Result<BlerpSaved> {
    let reply: Reply<WebData> = serde_json::from_str(body).map_err(|e| Error::Decode(e.to_string()))?;
    let web = reply.data.and_then(|d| d.web).unwrap_or_default();
    let Some(bite) = web.save_bite.or(web.unsave_bite).and_then(|e| e.bite) else {
        let message = reply.errors.as_ref().and_then(|e| e.first()).and_then(|e| e.message.clone());
        return Err(Error::Other(format!("Blerp: {}", message.unwrap_or_else(|| "no answer".into()))));
    };
    Ok(BlerpSaved { saved: bite.saved.unwrap_or(false), save_count: bite.total_save_count })
}

/// The extension's "Copy Product Link" URL (`buildExtensionProductUrl`); `None` without an id.
pub fn sound_page_url(channel: &BlerpChannel, sound: &BlerpSound) -> Option<String> {
    let key = if channel.url_key.is_empty() { channel.streamer_name.clone()? } else { channel.url_key.clone() };
    let mut url = url::Url::parse(WEB_HOST).ok()?;
    url.set_path(&format!("/x/{}", encode_uri_component(&key)));
    {
        let mut query = url.query_pairs_mut();
        let mut put = |name: &str, value: Option<&str>| {
            if let Some(v) = value.map(str::trim).filter(|v| !v.is_empty()) {
                query.append_pair(name, v);
            }
        };
        let title = Some(sound.title.as_str());
        let image = sound.image_url.as_deref();
        match sound.kind {
            BlerpKind::Other => {
                put("product", Some("CUSTOM_BUTTON"));
                put("buttonId", Some(sound.button_id.as_deref()?));
                put("title", title);
                put("imageUrl", image);
                put("price", sound.beets_cost.map(|p| p.to_string()).as_deref());
                put("points", sound.points_cost.map(|p| p.to_string()).as_deref());
            }
            kind => {
                let product = match kind {
                    BlerpKind::Tts => "TTS",
                    BlerpKind::Video => "VISUAL_AUDIO",
                    _ => "SOUND",
                };
                put("product", Some(product));
                put("itemId", Some(sound.asset_id.as_deref().unwrap_or(&sound.id)));
                put("title", title);
                put("imageUrl", image);
                if kind == BlerpKind::Video {
                    put("overlayUrl", sound.audio_url.as_deref());
                }
            }
        }
    }
    Some(url.to_string())
}

/// JavaScript's `encodeURIComponent`.
fn encode_uri_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Read as the extension's `playOutcome`; `status` is the HTTP status.
pub fn parse_play(status: u16, body: &str) -> BlerpPlayResult {
    let reply: Option<Reply<PlayData>> = serde_json::from_str(body).ok();
    if let Some(error) = reply.as_ref().and_then(|r| r.errors.as_ref()).and_then(|e| e.first()) {
        return BlerpPlayResult::failed(error.message.clone().filter(|m| !m.trim().is_empty()).unwrap_or_else(|| UNCONFIRMED_PLAY.into()));
    }
    if !(200..300).contains(&status) {
        return BlerpPlayResult::failed(format!("HTTP {status}"));
    }
    let Some(reply) = reply else {
        return BlerpPlayResult::failed("unreadable answer");
    };
    let Some(play) = reply.data.and_then(|d| d.sound_emotes).and_then(|s| s.beets_trade_to_creator_play_sound_emotes) else {
        return BlerpPlayResult::failed(UNCONFIRMED_PLAY);
    };
    let gacha = play.refund_return_record.as_ref().is_some_and(|r| r["type"] == "GACHA" && r["status"] == "SUCCESS");
    let points =
        play.channel_viewer_edge.and_then(|e| e.points).or_else(|| play.blerp_points_return.and_then(|r| r.channel_points_basket).and_then(|e| e.points));
    if play.transaction_successful == Some(true) || gacha {
        return BlerpPlayResult { success: true, points, error: None };
    }
    let message = non_empty(play.meta_data_pre_transaction.and_then(|m| m.transaction_message));
    BlerpPlayResult { success: false, points, error: Some(message.unwrap_or_else(|| UNCONFIRMED_PLAY.into())) }
}

/// The wait in "Cannot increment points yet! Please wait 22.111 seconds.", in ms.
pub fn parse_cooldown(message: &str) -> Option<u64> {
    let lower = message.to_ascii_lowercase();
    let mut words = lower.split_whitespace();
    while let Some(word) = words.next() {
        if word != "wait" {
            continue;
        }
        let number = words.next()?;
        if !words.next().is_some_and(|w| w.starts_with("second")) {
            return None;
        }
        let seconds: f64 = number.parse().ok().filter(|s: &f64| s.is_finite() && *s >= 0.)?;
        return Some((seconds * 1000.) as u64);
    }
    None
}

/// The Blerp session's JWT in a raw cookie header, matched on shape (not on the cookie's name).
pub fn session_token(cookies: &str) -> Option<String> {
    cookies.split(';').find_map(|pair| {
        let (_, value) = pair.trim().split_once('=')?;
        let value = value.trim();
        (value.starts_with("eyJ") && value.matches('.').count() == 2).then(|| value.to_string())
    })
}

/// `(Authorization, Cookie)` for a session's cookie header.
fn credentials(cookies: Option<&str>) -> (Option<String>, Option<String>) {
    let cookies = cookies.map(str::trim).filter(|c| !c.is_empty());
    (cookies.and_then(session_token).map(|t| format!("Bearer {t}")), cookies.map(str::to_string))
}

impl KickApi {
    /// `None` without a soundboard; `cookies` (the Blerp session's cookie header) adds the viewer's balance.
    pub async fn blerp_channel(&self, kick_username: &str, cookies: Option<&str>) -> Result<Option<BlerpChannel>> {
        let (authorization, cookie) = credentials(cookies);
        let reply = self.http().send(Endpoint::GetBlerpUsername { authorization, cookie, body: page_body(kick_username) }.request()).await?;
        if !reply.is_success() {
            return Err(Error::Status { status: reply.status, body: reply.body });
        }
        parse_page(&reply.body)
    }

    /// One watch-time points tick on the channel of Blerp id `owner_id`, as the signed-in viewer.
    pub async fn blerp_earn(&self, owner_id: &str, cookies: Option<&str>) -> EarnResult {
        let (authorization, cookie) = credentials(cookies);
        if cookie.is_none() {
            return EarnResult::Failed("not signed in to Blerp".into());
        }
        match self.http().send(Endpoint::EarnSnoots { authorization, cookie, body: earn_body(owner_id) }.request()).await {
            Ok(reply) => parse_earn(reply.status, &reply.body),
            Err(e) => EarnResult::Failed(e.to_string()),
        }
    }

    /// Claims the channel's bonus (gift button, `manualEarn`): earns points, never spends.
    pub async fn blerp_claim(&self, owner_id: &str, cookies: Option<&str>) -> EarnResult {
        let (authorization, cookie) = credentials(cookies);
        if cookie.is_none() {
            return EarnResult::Failed("not signed in to Blerp".into());
        }
        let body = earn_body_with(owner_id, true);
        match self.http().send(Endpoint::EarnSnoots { authorization, cookie, body }.request()).await {
            Ok(reply) => parse_earn(reply.status, &reply.body),
            Err(e) => EarnResult::Failed(e.to_string()),
        }
    }

    /// `cookies` makes prices and availability the viewer's own.
    pub async fn blerp_sounds(&self, query: &SoundQuery, cookies: Option<&str>) -> Result<BlerpSoundPage> {
        self.blerp_sound_page(sounds_body(query), cookies).await
    }

    /// Works signed out; `cookies` makes prices and saves the viewer's own.
    pub async fn blerp_curated(&self, query: &CuratedQuery, cookies: Option<&str>) -> Result<BlerpSoundPage> {
        let body = self.blerp_graphql(curated_body(query), cookies).await?;
        parse_curated(query.kind, &body)
    }

    pub async fn blerp_library(&self, query: &LibraryQuery, cookies: Option<&str>) -> Result<BlerpLibraryPage> {
        if cookies.map(str::trim).is_none_or(str::is_empty) {
            return Err(Error::Other("not signed in to Blerp".into()));
        }
        let body = self.blerp_graphql(library_body(query), cookies).await?;
        parse_library(query, &body)
    }

    /// The extension's heart; spends nothing.
    pub async fn blerp_save(&self, bite_id: &str, save: bool, cookies: Option<&str>) -> Result<BlerpSaved> {
        if cookies.map(str::trim).is_none_or(str::is_empty) {
            return Err(Error::Other("not signed in to Blerp".into()));
        }
        if bite_id.trim().is_empty() {
            return Err(Error::Other("invalid sound".into()));
        }
        let body = self.blerp_graphql(save_body(bite_id, save), cookies).await?;
        parse_save(&body)
    }

    /// Posts a GraphQL body; a GraphQL error on a non-2xx answer keeps its message.
    async fn blerp_graphql(&self, body: String, cookies: Option<&str>) -> Result<String> {
        let (authorization, cookie) = credentials(cookies);
        let reply = self.http().send(Endpoint::BlerpSoundboard { authorization, cookie, body }.request()).await?;
        if !reply.is_success() {
            return Err(match web_data(&reply.body) {
                Err(e @ Error::Other(_)) => e,
                _ => Error::Status { status: reply.status, body: reply.body },
            });
        }
        Ok(reply.body)
    }

    async fn blerp_sound_page(&self, body: String, cookies: Option<&str>) -> Result<BlerpSoundPage> {
        let (authorization, cookie) = credentials(cookies);
        let reply = self.http().send(Endpoint::BlerpSoundboard { authorization, cookie, body }.request()).await?;
        if !reply.is_success() {
            // A GraphQL error comes back on a 400 too: keep its message.
            return Err(match parse_sounds(&reply.body) {
                Err(e @ Error::Other(_)) => e,
                _ => Error::Status { status: reply.status, body: reply.body },
            });
        }
        parse_sounds(&reply.body)
    }

    /// Always pays with channel points. Send the listed price: if it moved, Blerp answers with an
    /// error ("price changed") and the list should be fetched again.
    pub async fn blerp_play_with_points(&self, streamer_id: &str, sound_id: &str, cost: i64, cookies: Option<&str>) -> BlerpPlayResult {
        let (authorization, cookie) = credentials(cookies);
        if cookie.is_none() {
            return BlerpPlayResult::failed("not signed in to Blerp");
        }
        if streamer_id.trim().is_empty() || sound_id.trim().is_empty() || cost < 0 {
            return BlerpPlayResult::failed("invalid sound");
        }
        let body = play_points_body(streamer_id, sound_id, cost);
        match self.http().send(Endpoint::BlerpSoundboard { authorization, cookie, body }.request()).await {
            Ok(reply) => parse_play(reply.status, &reply.body),
            Err(e) => BlerpPlayResult::failed(e.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bodies() {
        let page: serde_json::Value = serde_json::from_str(&page_body("eddie")).unwrap();
        assert_eq!(page["operationName"], "viewerBrowserExtension");
        assert_eq!(page["variables"]["kickUsername"], "eddie");
        assert!(page["query"].as_str().unwrap().contains("currentStreamerPage(kickUsername: $kickUsername)"));
        let earn: serde_json::Value = serde_json::from_str(&earn_body("65ab")).unwrap();
        assert_eq!(earn["operationName"], "earnSomeSnoots");
        assert_eq!(earn["variables"]["channelOwnerId"], "65ab");
        assert_eq!(earn["variables"]["manualEarn"], false);
    }

    #[test]
    fn channel_page() {
        let body = r#"{"data":{"soundEmotes":{"currentStreamerPage":{
            "streamerBlerpUser":{"_id":"6123abc","soundEmotesObject":{"urlKey":"streamer-key","channelPointsDisabled":false}},
            "channelViewerEdge":{"points":1250,"showManualButton":true,"standardMS":600000,"manualMS":1500000}}}}}"#;
        let channel = parse_page(body).unwrap().unwrap();
        assert_eq!(
            channel,
            BlerpChannel {
                url: "https://blerp.com/x/streamer-key".into(),
                url_key: "streamer-key".into(),
                watch_earn_on: true,
                owner_id: Some("6123abc".into()),
                points_disabled: false,
                points: Some(1250),
                show_manual_button: true,
                standard_ms: Some(600_000),
                tabs: vec![TAB_ALL.into()],
                ..Default::default()
            }
        );
        // Signed out: no viewer edge.
        let body = r#"{"data":{"soundEmotes":{"currentStreamerPage":{
            "streamerBlerpUser":{"_id":"6123abc","soundEmotesObject":{"urlKey":"k","channelPointsDisabled":true}},
            "channelViewerEdge":null}}}}"#;
        let channel = parse_page(body).unwrap().unwrap();
        assert!(channel.points_disabled);
        assert_eq!((channel.points, channel.show_manual_button, channel.standard_ms), (None, false, None));
    }

    #[test]
    fn channel_profile() {
        let body = r#"{"data":{"soundEmotes":{"currentStreamerPage":{
            "streamerBlerpUser":{"_id":"s1","blerpPointsName":"Snoots","activatedProfileId":"prof1",
              "soundEmotesObject":{"urlKey":"k","channelPointsDisabled":false,"channelCurrencyPool":420,"channelCurrencyGiftingEnabled":false},
              "activatedConfigProfile":{"_id":"prof1","gifting":{"isEnabled":true},
                "settingsSource":{"features":[{"purposeType":"SOUND"},{"purposeType":"TTS"},{"purposeType":"VISUAL_AUDIO"}]},
                "viewerSettingsSource":{
                  "features":[{"name":"All","section":"ALL"},{"name":"Sounds","section":"SOUND"},{"name":"TTS","section":"TTS"},
                              {"name":"Video","section":"VISUAL_AUDIO"},{"name":"Other","section":"OTHER"}],
                  "chips":[{"key":"memes","label":"Memes","features":["Meme"],"purposeTypes":["SOUND"],"showWhenOn":false},
                           {"key":"ALL","label":"x"},{"key":"pinned","label":null,"showWhenOn":true}]},
                "soundSettings":{"isEnabled":true},"textToSpeech":{"isEnabled":false},"visualAudio":{"isEnabled":true}}},
            "channelViewerEdge":null},
            "userSignedIn":{"_id":"u1","username":"viewer"}}}}"#;
        let c = parse_page(body).unwrap().unwrap();
        assert_eq!(c.profile_id.as_deref(), Some("prof1"));
        assert_eq!(c.points_name.as_deref(), Some("Snoots"));
        assert_eq!(c.wallet, Some(420));
        assert!(c.gifting, "the profile's gifting setting wins");
        assert_eq!(c.signed_in_as.as_deref(), Some("viewer"));
        // TTS is off in the profile: no tab for it.
        assert_eq!(c.tabs, vec!["ALL", "SOUND", "VISUAL_AUDIO", "OTHER"]);
        assert_eq!(c.chips.len(), 2, "a built-in key isn't a chip");
        assert_eq!(c.chips[0], BlerpChip { key: "memes".into(), label: "Memes".into(), always: false, kinds: vec!["meme".into(), "purpose:SOUND".into()] });
        assert_eq!((c.chips[1].label.as_str(), c.chips[1].always), ("pinned", true));
        let seen = ["purpose:SOUND".to_string()];
        assert!(c.chips[0].visible(seen.iter()));
        assert!(!c.chips[0].visible([].iter()));
        assert!(c.chips[1].visible([].iter()));
    }

    #[test]
    fn no_soundboard() {
        assert_eq!(parse_page(r#"{"data":{"soundEmotes":{"currentStreamerPage":null}}}"#).unwrap(), None);
        assert_eq!(parse_page(r#"{"data":{"soundEmotes":{"currentStreamerPage":{"streamerBlerpUser":null}}}}"#).unwrap(), None);
        let empty_key = r#"{"data":{"soundEmotes":{"currentStreamerPage":{"streamerBlerpUser":{"_id":"1","soundEmotesObject":{"urlKey":""}}}}}}"#;
        assert_eq!(parse_page(empty_key).unwrap(), None);
        assert_eq!(parse_page(r#"{"errors":[{"message":"x"}],"data":null}"#).unwrap(), None);
        assert!(parse_page("<html>").is_err());
    }

    #[test]
    fn earn_answers() {
        let body = r#"{"data":{"soundEmotes":{"earningSnoots":{"pointsIncremented":50,
            "channelViewerEdge":{"_id":"e","points":1300,"lastIncrementedAt":"2026-01-01T00:00:00Z","showManualButton":false,"standardMS":600000,"manualMS":1500000}}}}}"#;
        assert_eq!(
            parse_earn(200, body),
            EarnResult::Earned { points_incremented: Some(50), total_points: Some(1300), interval_ms: Some(600_000), show_manual_button: false }
        );
        let early = r#"{"errors":[{"message":"Cannot increment points yet! Please wait 22.111 seconds."}],"data":null}"#;
        assert_eq!(parse_earn(200, early), EarnResult::TooEarly { retry_after_ms: 22_111 });
        // A GraphQL error on a 400 is still read.
        assert_eq!(parse_earn(400, early), EarnResult::TooEarly { retry_after_ms: 22_111 });
        assert_eq!(parse_earn(200, r#"{"errors":[{"message":"Unauthorized"}]}"#), EarnResult::Failed("Unauthorized".into()));
        assert!(matches!(parse_earn(502, "Bad gateway"), EarnResult::Failed(_)));
        assert!(matches!(parse_earn(200, "nope"), EarnResult::Failed(_)));
    }

    #[test]
    fn sound_bodies() {
        let q = SoundQuery { streamer_id: "65ab".into(), profile_id: Some("p1".into()), page: 1, per_page: 12, ..Default::default() };
        let list: serde_json::Value = serde_json::from_str(&sounds_body(&q)).unwrap();
        assert_eq!(list["operationName"], "webExtensionGetFeaturedBites");
        let v = &list["variables"];
        assert_eq!((v["page"].clone(), v["perPage"].clone(), v["streamerId"].clone()), (json!(1), json!(12), json!("65ab")));
        assert_eq!(v["configProfileId"], "p1");
        assert_eq!(v["purposeTypes"], json!([]));
        assert_eq!(v["addedTypes"], json!(["FEATURED"]));
        assert_eq!(v["sortOverride"], "LEX_DESC_REAL");
        assert!(v.get("viewerChip").is_none() && v.get("searchTerm").is_none());
        let query = list["query"].as_str().unwrap();
        assert!(query.contains("userId: $streamerId") && query.contains("configProfileIdOverride: $configProfileId"));
        assert!(query.contains("soundEmotesContext(ownerId: $streamerId)"));

        let tts = SoundQuery { tab: TAB_TTS.into(), search: Some(" bruh ".into()), page: 2, ..q.clone() };
        let v: serde_json::Value = serde_json::from_str(&sounds_body(&tts)).unwrap();
        assert_eq!(v["variables"]["purposeTypes"], json!(["TTS"]));
        assert_eq!(v["variables"]["addedTypes"], json!(["FEATURED", "ADDED"]));
        assert_eq!(v["variables"]["searchTerm"], "bruh");
        assert_eq!(v["variables"]["page"], 2);

        let other = SoundQuery { tab: TAB_OTHER.into(), visible_chips: vec!["memes".into()], ..q.clone() };
        let v: serde_json::Value = serde_json::from_str(&sounds_body(&other)).unwrap();
        assert_eq!(v["variables"]["purposeTypes"], json!(["OTHER"]));
        assert_eq!(v["variables"]["viewerChip"], "OTHER");
        assert_eq!(v["variables"]["excludeChipKeys"], json!(["memes"]));
        let other_alone = SoundQuery { tab: TAB_OTHER.into(), ..q.clone() };
        let v: serde_json::Value = serde_json::from_str(&sounds_body(&other_alone)).unwrap();
        assert!(v["variables"].get("viewerChip").is_none());

        let chip = SoundQuery { tab: "memes".into(), search: Some("  ".into()), profile_id: None, ..q };
        let v: serde_json::Value = serde_json::from_str(&sounds_body(&chip)).unwrap();
        assert_eq!(v["variables"]["purposeTypes"], json!([]));
        assert_eq!(v["variables"]["viewerChip"], "memes");
        assert!(v["variables"].get("searchTerm").is_none() && v["variables"].get("configProfileId").is_none());
    }

    #[test]
    fn play_body_pays_with_points_only() {
        let play: serde_json::Value = serde_json::from_str(&play_points_body("65ab", "bite1", 250)).unwrap();
        assert_eq!(play["operationName"], "soundEmotesBeetsTradeToCreator");
        let vars = &play["variables"];
        assert_eq!(vars["platformOverride"], "BROWSER_EXTENSION");
        assert_eq!(vars["extensionPlatform"], "KICK");
        assert_eq!(
            vars["record"],
            json!({
                "blerpIdToPlay": "bite1",
                "soundEmotesStreamerId": "65ab",
                "biteCost": "250",
                "currencyType": "BLERP_POINTS",
                "shareType": "BLERP",
                "blast": {},
            })
        );
        // Nothing that could pay another way.
        for key in ["creatorCheckoutPayment", "recordBitsBlerp", "recordBitsTTS", "subTier", "testAudio"] {
            assert!(vars.get(key).is_none(), "{key}");
        }
        let query = play["query"].as_str().unwrap();
        assert!(query.contains("beetsTradeToCreatorPlaySoundEmotes(record: $record"));
        assert!(!query.contains("creatorCheckoutPayment"));
    }

    const SOUNDS: &str = r#"{"data":{"soundEmotes":{"soundEmotesFeaturedContentPagination":{
        "items":[
          {"_id":"edge1","biteId":"bite1","beetAmount":40,"channelPointsAmount":300,"status":"ACTIVE","title":"Bruh",
           "imageUrlCached":"https://cdn.blerp.com/thumb/bruh.webp",
           "streamProfileItemContext":{"streamProfileProductInfo":{"_id":"p1","canPlayOnStream":true}},
           "bite":{"_id":"bite1","title":"bruh sound effect",
             "image":{"original":{"url":"https://cdn.blerp.com/bruh.png"}},
             "audio":{"mp3":{"url":"https://audio.blerp.com/bruh.mp3"}},
             "audioDuration":1250.4,
             "streamProfileItemContext":{"streamProfileProductInfo":{"_id":"p1","canPlayOnStream":true,
               "backendComputedChannelPoints":250,"backendBlerpChannelPointsEnabled":true,"backendComputedPrice":35,
               "backendComputedPriceList":[{"currencyType":"BEETS","amount":30,"fullAmount":40},{"currencyType":"BLERP_POINTS","amount":250}]}},
             "soundEmotesContext":{"_id":"c1","beetAmount":40,"channelPointsAmount":300,"channelPointsDisabled":false,
               "beetsDisabled":false,"canPlay":true,"imageUrlCached":null,"title":"Bruh"}}},
          {"_id":"edge2","biteId":"bite2","beetAmount":20,"channelPointsAmount":100,"status":"ACTIVE","title":null,"imageUrlCached":null,
           "streamProfileItemContext":null,
           "bite":{"_id":"bite2","title":"Vine boom","image":{"original":{"url":"https://cdn.blerp.com/boom.png"}},
             "audio":{"mp3":{"url":"https://audio.blerp.com/boom.mp3"}},"audioDuration":900,
             "streamProfileItemContext":{"streamProfileProductInfo":{"_id":"p2","canPlayOnStream":false,
               "backendComputedChannelPoints":100,"backendBlerpChannelPointsEnabled":false,"backendComputedPrice":20,"backendComputedPriceList":null}},
             "soundEmotesContext":{"_id":"c2","beetAmount":20,"channelPointsAmount":100,"channelPointsDisabled":false,
               "beetsDisabled":true,"canPlay":false,"imageUrlCached":null,"title":null}}},
          {"_id":"edge3","biteId":null,"status":"ACTIVE","title":"TTS","purposeType":"TTS","beetAmount":50,"bite":null,
           "cachedActionFeatures":["Voice"],
           "ttsBlerpVoice":{"_id":"v1","title":"Narrator","imageUrlCached":"https://cdn.blerp.com/v.png","previewCachedAudioUrl":"https://audio.blerp.com/v.mp3"}},
          {"_id":"edge4","biteId":"bite4","status":"INACTIVE","title":"Off","bite":{"_id":"bite4","title":"off"}},
          {"_id":"edge5","biteId":"bite5","status":"ACTIVE","title":"Hidden",
           "streamProfileItemContext":{"streamProfileProductInfo":{"_id":"p5","canPlayOnStream":false}},"bite":{"_id":"bite5"}},
          {"_id":"edge6","biteId":"bite6","channelPointsAmount":75,"status":"ACTIVE","title":"Old",
           "bite":{"_id":"bite6","title":"old one","audio":null,"audioDuration":null,"streamProfileItemContext":null,
             "soundEmotesContext":{"channelPointsAmount":80,"channelPointsDisabled":true,"beetAmount":10}}}
        ],
        "pageInfo":{"currentPage":1,"pageCount":3,"itemCount":30,"hasNextPage":true}}}}}"#;

    #[test]
    fn soundboard() {
        let page = parse_sounds(SOUNDS).unwrap();
        assert!(page.has_next_page);
        assert_eq!(page.sounds.len(), 4, "no INACTIVE or unavailable button");
        assert_eq!(
            page.sounds[0],
            BlerpSound {
                id: "bite1".into(),
                kind: BlerpKind::Sound,
                kinds: vec![],
                title: "Bruh".into(),
                image_url: Some("https://cdn.blerp.com/thumb/bruh.webp".into()),
                audio_url: Some("https://audio.blerp.com/bruh.mp3".into()),
                duration_ms: Some(1250),
                points_cost: Some(250),
                beets_cost: Some(30),
                can_play: true,
                button_id: Some("edge1".into()),
                asset_id: Some("bite1".into()),
                saved: false,
                save_count: None,
                private: false,
                rule: None,
            }
        );
        // Points switched off by the backend, Beets by the streamer, and not playable right now.
        let boom = &page.sounds[1];
        assert_eq!((boom.id.as_str(), boom.title.as_str()), ("bite2", "Vine boom"));
        assert_eq!(boom.image_url.as_deref(), Some("https://cdn.blerp.com/boom.png"));
        assert_eq!((boom.points_cost, boom.beets_cost, boom.can_play), (None, None, false));
        let tts = &page.sounds[2];
        assert_eq!((tts.id.as_str(), tts.kind, tts.title.as_str()), ("edge3", BlerpKind::Tts, "TTS"));
        assert_eq!(tts.kinds, vec!["voice", "purpose:TTS"]);
        assert_eq!(tts.audio_url.as_deref(), Some("https://audio.blerp.com/v.mp3"));
        assert_eq!((tts.points_cost, tts.beets_cost), (None, Some(50)));
        // No product info: the context's switch decides, the button's own price is the fallback.
        let old = &page.sounds[3];
        assert_eq!((old.title.as_str(), old.audio_url.as_deref(), old.duration_ms), ("Old", None, None));
        assert_eq!((old.points_cost, old.beets_cost, old.can_play), (None, Some(10), true));
    }

    #[test]
    fn soundboard_edges() {
        let empty = r#"{"data":{"soundEmotes":{"soundEmotesFeaturedContentPagination":{"items":[],"pageInfo":{"hasNextPage":false}}}}}"#;
        assert_eq!(parse_sounds(empty).unwrap(), BlerpSoundPage::default());
        assert_eq!(parse_sounds(r#"{"data":{"soundEmotes":null}}"#).unwrap(), BlerpSoundPage::default());
        let error = parse_sounds(r#"{"errors":[{"message":"Variable \"$streamerId\" of required type \"MongoID!\" was not provided."}]}"#);
        assert!(matches!(error, Err(Error::Other(m)) if m.contains("streamerId")));
        assert!(parse_sounds("<html>").is_err());
    }

    #[test]
    fn play_answers() {
        let ok = r#"{"data":{"soundEmotes":{"beetsTradeToCreatorPlaySoundEmotes":{"transactionSuccessful":true,
            "refundReturnRecord":null,"blerpPointsReturn":null,
            "channelViewerEdge":{"_id":"e","points":1050},
            "metaDataPreTransaction":{"_id":"m","transactionState":"COMPLETED","transactionMessage":null}}}}}"#;
        assert_eq!(parse_play(200, ok), BlerpPlayResult { success: true, points: Some(1050), error: None });
        // The balance from the points basket when the edge is missing.
        let basket = r#"{"data":{"soundEmotes":{"beetsTradeToCreatorPlaySoundEmotes":{"transactionSuccessful":true,
            "blerpPointsReturn":{"channelPointsBasket":{"_id":"e","points":800}},"channelViewerEdge":null}}}}"#;
        assert_eq!(parse_play(200, basket).points, Some(800));
        let gacha = r#"{"data":{"soundEmotes":{"beetsTradeToCreatorPlaySoundEmotes":{"transactionSuccessful":false,
            "refundReturnRecord":{"type":"GACHA","status":"SUCCESS"}}}}}"#;
        assert!(parse_play(200, gacha).success);
        let cooldown = r#"{"errors":[{"message":"Please wait 12 seconds before playing another sound."}],"data":null}"#;
        let failed = parse_play(400, cooldown);
        assert!(!failed.success);
        assert_eq!(parse_cooldown(failed.error.as_deref().unwrap()), Some(12_000));
        let refused = r#"{"data":{"soundEmotes":{"beetsTradeToCreatorPlaySoundEmotes":{"transactionSuccessful":false,
            "channelViewerEdge":{"_id":"e","points":20},"metaDataPreTransaction":{"transactionMessage":"Not enough points"}}}}}"#;
        assert_eq!(parse_play(200, refused), BlerpPlayResult { success: false, points: Some(20), error: Some("Not enough points".into()) });
        let unclear = r#"{"data":{"soundEmotes":{"beetsTradeToCreatorPlaySoundEmotes":null}}}"#;
        assert_eq!(parse_play(200, unclear).error.as_deref(), Some(UNCONFIRMED_PLAY));
        assert_eq!(parse_play(502, "Bad gateway").error.as_deref(), Some("HTTP 502"));
        assert!(!parse_play(200, "nope").success);
    }

    #[test]
    fn cooldowns() {
        assert_eq!(parse_cooldown("Please wait 3 seconds"), Some(3_000));
        assert_eq!(parse_cooldown("please WAIT 0.5 Seconds."), Some(500));
        assert_eq!(parse_cooldown("wait for it"), None);
        assert_eq!(parse_cooldown("Unauthorized"), None);
    }

    #[test]
    fn session_tokens() {
        let jwt = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.c2ln";
        assert_eq!(session_token(&format!("_ga=GA1.2.3; blerp_session={jwt}; other=1")).as_deref(), Some(jwt));
        assert_eq!(session_token("a=eyJnotajwt; b=c.d"), None);
        assert_eq!(credentials(Some(&format!("t={jwt}"))), (Some(format!("Bearer {jwt}")), Some(format!("t={jwt}"))));
        assert_eq!(credentials(Some("  ")), (None, None));
        assert_eq!(credentials(None), (None, None));
    }

    const CHANNEL: &str = r##"{"data":{"soundEmotes":{"currentStreamerPage":{
        "streamerBlerpUser":{"_id":"s1","username":"jahrein","activatedProfileId":"p1","browserOnline":true,
          "universalIsPaused":false,"userCooldown":20000,"channelCooldown":10000,
          "mostRecentShareChannelCooldown":"2026-12-25T23:49:44.752Z","betaAccessOlmegaNewBlerp":"ENABLED",
          "migratedNewButtonsContentAt":"2025-07-06T15:06:01.531Z",
          "soundEmotesObject":{"urlKey":"jah rein","channelPointsDisabled":false,"beetsDisabled":true,"extensionPaused":true,
            "extensionDisabled":false,"channelCurrencyPool":0,
            "extensionPallette":{"inverted":true,"baseColor":"#1b644e","pallette":{"extensionColor0":{"main":"#dbf5ed"},
              "extensionColor2":{"main":"#93e1ca"},"extensionColor10":{"main":"#0a1f19","light":"#fff"},"extensionColor4":{"main":""}}}},
          "activatedConfigProfile":{"_id":"p1","pinnedToBottomLibrary":"TTS_LIBRARY",
            "blerpChannelPoints":{"isEnabled":true,"watchEarnEnabled":null},
            "soundSettings":{"isEnabled":true,"baseLibrary":{"isLibraryEnabled":true}},
            "textToSpeech":{"isEnabled":true,"baseLibrary":{"isLibraryEnabled":true}},
            "visualAudio":{"isEnabled":false,"baseLibrary":{"isLibraryEnabled":true}}}},
        "channelViewerEdge":{"points":10,"channelCurrency":250,"mostRecentShareOnChannel":"2026-12-25T23:49:50.000Z"}},
        "userSignedIn":{"_id":"u1","username":"viewer"}}}}"##;

    #[test]
    fn channel_extras() {
        let c = parse_page(CHANNEL).unwrap().unwrap();
        assert_eq!((c.url.as_str(), c.url_key.as_str()), ("https://blerp.com/x/jah%20rein", "jah rein"));
        assert_eq!((c.streamer_name.as_deref(), c.viewer_id.as_deref()), (Some("jahrein"), Some("u1")));
        assert_eq!((c.online, c.paused, c.extension_paused, c.extension_disabled), (Some(true), false, true, false));
        assert_eq!((c.user_cooldown_ms, c.channel_cooldown_ms), (Some(20_000), Some(10_000)));
        let channel_at = parse_iso_millis("2026-12-25T23:49:44.752Z").unwrap();
        let viewer_at = parse_iso_millis("2026-12-25T23:49:50.000Z").unwrap();
        assert_eq!((c.channel_share_at_ms, c.viewer_share_at_ms), (Some(channel_at), Some(viewer_at)));
        // The profile has points settings without watchEarnEnabled: off, as the extension reads it.
        assert!(!c.watch_earn_on);
        assert!(!c.can_claim());
        assert!(c.beets_disabled && c.credits_enabled && c.migrated_chips);
        assert_eq!(c.channel_credits, Some(250));
        // Video is off in the profile: no section for it, whatever its library says.
        assert_eq!(c.libraries, vec![CuratedKind::Sounds, CuratedKind::Tts]);
        assert_eq!(c.bottom_library, Some(CuratedKind::Tts));
        assert!(c.library_enabled);
        assert_eq!(c.library_sections(TAB_ALL, false), vec![CuratedKind::Tts]);
        assert_eq!(c.library_sections("", true), vec![CuratedKind::Sounds, CuratedKind::Tts]);
        assert_eq!(c.library_sections(TAB_SOUND, false), vec![CuratedKind::Sounds]);
        assert_eq!(c.library_sections(TAB_VIDEO, true), vec![]);

        let palette = c.palette.clone().unwrap();
        assert_eq!((palette.color(0), palette.color(2), palette.color(4), palette.color(10)), (Some("#dbf5ed"), Some("#93e1ca"), None, Some("#0a1f19")));
        let theme = BlerpTheme::of(Some(&palette));
        assert_eq!(
            (theme.text_primary.as_str(), theme.action.as_str(), theme.page.as_str(), theme.action_text.as_str()),
            ("#dbf5ed", "#93e1ca", "#0a1f19", "#0a1f19")
        );
        assert_eq!(theme.surface, "#1A1B1E", "the extension's default where the palette has none");
        assert_eq!(BlerpTheme::default().text_primary, "#ffffff");

        assert_eq!(c.offline_text(), "jahrein isn\u{2019}t live right now");
        let own = BlerpChannel { owner_id: Some("u1".into()), ..c.clone() };
        assert_eq!(own.offline_text(), "Your browser source isn\u{2019}t connected");
        assert_eq!(c.cooldown_text(), "This channel only allows sounds to be played every 10 sec and individuals to play sounds every 20 sec.");
    }

    #[test]
    fn cooldown_left() {
        let c = parse_page(CHANNEL).unwrap().unwrap();
        let viewer_at = c.viewer_share_at_ms.unwrap();
        let channel_at = c.channel_share_at_ms.unwrap();
        // 5 s after the viewer's play: 15 s of theirs left (the channel's 10 s ended at +4.752 s).
        assert_eq!(c.cooldown_left_secs(viewer_at + 5_000), 15);
        assert_eq!(c.cooldown_left_ms(viewer_at + 5_000), Some(15_000));
        // Rounded as the extension: 0.4 s left shows no cooldown at all.
        assert_eq!(c.cooldown_left_secs(viewer_at + 19_600), 0);
        assert_eq!(c.cooldown_left_ms(viewer_at + 19_600), None);
        assert_eq!(c.cooldown_left_secs(viewer_at + 19_400), 1);
        assert_eq!(c.cooldown_left_ms(viewer_at + 60_000), None);
        // Only the channel's cooldown (another viewer played).
        let fresh = BlerpChannel { viewer_share_at_ms: None, ..c.clone() };
        assert_eq!(fresh.cooldown_left_secs(channel_at + 3_000), 7);
        // No cooldown set: never cooling.
        let none = BlerpChannel { user_cooldown_ms: None, channel_cooldown_ms: None, ..c };
        assert_eq!((none.cooldown_left_secs(viewer_at), none.cooldown_left_ms(viewer_at)), (0, None));
    }

    #[test]
    fn watch_earn_rule() {
        let on = |e: Option<bool>, w: Option<bool>| watch_earn_on(Some(&ChannelPointsSettings { is_enabled: e, watch_earn_enabled: w }));
        assert!(watch_earn_on(None));
        assert!(on(None, None));
        assert!(on(Some(true), Some(true)));
        assert!(!on(None, Some(false)));
        assert!(!on(Some(true), None));
        assert!(!on(Some(false), None));
    }

    const GRID: &str = r#"{"data":{"soundEmotes":{"soundEmotesFeaturedContentPagination":{
        "items":[
          {"_id":"e1","biteId":"b1","status":"ACTIVE","title":"Fav","purposeType":"SOUND","useCount":2,"maxUses":5,
           "cooldownSeconds":30,"lastTriggeredAt":"2026-12-25T12:00:00.000Z",
           "accessPolicy":"{\"rules\":[{\"kind\":\"Subscriber_Tier\",\"value\":\"TIER3\"},{\"kind\":\"blerp_role\",\"value\":\"editor\"},{\"kind\":\"x\",\"value\":1}]}",
           "bite":{"_id":"b1","title":"fav","saved":true,"totalSaveCount":12,"redactionType":"NONE","owned":false}},
          {"_id":"e2","status":"ACTIVE","purposeType":"SOUND","positionType":"BOTTOM_INFINITE_SCROLL","bite":{"_id":"b2"}},
          {"_id":"e3","status":"ACTIVE","purposeType":"SOUND_LIBRARY","title":"All Sounds"},
          {"_id":"e4","status":"ACTIVE","purposeType":"SOUND","bite":{"_id":"b4","redactionType":"PRIVATE","owned":false}},
          {"_id":"e5","status":"ACTIVE","purposeType":"SOUND","bite":{"_id":"b5","title":"mine","redactionType":"PRIVATE","owned":true}},
          {"_id":"e1","biteId":"b1","status":"ACTIVE","title":"Fav again","purposeType":"SOUND","bite":{"_id":"b1"}},
          {"_id":"e6","status":"ACTIVE","purposeType":"CUSTOM_BUTTON","title":"Hydrate","beetAmount":100,"maxUses":3,"useCount":3,
           "accessPolicy":{"rules":[{"kind":"platform_role","value":"subscriber"},{"kind":"subscriber_tier","value":"tier2"}]}},
          {"_id":"e7","status":"ACTIVE","purposeType":"VISUAL_AUDIO","title":"Slap",
           "visualVideoAsset":{"_id":"v7","title":"slap","imageUrl":"https://cdn.blerp.com/v.png","overlayUrl":"https://cdn.blerp.com/v.mp4","duration":2.5}}
        ],
        "pageInfo":{"currentPage":1,"hasNextPage":false}}}}}"#;

    #[test]
    fn grid_filters_and_rules() {
        let page = parse_sounds(GRID).unwrap();
        let ids: Vec<&str> = page.sounds.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, vec!["b1", "b5", "e6", "e7"], "placeholders, others' private sounds and repeats are dropped");
        assert_eq!(page.current_page, Some(1));
        let fav = &page.sounds[0];
        assert_eq!((fav.title.as_str(), fav.saved, fav.save_count, fav.private), ("Fav", true, Some(12), false));
        assert_eq!((fav.button_id.as_deref(), fav.asset_id.as_deref()), (Some("e1"), Some("b1")));
        let rule = fav.rule.clone().unwrap();
        let at = parse_iso_millis("2026-12-25T12:00:00.000Z").unwrap();
        assert_eq!(
            rule,
            BlerpRule {
                used: 2,
                limit: Some(5),
                cooldown_secs: Some(30),
                ready_at_ms: Some(at + 30_000),
                access: vec!["subscriber_tier:tier3".into(), "blerp_role:editor".into()]
            }
        );
        assert_eq!((rule.usage().as_deref(), rule.used_up()), (Some("2/5"), false));
        assert_eq!(rule.ready_in_secs(at + 10_500), 20);
        assert_eq!(rule.ready_in_secs(at + 31_000), 0);
        assert_eq!(rule.access_label().as_deref(), Some("Tier 3 subs, editors"));
        assert_eq!(rule.access_line().as_deref(), Some("Only tier 3 subscribers and editors can use this button"));
        assert!(page.sounds[1].private, "the viewer's own private sound stays");
        let button = &page.sounds[2];
        assert_eq!((button.kind, button.button_id.as_deref(), button.asset_id.as_deref()), (BlerpKind::Other, Some("e6"), None));
        let rule = button.rule.clone().unwrap();
        assert!(rule.used_up());
        assert_eq!(rule.access, vec!["platform_role:subscriber"], "a subscriber rule covers the tiers");
        assert_eq!(rule.access_line().as_deref(), Some("Only subscribers can use this button"));
        let video = &page.sounds[3];
        assert_eq!((video.kind, video.asset_id.as_deref(), video.duration_ms), (BlerpKind::Video, Some("v7"), Some(2_500)));
        assert_eq!(format_cooldown_left(5), "0:05");
        assert_eq!(format_cooldown_left(125), "2:05");
        assert_eq!(format_cooldown_left(3_725), "1:02:05");
    }

    #[test]
    fn pages_merge_unique() {
        let mut page = parse_sounds(GRID).unwrap();
        let more = parse_sounds(SOUNDS).unwrap();
        let before = page.sounds.len();
        page.extend_unique(more.clone());
        assert_eq!(page.sounds.len(), before + more.sounds.len());
        page.extend_unique(more);
        assert_eq!(page.sounds.len(), before + 4, "the same page twice adds nothing");
        assert!(page.has_next_page);
    }

    #[test]
    fn curated_bodies() {
        let q = CuratedQuery {
            kind: CuratedKind::Sounds,
            streamer_id: "s1".into(),
            profile_id: Some("p1".into()),
            page: 0,
            seed: 42,
            search: Some("x".into()),
            ..Default::default()
        };
        let v: serde_json::Value = serde_json::from_str(&curated_body(&q)).unwrap();
        assert_eq!(v["operationName"], "soundEmotesGetCuratedBites");
        assert_eq!(v["variables"], json!({ "page": 0, "perPage": 12, "channelOwnerId": "s1", "configProfileId": "p1", "streamerId": "s1", "randomSeed": 42 }));
        assert!(v["query"].as_str().unwrap().contains("soundEmotesCuratedContentPagination(page: $page"));
        let tts = CuratedQuery { kind: CuratedKind::Tts, page: 1, search: Some(" hi ".into()), ..q.clone() };
        let v: serde_json::Value = serde_json::from_str(&curated_body(&tts)).unwrap();
        assert_eq!(v["operationName"], "voicesOnStream");
        assert_eq!(v["variables"]["searchTerm"], "hi");
        assert_eq!((v["variables"]["perPage"].clone(), v["variables"]["random"].clone()), (json!(12), json!(false)));
        assert_eq!(v["variables"]["record"], json!({ "channelOwnerId": "s1", "configProfileIdOverride": "p1" }));
        let video = CuratedQuery { kind: CuratedKind::Video, page: 1, per_page: 0, ..q };
        let v: serde_json::Value = serde_json::from_str(&curated_body(&video)).unwrap();
        assert_eq!(v["operationName"], "visualAudioLibraryQuery");
        assert_eq!(v["variables"]["perPage"], 9);
        assert_eq!(v["variables"]["useGlobalMode"], false);
        assert_eq!(v["variables"]["record"]["purposeType"], "VISUAL_AUDIO");
        assert_eq!((CuratedKind::Sounds.first_page(), CuratedKind::Tts.first_page()), (0, 1));
        assert_eq!(CuratedKind::Video.title(), "All Video");
    }

    #[test]
    fn curated_answers() {
        let sounds = r#"{"data":{"browserExtension":{"soundEmotesCuratedContentPagination":{"items":[
            {"_id":"b1","title":"Beeps","saved":false,"totalSaveCount":3,"redactionType":null,"owned":false,"audioDuration":3461,
             "image":{"original":{"url":"https://cdn.blerp.com/t.png"}},"audio":{"mp3":{"url":"https://cdn.blerp.com/a.mp3"}},
             "streamProfileItemContext":{"streamProfileProductInfo":{"_id":"x","canPlayOnStream":true,"backendComputedChannelPoints":900,
               "backendBlerpChannelPointsEnabled":true,"backendComputedPrice":42,"backendComputedPriceList":null}},
             "soundEmotesContext":{"_id":"c","channelPointsAmount":10,"channelPointsDisabled":false,"canPlay":true,"title":null}},
            {"_id":"b2","title":"gone","streamProfileItemContext":{"streamProfileProductInfo":{"_id":"y","canPlayOnStream":false}}}],
            "pageInfo":{"currentPage":0,"hasNextPage":true}}}}}"#;
        let page = parse_curated(CuratedKind::Sounds, sounds).unwrap();
        assert_eq!((page.sounds.len(), page.has_next_page, page.current_page), (1, true, Some(0)));
        let s = &page.sounds[0];
        assert_eq!((s.id.as_str(), s.kind, s.button_id.clone(), s.asset_id.as_deref()), ("b1", BlerpKind::Sound, None, Some("b1")));
        assert_eq!((s.points_cost, s.beets_cost, s.duration_ms, s.save_count), (Some(900), Some(42), Some(3461), Some(3)));
        assert_eq!(s.kinds, vec!["purpose:SOUND"]);

        let tts = r#"{"data":{"web":{"ttsLibraryVoices":{"voices":[{"_id":"v1","title":"Alduin","speakerName":null,
            "imageUrlCached":"https://cdn.blerp.com/v.png","previewCachedAudioUrl":"https://cdn.blerp.com/v.mp3",
            "streamProfileItemContext":{"streamProfileProductInfo":{"_id":"z","canPlayOnStream":true,"backendComputedPrice":25,
              "backendComputedPriceList":[{"currencyType":"BEETS","amount":20}]}}}],"hasNextPage":false,"pageCount":1}}}}"#;
        let page = parse_curated(CuratedKind::Tts, tts).unwrap();
        let v = &page.sounds[0];
        assert_eq!((v.id.as_str(), v.kind, v.title.as_str(), v.asset_id.as_deref()), ("v1", BlerpKind::Tts, "Alduin", Some("v1")));
        assert_eq!((v.audio_url.as_deref(), v.points_cost, v.beets_cost), (Some("https://cdn.blerp.com/v.mp3"), None, Some(20)));
        assert!(!page.has_next_page);

        let video = r#"{"data":{"web":{"visualAudioLibrary":{"visualAudioVideos":[{"_id":"a1","title":"tokat","duration":2.369033,
            "imageUrl":"https://cdn.blerp.com/i.png","overlayUrl":"https://cdn.blerp.com/o.mp4","visualAlertTypes":["STANDARD"],
            "streamProfileItemContext":{"streamProfileProductInfo":{"_id":"w","canPlayOnStream":true,"buttonThumbnailUrl":"https://cdn.blerp.com/i.png"}}}],
            "hasNextPage":true,"pageCount":1}}}}"#;
        let page = parse_curated(CuratedKind::Video, video).unwrap();
        let v = &page.sounds[0];
        assert_eq!((v.kind, v.duration_ms, v.audio_url.as_deref()), (BlerpKind::Video, Some(2_369), Some("https://cdn.blerp.com/o.mp4")));
        assert!(page.has_next_page);

        assert_eq!(parse_curated(CuratedKind::Sounds, r#"{"data":{"browserExtension":null}}"#).unwrap(), BlerpSoundPage::default());
        let error = parse_curated(CuratedKind::Tts, r#"{"errors":[{"message":"Cannot query field \"x\""}]}"#);
        assert!(matches!(error, Err(Error::Other(m)) if m.contains("Cannot query field")));
    }

    #[test]
    fn library_bodies() {
        let q = LibraryQuery {
            owner_id: "u1".into(),
            streamer_id: "s1".into(),
            profile_id: Some("p1".into()),
            page: 2,
            search: Some(" boom ".into()),
            ..Default::default()
        };
        let v: serde_json::Value = serde_json::from_str(&library_body(&q)).unwrap();
        assert_eq!(v["operationName"], "webGetUserLibrary");
        assert_eq!(
            v["variables"],
            json!({ "perPage": 15, "page": 2, "ownerId": "u1", "streamerId": "s1", "query": "boom", "channelOwnerId": "s1",
                    "types": ["SavedBiteEdge", "CreatedBiteEdge", "OwnedBiteEdge", "CreatedGroupEdge", "SavedGroupEdge"] })
        );
        for (filter, types) in [
            (LibraryFilter::Favorites, json!(["SavedBiteEdge"])),
            (LibraryFilter::Creations, json!(["OwnedBiteEdge", "CreatedBiteEdge"])),
            (LibraryFilter::Collections, json!(["CreatedGroupEdge", "SavedGroupEdge"])),
        ] {
            let v: serde_json::Value = serde_json::from_str(&library_body(&LibraryQuery { filter, ..q.clone() })).unwrap();
            assert_eq!(v["variables"]["types"], types, "{filter:?}");
        }
        let v: serde_json::Value = serde_json::from_str(&library_body(&LibraryQuery { filter: LibraryFilter::Videos, ..q.clone() })).unwrap();
        assert_eq!(v["operationName"], "extensionCreatedVideosLibrary");
        assert_eq!(
            (v["variables"]["limit"].clone(), v["variables"]["skip"].clone(), v["variables"]["searchQuery"].clone()),
            (json!(15), json!(30), json!("boom"))
        );
        let v: serde_json::Value = serde_json::from_str(&library_body(&LibraryQuery { filter: LibraryFilter::Voices, page: 0, ..q })).unwrap();
        assert_eq!(v["operationName"], "extensionCreatedVoicesLibrary");
        assert_eq!((v["variables"]["page"].clone(), v["variables"]["perPage"].clone()), (json!(1), json!(15)));
        assert_eq!(LibraryFilter::ALL.map(LibraryFilter::label), ["All", "Favorites", "Creations", "Collections", "Videos", "Voices"]);
    }

    #[test]
    fn library_answers() {
        let q = LibraryQuery { owner_id: "u1".into(), streamer_id: "s1".into(), ..Default::default() };
        let body = r#"{"data":{"web":{"searchLibraryPaginated":{"paginationInfo":{"currentPage":0,"hasNextPage":true},"values":[
            {"_id":"se1","title":"x","createdAt":"2026-01-01","bite":{"_id":"b1","title":"Saved one","saved":true,"totalSaveCount":4,
              "audio":{"mp3":{"url":"https://cdn.blerp.com/b1.mp3"}}}},
            {"_id":"ce1","title":"My pack","groupId":"g1","group":{"_id":"g1","title":"Pack","image":{"original":{"url":"https://cdn.blerp.com/g.png"}},"isPremium":true,"owned":true}},
            {"_id":"oe1","bite":{"_id":"b1","title":"dup"}},
            {"_id":"ce2","groupId":null,"group":null}
        ]}}}}"#;
        let page = parse_library(&q, body).unwrap();
        assert!(page.has_next_page);
        assert_eq!(page.sounds.len(), 1, "a bite both saved and owned is listed once");
        assert_eq!((page.sounds[0].id.as_str(), page.sounds[0].saved, page.sounds[0].save_count), ("b1", true, Some(4)));
        assert_eq!(
            page.collections,
            vec![BlerpCollection {
                id: "g1".into(),
                title: "My pack".into(),
                image_url: Some("https://cdn.blerp.com/g.png".into()),
                premium: true,
                owned: true
            }]
        );
        let videos = LibraryQuery { filter: LibraryFilter::Videos, per_page: 1, ..q.clone() };
        let body = r#"{"data":{"web":{"getCreatedVideosByOwner":[{"_id":"a1","title":"clip","imageUrl":"https://cdn.blerp.com/i.png","overlayUrl":"https://cdn.blerp.com/o.mp4"}]}}}"#;
        let page = parse_library(&videos, body).unwrap();
        assert_eq!((page.sounds[0].kind, page.has_next_page), (BlerpKind::Video, true));
        let voices = LibraryQuery { filter: LibraryFilter::Voices, ..q.clone() };
        let body = r#"{"data":{"web":{"featuredVoicesOrOwner":{"voices":[{"_id":"v1","title":null,"speakerName":"Me"}],"hasNextPage":false}}}}"#;
        let page = parse_library(&voices, body).unwrap();
        assert_eq!((page.sounds[0].kind, page.sounds[0].title.as_str(), page.has_next_page), (BlerpKind::Tts, "Me", false));
        assert_eq!(parse_library(&q, r#"{"data":{"web":null}}"#).unwrap(), BlerpLibraryPage::default());
    }

    #[test]
    fn save_toggle() {
        let v: serde_json::Value = serde_json::from_str(&save_body("b1", true)).unwrap();
        assert_eq!((v["operationName"].clone(), v["variables"].clone()), (json!("webSaveBite"), json!({ "biteId": "b1" })));
        assert!(v["query"].as_str().unwrap().contains("saveBite(biteId: $biteId, analytics: { data: $data })"));
        let v: serde_json::Value = serde_json::from_str(&save_body("b1", false)).unwrap();
        assert!(v["query"].as_str().unwrap().contains("unsaveBite(biteId: $biteId"));
        let saved = r#"{"data":{"web":{"saveBite":{"_id":"se","bite":{"_id":"b1","saved":true,"totalSaveCount":13}}}}}"#;
        assert_eq!(parse_save(saved).unwrap(), BlerpSaved { saved: true, save_count: Some(13) });
        let unsaved = r#"{"data":{"web":{"unsaveBite":{"_id":"se","bite":{"_id":"b1","saved":false,"totalSaveCount":12}}}}}"#;
        assert_eq!(parse_save(unsaved).unwrap(), BlerpSaved { saved: false, save_count: Some(12) });
        let refused = parse_save(r#"{"errors":[{"message":"User not signed in!"}],"data":{"web":{"saveBite":null}}}"#);
        assert!(matches!(refused, Err(Error::Other(m)) if m == "Blerp: User not signed in!"));
        assert!(matches!(parse_save(r#"{"errors":[{"message":"User not signed in!"}]}"#), Err(Error::Other(m)) if m.contains("signed in")));
    }

    #[test]
    fn product_links() {
        let channel = parse_page(CHANNEL).unwrap().unwrap();
        let grid = parse_sounds(GRID).unwrap();
        assert_eq!(sound_page_url(&channel, &grid.sounds[0]).as_deref(), Some("https://blerp.com/x/jah%20rein?product=SOUND&itemId=b1&title=Fav"));
        let video = &grid.sounds[3];
        assert_eq!(
            sound_page_url(&channel, video).as_deref(),
            Some(
                "https://blerp.com/x/jah%20rein?product=VISUAL_AUDIO&itemId=v7&title=Slap&imageUrl=https%3A%2F%2Fcdn.blerp.com%2Fv.png&overlayUrl=https%3A%2F%2Fcdn.blerp.com%2Fv.mp4"
            )
        );
        assert_eq!(
            sound_page_url(&channel, &grid.sounds[2]).as_deref(),
            Some("https://blerp.com/x/jah%20rein?product=CUSTOM_BUTTON&buttonId=e6&title=Hydrate&price=100")
        );
        let tts = BlerpSound { kind: BlerpKind::Tts, id: "edge".into(), asset_id: Some("v1".into()), title: "A b&c".into(), ..Default::default() };
        assert_eq!(sound_page_url(&channel, &tts).as_deref(), Some("https://blerp.com/x/jah%20rein?product=TTS&itemId=v1&title=A+b%26c"));
        let no_button = BlerpSound { kind: BlerpKind::Other, ..Default::default() };
        assert_eq!(sound_page_url(&channel, &no_button), None);
        assert_eq!(encode_uri_component("a b/c~*'()é"), "a%20b%2Fc~*'()%C3%A9");
    }
}
