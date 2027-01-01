//! The window shell, laid out like Kick's site: top bar, channel sidebar and the routed page.
//! A stream, VOD or clip left playing continues in a mini player on other pages.

use crate::pages::browse::Browse;
use crate::pages::category::CategoryPage;
use crate::pages::channel::ChannelPage;
use crate::pages::events::EventsPage;
use crate::pages::following::FollowingPage;
use crate::pages::home::Home;
use crate::system::i18n::t;
use crate::system::launch::Launch;
use crate::pages::login::LoginPage;
use crate::pages::rewards_hub::{HubTab, RewardsHub};
use crate::pages::search::{SearchBox, SearchPage};
use crate::pages::settings::SettingsPage;
use crate::ui::shortcuts::{self, Global};
use crate::player::vod::{VodPage, VodTarget};
use crate::player::watch::Watch;
use crate::{ui::theme, ui::titlebar, ui};
use gpui::{
    AnimationExt, AnyView, App, ClickEvent, Context, ElementId, Entity, FontWeight, IntoElement,
    MouseButton, NavigationDirection, ObjectFit, ParentElement, Render, Styled, Subscription,
    WeakEntity, Window, div, img, prelude::*, px,
};

/// The page on screen. Pages switch it with [`go`].
#[derive(Clone, Debug, PartialEq)]
pub enum Route {
    Home,
    Browse,
    Category {
        slug: String,
    },
    Search {
        query: String,
    },
    Channel {
        slug: String,
    },
    Watch {
        slug: String,
    },
    Vod(VodTarget),
    Following,
    Settings,
    Login,
    /// The rewards hub, opened on its overview tab.
    Rewards,
    Inventory,
    Drops,
    Collectibles,
    Events,
    Chats,
    About,
}

struct SidebarResize;

/// Releasing the sidebar's edge here collapses it to avatars.
fn collapse_edge(x: f32) -> bool {
    x < (theme::RAIL_W + theme::SIDEBAR_MIN_W) / 2.
}

enum Page {
    Home(Entity<Home>),
    Browse(Entity<Browse>),
    Category(Entity<CategoryPage>),
    Search(Entity<SearchPage>),
    Channel(Entity<ChannelPage>),
    /// The live stream in `Root::watching`, full size.
    Watch,
    Vod(Entity<VodPage>),
    Following(Entity<FollowingPage>),
    Settings(Entity<SettingsPage>),
    Login(Entity<LoginPage>),
    /// Rewards, Inventory, Drops and Collectibles are its tabs.
    Rewards(Entity<RewardsHub>),
    Events(Entity<EventsPage>),
    Chats(Entity<crate::pages::chats_page::ChatsPage>),
}

pub struct Root {
    me: WeakEntity<Root>,
    /// Its width is saved when the drag ends.
    sidebar_resizing: bool,
    /// A stream opening from its thumbnail: the picture growing into the player's place.
    zoom: Option<crate::player::stream_zoom::Zoom>,
    route: Route,
    page: Page,
    back: Vec<Route>,
    home: Entity<Home>,
    /// Kept once opened so coming back is instant; it refreshes quietly.
    following: Option<Entity<FollowingPage>>,
    /// Released a while after this; see [`Root::release_kept`].
    following_left: Option<std::time::Instant>,
    /// Full size on its route, a mini player elsewhere.
    watching: Option<Entity<Watch>>,
    /// A VOD or clip left while playing; it continues in the mini player.
    vod_mini: Option<Entity<VodPage>>,
    search: Entity<SearchBox>,
    /// Cached: redrawn only when it changes.
    sidebar_view: Entity<crate::ui::sidebar::SidebarView>,
    /// Bumped on every page switch; keys the page's fade-in.
    page_gen: u64,
    help_open: bool,
    intro: Option<Entity<crate::pages::intro::Intro>>,
    _subscriptions: Vec<Subscription>,
}

thread_local! {
    /// For opening pages from outside (a second launch, a notification click).
    static CURRENT: std::cell::RefCell<Option<WeakEntity<Root>>> = const { std::cell::RefCell::new(None) };
}

pub fn current() -> Option<Entity<Root>> {
    CURRENT.with(|c| c.borrow().as_ref().and_then(|w| w.upgrade()))
}

/// Opens settings, switching to the requested section when already open.
pub fn open_settings(cx: &mut App) {
    let Some(root) = current() else { return };
    cx.defer(move |cx| {
        let Some(window) = cx.windows().into_iter().next() else {
            return;
        };
        let _ = window.update(cx, |_, window, cx| {
            root.update(cx, |root, cx| {
                if let Page::Settings(page) = &root.page {
                    page.update(cx, |page, cx| page.take_open_section(cx));
                } else {
                    root.navigate(Route::Settings, window, cx);
                }
            })
        });
    });
}

