//! Every Kick, Blerp and GitHub endpoint the apps call, as data; [`Endpoint::request`] builds the request.
//! Each variant mirrors one Android Retrofit method: same method, path, query names, static headers and body.

use crate::http::{BLERP_BASE, GITHUB_BASE, KICK_BASE, Method, Request, SEARCH_BASE, WEB_BASE};

fn kick(path: &str) -> String {
    format!("{KICK_BASE}{path}")
}
fn web(path: &str) -> String {
    format!("{WEB_BASE}{path}")
}
fn search(path: &str) -> String {
    format!("{SEARCH_BASE}{path}")
}
fn github(path: &str) -> String {
    format!("{GITHUB_BASE}{path}")
}
fn blerp(path: &str) -> String {
    format!("{BLERP_BASE}{path}")
}
/// A path segment, escaped.
fn seg(s: &str) -> String {
    urlencoding::encode(s).into_owned()
}
/// `kick.com/api/v2/channels/{slug}{rest}`.
fn ch(slug: &str, rest: &str) -> String {
    kick(&format!("api/v2/channels/{}{rest}", seg(slug)))
}
/// Kick's public Typesense key, as the web client sends it.
const TYPESENSE_KEY: &str = "nXIMW0iEN6sMujFYjFuhdrSwVow3pDQu";

trait Ext: Sized {
    /// A required Authorization header (skipped when empty, like [`Request::auth`]).
    fn tok(self, token: &str) -> Self;
    /// A header sent only when present, as Retrofit drops null `@Header`s.
    fn header_opt(self, name: &str, value: Option<&String>) -> Self;
    /// An empty body, so a bodiless POST still carries `Content-Length: 0` like Retrofit's.
    fn empty(self) -> Self;
    /// `Accept` plus `Content-Type: application/json` with the given body.
    fn body(self, body: &str) -> Self;
}

impl Ext for Request {
    fn tok(self, token: &str) -> Self {
        self.auth(Some(token))
    }
    fn header_opt(self, name: &str, value: Option<&String>) -> Self {
        match value {
            Some(v) => self.header(name, v.as_str()),
            None => self,
        }
    }
    fn empty(mut self) -> Self {
        self.body = Some(String::new());
        self
    }
    fn body(self, body: &str) -> Self {
        self.json(body)
    }
}

