//! Typed Kick responses, mirroring the Android app's Gson models; live chat events are in [`crate::chat::events`].
//! Every struct is `#[serde(default)]` with lenient [`de`] decoders, so a missing, `null` or mistyped
//! field degrades to its default instead of failing the whole response.

pub mod category;
pub mod channel;
pub mod chat;
pub mod clip;
pub mod common;
pub mod de;
pub mod emote;
pub mod item;
pub mod livestreams;
pub mod search;
pub mod video;

pub use category::{CategorySearchResponse, SubcategoriesResponse, TopCategory};
pub use channel::{ChannelDetail, ChatroomInfo, LivestreamDetail, LivestreamResponse, LivestreamResponseWrapper, UserDetail};
pub use chat::{ChatBadge, ChatBadgeV2, ChatHistoryResponse, ChatMessage, ChatSender, MessageKind, PinnedMessage, ReplyTo};
pub use clip::{ChannelClip, ChannelClipsResponse};
pub use common::{CategoryInfo, FlexId, ImageInfo, Pagination, ParentCategory};
pub use emote::{Emote, EmoteCategory, emote_url};
pub use item::{ChannelItem, ChannelListData};
pub use livestreams::{FollowedChannelItem, FollowedChannelsResponse, LiveStreamItem, LiveStreamsResponse, StreamChannel};
pub use search::{MultiSearchResponse, SearchResultItem};
pub use video::{ListChannelVideo, StreamPlaybackResponse, WebChannelVideo, WebChannelVideosResponse};