pub fn go(root: &WeakEntity<Root>, route: Route, cx: &mut App) {
    let root = root.clone();
    // Deferred: pages call this from inside their own update, which must end first.
    cx.defer(move |cx| {
        let Some(root) = root.upgrade() else { return };
        let Some(window) = cx.windows().into_iter().next() else {
            return;
        };
        let _ = window.update(cx, |_, window, cx| {
            root.update(cx, |root, cx| root.navigate(route, window, cx))
        });
    });
}

impl Root {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let me = cx.entity().downgrade();
        let home = cx.new(|cx| Home::new(me.clone(), cx));
        let search = cx.new(|cx| SearchBox::new(me.clone(), window, cx));
        crate::pages::login::restore(me.clone(), cx);
        CURRENT.with(|c| *c.borrow_mut() = Some(me.clone()));
        let window_id = window.window_handle().window_id();
        let keys = {
            let me = me.clone();
            // Before the focused element sees the key, so a handled shortcut isn't also typed.
            cx.intercept_keystrokes(move |event, window, cx| {
                // Behind the lock screen the app takes no keys.
                if window.window_handle().window_id() != window_id || crate::account::lock::is_locked() {
                    return;
                }
                let Some(root) = me.upgrade() else { return };
                let help_open = root.read(cx).help_open;
                let Some(shortcut) = shortcuts::global(event, help_open) else {
                    return;
                };
                cx.stop_propagation();
                root.update(cx, |root, cx| root.shortcut(shortcut, window, cx));
            })
        };
        let bounds = cx.observe_window_bounds(window, |_, window, cx| {
            crate::system::window_state::changed(window, cx)
        });
        let intro = crate::pages::intro::due()
            .then(|| cx.new(|cx| crate::pages::intro::Intro::new(me.clone(), window, cx)));
        let me_for_sidebar = me.clone();
        Root {
            me,
            sidebar_resizing: false,
            zoom: None,
            route: Route::Home,
            page: Page::Home(home.clone()),
            back: Vec::new(),
            home,
            following: None,
            following_left: None,
            watching: None,
            vod_mini: None,
            search,
            sidebar_view: cx.new(move |_| crate::ui::sidebar::SidebarView::new(me_for_sidebar)),
            page_gen: 0,
            help_open: false,
            intro,
            _subscriptions: vec![keys, bounds],
        }
    }

    pub fn play_intro(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let me = self.me.clone();
        self.intro = Some(cx.new(|cx| crate::pages::intro::Intro::new(me, window, cx)));
        cx.notify();
    }

    pub fn end_intro(&mut self, cx: &mut Context<Self>) {
        if self.intro.take().is_some() {
            cx.notify();
        }
    }

    fn shortcut(&mut self, shortcut: Global, window: &mut Window, cx: &mut Context<Self>) {
        match shortcut {
            Global::Help => self.help_open = !self.help_open,
            Global::Close => self.help_open = false,
            Global::Search => {
                self.help_open = false;
                self.search
                    .update(cx, |search, cx| search.focus(window, cx));
            }
            Global::Back => self.go_back(window, cx),
            Global::Settings => {
                self.help_open = false;
                self.navigate(Route::Settings, window, cx);
            }
            Global::Lock => {
                self.help_open = false;
                crate::account::lock::lock_now(cx);
            }
        }
        cx.notify();
    }

    /// Opens what came from outside (the command line, a second launch, a notification).
    pub fn open(&mut self, launch: Launch, window: &mut Window, cx: &mut Context<Self>) {
        match launch {
            Launch::Route(route) => self.navigate(route, window, cx),
            Launch::VodAt {
                uuid,
                channel_slug,
                seconds,
            } => crate::player::vod::open_at(&self.me, uuid, channel_slug, seconds, cx),
            Launch::Focus => {}
            Launch::Chats(goal) => {
                crate::pages::chats_page::want(goal);
                self.navigate(Route::Chats, window, cx);
                crate::pages::chats_page::changed(cx);
            }
        }
    }

    /// Kept alive while other pages are open.
    pub fn home(&self) -> &Entity<Home> {
        &self.home
    }

    pub fn watching(&self) -> Option<&Entity<Watch>> {
        self.watching.as_ref()
    }

    pub fn vod_mini(&self) -> Option<&Entity<VodPage>> {
        self.vod_mini.as_ref()
    }

    pub fn route(&self) -> &Route {
        &self.route
    }

    /// For Discord Rich Presence.
    pub fn playing_video(&self, cx: &App) -> Option<crate::system::discord::Video> {
        let page = match &self.page {
            Page::Vod(page) => Some(page),
            _ => self.vod_mini.as_ref(),
        }?;
        page.read(cx).presence()
    }

    /// The page's channel or category name and picture, for Discord Rich Presence.
    pub fn page_presence(&self, cx: &App) -> Option<(String, String)> {
        match &self.page {
            Page::Channel(page) => page.read(cx).presence(),
            Page::Category(page) => page.read(cx).presence(),
            _ => None,
        }
    }

    /// Counts as activity for the auto-lock while the window shows.
    pub fn is_playing(&self) -> bool {
        self.watching.is_some() || self.vod_mini.is_some() || matches!(self.page, Page::Vod(_))
    }

    /// Stops the stream or mini player video and closes the mini player.
    pub fn close_player(&mut self, cx: &mut Context<Self>) {
        self.watching = None;
        self.vod_mini = None;
        if matches!(self.page, Page::Watch) {
            self.page = Page::Home(self.home.clone());
            self.route = Route::Home;
        }
        cx.notify();
    }

    pub fn navigate(&mut self, route: Route, window: &mut Window, cx: &mut Context<Self>) {
        // About is a settings section.
        let route = if route == Route::About {
            crate::pages::settings::open_on_about();
            if let Page::Settings(page) = &self.page {
                page.update(cx, |page, cx| page.take_open_section(cx));
            }
            Route::Settings
        } else {
            route
        };
        if route == self.route {
            return;
        }
        // Not from the mini player: that one already is the stream.
        self.zoom = match &route {
            Route::Watch { slug }
                if self
                    .watching
                    .as_ref()
                    .is_none_or(|w| w.read(cx).slug() != slug.as_str()) =>
            {
                crate::player::stream_zoom::take(slug, window.mouse_position())
            }
            _ => None,
        };
        let previous = std::mem::replace(&mut self.route, route.clone());
        self.back.push(previous);
        if self.back.len() > 50 {
            self.back.remove(0);
        }
        self.show(route, window, cx);
    }

    fn show(&mut self, route: Route, window: &mut Window, cx: &mut Context<Self>) {
        let route = if route == Route::About {
            crate::pages::settings::open_on_about();
            self.route = Route::Settings;
            Route::Settings
        } else {
            route
        };
        let me = self.me.clone();
        if let Some(w) = &self.watching {
            w.update(cx, |w, _| w.leave_fullscreen());
        }
        if window.is_fullscreen() {
            window.toggle_fullscreen();
        }
        // A VOD has its own sound: the live stream stops rather than playing under it.
        if matches!(route, Route::Vod(_)) {
            self.watching = None;
        }
        // A playing video continues in the mini player, unless a stream or another video opens.
        if let Page::Vod(page) = &self.page {
            let same = matches!(&route, Route::Vod(t) if t == page.read(cx).target());
            if !same
                && !matches!(route, Route::Vod(_) | Route::Watch { .. })
                && page.read(cx).keeps_playing()
            {
                page.update(cx, |p, _| p.leave_fullscreen());
                self.vod_mini = Some(page.clone());
            }
        }
        // A live stream or another video has its own sound: the mini player's one stops.
        let reused = match &route {
            Route::Vod(target) => self
                .vod_mini
                .take()
                .filter(|p| p.read(cx).target() == target),
            Route::Watch { .. } => {
                self.vod_mini = None;
                None
            }
            _ => None,
        };
        if matches!(route, Route::Following) {
            self.following_left = None;
        } else if self.following.is_some() && self.following_left.is_none() {
            self.following_left = Some(std::time::Instant::now());
        }
        crate::system::analytics::route(&route);
        let was_watch = matches!(self.page, Page::Watch);
        let mut same_page = false;
        self.page = match route {
            Route::Home => Page::Home(self.home.clone()),
            Route::Browse => Page::Browse(cx.new(|cx| Browse::new(me, window, cx))),
            Route::Category { slug } => {
                Page::Category(cx.new(|cx| CategoryPage::new(slug, me, window, cx)))
            }
            Route::Search { query } => {
                Page::Search(cx.new(|cx| SearchPage::new(query, me, window, cx)))
            }
            Route::Channel { slug } => {
                Page::Channel(cx.new(|cx| ChannelPage::new(slug, me, window, cx)))
            }
            Route::Watch { slug } => {
                crate::system::prefs::remember_watched(&slug);
                let same = self
                    .watching
                    .as_ref()
                    .is_some_and(|w| w.read(cx).slug() == slug);
                if same {
                    // Already playing here: a stream handed over for it isn't needed.
                    crate::player::watch::discard_bridge();
                } else {
                    self.watching = Some(cx.new(|cx| Watch::new(slug, me, window, cx)));
                }
                Page::Watch
            }
            Route::Vod(target) => Page::Vod(match reused {
                Some(page) => page,
                None => cx.new(|cx| VodPage::new(target, me, window, cx)),
            }),
            Route::Following => Page::Following(match &self.following {
                Some(page) => {
                    page.update(cx, |p, cx| p.refresh(cx));
                    page.clone()
                }
                None => {
                    let page = cx.new(|cx| FollowingPage::new(me, window, cx));
                    self.following = Some(page.clone());
                    page
                }
            }),
            Route::Settings => Page::Settings(cx.new(|cx| SettingsPage::new(me, window, cx))),
            Route::Login => Page::Login(cx.new(|cx| LoginPage::new(me, window, cx))),
            Route::Rewards | Route::Inventory | Route::Drops | Route::Collectibles => {
                let tab = HubTab::of(&route).unwrap_or(HubTab::Overview);
                match &self.page {
                    // Same hub on screen: switch tabs without a page fade.
                    Page::Rewards(hub) => {
                        hub.update(cx, |hub, cx| hub.set_tab(tab, window, cx));
                        same_page = true;
                        Page::Rewards(hub.clone())
                    }
                    _ => Page::Rewards(cx.new(|cx| RewardsHub::new(tab, me, window, cx))),
                }
            }
            Route::Events => Page::Events(cx.new(|cx| EventsPage::new(me, window, cx))),
            Route::Chats => {
                Page::Chats(cx.new(|cx| crate::pages::chats_page::ChatsPage::new(me, window, cx)))
            }
            Route::About => unreachable!("About opens in settings"),
        };
        if !same_page {
            self.page_gen += 1;
        }
        // The live stream went on in the mini player.
        if was_watch && !matches!(self.page, Page::Watch) && self.watching.is_some() {
            crate::system::analytics::event("mini_player_used");
        }
        // The new page claims the backdrop's picture while it renders, or the aurora comes back.
        crate::ui::backdrop::page_changed();
        crate::player::card_preview::close(cx);
        cx.notify();
    }

    /// Releases kept pages off screen: at once when `now` (window hidden), else after a few idle minutes.
    pub fn release_kept(&mut self, now: bool) {
        const KEEP: std::time::Duration = std::time::Duration::from_secs(5 * 60);
        if matches!(self.page, Page::Following(_)) {
            return;
        }
        if self
            .following_left
            .is_some_and(|left| now || left.elapsed() >= KEEP)
        {
            self.following = None;
            self.following_left = None;
        }
    }

    fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(route) = self.back.pop() else { return };
        self.route = route.clone();
        self.show(route, window, cx);
    }

    fn nav(&mut self, route: Route, window: &mut Window, cx: &mut Context<Self>) {
        self.navigate(route, window, cx);
    }

    /// The channel sidebar: what plays, followed and recommended channels.
    fn sidebar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        // While easing to a new width it keeps its full layout (folding: until it settles), clipped.
        let width = theme::sidebar_w(window);
        let moving = theme::sidebar_moving();
        if moving {
            window.request_animation_frame();
        }
        // Hiding or showing as avatars (narrower than their column), it already is the avatars.
        let rail = theme::sidebar_rail(window) && (!moving || width <= theme::RAIL_W + 0.5);
        div()
            .flex_none()
            .w(px(width))
            .h_full()
            .overflow_hidden()
            .bg(theme::chrome())
            .border_r_1()
            .border_color(theme::edge())
            .child({
                let route = self.route.clone();
                let changed = self.sidebar_view.update(cx, |v, cx| v.set(rail, &route, cx));
                let view = gpui::AnyView::from(self.sidebar_view.clone());
                if changed {
                    // Drawn now with what changed; the cache is for later frames.
                    div().h_full().child(view).into_any_element()
                } else {
                    view.cached(
                        gpui::StyleRefinement::default()
                            .h_full()
                            .w(px(crate::ui::sidebar::content_w(rail))),
                    )
                    .into_any_element()
                }
            })
    }

    /// The sidebar's draggable right edge; released near the avatars' width it collapses to them.
    fn sidebar_edge(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A narrow window keeps the avatars whatever the drag says.
        let narrow = f32::from(window.viewport_size().width) < theme::RAIL_BELOW;
        div()
            .id("sidebar-resize")
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(theme::sidebar_w(window) - 3.))
            .w(px(6.))
            .when(!narrow, |d| {
                d.cursor_col_resize()
                    .group("sidebar-resize")
                    .on_drag(SidebarResize, |_, _, _, cx| cx.new(|_| ui::NoDragImage))
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .left(px(2.))
                            .w(px(2.))
                            .when(self.sidebar_resizing, |d| d.bg(theme::ink(0.28)))
                            .group_hover("sidebar-resize", |s| s.bg(theme::ink(0.28))),
                    )
            })
            .on_drag_move::<SidebarResize>(cx.listener(
                |this, e: &gpui::DragMoveEvent<SidebarResize>, window, cx| {
                    // The page's left edge is the window's, so the mouse x is the sidebar width.
                    let x = f32::from(e.event.position.x);
                    let collapse = collapse_edge(x);
                    // Collapsing or opening still eases; widening follows the mouse.
                    theme::set_sidebar_dragging(!collapse && !theme::sidebar_collapsed());
                    let changed = collapse != theme::sidebar_collapsed()
                        || (!collapse
                            && (x.clamp(theme::SIDEBAR_MIN_W, theme::SIDEBAR_MAX_W)
                                - theme::sidebar_open_w())
                            .abs()
                                >= 1.);
                    if collapse {
                        theme::set_sidebar_collapsed(true);
                    } else {
                        // Opened by hand: a page that folded it for room leaves it open.
                        if theme::sidebar_auto() {
                            theme::dismiss_sidebar_auto();
                        }
                        theme::set_sidebar_collapsed(false);
                        theme::set_sidebar_open_w(x);
                    }
                    this.sidebar_resizing = true;
                    if changed {
                        window.refresh();
                        cx.notify();
                    }
                },
            ))
    }

    /// The full-size player hides the top bar in its own fullscreen mode.
    pub fn player_fullscreen(&self, cx: &App) -> bool {
        (matches!(self.page, Page::Watch)
            && self
                .watching
                .as_ref()
                .is_some_and(|w| w.read(cx).is_fullscreen()))
            || matches!(&self.page, Page::Vod(p) if p.read(cx).is_fullscreen())
    }

    /// The bare title bar under the welcome: the logo where the real one sits and the window buttons.
    pub fn intro_bar(window: &Window) -> gpui::Div {
        let rail = theme::sidebar_rail(window);
        let lights = if cfg!(target_os = "macos") {
            titlebar::TRAFFIC_LIGHTS
        } else {
            0.
        };
        div()
            .flex()
            .items_center()
            .h(px(titlebar::HEIGHT))
            .w_full()
            .child(titlebar::drag(
                div()
                    .flex()
                    .flex_1()
                    .h_full()
                    .items_center()
                    .pl(px(lights
                        + if rail {
                            (theme::RAIL_W - 28.) / 2.
                        } else {
                            16.
                        }))
                    .child(brand_button("intro-logo")),
            ))
            .child(titlebar::window_buttons(window))
    }

    /// The window title bar merged with the app's top bar; empty parts drag the window.
    fn title_bar(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let can_back = !self.back.is_empty();
        let back = div()
            .id("back")
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(32.))
            .rounded(px(8.))
            .when(can_back, |d| {
                d.cursor_pointer()
                    .hover(|s| s.bg(theme::hover()))
                    .active(|s| s.bg(theme::pressed()))
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| this.go_back(window, cx)),
                    )
                    .tooltip(|window, cx| {
                        gpui_component::tooltip::Tooltip::new(t("back")).build(window, cx)
                    })
            })
            .child(ui::icon("arrow-left", 18.).text_color(if can_back {
                theme::text()
            } else {
                theme::dim()
            }));
        // Hidden, the sidebar leaves the logo a column as wide as the avatars' (and no name).
        let rail = theme::sidebar_rail(window) || theme::sidebar_hidden();
        let width = f32::from(window.viewport_size().width);
        let lights = if cfg!(target_os = "macos") {
            titlebar::TRAFFIC_LIGHTS
        } else {
            0.
        };
        // Rough width budget (a semibold 14 px glyph is ~7.8 px): links shrink to icons, then the account
        // button drops the name, so the window buttons are never pushed out.
        let labels = [
            t("nav_home"),
            t("nav_browse"),
            t("nav_following"),
            t("events_title"),
            t("chats_title"),
            t("hub_nav"),
        ];
        let text_w = |s: &str| s.chars().count() as f32 * 7.8;
        let links_full: f32 = labels.iter().map(|l| text_w(l) + 24. + 17. + 7. + 2.).sum();
        let links_compact = labels.len() as f32 * (18. + 17. + 2.);
        let user_name = crate::account::session::user()
            .map(|u| u.username)
            .unwrap_or_default();
        let name_w = text_w(&user_name).min(140.) + 8.;
        let buttons_w = if cfg!(target_os = "macos") {
            8.
        } else {
            3. * 46. + 12.
        };
        // Brand column, back button, paddings, narrowest search, the nameless account cluster (language,
        // settings, rewards, avatar), the window buttons, and some slack for the guess.
        let fixed = theme::sidebar_w(window).max(theme::RAIL_W)
            + lights
            + 32.
            + 8.
            + 12.
            + (180. + 32.)
            + (34. * 3. + 12. + 28. + 14. + 40.)
            + buttons_w
            + 48.;
        // An update banner takes its room too: the links go first, then the banner keeps only the version.
        let banner_full = crate::system::updater::banner_width(false, text_w);
        let banner_short = crate::system::updater::banner_width(true, text_w);
        let compact = width < fixed + links_full + name_w + banner_full;
        let short = width < fixed + links_compact + name_w + banner_full;
        let tight = width < fixed + links_compact + name_w + banner_short;
        crate::account::account_menu::set_compact(tight);
        crate::system::updater::set_short(short);
        // The logo lines up with the sidebar column (the name too, unless collapsed).
        let brand = titlebar::drag(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(10.))
                .h_full()
                .w(px(theme::sidebar_w(window).max(theme::RAIL_W) + lights))
                .pl(px(lights
                    + if rail {
                        (theme::RAIL_W - 28.) / 2.
                    } else {
                        16.
                    }))
                .child(brand_button("logo"))
                .when(!rail, |d| {
                    d.child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::BOLD)
                            .child("KCIKTV"),
                    )
                }),
        );
        let current = self.route.clone();
        let in_hub = HubTab::of(&current).is_some();
        let link = |id: &'static str,
                    icon: &'static str,
                    label: gpui::SharedString,
                    route: Route,
                    cx: &mut Context<Self>| {
            let active = std::mem::discriminant(&route) == std::mem::discriminant(&current)
                || (in_hub && route == Route::Rewards);
            top_link(id, icon, label, active, compact).on_click(cx.listener(
                move |this, _: &ClickEvent, window, cx| this.nav(route.clone(), window, cx),
            ))
        };
        let links = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .child(link("nav-home", "house", t("nav_home"), Route::Home, cx))
            .child(link(
                "nav-browse",
                "compass",
                t("nav_browse"),
                Route::Browse,
                cx,
            ))
            .child(link(
                "nav-following",
                "heart",
                t("nav_following"),
                Route::Following,
                cx,
            ))
            .child(link(
                "nav-events",
                "calendar",
                t("events_title"),
                Route::Events,
                cx,
            ))
            .child({
                // A dot for an unread mention in a followed chat, an unread encrypted message or a request.
                let mentions = crate::chat::chats::unread_mentions() > 0
                    || crate::chat::secure::unread_total() > 0
                    || crate::chat::secure::has_requests();
                div()
                    .relative()
                    .child(link(
                        "nav-chats",
                        "message-square",
                        t("chats_title"),
                        Route::Chats,
                        cx,
                    ))
                    .when(mentions, |d| {
                        d.child(
                            div()
                                .absolute()
                                .top(px(6.))
                                .right(px(6.))
                                .size(px(7.))
                                .rounded_full()
                                .bg(theme::accent()),
                        )
                    })
            })
            .child(link(
                "nav-rewards",
                "trophy",
                t("hub_nav"),
                Route::Rewards,
                cx,
            ));
        let left = div()
            .flex()
            .flex_none()
            .h_full()
            .items_center()
            .gap(px(theme::S2))
            .pl(px(theme::S3))
            .child(back)
            .child(links);
        let middle = div()
            .relative()
            .flex()
            .flex_1()
            .min_w(px(if tight { 0. } else { 180. }))
            .h_full()
            .items_center()
            .justify_center()
            .px(px(theme::S4))
            .child(titlebar::drag(div().absolute().inset_0()))
            .child(div().w_full().max_w(px(440.)).child(self.search.clone()));
        let right = div()
            .flex()
            .flex_none()
            .h_full()
            .items_center()
            .gap(px(theme::S1))
            .child(crate::ui::filter_bar::language_menu())
            .child(
                bar_icon(
                    "nav-settings",
                    "settings",
                    t("settings"),
                    matches!(current, Route::Settings),
                )
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.nav(Route::Settings, window, cx)
                })),
            )
            .child(div().w(px(theme::S1)))
            .child(crate::pages::login::account_button(self.me.clone(), cx))
            .child(div().w(px(theme::S2)));
        titlebar::bar()
            .bg(theme::chrome())
            .border_b_1()
            .border_color(theme::edge())
            .child(brand)
            .child(left)
            .child(middle)
            .child(right)
            .child(titlebar::window_buttons(window))
    }
}