fn put(url: String) -> Request {
    Request::new(Method::Put, url)
}
fn patch(url: String) -> Request {
    Request::new(Method::Patch, url)
}
fn delete(url: String) -> Request {
    Request::new(Method::Delete, url)
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum Endpoint {
    // ---- kick.com: channels (ChannelApiService) ----
    /// GET api/v2/channels/{slug}
    GetChannel { slug: String, token: Option<String> },
    /// GET api/v2/channels/{slug}/livestream
    GetChannelLivestream { slug: String },
    /// GET api/v2/channels/followed-page?cursor (Referer kick.com/following)
    GetFollowingLiveStreams { token: String, cursor: Option<i32> },
    /// GET api/v1/user/livestreams (Referer kick.com/following)
    GetFollowingLiveStreamsV1 { token: String },
    /// GET emotes/{slug}
    GetEmotes { slug: String, token: Option<String> },
    /// GET api/v2/chatrooms/{chatroomId}/messages?nextCursor
    GetChatMessages { chatroom_id: i64, cursor: Option<String> },
    /// GET api/v2/channels/{channelSlug}/users/{userSlug}
    GetChannelUserInfo { channel_slug: String, user_slug: String, token: Option<String> },
    /// GET api/v2/channels/{slug}/me
    GetChannelUserMe { slug: String, token: String },
    /// POST api/v2/chatrooms/{chatroomId}/celebrations/{celebrationId}/action
    PostChannelCelebrationAction { chatroom_id: i64, celebration_id: String, token: String, body: String },
    /// POST api/v2/channels/{slug}/follow
    FollowChannel { slug: String, token: String },
    /// DELETE api/v2/channels/{slug}/follow
    UnfollowChannel { slug: String, token: String },
    /// PUT api/v2/user/channels/{slug}/notifications `{"enabled": bool}`: a followed channel's go-live bell.
    UpdateChannelNotifications { slug: String, token: String, enabled: bool },
    /// GET api/v2/channels/{channelId}/users/{userId}/identity
    GetChatIdentity { channel_id: i64, user_id: i64, token: Option<String> },
    /// PUT api/v2/channels/{channelId}/users/{userId}/identity
    UpdateChatIdentity { channel_id: i64, user_id: i64, token: String, body: String },
    /// GET current-viewers?ids[]
    GetCurrentViewers { livestream_id: i64 },
    /// DELETE api/v2/channels/{slug}/pinned-message
    UnpinMessage { slug: String, token: String },
    /// POST api/v2/channels/{slug}/pinned-message
    PinMessage { slug: String, token: String, body: String },
    /// DELETE api/v2/chatrooms/{chatroomId}/messages/{messageId}
    DeleteMessage { chatroom_id: i64, message_id: String, token: String },
    /// POST api/v2/channels/{slug}/bans (with a duration)
    TimeoutUser { slug: String, token: String, body: String },
    /// POST api/v2/channels/{slug}/bans (permanent)
    BanUser { slug: String, token: String, body: String },
    /// DELETE api/v2/channels/{slug}/bans/{username}
    UnbanUser { slug: String, username: String, token: String },
    /// GET api/v2/channels/{slug}/bans
    GetBans { slug: String, token: String },
    /// GET api/internal/v1/user/moderators: the channels the user moderates (cross-ban).
    UserModerators { token: String },
    /// GET api/v2/channels/followed?cursor: the sidebar's followed channels, live first.
    SidebarFollowed { cursor: Option<i64>, limit: u32, token: String },
    /// GET web.kick.com/api/v1/recommendations/channels/similar: live channels like `channel_id`.
    SimilarChannels { channel_id: i64, lang: String, limit: u32, token: String },
    /// GET web.kick.com/api/v1/recommendations/livestreams/sidebar: what Kick suggests to the user.
    SidebarSuggestions { lang: String, token: String },
    /// GET web.kick.com/api/v1/recommendations/livestreams/list?cursor: Kick's suggestions, paged.
    SuggestionsPage { lang: String, cursor: Option<String>, limit: u32, token: String },
    /// GET web.kick.com/api/v1/channels/{channelId}/unban-requests?statuses=pending&cursor&username
    UnbanRequests { channel_id: i64, cursor: Option<String>, username: Option<String>, token: String },
    /// PATCH web.kick.com/api/v1/channels/{channelId}/unban-requests/{requestId} {"status":"approved"|"rejected"}
    ResolveUnbanRequest { channel_id: i64, request_id: String, token: String, body: String },
    /// PUT api/v2/channels/{slug}/chatroom
    UpdateChatroomSettings { slug: String, token: String, body: String },
    /// PATCH api/v2/channels/{slug}/stream-info
    UpdateChannelInfo { slug: String, token: String, body: String },
    /// GET api/v2/channels/{slug}/stream-info
    GetStreamInfo { slug: String, token: Option<String> },
    /// GET api/v2/channels/{channelId}/users/{userId}/messages?cursor (Origin dashboard.kick.com)
    GetUserChatHistory { channel_id: i64, user_id: i64, token: String, referer: String, cursor: Option<String> },
    /// POST api/v2/channels/{slug}/chat-commands
    ExecuteChatCommand { slug: String, token: String, body: String },
    /// GET api/v2/channels/{slug}/rewards?is_enabled
    GetChannelRewards { slug: String, is_enabled: bool },
    /// GET api/v2/channels/{slug}/rewards (moderator, all rewards)
    GetCustomChannelRewards { slug: String, token: String },
    /// GET api/v2/channels/{slug}/redemptions?status&reward_id&next_page_token
    GetChannelRedemptions { slug: String, token: String, status: String, reward_id: Option<String>, next_page_token: Option<String> },
    /// GET api/v2/channels/{slug}/redemption-metadata
    GetRedemptionMetadata { slug: String, token: String },
    /// PATCH api/v2/channels/{slug}/rewards/{rewardId}
    PatchReward { slug: String, reward_id: String, token: String, body: String },
    /// POST api/v2/channels/{slug}/redemptions/accept
    AcceptRedemptions { slug: String, token: String, body: String },
    /// POST api/v2/channels/{slug}/redemptions/reject
    RejectRedemptions { slug: String, token: String, body: String },
    /// POST api/v2/channels/{slug}/rewards/{rewardId}/redeem
    RedeemReward { slug: String, reward_id: String, token: String, body: String },
    /// GET api/v2/channels/{slug}/points
    GetChannelPoints { slug: String, token: String },
    /// POST api/v2/channels/{slug}/polls/vote
    VoteInPoll { slug: String, token: String, body: String },
    /// POST api/v2/channels/{slug}/predictions/vote
    VoteInPrediction { slug: String, token: String, body: String },
    /// PATCH api/v2/channels/{slug}/predictions/{id} (Origin dashboard.kick.com)
    UpdatePrediction { slug: String, prediction_id: String, token: String, body: String },
    /// POST api/v2/channels/{slug}/predictions
    CreatePrediction { slug: String, token: String, body: String },
    /// GET api/v2/channels/{slug}/predictions/latest
    GetLatestPrediction { slug: String, token: Option<String> },
    /// GET api/v2/channels/{slug}/predictions/recent
    GetRecentPredictions { slug: String, token: String },
    /// GET {url} (websockets.kick.com/viewer/v1/token by default)
    GetViewerToken { url: String },
    /// POST api/v2/channels/{slug}/polls
    CreatePoll { slug: String, token: String, body: String },
    /// DELETE api/v2/channels/{slug}/polls
    DeletePoll { slug: String, token: String },
    /// GET api/v1/categories/top
    GetTopCategories,
    /// GET api/v1/subcategories?limit&page
    GetSubcategories { limit: i32, page: i32 },
    /// GET api/v1/subcategories/{slug}
    GetSubcategoryDetails { slug: String },
    /// GET api/v2/channels/{slug}/videos
    GetChannelVideos { slug: String },
    /// POST web.kick.com api/v1/clips: a draft from the live broadcast's `vod_id` or a past broadcast's `position`.
    InitiateClip { token: String, body: String },
    /// POST web.kick.com api/v1/clips/{clipId}/finalize: `{title, trim_start, trim_duration}` in seconds
    FinalizeWebClip { clip_id: String, token: String, body: String },
    /// GET api/v2/channels/{slug}/info: the channel with its live broadcast's `vod_id` (the clip's video)
    GetChannelInfo { slug: String },
    /// POST api/internal/v1/livestreams/{slug}/clips (no longer answered: 404)
    CreateClipDraft { slug: String, token: String, body: String },
    /// POST api/internal/v1/videos/{slug}/clips/{clipId}/finalize
    FinalizeClip { slug: String, clip_id: String, token: String, body: String },
    /// POST api/internal/v1/videos/{uuid}/clips (a clip from a past broadcast or a rewound stream)
    CreateVideoClipDraft { uuid: String, token: String, body: String },
    /// POST api/internal/v1/livestreams/{slug}/clips/{clipId}/finalize (a draft made from the live stream)
    FinalizeLivestreamClip { slug: String, clip_id: String, token: String, body: String },
    /// GET api/v2/channels/{slug}/clips?cursor&sort&time
    GetChannelClips { slug: String, cursor: Option<String>, sort: String, time: String },
    /// GET api/v1/channels/{slug}/links
    GetChannelLinks { slug: String },
    /// GET api/v2/clips/{clipId}/play
    GetClipPlayDetails { clip_id: String },
    /// GET api/v1/chat/{channelId}/history?start_time&cursor (on kick.com, as the service declares)
    GetChatHistoryFromTime { channel_id: i64, start_time: String, cursor: Option<String> },
    /// GET api/v1/video/{id}
    GetVideo { id: String },
    /// GET api/v2/channels/{slug}/chatroom/rules
    GetChatRules { slug: String },
    /// GET api/v2/clips?sort&time&cursor
    GetBrowseClips { sort: String, time: String, cursor: Option<String> },
    /// GET api/v2/categories/{slug}/clips?sort&time&cursor
    GetCategoryClips { slug: String, sort: String, time: String, cursor: Option<String> },
    /// GET web.kick.com api/v1/clips?sort&time&cursor (`sort`: `views` or `date`); the api/v2 lists answer empty pages.
    GetWebClips { sort: String, time: String, cursor: Option<String> },
    /// GET web.kick.com api/v1/categories/{categoryId}/clips?sort&time&cursor
    GetWebCategoryClips { category_id: i64, sort: String, time: String, cursor: Option<String> },
    /// GET web.kick.com api/v1/channels/{channelId}/clips?sort&time&cursor
    GetWebChannelClips { channel_id: i64, sort: String, time: String, cursor: Option<String> },
    /// GET web.kick.com api/v1/clips/{clipId}: with `playback_url` (new clips aren't on api/v2/clips/{clipId}/play).
    GetWebClip { clip_id: String },
    /// GET api/v2/clips/{clipId}/download
    GetClipDownload { clip_id: String, token: Option<String> },
    /// POST api/v1/subcategories/{slug}/toggle-follow
    ToggleCategoryFollow { slug: String, token: String },
    /// GET api/v1/user/categories/top
    GetFollowedCategories { token: String },
    /// GET api/internal/v1/channels/{slug}/events
    GetChannelEvents { slug: String, token: String },
    /// GET api/internal/v1/chatrooms/{chatroomId}/events
    GetChatroomEvents { chatroom_id: i64, token: String },

    // ---- web.kick.com (LiveStreamsApiService) ----
    /// GET api/v1/livestreams?language[]&sort&after&limit&category_id
    GetLivestreams { languages: Option<Vec<String>>, sort: String, after: Option<String>, limit: i32, category_id: Option<i64> },
    /// GET api/v1/chat/{chatroomId}/history?cursor&start_time
    GetChatHistory { chatroom_id: i64, cursor: Option<String>, start_time: Option<String> },
    /// GET api/v1/kicks/{channelId}/pinned-gifts
    GetPinnedGifts { channel_id: i64 },
    /// GET api/v1/kicks/gifts
    GetGifts,
    /// GET api/v1/kicks/{channelId}/leaderboard: `data.kicks_gifts_{week,month,lifetime}`
    GetKicksLeaderboard { channel_id: i64 },
    /// GET api/v1/channels/{channelId}/chat/settings
    GetChatSettings { channel_id: i64 },
    /// PATCH api/v1/channels/{channelId}/chat/settings
    UpdateChatSettings { channel_id: i64, token: String, body: String },
    /// GET api/v1/channels/{channelId}/chat/banned-words
    GetChatBannedWords { channel_id: i64, token: String },
    /// PUT api/v1/channels/{channelId}/chat/banned-words: `{additions, removals}`
    UpdateChatBannedWords { channel_id: i64, token: String, body: String },
    /// GET api/v1/channels/{channelId}/chat/moderation-rules (AI moderation levels)
    GetChatModerationRules { channel_id: i64, token: String },
    /// PUT api/v1/channels/{channelId}/chat/moderation-rules
    UpdateChatModerationRules { channel_id: i64, token: String, body: String },
    /// GET api/v1/channels/{channelId}/settings (`show_view_count`, leaderboards)
    GetChannelSettings { channel_id: i64, token: String },
    /// PATCH api/v1/channels/{channelId}/settings
    UpdateChannelSettings { channel_id: i64, token: String, body: String },
    /// GET api/v2/channels/{slug}/goals
    GetChannelGoals { slug: String, token: String },
    /// GET api/v2/channels/{slug}/leaderboards: gifted subs, `gifts{,_week,_month}`
    GetGiftLeaderboard { slug: String },
    /// GET api/v2/channels/{slug}/emotes/goals
    GetChannelGoalEmotes { slug: String, token: String },
    /// POST api/v2/channels/{slug}/goals
    CreateChannelGoal { slug: String, token: String, body: String },
    /// DELETE api/v2/channels/{slug}/goals/{goalId}
    DeleteChannelGoal { slug: String, goal_id: String, token: String },
    /// GET api/v1/gamification/user/level
    GetUserLevel { token: String },
    /// GET api/v1/gamification/users/{userId}/streak
    GetUserStreak { user_id: i64, token: String },
    /// GET api/v1/gamification/challenges
    GetChallenges { token: String },
    /// POST api/v1/gamification/challenges/{id}/claim
    ClaimChallenge { challenge_id: String, token: String },
    /// GET api/v1/gamification/collectibles
    GetCollectibles { token: String },
    /// GET api/v1/drops/campaigns
    GetDropCampaigns { token: Option<String> },
    /// GET api/v1/drops/progress
    GetDropProgress { token: String },
    /// POST api/v1/drops/claim
    ClaimDropReward { token: String, body: String },
    /// GET api/v2/rewards (the signed-in user's inventory)
    GetRewardInventory { token: String },
    /// GET api/v1/events/browse?status&cursor&sort_by&display_language (`status` `featured`: ?collection=featured)
    GetEventsBrowse { status: String, cursor: Option<String>, language: String, token: Option<String> },
    /// GET api/v1/events/{eventId}
    GetEvent { event_id: String, token: Option<String> },
    /// GET api/v1/events/{eventId}/participants
    GetEventParticipants { event_id: String },
    /// GET api/v1/events/{eventId}/me/follower
    GetEventFollower { event_id: String, token: String },
    /// POST / DELETE api/v1/events/{eventId}/follow (the reminder)
    FollowEvent { event_id: String, follow: bool, token: String },
    /// GET api/v1/events/clips?time_range&sort_by
    GetEventClips { time_range: String },
    /// GET api/v1/gamification/streak?window_size (the signed-in user's streak, its cells and recharges)
    GetSelfStreak { window_size: i32, token: String },
    /// POST api/v1/gamification/streak/recharge (fills the days missed, with one recharge)
    RechargeStreak { token: String },
    /// GET api/v1/user/profile/skins (the signed-in user's profile themes and the one worn)
    GetMyProfileSkins { token: String },
    /// GET api/v1/user/profile/{userId}/skin
    GetUserProfileSkin { user_id: i64, token: Option<String> },
    /// PUT api/v1/user/profile/skin `{"skin_id": id | null}`
    SetMyProfileSkin { body: String, token: String },
    /// GET api/v1/drops/campaigns/{campaignId}/livestreams?lang_code
    GetDropCampaignLivestreams { campaign_id: String, lang_code: String },
    /// GET api/v1/channels/{channelId}/videos
    GetChannelVideoIds { channel_id: i64 },
    /// POST api/v1/stream/{videoId}/playback
    GetStreamPlayback { video_id: String, body: String },

    // ---- kick.com + web.kick.com: account (AuthApiService) ----
    /// POST mobile/token
    MobileLogin { kpsdk_cd: Option<String>, kpsdk_ct: Option<String>, body: String },
    /// GET api/v1/user
    GetUser { token: String },
    /// GET / (kick.com root, Cloudflare warm-up)
    GetBaseUrl,
    /// POST api/v2/messages/send/{chatroom_id}
    SendChatMessage { token: String, chatroom_id: i64, body: String },
    /// POST web.kick.com/api/v1/realtime/connection
    GetRealtimeConnection { token: Option<String>, body: String },
    /// POST web.kick.com/api/v1/realtime/auth/connection
    GetRealtimeConnectionToken { token: Option<String>, body: String },
    /// POST web.kick.com/api/v1/realtime/auth/channel
    GetRealtimeChannelToken { token: String, body: String },
    /// GET web.kick.com/api/v1/kicks/balance
    GetKicksBalance { token: String },
    /// POST web.kick.com/api/v1/kicks/{channelId}/gift
    SendGift { token: String, channel_id: i64, body: String },
    /// POST api/tv/link/setup
    LinkTvDevice { token: String, body: String },

    // ---- search.kick.com (SearchApiService) ----
    /// GET collections/subcategory_index/documents/search?q&query_by
    SearchCategories { query: String, query_by: String },
    /// POST multi_search
    MultiSearch { body: String },

    // ---- api.blerp.com (BlerpApiService) ----
    /// POST graphql (viewerBrowserExtension)
    GetBlerpUsername { authorization: Option<String>, cookie: Option<String>, body: String },
    /// POST graphql (earnSomeSnoots)
    EarnSnoots { authorization: Option<String>, cookie: Option<String>, body: String },
    /// POST graphql (the soundboard list and search, a sound played with channel points)
    BlerpSoundboard { authorization: Option<String>, cookie: Option<String>, body: String },

    // ---- api.github.com (GithubApiService) ----
    /// GET repos/{owner}/{repo}/releases
    GetReleases { owner: String, repo: String },
    /// GET repos/{owner}/{repo}/releases/latest
    GetLatestRelease { owner: String, repo: String },
}

impl Endpoint {
    pub fn request(&self) -> Request {
        use Endpoint::*;
        match self {
            GetChannel { slug, token } => Request::get(ch(slug, "")).auth(token.as_deref()),
            GetChannelLivestream { slug } => Request::get(ch(slug, "/livestream")),
            GetFollowingLiveStreams { token, cursor } => Request::get(kick("api/v2/channels/followed-page"))
                .header("Referer", "https://kick.com/following")
                .tok(token)
                .query_opt("cursor", *cursor),
            GetFollowingLiveStreamsV1 { token } => {
                Request::get(kick("api/v1/user/livestreams")).header("Referer", "https://kick.com/following").tok(token)
            }
            GetEmotes { slug, token } => Request::get(kick(&format!("emotes/{}", seg(slug)))).auth(token.as_deref()),
            GetChatMessages { chatroom_id, cursor } => {
                Request::get(kick(&format!("api/v2/chatrooms/{chatroom_id}/messages"))).query_opt("nextCursor", cursor.as_ref())
            }
            GetChannelUserInfo { channel_slug, user_slug, token } => {
                Request::get(ch(channel_slug, &format!("/users/{}", seg(user_slug)))).auth(token.as_deref())
            }
            GetChannelUserMe { slug, token } => Request::get(ch(slug, "/me")).tok(token),
            PostChannelCelebrationAction { chatroom_id, celebration_id, token, body } => Request::post(kick(&format!(
                "api/v2/chatrooms/{chatroom_id}/celebrations/{}/action",
                seg(celebration_id)
            )))
            .tok(token)
            .body(body),
            FollowChannel { slug, token } => Request::post(ch(slug, "/follow")).tok(token).empty(),
            UnfollowChannel { slug, token } => delete(ch(slug, "/follow")).tok(token),
            UpdateChannelNotifications { slug, token, enabled } => {
                put(kick(&format!("api/v2/user/channels/{}/notifications", seg(slug))))
                    .kick_origin()
                    .tok(token)
                    .body(&format!("{{\"enabled\":{enabled}}}"))
            }
            GetChatIdentity { channel_id, user_id, token } => {
                Request::get(kick(&format!("api/v2/channels/{channel_id}/users/{user_id}/identity"))).auth(token.as_deref())
            }
            UpdateChatIdentity { channel_id, user_id, token, body } => {
                put(kick(&format!("api/v2/channels/{channel_id}/users/{user_id}/identity"))).kick_origin().tok(token).body(body)
            }
            GetCurrentViewers { livestream_id } => Request::get(kick("current-viewers")).query("ids[]", livestream_id),
            UnpinMessage { slug, token } => delete(ch(slug, "/pinned-message")).kick_origin().tok(token),
            PinMessage { slug, token, body } => Request::post(ch(slug, "/pinned-message")).kick_origin().tok(token).body(body),
            DeleteMessage { chatroom_id, message_id, token } => {
                delete(kick(&format!("api/v2/chatrooms/{chatroom_id}/messages/{}", seg(message_id)))).kick_origin().tok(token)
            }
            TimeoutUser { slug, token, body } | BanUser { slug, token, body } => {
                Request::post(ch(slug, "/bans")).kick_origin().tok(token).body(body)
            }
            UnbanUser { slug, username, token } => {
                delete(ch(slug, &format!("/bans/{}", seg(username)))).kick_origin().tok(token)
            }
            GetBans { slug, token } => Request::get(ch(slug, "/bans")).tok(token),
            UserModerators { token } => Request::get(kick("api/internal/v1/user/moderators")).kick_origin().tok(token),
            SidebarFollowed { cursor, limit, token } => Request::get(kick("api/v2/channels/followed"))
                .query_opt("cursor", *cursor)
                .query("limit", limit)
                .kick_origin()
                .tok(token),
            SimilarChannels { channel_id, lang, limit, token } => {
                Request::get(web("api/v1/recommendations/channels/similar"))
                    .query("lang_code", lang)
                    .query("channel_ids", channel_id)
                    .query("limit", limit)
                    .kick_origin()
                    .header("x-app-platform", "web")
                    .tok(token)
            }
            SidebarSuggestions { lang, token } => Request::get(web("api/v1/recommendations/livestreams/sidebar"))
                .query("lang_code", lang)
                .kick_origin()
                .header("x-app-platform", "web")
                .tok(token),
            UnbanRequests { channel_id, cursor, username, token } => {
                Request::get(web(&format!("api/v1/channels/{channel_id}/unban-requests")))
                    .query("statuses", "pending")
                    .query_opt("cursor", cursor.as_deref())
                    .query_opt("username", username.as_deref())
                    .kick_origin()
                    .header("x-app-platform", "web")
                    .tok(token)
            }
            ResolveUnbanRequest { channel_id, request_id, token, body } => {
                patch(web(&format!("api/v1/channels/{channel_id}/unban-requests/{request_id}")))
                    .kick_origin()
                    .header("x-app-platform", "web")
                    .tok(token)
                    .body(body)
            }
            SuggestionsPage { lang, cursor, limit, token } => {
                Request::get(web("api/v1/recommendations/livestreams/list"))
                    .query("lang_code", lang)
                    .query("limit", limit)
                    .query_opt("cursor", cursor.as_deref())
                    .kick_origin()
                    .header("x-app-platform", "web")
                    .tok(token)
            }
            UpdateChatroomSettings { slug, token, body } => put(ch(slug, "/chatroom")).kick_origin().tok(token).body(body),
            UpdateChannelInfo { slug, token, body } => patch(ch(slug, "/stream-info")).kick_origin().tok(token).body(body),
            GetStreamInfo { slug, token } => Request::get(ch(slug, "/stream-info")).kick_origin().auth(token.as_deref()),
            GetUserChatHistory { channel_id, user_id, token, referer, cursor } => {
                Request::get(kick(&format!("api/v2/channels/{channel_id}/users/{user_id}/messages")))
                    .header("Origin", "https://dashboard.kick.com")
                    .tok(token)
                    .header("Referer", referer.as_str())
                    .query_opt("cursor", cursor.as_ref())
            }
            ExecuteChatCommand { slug, token, body } => {
                Request::post(ch(slug, "/chat-commands")).kick_origin().tok(token).body(body)
            }
            GetChannelRewards { slug, is_enabled } => Request::get(ch(slug, "/rewards")).query("is_enabled", is_enabled),
            GetCustomChannelRewards { slug, token } => Request::get(ch(slug, "/rewards")).tok(token),
            GetChannelRedemptions { slug, token, status, reward_id, next_page_token } => {
                Request::get(ch(slug, "/redemptions"))
                    .tok(token)
                    .query("status", status)
                    .query_opt("reward_id", reward_id.as_ref())
                    .query_opt("next_page_token", next_page_token.as_ref())
            }
            GetRedemptionMetadata { slug, token } => Request::get(ch(slug, "/redemption-metadata")).tok(token),
            PatchReward { slug, reward_id, token, body } => {
                patch(ch(slug, &format!("/rewards/{}", seg(reward_id)))).tok(token).body(body)
            }
            AcceptRedemptions { slug, token, body } => Request::post(ch(slug, "/redemptions/accept")).tok(token).body(body),
            RejectRedemptions { slug, token, body } => Request::post(ch(slug, "/redemptions/reject")).tok(token).body(body),
            RedeemReward { slug, reward_id, token, body } => {
                Request::post(ch(slug, &format!("/rewards/{}/redeem", seg(reward_id)))).tok(token).body(body)
            }
            GetChannelPoints { slug, token } => Request::get(ch(slug, "/points")).tok(token),
            VoteInPoll { slug, token, body } => Request::post(ch(slug, "/polls/vote")).kick_origin().tok(token).body(body),
            VoteInPrediction { slug, token, body } => {
                Request::post(ch(slug, "/predictions/vote")).kick_origin().tok(token).body(body)
            }
            UpdatePrediction { slug, prediction_id, token, body } => {
                patch(ch(slug, &format!("/predictions/{}", seg(prediction_id))))
                    .header("Referer", "https://dashboard.kick.com/")
                    .header("Origin", "https://dashboard.kick.com")
                    .tok(token)
                    .body(body)
            }
            CreatePrediction { slug, token, body } => {
                Request::post(ch(slug, "/predictions")).kick_origin().tok(token).body(body)
            }
            GetLatestPrediction { slug, token } => Request::get(ch(slug, "/predictions/latest")).auth(token.as_deref()),
            GetRecentPredictions { slug, token } => Request::get(ch(slug, "/predictions/recent")).tok(token),
            GetViewerToken { url } => Request::get(url.as_str()),
            CreatePoll { slug, token, body } => Request::post(ch(slug, "/polls")).kick_origin().tok(token).body(body),
            DeletePoll { slug, token } => delete(ch(slug, "/polls")).kick_origin().tok(token),
            GetTopCategories => Request::get(kick("api/v1/categories/top")),
            GetSubcategories { limit, page } => {
                Request::get(kick("api/v1/subcategories")).query("limit", limit).query("page", page)
            }
            GetSubcategoryDetails { slug } => Request::get(kick(&format!("api/v1/subcategories/{}", seg(slug)))),
            GetChannelVideos { slug } => Request::get(ch(slug, "/videos")),
            InitiateClip { token, body } => {
                Request::post(web("api/v1/clips")).kick_origin().header("x-app-platform", "web").tok(token).body(body)
            }
            FinalizeWebClip { clip_id, token, body } => {
                Request::post(web(&format!("api/v1/clips/{}/finalize", seg(clip_id))))
                    .kick_origin()
                    .header("x-app-platform", "web")
                    .tok(token)
                    .body(body)
            }
            GetChannelInfo { slug } => Request::get(kick(&format!("api/v2/channels/{}/info", seg(slug)))),
            CreateClipDraft { slug, token, body } => {
                Request::post(kick(&format!("api/internal/v1/livestreams/{}/clips", seg(slug))))
                    .kick_origin()
                    .header("X-Kick-App-Platform", "android")
                    .tok(token)
                    .body(body)
            }
            FinalizeClip { slug, clip_id, token, body } => Request::post(kick(&format!(
                "api/internal/v1/videos/{}/clips/{}/finalize",
                seg(slug),
                seg(clip_id)
            )))
            .kick_origin()
            .tok(token)
            .body(body),
            CreateVideoClipDraft { uuid, token, body } => {
                Request::post(kick(&format!("api/internal/v1/videos/{}/clips", seg(uuid))))
                    .kick_origin()
                    .header("X-Kick-App-Platform", "android")
                    .tok(token)
                    .body(body)
            }
            FinalizeLivestreamClip { slug, clip_id, token, body } => Request::post(kick(&format!(
                "api/internal/v1/livestreams/{}/clips/{}/finalize",
                seg(slug),
                seg(clip_id)
            )))
            .kick_origin()
            .tok(token)
            .body(body),
            GetChannelClips { slug, cursor, sort, time } => Request::get(ch(slug, "/clips"))
                .query_opt("cursor", cursor.as_ref())
                .query("sort", sort)
                .query("time", time),
            GetChannelLinks { slug } => Request::get(kick(&format!("api/v1/channels/{}/links", seg(slug)))),
            GetClipPlayDetails { clip_id } => Request::get(kick(&format!("api/v2/clips/{}/play", seg(clip_id)))),
            GetChatHistoryFromTime { channel_id, start_time, cursor } => {
                Request::get(kick(&format!("api/v1/chat/{channel_id}/history")))
                    .query("start_time", start_time)
                    .query_opt("cursor", cursor.as_ref())
            }
            GetVideo { id } => Request::get(kick(&format!("api/v1/video/{}", seg(id)))),
            GetChatRules { slug } => Request::get(ch(slug, "/chatroom/rules")),
            GetBrowseClips { sort, time, cursor } => Request::get(kick("api/v2/clips"))
                .query("sort", sort)
                .query("time", time)
                .query_opt("cursor", cursor.as_ref()),
            GetCategoryClips { slug, sort, time, cursor } => {
                Request::get(kick(&format!("api/v2/categories/{}/clips", seg(slug))))
                    .query("sort", sort)
                    .query("time", time)
                    .query_opt("cursor", cursor.as_ref())
            }
            GetWebClips { sort, time, cursor } => Request::get(web("api/v1/clips"))
                .query("sort", sort)
                .query("time", time)
                .query_opt("cursor", cursor.as_ref()),
            GetWebCategoryClips { category_id, sort, time, cursor } => {
                Request::get(web(&format!("api/v1/categories/{category_id}/clips")))
                    .query("sort", sort)
                    .query("time", time)
                    .query_opt("cursor", cursor.as_ref())
            }
            GetWebChannelClips { channel_id, sort, time, cursor } => {
                Request::get(web(&format!("api/v1/channels/{channel_id}/clips")))
                    .query("sort", sort)
                    .query("time", time)
                    .query_opt("cursor", cursor.as_ref())
            }
            GetWebClip { clip_id } => Request::get(web(&format!("api/v1/clips/{}", seg(clip_id)))),
            GetClipDownload { clip_id, token } => {
                Request::get(kick(&format!("api/v2/clips/{}/download", seg(clip_id)))).auth(token.as_deref())
            }
            ToggleCategoryFollow { slug, token } => {
                Request::post(kick(&format!("api/v1/subcategories/{}/toggle-follow", seg(slug)))).tok(token).empty()
            }
            GetFollowedCategories { token } => Request::get(kick("api/v1/user/categories/top")).tok(token),
            GetChannelEvents { slug, token } => {
                Request::get(kick(&format!("api/internal/v1/channels/{}/events", seg(slug)))).tok(token)
            }
            GetChatroomEvents { chatroom_id, token } => {
                Request::get(kick(&format!("api/internal/v1/chatrooms/{chatroom_id}/events"))).tok(token)
            }

            GetLivestreams { languages, sort, after, limit, category_id } => {
                let mut r = Request::get(web("api/v1/livestreams"));
                for lang in languages.iter().flatten() {
                    r = r.query("language", lang);
                }
                r.query("sort", sort).query_opt("after", after.as_ref()).query("limit", limit).query_opt("category_id", *category_id)
            }
            GetChatHistory { chatroom_id, cursor, start_time } => {
                Request::get(web(&format!("api/v1/chat/{chatroom_id}/history")))
                    .query_opt("cursor", cursor.as_ref())
                    .query_opt("start_time", start_time.as_ref())
            }
            GetPinnedGifts { channel_id } => Request::get(web(&format!("api/v1/kicks/{channel_id}/pinned-gifts"))),
            GetGifts => Request::get(web("api/v1/kicks/gifts")),
            GetKicksLeaderboard { channel_id } => Request::get(web(&format!("api/v1/kicks/{channel_id}/leaderboard"))),
            GetChatSettings { channel_id } => Request::get(web(&format!("api/v1/channels/{channel_id}/chat/settings"))),
            UpdateChatSettings { channel_id, token, body } => {
                patch(web(&format!("api/v1/channels/{channel_id}/chat/settings"))).kick_origin().tok(token).body(body)
            }
            GetChatBannedWords { channel_id, token } => {
                Request::get(web(&format!("api/v1/channels/{channel_id}/chat/banned-words"))).tok(token)
            }
            UpdateChatBannedWords { channel_id, token, body } => {
                put(web(&format!("api/v1/channels/{channel_id}/chat/banned-words"))).kick_origin().tok(token).body(body)
            }
            GetChatModerationRules { channel_id, token } => {
                Request::get(web(&format!("api/v1/channels/{channel_id}/chat/moderation-rules"))).tok(token)
            }
            UpdateChatModerationRules { channel_id, token, body } => {
                put(web(&format!("api/v1/channels/{channel_id}/chat/moderation-rules"))).kick_origin().tok(token).body(body)
            }
            GetChannelSettings { channel_id, token } => {
                Request::get(web(&format!("api/v1/channels/{channel_id}/settings"))).tok(token)
            }
            UpdateChannelSettings { channel_id, token, body } => {
                patch(web(&format!("api/v1/channels/{channel_id}/settings"))).kick_origin().tok(token).body(body)
            }
            GetChannelGoals { slug, token } => Request::get(ch(slug, "/goals")).tok(token),
            GetGiftLeaderboard { slug } => Request::get(ch(slug, "/leaderboards")),
            GetChannelGoalEmotes { slug, token } => Request::get(ch(slug, "/emotes/goals")).tok(token),
            CreateChannelGoal { slug, token, body } => Request::post(ch(slug, "/goals")).kick_origin().tok(token).body(body),
            DeleteChannelGoal { slug, goal_id, token } => {
                delete(ch(slug, &format!("/goals/{}", seg(goal_id)))).kick_origin().tok(token)
            }
            GetUserLevel { token } => Request::get(web("api/v1/gamification/user/level")).tok(token),
            GetUserStreak { user_id, token } => {
                Request::get(web(&format!("api/v1/gamification/users/{user_id}/streak"))).tok(token)
            }
            GetChallenges { token } => Request::get(web("api/v1/gamification/challenges")).tok(token),
            ClaimChallenge { challenge_id, token } => {
                Request::post(web(&format!("api/v1/gamification/challenges/{}/claim", seg(challenge_id)))).tok(token).empty()
            }
            GetCollectibles { token } => Request::get(web("api/v1/gamification/collectibles")).tok(token),
            GetDropCampaigns { token } => Request::get(web("api/v1/drops/campaigns")).auth(token.as_deref()),
            GetDropProgress { token } => Request::get(web("api/v1/drops/progress")).tok(token),
            ClaimDropReward { token, body } => Request::post(web("api/v1/drops/claim")).tok(token).body(body),
            GetRewardInventory { token } => Request::get(web("api/v2/rewards")).tok(token),
            // `featured` is Kick's collection of events it puts at the top of its page (not a status).
            GetEventsBrowse { status, cursor, language, token } => {
                let r = Request::get(web("api/v1/events/browse"));
                let r = if status == "featured" {
                    r.query("collection", "featured")
                } else {
                    r.query("status", status).query("cursor", cursor.as_deref().unwrap_or_default())
                };
                r.query("sort_by", "recommended").query("display_language", language).auth(token.as_deref())
            }
            GetEvent { event_id, token } => Request::get(web(&format!("api/v1/events/{}", seg(event_id)))).auth(token.as_deref()),
            GetEventParticipants { event_id } => Request::get(web(&format!("api/v1/events/{}/participants", seg(event_id)))),
            GetEventFollower { event_id, token } => Request::get(web(&format!("api/v1/events/{}/me/follower", seg(event_id)))).tok(token),
            FollowEvent { event_id, follow, token } => {
                let url = web(&format!("api/v1/events/{}/follow", seg(event_id)));
                if *follow { Request::post(url).tok(token).empty() } else { delete(url).tok(token) }
            }
            GetSelfStreak { window_size, token } => {
                Request::get(web("api/v1/gamification/streak")).query("window_size", &window_size.to_string()).tok(token)
            }
            RechargeStreak { token } => Request::post(web("api/v1/gamification/streak/recharge")).tok(token).empty(),
            GetMyProfileSkins { token } => Request::get(web("api/v1/user/profile/skins")).tok(token),
            GetUserProfileSkin { user_id, token } => Request::get(web(&format!("api/v1/user/profile/{user_id}/skin"))).auth(token.as_deref()),
            SetMyProfileSkin { body, token } => put(web("api/v1/user/profile/skin")).tok(token).body(body),
            GetEventClips { time_range } => Request::get(web("api/v1/events/clips")).query("time_range", time_range).query("sort_by", "view_count"),
            GetDropCampaignLivestreams { campaign_id, lang_code } => {
                Request::get(web(&format!("api/v1/drops/campaigns/{}/livestreams", seg(campaign_id))))
                    .query("lang_code", lang_code)
            }
            GetChannelVideoIds { channel_id } => Request::get(web(&format!("api/v1/channels/{channel_id}/videos"))),
            GetStreamPlayback { video_id, body } => {
                Request::post(web(&format!("api/v1/stream/{}/playback", seg(video_id)))).body(body)
            }

            MobileLogin { kpsdk_cd, kpsdk_ct, body } => Request::post(kick("mobile/token"))
                .header("X-Requested-With", "com.kick.mobile")
                .header_opt("X-KPSDK-CD", kpsdk_cd.as_ref())
                .header_opt("X-KPSDK-CT", kpsdk_ct.as_ref())
                .body(body),
            GetUser { token } => Request::get(kick("api/v1/user")).tok(token),
            GetBaseUrl => Request::get(KICK_BASE),
            SendChatMessage { token, chatroom_id, body } => {
                Request::post(kick(&format!("api/v2/messages/send/{chatroom_id}"))).tok(token).body(body)
            }
            GetRealtimeConnection { token, body } => {
                Request::post(web("api/v1/realtime/connection")).auth(token.as_deref()).body(body)
            }
            GetRealtimeConnectionToken { token, body } => {
                Request::post(web("api/v1/realtime/auth/connection")).auth(token.as_deref()).body(body)
            }
            GetRealtimeChannelToken { token, body } => {
                Request::post(web("api/v1/realtime/auth/channel")).tok(token).body(body)
            }
            GetKicksBalance { token } => Request::get(web("api/v1/kicks/balance")).tok(token),
            SendGift { token, channel_id, body } => {
                Request::post(web(&format!("api/v1/kicks/{channel_id}/gift"))).tok(token).body(body)
            }
            LinkTvDevice { token, body } => Request::post(kick("api/tv/link/setup")).tok(token).body(body),

            SearchCategories { query, query_by } => {
                Request::get(search("collections/subcategory_index/documents/search"))
                    .header("x-typesense-api-key", TYPESENSE_KEY)
                    .query("q", query)
                    .query("query_by", query_by)
            }
            MultiSearch { body } => Request::post(search("multi_search")).header("x-typesense-api-key", TYPESENSE_KEY).body(body),

            GetBlerpUsername { authorization, cookie, body }
            | EarnSnoots { authorization, cookie, body }
            | BlerpSoundboard { authorization, cookie, body } => {
                Request::post(blerp("graphql")).auth(authorization.as_deref()).header_opt("Cookie", cookie.as_ref()).body(body)
            }

            GetReleases { owner, repo } => Request::get(github(&format!("repos/{}/{}/releases", seg(owner), seg(repo)))),
            GetLatestRelease { owner, repo } => {
                Request::get(github(&format!("repos/{}/{}/releases/latest", seg(owner), seg(repo))))
            }
        }
    }

    /// The method, for callers that only need to know whether it writes.
    pub fn method(&self) -> Method {
        self.request().method
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header<'a>(r: &'a Request, name: &str) -> Option<&'a str> {
        r.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
    fn q(r: &Request) -> Vec<(&str, &str)> {
        r.query.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect()
    }

    #[test]
    fn leaderboards() {
        assert_eq!(
            Endpoint::GetGiftLeaderboard { slug: "chips".into() }.request().url,
            "https://kick.com/api/v2/channels/chips/leaderboards"
        );
        assert_eq!(
            Endpoint::GetKicksLeaderboard { channel_id: 25882890 }.request().url,
            "https://web.kick.com/api/v1/kicks/25882890/leaderboard"
        );
    }

    #[test]
    fn current_viewers_uses_array_query_name() {
        let r = Endpoint::GetCurrentViewers { livestream_id: 91649180 }.request();
        assert_eq!(r.url, "https://kick.com/current-viewers");
        assert_eq!(q(&r), [("ids[]", "91649180")]);
    }

    #[test]
    fn livestreams_repeats_language_and_omits_nulls() {
        let r = Endpoint::GetLivestreams {
            languages: Some(vec!["tr".into(), "en".into()]),
            sort: "viewer_count_desc".into(),
            after: None,
            limit: 100,
            category_id: None,
        }
        .request();
        assert_eq!(r.url, "https://web.kick.com/api/v1/livestreams");
        assert_eq!(q(&r), [("language", "tr"), ("language", "en"), ("sort", "viewer_count_desc"), ("limit", "100")]);
        let none = Endpoint::GetLivestreams { languages: None, sort: "s".into(), after: Some("c".into()), limit: 1, category_id: Some(5) }
            .request();
        assert_eq!(q(&none), [("sort", "s"), ("after", "c"), ("limit", "1"), ("category_id", "5")]);
    }

    #[test]
    fn user_chat_history_carries_dashboard_origin_and_caller_referer() {
        let r = Endpoint::GetUserChatHistory {
            channel_id: 1,
            user_id: 2,
            token: "Bearer t".into(),
            referer: "https://dashboard.kick.com/x".into(),
            cursor: None,
        }
        .request();
        assert_eq!(r.url, "https://kick.com/api/v2/channels/1/users/2/messages");
        assert_eq!(header(&r, "Origin"), Some("https://dashboard.kick.com"));
        assert_eq!(header(&r, "Referer"), Some("https://dashboard.kick.com/x"));
        assert_eq!(header(&r, "Authorization"), Some("Bearer t"));
        assert!(r.query.is_empty());
    }

    #[test]
    fn clip_draft_has_platform_header_and_json_body() {
        let r = Endpoint::CreateClipDraft { slug: "a b".into(), token: "T".into(), body: "{}".into() }.request();
        assert_eq!(r.method, Method::Post);
        assert_eq!(r.url, "https://kick.com/api/internal/v1/livestreams/a%20b/clips");
        assert_eq!(header(&r, "X-Kick-App-Platform"), Some("android"));
        assert_eq!(header(&r, "Origin"), Some("https://kick.com"));
        assert_eq!(header(&r, "Content-Type"), Some("application/json"));
        assert_eq!(r.body.as_deref(), Some("{}"));
    }

    #[test]
    fn mobile_login_drops_null_kpsdk_headers() {
        let r = Endpoint::MobileLogin { kpsdk_cd: Some("cd".into()), kpsdk_ct: None, body: "{}".into() }.request();
        assert_eq!(r.url, "https://kick.com/mobile/token");
        assert_eq!(header(&r, "X-Requested-With"), Some("com.kick.mobile"));
        assert_eq!(header(&r, "X-KPSDK-CD"), Some("cd"));
        assert_eq!(header(&r, "X-KPSDK-CT"), None);
    }

    #[test]
    fn absolute_and_root_urls() {
        assert_eq!(Endpoint::GetBaseUrl.request().url, "https://kick.com/");
        let r = Endpoint::GetRealtimeConnectionToken { token: None, body: "{}".into() }.request();
        assert_eq!(r.url, "https://web.kick.com/api/v1/realtime/auth/connection");
        assert_eq!(header(&r, "Authorization"), None);
        let v = Endpoint::GetViewerToken { url: "https://websockets.kick.com/viewer/v1/token".into() }.request();
        assert_eq!(v.url, "https://websockets.kick.com/viewer/v1/token");
    }

    #[test]
    fn methods_and_empty_bodies() {
        let follow = Endpoint::FollowChannel { slug: "x".into(), token: "T".into() }.request();
        assert_eq!((follow.method, follow.body.as_deref()), (Method::Post, Some("")));
        assert_eq!(header(&follow, "Content-Type"), None);
        let bell = Endpoint::UpdateChannelNotifications { slug: "x".into(), token: "T".into(), enabled: false }.request();
        assert_eq!((bell.method, bell.body.as_deref()), (Method::Put, Some(r#"{"enabled":false}"#)));
        assert!(bell.url.ends_with("api/v2/user/channels/x/notifications"));
        let unfollow = Endpoint::UnfollowChannel { slug: "x".into(), token: "T".into() }.request();
        assert_eq!((unfollow.method, unfollow.body), (Method::Delete, None));
        let pred = Endpoint::UpdatePrediction { slug: "x".into(), prediction_id: "p".into(), token: "T".into(), body: "{}".into() };
        let r = pred.request();
        assert_eq!(r.method, Method::Patch);
        assert_eq!(header(&r, "Referer"), Some("https://dashboard.kick.com/"));
    }

    #[test]
    fn search_and_blerp_headers() {
        let r = Endpoint::SearchCategories { query: "just chatting".into(), query_by: "name".into() }.request();
        assert_eq!(r.url, "https://search.kick.com/collections/subcategory_index/documents/search");
        assert_eq!(header(&r, "x-typesense-api-key"), Some(TYPESENSE_KEY));
        assert_eq!(q(&r), [("q", "just chatting"), ("query_by", "name")]);
        let b = Endpoint::EarnSnoots { authorization: None, cookie: Some("c=1".into()), body: "{}".into() }.request();
        assert_eq!(b.url, "https://api.blerp.com/graphql");
        assert_eq!(header(&b, "Cookie"), Some("c=1"));
        assert_eq!(header(&b, "Authorization"), None);
    }

    #[test]
    fn rewards_bool_query() {
        let r = Endpoint::GetChannelRewards { slug: "x".into(), is_enabled: true }.request();
        assert_eq!(q(&r), [("is_enabled", "true")]);
    }
}
