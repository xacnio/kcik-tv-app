//! Kick clip links in chat get a small card under the line (fetched once per clip, only for drawn lines);
//! clicking it opens the clip in the app.

use super::{ChatLine, ChatPanel, Token, links};
use crate::root::Route;
use crate::player::vod::VodTarget;
use crate::{ui::images, system::rt, ui::theme, ui};
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, IntoElement, ParentElement, SharedString, Styled,
    div, img, prelude::*, px,
};
use kciktv_core::format::{format_duration_short, format_number_grouped};
use kciktv_core::models::clip::ChannelClip;
use std::sync::Arc;

pub(super) enum ClipCard {
    Loading,
    Ready(Arc<ChannelClip>),
    Failed,
}

/// The first Kick clip a line links to: its id and the link.
fn clip_of(line: &ChatLine) -> Option<(String, SharedString)> {
    line.tokens.iter().find_map(|t| match t {
        Token::Link(_, url) => match links::kick_route(url) {
            Some(Route::Vod(VodTarget::Clip { id, .. })) if !id.is_empty() => {
                Some((id, url.clone()))
            }
            _ => None,
        },
        _ => None,
    })
}

impl ChatPanel {
    /// The card for the clip `line` links to, once loaded (nothing until then, so the line grows once).
    pub(super) fn clip_card(
        &mut self,
        line: &ChatLine,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if line.deleted || line.notice {
            return None;
        }
        let (id, url) = clip_of(line)?;
        let clip = match self.clips.get(&id) {
            Some(ClipCard::Ready(clip)) => clip.clone(),
            Some(_) => return None,
            None => {
                self.load_clip(id, cx);
                return None;
            }
        };
        let seq = line.seq as usize;
        let thumb = clip
            .thumbnail_url
            .as_deref()
            .and_then(|u| images::get(u, cx));
        let title: SharedString = clip
            .title
            .clone()
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| "Clip".into())
            .into();
        let channel = clip
            .channel
            .as_ref()
            .and_then(|c| c.username.clone())
            .unwrap_or_default();
        let views = txf!(
            "chat_clip_views",
            "%s views",
            format_number_grouped(clip.view_count())
        );
        let meta: SharedString = if channel.is_empty() {
            views
        } else {
            format!("{channel} · {views}").into()
        };
        let mut picture = div()
            .relative()
            .flex_none()
            .w(px(96.))
            .h(px(54.))
            .rounded(px(theme::R_SM))
            .overflow_hidden()
            .bg(theme::skeleton());
        if let Some(image) = thumb {
            picture = picture.child(img(image).size_full().object_fit(gpui::ObjectFit::Cover));
        }
        if let Some(d) = clip.duration.filter(|d| *d > 0) {
            picture = picture.child(
                div()
                    .absolute()
                    .bottom(px(3.))
                    .right(px(3.))
                    .px(px(4.))
                    .rounded(px(3.))
                    .bg(gpui::rgba(0x000000b3))
                    .text_color(gpui::white())
                    .text_size(px(10.))
                    .font_family(theme::FONT_MONO)
                    .child(SharedString::from(format_duration_short(d))),
            );
        }
        Some(
            div()
                .id(("chat-clip", seq))
                .mt(px(4.))
                .flex()
                .items_center()
                .gap(px(theme::S2))
                .p(px(5.))
                .rounded(px(theme::R_MD))
                .bg(theme::glass_fill())
                .border_1()
                .border_color(theme::edge())
                .cursor_pointer()
                .hover(|s| s.bg(theme::hover()))
                .child(picture)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(4.))
                                .text_xs()
                                .text_color(theme::accent())
                                .child(ui::icon("clapperboard", 11.).text_color(theme::accent()))
                                .child(tx!("chat_clip", "Clip")),
                        )
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .truncate()
                                .child(title),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme::muted())
                                .truncate()
                                .child(meta),
                        ),
                )
                .on_click(
                    cx.listener(move |panel, _: &ClickEvent, _, cx| panel.open_link(&url, cx)),
                )
                .into_any_element(),
        )
    }

    fn load_clip(&mut self, id: String, cx: &mut Context<Self>) {
        self.clips.insert(id.clone(), ClipCard::Loading);
        let key = id.clone();
        self.act(
            async move { rt::api().clip_play(&key).await },
            move |panel, result, cx| {
                let card = match result {
                    Ok(clip) => ClipCard::Ready(Arc::new(clip)),
                    Err(e) => {
                        log::debug!("clip {id}: {e}");
                        ClipCard::Failed
                    }
                };
                let ready = matches!(card, ClipCard::Ready(_));
                panel.clips.insert(id.clone(), card);
                if ready {
                    // The lines with this clip grow: have the list measure them again.
                    panel.sync_list();
                    for ix in 0..panel.lines.len() {
                        if clip_of(&panel.lines[ix]).is_some_and(|(c, _)| c == id) {
                            panel.list.splice(ix..ix + 1, 1);
                        }
                    }
                    cx.notify();
                }
            },
            cx,
        );
    }
}