/// A top bar page link (icon only when `compact`); the active one is white with a green icon.
fn top_link(
    id: &'static str,
    icon: &'static str,
    label: gpui::SharedString,
    active: bool,
    compact: bool,
) -> gpui::Stateful<gpui::Div> {
    let group: gpui::SharedString = format!("{id}-g").into();
    let tip = label.clone();
    div()
        .id(id)
        .group(group.clone())
        .flex()
        .flex_none()
        .items_center()
        .gap(px(7.))
        .h(px(34.))
        .px(px(if compact { 9. } else { 12. }))
        .rounded(px(8.))
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .cursor_pointer()
        .when(compact, |d| {
            d.tooltip(move |window, cx| {
                gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
            })
        })
        .when(active, |d| {
            d.bg(theme::selected())
                .text_color(theme::text())
                .child(ui::icon(icon, 17.).text_color(theme::accent()))
        })
        .when(!active, |d| {
            d.text_color(theme::muted())
                .hover(|s| s.bg(theme::hover()).text_color(theme::text()))
                .active(|s| s.bg(theme::pressed()))
                .child(
                    ui::icon(icon, 17.)
                        .text_color(theme::muted())
                        .group_hover(group, |s| s.text_color(theme::text())),
                )
        })
        .when(!compact, |d| d.child(label))
}

