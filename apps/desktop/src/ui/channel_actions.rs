//! A channel's actions beside its name: go-live bell, follow, gift subs and subscribe. Gifting and
//! subscribing open Kick's own page in the app's browser window; payment stays entirely on Kick.

use crate::system::i18n::t;
use crate::root::{Root, Route, go};
use crate::{ui::kit, system::rt, account::session, ui::theme, ui};
use gpui::{
    ClickEvent, Context, EventEmitter, IntoElement, ParentElement, Render, SharedString, Styled,
    WeakEntity, Window, div, prelude::*, px,
};
use gpui_component::tooltip::Tooltip;

/// The follow state changed (the channel page adjusts its follower count).
pub enum ActionsEvent {
    Followed(bool),
}

/// Which of Kick's buttons the browser window presses.
#[derive(Clone, Copy)]
enum KickButton {
    Subscribe,
    GiftSubs,
}

impl KickButton {
    /// The button's `data-testid` on kick.com's channel page.
    fn selector(self) -> &'static str {
        match self {
            KickButton::Subscribe => r#"[data-testid="sub-button"]"#,
            KickButton::GiftSubs => r#"[data-testid="gift-sub-button"]"#,
        }
    }
}

pub struct ChannelActions {
    root: WeakEntity<Root>,
    slug: String,
    name: String,
    /// The channel takes subscriptions (Kick shows the subscribe and gift buttons then).
    subscriptions: bool,
    following: Option<bool>,
    /// The subscribe button becomes Kick's green "subscribed" one, its tooltip saying until when.
    subscribed: bool,
    /// When the subscription runs out (ms), as Kick reports.
    subscribed_until: Option<i64>,
    /// The viewer's own channel: no follow, bell or subscribe.
    own: bool,
    /// Go-live notifications are on.
    notifications: bool,
    follow_busy: bool,
    bell_busy: bool,
    error: Option<SharedString>,
    /// Bumped when the channel changes, so answers for the previous one are dropped.
    generation: u64,
}

impl EventEmitter<ActionsEvent> for ChannelActions {}

impl ChannelActions {
    pub fn new(root: WeakEntity<Root>) -> Self {
        ChannelActions {
            root,
            slug: String::new(),
            name: String::new(),
            subscriptions: false,
            following: None,
            subscribed: false,
            subscribed_until: None,
            own: false,
            notifications: false,
            follow_busy: false,
            bell_busy: false,
            error: None,
            generation: 0,
        }
    }

