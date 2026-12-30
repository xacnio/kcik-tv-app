//! The channel's About under the live player: bio, socials and the channel's own panels.

use gpui::{Context, IntoElement, ParentElement, Render, Styled, Window, div, px};
use kciktv_core::api_discovery::ChannelLink;
use kciktv_core::models::ChannelDetail;

use crate::player::player_view as pv;
use crate::{system::rt, ui::theme, ui};

pub struct ChannelAbout {
    detail: Option<ChannelDetail>,
    links: Vec<ChannelLink>,
}

impl ChannelAbout {
    pub fn new(slug: String, cx: &mut Context<Self>) -> Self {
        let channel = {
            let slug = slug.clone();
            rt::spawn(async move { rt::api().channel(&slug).await })
        };
        cx.spawn(async move |this, cx| {
            if let Some(Ok(detail)) = channel.await {
                let _ = this.update(cx, |about, cx| {
                    about.detail = Some(detail);
                    cx.notify();
                });
            }
        })
        .detach();
        let links = rt::spawn(async move { rt::api().channel_links(&slug).await });
        cx.spawn(async move |this, cx| {
            if let Some(Ok(links)) = links.await {
                let _ = this.update(cx, |about, cx| {
                    about.links = links;
                    cx.notify();
                });
            }
        })
        .detach();
        ChannelAbout {
            detail: None,
            links: Vec::new(),
        }
    }
}

impl Render for ChannelAbout {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(detail) = self.detail.clone() else {
            return div()
                .flex()
                .flex_col()
                .gap(px(theme::S3))
                .child(ui::skeleton("about-sk-title", px(220.), px(18.), 5.))
                .child(ui::skeleton_lines("about-sk", 3, 12.))
                .into_any_element();
        };
        let width = pv::stage_width(window, true, crate::player::watch::chat_width(window));
        let columns = ((width / 300.).floor() as usize).clamp(1, 3);
        crate::pages::channel::about_view(&detail, &self.links, columns, false, window, cx)
    }
}