fn bar_icon(
    id: &'static str,
    icon: &'static str,
    tip: gpui::SharedString,
    active: bool,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(34.))
        .rounded(px(8.))
        .cursor_pointer()
        .when(active, |d| d.bg(theme::selected()))
        .hover(|s| s.bg(theme::hover()))
        .active(|s| s.bg(theme::pressed()))
        .tooltip(move |window, cx| {
            gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
        })
        .child(ui::icon(icon, 18.).text_color(if active {
            theme::accent()
        } else {
            theme::muted()
        }))
}

/// The logo: a click hides the sidebar entirely, another shows it again as it was.
fn brand_button(id: &'static str) -> impl IntoElement {
    let hidden = theme::sidebar_hidden();
    div()
        .id(id)
        .flex_none()
        .rounded(px(8.))
        .cursor_pointer()
        // Over the bar's drag area: the click is the logo's, not the window's.
        .occlude()
        .hover(|s| s.opacity(0.85))
        .active(|s| s.opacity(0.7))
        .tooltip(move |window, cx| {
            gpui_component::tooltip::Tooltip::new(t(if hidden {
                "sidebar_show"
            } else {
                "sidebar_hide"
            }))
            .build(window, cx)
        })
        .on_click(|_, window, cx| {
            let hide = !theme::sidebar_hidden();
            theme::set_sidebar_hidden(hide);
            crate::system::prefs::update(|p| p.sidebar_hidden = hide);
            window.refresh();
            cx.refresh_windows();
        })
        .child(brand_mark())
}