    /// Shows `slug`'s actions; `following` when the page already knows. A new channel looks up follow and bell state.
    pub fn set_channel(
        &mut self,
        slug: &str,
        name: &str,
        subscriptions: bool,
        following: Option<bool>,
        cx: &mut Context<Self>,
    ) {
        self.name = name.to_string();
        self.subscriptions = subscriptions;
        if self.slug.eq_ignore_ascii_case(slug) {
            if self.following.is_none() && following.is_some() {
                self.following = following;
            }
            cx.notify();
            return;
        }
        self.slug = slug.to_string();
        self.following = following;
        self.subscribed = false;
        self.subscribed_until = None;
        self.own = false;
        self.notifications = false;
        self.follow_busy = false;
        self.bell_busy = false;
        self.error = None;
        self.generation += 1;
        self.load(cx);
        cx.notify();
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        if !session::signed_in() || self.slug.is_empty() {
            return;
        }
        let (slug, generation) = (self.slug.clone(), self.generation);
        let fetch = rt::spawn(async move { rt::api().channel_me(&slug).await });
        cx.spawn(async move |this, cx| {
            let result = fetch.await;
            let _ = this.update(cx, |a, cx| {
                if a.generation != generation {
                    return;
                }
                match result {
                    Some(Ok(me)) => {
                        a.following = Some(me.is_following || me.following_since.is_some());
                        a.notifications = me.has_notifications;
                        crate::system::golive::remember_bell(&a.slug, me.has_notifications);
                        a.subscribed = me.is_subscribed();
                        a.subscribed_until = me.subscription.as_ref().and_then(subscription_end);
                        a.own = me.is_broadcaster;
                    }
                    Some(Err(e)) => log::debug!("channel {}/me: {e}", a.slug),
                    None => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn toggle_follow(&mut self, cx: &mut Context<Self>) {
        if self.follow_busy || self.slug.is_empty() {
            return;
        }
        let follow = !self.following.unwrap_or(false);
        self.follow_busy = true;
        self.error = None;
        let (slug, generation) = (self.slug.clone(), self.generation);
        let fetch = rt::spawn(async move {
            let api = rt::api();
            if follow {
                api.follow_channel(&slug).await
            } else {
                api.unfollow_channel(&slug).await
            }
        });
        cx.spawn(async move |this, cx| {
            let result = fetch.await;
            let _ = this.update(cx, |a, cx| {
                if a.generation != generation {
                    return;
                }
                a.follow_busy = false;
                match result {
                    Some(Ok(())) => {
                        a.following = Some(follow);
                        // Kick turns the bell on with a follow.
                        a.notifications = follow;
                        crate::system::golive::remember_bell(&a.slug, follow);
                        cx.emit(ActionsEvent::Followed(follow));
                    }
                    Some(Err(e)) => a.error = Some(e.to_string().into()),
                    None => a.error = Some("cancelled".into()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn toggle_bell(&mut self, cx: &mut Context<Self>) {
        if self.bell_busy || self.slug.is_empty() {
            return;
        }
        let enabled = !self.notifications;
        // Optimistic, as kick.com does; reverted if Kick refuses.
        self.notifications = enabled;
        self.bell_busy = true;
        self.error = None;
        let (slug, generation) = (self.slug.clone(), self.generation);
        let fetch =
            rt::spawn(async move { rt::api().set_channel_notifications(&slug, enabled).await });
        cx.spawn(async move |this, cx| {
            let result = fetch.await;
            let _ = this.update(cx, |a, cx| {
                if a.generation != generation {
                    return;
                }
                a.bell_busy = false;
                if matches!(result, Some(Ok(()))) {
                    crate::system::golive::remember_bell(&a.slug, enabled);
                } else {
                    if let Some(Err(e)) = &result {
                        log::warn!("notifications of {}: {e}", a.slug);
                    }
                    a.notifications = !enabled;
                    a.error = Some(t("channel_notifications_failed"));
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Opens the channel on Kick's page in the app's browser window, signed in, and presses `button` there.
    fn open_on_kick(&mut self, button: KickButton, window: &Window, cx: &mut Context<Self>) {
        let label = match button {
            KickButton::Subscribe => t("channel_subscribe"),
            KickButton::GiftSubs => t("channel_gift_subs"),
        };
        let near = Some(crate::player::media_controls::native_handle(window)).filter(|h| *h != 0);
        let open = crate::system::webview::SiteOpen {
            title: format!("{} · {label}", self.name),
            url: crate::ui::cards::channel_url(&self.slug),
            near,
            kick_token: session::raw_token(),
            click: Some(button.selector().to_string()),
        };
        if let Err(e) = crate::system::webview::open_site_with(open) {
            log::warn!("opening Kick's page failed: {e}");
            self.error = Some(e.into());
            cx.notify();
        }
    }
}

/// When a subscription (`channel_me`'s `subscription`) runs out, in ms.
fn subscription_end(sub: &serde_json::Value) -> Option<i64> {
    [
        "expires_at",
        "ends_at",
        "renews_at",
        "end_date",
        "next_billing_date",
    ]
    .iter()
    .find_map(|key| sub.get(*key)?.as_str())
    .and_then(|iso| {
        let mut text = iso.trim().replace(' ', "T");
        if !text.ends_with('Z') && !text.contains('+') {
            text.push('Z');
        }
        kciktv_core::format::parse_iso_millis(&text)
    })
    .filter(|ms| *ms > 0)
}

/// `ms` as a day in the local time zone (English month names: chrono has no others).
fn local_date(ms: i64) -> String {
    use chrono::TimeZone;
    let pattern = if crate::system::i18n::language() == "en" {
        "%d %b %Y"
    } else {
        "%d.%m.%Y"
    };
    chrono::Local
        .timestamp_millis_opt(ms)
        .single()
        .map(|t| t.format(pattern).to_string())
        .unwrap_or_default()
}

/// A tooltip noting the button leads to Kick's page.
fn on_kick_label(label: SharedString) -> SharedString {
    format!("{label} · {}", t("channel_opens_on_kick")).into()
}

impl Render for ChannelActions {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut row = div().flex().flex_none().items_center().gap(px(theme::S2));
        if self.slug.is_empty() {
            return row;
        }
        let signed_in = session::signed_in();
        let following = self.following.unwrap_or(false);
        let own = self.own
            || session::user()
                .is_some_and(|u| !u.slug.is_empty() && u.slug.eq_ignore_ascii_case(&self.slug));
        // The bell: followed channels only, as on kick.com.
        if signed_in && following && !own {
            let (icon, tip) = if self.notifications {
                ("bell-ring", t("channel_notifications_on"))
            } else {
                ("bell", t("channel_notifications_off"))
            };
            row = row.child(
                kit::icon_button("channel-bell", icon, tip)
                    .when(self.notifications, |b| b.border_color(theme::accent()))
                    .when(self.bell_busy, |b| b.opacity(0.6))
                    .on_click(cx.listener(|a, _: &ClickEvent, _, cx| a.toggle_bell(cx))),
            );
        }
        // Icons only, each named by its tooltip.
        if !own {
            let follow = if !signed_in {
                let root = self.root.clone();
                kit::icon_primary("channel-follow", "heart", t("sign_in_to_follow"))
                    .on_click(move |_, _, cx| go(&root, Route::Login, cx))
                    .into_any_element()
            } else if self.follow_busy {
                kit::icon_button("channel-follow", "heart", t("follow"))
                    .child(ui::spinner("channel-follow-spin", 16.))
                    .into_any_element()
            } else if following {
                // Confirms first, as on the following page.
                let me = cx.entity().downgrade();
                let name = if self.name.is_empty() {
                    self.slug.clone()
                } else {
                    self.name.clone()
                };
                kit::confirm(
                    "channel-unfollow-pop",
                    kit::icon_button("channel-follow", "heart-off", t("unfollow")),
                    gpui::Corner::TopRight,
                    crate::system::i18n::tf("unfollow_confirm_title", &[&name]),
                    Some(crate::system::i18n::tf("unfollow_confirm_message", &[&name])),
                    t("unfollow"),
                    move |_, cx| {
                        let _ = me.update(cx, |a, cx| a.toggle_follow(cx));
                    },
                )
            } else {
                kit::icon_primary("channel-follow", "heart", t("follow"))
                    .on_click(cx.listener(|a, _: &ClickEvent, _, cx| a.toggle_follow(cx)))
                    .into_any_element()
            };
            row = row.child(follow);
        }
        if self.subscriptions {
            if signed_in {
                row = row.child(
                    kit::icon_button(
                        "channel-gift",
                        "gift",
                        on_kick_label(t("channel_gift_subs")),
                    )
                    .on_click(cx.listener(|a, _: &ClickEvent, window, cx| {
                        a.open_on_kick(KickButton::GiftSubs, window, cx)
                    })),
                );
            }
        }
        if self.subscriptions && !own {
            let subscribe = if self.subscribed && signed_in {
                // Kick's green "subscribed" button; on Kick's page it manages the subscription.
                let tip = match self.subscribed_until.map(local_date) {
                    Some(day) => crate::system::i18n::tf("channel_subscribed_until", &[&day]),
                    None => t("channel_subscribed"),
                };
                kit::icon_primary("channel-subscribe", "sparkle", on_kick_label(tip))
            } else {
                kit::icon_button(
                    "channel-subscribe",
                    "star",
                    on_kick_label(t("channel_subscribe")),
                )
            };
            row = row.child(if signed_in {
                subscribe.on_click(cx.listener(|a, _: &ClickEvent, window, cx| {
                    a.open_on_kick(KickButton::Subscribe, window, cx)
                }))
            } else {
                let root = self.root.clone();
                subscribe.on_click(move |_, _, cx| go(&root, Route::Login, cx))
            });
        }
        row.when_some(self.error.clone(), |r, e| {
            r.child(
                div()
                    .id("channel-actions-error")
                    .max_w(px(220.))
                    .truncate()
                    .text_xs()
                    .text_color(theme::danger())
                    .child(e.clone())
                    .tooltip(move |window, cx| Tooltip::new(e.clone()).build(window, cx)),
            )
        })
    }
}