fn brand_mark() -> impl IntoElement {
    div()
        .flex_none()
        .size(px(28.))
        .rounded(px(8.))
        .shadow(vec![gpui::BoxShadow {
            color: theme::alpha(0x000000, 0.3),
            offset: gpui::point(px(0.), px(2.)),
            blur_radius: px(14.),
            spread_radius: px(-2.),
        }])
        .child(
            img(crate::pages::about::app_icon())
                .size(px(28.))
                .rounded(px(8.))
                .object_fit(ObjectFit::Contain),
        )
}

impl Render for Root {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _p = crate::system::profile::span("root");
        // Re-applied after the appearance resets gpui-component's theme.
        crate::ui::font_pref::apply(cx);
        // Only the watch page folds the sidebar for room.
        if !matches!(self.page, Page::Watch) {
            theme::release_sidebar_auto();
        }
        // A sidebar edge drag ended (wherever the mouse was released): save the layout.
        if self.sidebar_resizing && !cx.has_active_drag() {
            self.sidebar_resizing = false;
            theme::set_sidebar_dragging(false);
            let (width, collapsed) = (theme::sidebar_open_w(), theme::sidebar_collapsed());
            crate::system::prefs::update(|p| {
                p.sidebar_width = Some(width);
                p.sidebar_collapsed = collapsed;
            });
        }
        let page: AnyView = match &self.page {
            Page::Home(p) => p.clone().into(),
            Page::Browse(p) => p.clone().into(),
            Page::Category(p) => p.clone().into(),
            Page::Search(p) => p.clone().into(),
            Page::Channel(p) => p.clone().into(),
            Page::Watch => match &self.watching {
                Some(w) => w.clone().into(),
                None => self.home.clone().into(),
            },
            Page::Vod(p) => p.clone().into(),
            Page::Following(p) => p.clone().into(),
            Page::Settings(p) => p.clone().into(),
            Page::Login(p) => p.clone().into(),
            Page::Rewards(p) => p.clone().into(),
            Page::Events(p) => p.clone().into(),
            Page::Chats(p) => p.clone().into(),
        };
        let on_watch = matches!(self.page, Page::Watch);
        // With a mini player the window redraws per video frame; the page under it is a cached view so
        // it isn't redrawn 30-60 times a second.
        let page = if !on_watch && (self.watching.is_some() || self.vod_mini.is_some()) {
            page.cached(gpui::StyleRefinement::default().size_full())
        } else {
            page
        };
        let fullscreen = self.player_fullscreen(cx);
        let mut content = div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full();
        let page_gen = self.page_gen;
        content = content.child(
            div().flex_1().min_h_0().child(
                div().size_full().child(page).with_animation(
                    ElementId::NamedInteger("page".into(), page_gen),
                    gpui::Animation::new(std::time::Duration::from_millis(240))
                        .with_easing(gpui::ease_out_quint()),
                    |d, delta| d.opacity(0.2 + 0.8 * delta),
                ),
            ),
        );
        if !on_watch {
            if let Some(w) = &self.watching {
                content = content.child(crate::player::watch::mini_player(
                    w.clone(),
                    self.me.clone(),
                    window,
                    cx,
                ));
            } else if let Some(v) = &self.vod_mini {
                content = content.child(crate::player::vod::mini_player(
                    v.clone(),
                    self.me.clone(),
                    window,
                    cx,
                ));
            }
        }
        let mut window_root = div()
            .id("window-root")
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|this, _, window, cx| this.go_back(window, cx)),
            )
            .text_color(theme::text())
            .font_family(crate::ui::font_pref::family())
            // Layer 1: the aurora or the page's blurred picture (over the Acrylic when frosted).
            .child(crate::ui::backdrop::layer(cx));
        if !fullscreen {
            window_root = window_root.child(self.title_bar(window, cx));
        }
        // Absolutely sized so every page gets definite bounds.
        let mut body = div()
            .absolute()
            .top(px(if fullscreen { 0. } else { titlebar::HEIGHT }))
            .left_0()
            .right_0()
            .bottom_0()
            .flex();
        if !fullscreen {
            // Hidden (via the logo): drawn only while it slides away or back.
            theme::sidebar_w(window);
            let hidden = theme::sidebar_hidden();
            let shown = !hidden || theme::sidebar_moving();
            // The page's room for it eases along (see `theme::sidebar_page_w`); the sidebar is drawn over
            // the page's left edge after it.
            if shown {
                body = body.child(div().flex_none().h_full().w(px(theme::sidebar_page_w(window))));
            }
            body = body.child(content);
            if shown {
                body = body.child(div().absolute().top_0().bottom_0().left_0().child(self.sidebar(window, cx)));
            }
            if !hidden {
                body = body.child(self.sidebar_edge(window, cx));
            }
        } else {
            body = body.child(content);
        }
        window_root = window_root.child(body);
        if self.help_open {
            let me = self.me.clone();
            window_root = window_root.child(shortcuts::dialog(move |_, cx| {
                let _ = me.update(cx, |root, cx| {
                    root.help_open = false;
                    cx.notify();
                });
            }));
        }
        if let Some(editor) = crate::chat::chat_view::stream_editor::dialog() {
            window_root = window_root.child(editor);
        }
        if let Some(unban) = crate::chat::chat_view::unban::dialog() {
            window_root = window_root.child(unban);
        }
        if let Some(prompt) = crate::ui::link_prompt::dialog(cx) {
            window_root = window_root.child(prompt);
        }
        if let Some(prompt) = crate::ui::close_prompt::dialog(cx) {
            window_root = window_root.child(prompt);
        }
        if let Some(d) = crate::account::streak::dialog(cx) {
            window_root = window_root.child(d);
        }
        if let Some(d) = crate::account::skins::dialog(cx) {
            window_root = window_root.child(d);
        }
        if let Some(zoom) = &self.zoom {
            match crate::player::stream_zoom::layer(zoom, window, cx) {
                Some(layer) => window_root = window_root.child(layer),
                None => self.zoom = None,
            }
        }
        if let Some(o) = crate::account::rewards::overlay(window, cx) {
            window_root = window_root.child(o);
        }
        if let Some(o) = crate::ui::picture_view::overlay(window, cx) {
            window_root = window_root.child(o);
        }
        // The welcome goes over everything and draws its own bare title bar.
        if let Some(intro) = &self.intro {
            window_root = window_root.child(intro.clone());
        }
        window_root
    }
}
