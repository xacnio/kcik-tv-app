//! Approving a TV's sign-in from here, like Android's QR scanner: paste the TV's link or a screenshot of its QR
//! (`kick.com/tv/login?uuid=…&code=…`), compare the code, and confirm with this account's token.

use crate::system::i18n::{t, tf};
use crate::{system::rt, account::session, ui::theme, ui, ui::widgets};
use gpui::{
    ClipboardEntry, Context, Entity, FontWeight, IntoElement, ParentElement, Render, SharedString,
    Styled, Window, div, prelude::*, px,
};
use gpui_component::input::{Input, InputEvent, InputState};
use kciktv_core::Endpoint;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TvCode {
    pub uuid: String,
    pub code: String,
}

/// The `uuid` and `code` of a TV sign-in link (a URL, or only its `?query`); `None` if it has none.
pub fn parse(text: &str) -> Option<TvCode> {
    let text = text.trim();
    let query = match text.split_once('?') {
        Some((_, q)) => q,
        None if text.contains('=') => text,
        None => return None,
    };
    let query = query.split('#').next().unwrap_or("");
    let mut uuid = None;
    let mut code = None;
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        let value = crate::system::webview::percent_decode(&value.replace('+', " "))
            .trim()
            .to_string();
        if value.is_empty() {
            continue;
        }
        match key {
            "uuid" => uuid = Some(value),
            "code" => code = Some(value),
            _ => {}
        }
    }
    Some(TvCode {
        uuid: uuid?,
        code: code?,
    })
}

/// The text of the first QR code in a picture (PNG, JPEG, …).
pub fn decode_qr(bytes: &[u8]) -> Option<String> {
    let picture = image::load_from_memory(bytes).ok()?;
    // Very large screenshots: a smaller copy is quicker and reads as well.
    let picture = if picture.width().max(picture.height()) > 2000 {
        picture.thumbnail(2000, 2000)
    } else {
        picture
    };
    let mut prepared = rqrr::PreparedImage::prepare(picture.to_luma8());
    prepared
        .detect_grids()
        .into_iter()
        .find_map(|grid| grid.decode().ok().map(|(_, text)| text))
}

enum Phase {
    /// Waiting for a link or a picture; a note about the last try.
    Entry(Option<SharedString>),
    Reading,
    Confirm(TvCode),
    Sending(TvCode),
    Sent,
    Failed(TvCode, String),
}

pub struct TvApprove {
    input: Entity<InputState>,
    phase: Phase,
    _sub: gpui::Subscription,
}

impl TvApprove {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("https://kick.com/tv/login?uuid=…&code=…")
        });
        let sub =
            cx.subscribe_in(
                &input,
                window,
                |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => this.use_input(window, cx),
                    InputEvent::Change => {
                        // A pasted link goes straight to the confirmation.
                        let text = this.input.read(cx).value().to_string();
                        if let Some(found) = parse(&text) {
                            this.found(found, window, cx);
                        }
                    }
                    _ => {}
                },
            );
        Self {
            input,
            phase: Phase::Entry(None),
            _sub: sub,
        }
    }

    fn found(&mut self, code: TvCode, window: &mut Window, cx: &mut Context<Self>) {
        self.phase = Phase::Confirm(code);
        self.input.update(cx, |i, cx| i.set_value("", window, cx));
        cx.notify();
    }

    fn invalid(&mut self, cx: &mut Context<Self>) {
        self.phase = Phase::Entry(Some(t("invalid_qr_code")));
        cx.notify();
    }

    fn use_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value().to_string();
        if text.trim().is_empty() {
            return;
        }
        match parse(&text) {
            Some(code) => self.found(code, window, cx),
            None => self.invalid(cx),
        }
    }

    /// A link, a copied picture or a copied picture file from the clipboard.
    fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else {
            return self.invalid(cx);
        };
        for entry in item.entries() {
            match entry {
                ClipboardEntry::String(text) => {
                    if let Some(code) = parse(text.text()) {
                        return self.found(code, window, cx);
                    }
                    // A copied picture file comes as its path.
                    let path = std::path::PathBuf::from(
                        text.text()
                            .lines()
                            .next()
                            .unwrap_or("")
                            .trim()
                            .trim_matches('"'),
                    );
                    if path.is_file() {
                        return self.read_file(path, cx);
                    }
                }
                ClipboardEntry::Image(image) => return self.read_picture(image.bytes.clone(), cx),
            }
        }
        self.invalid(cx);
    }

    fn pick_file(&mut self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("tv_approve_open_image")),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update(cx, |this, cx| this.read_file(path, cx));
        })
        .detach();
    }

    fn read_file(&mut self, path: std::path::PathBuf, cx: &mut Context<Self>) {
        match std::fs::read(&path) {
            Ok(bytes) => self.read_picture(bytes, cx),
            Err(_) => self.invalid(cx),
        }
    }

    fn read_picture(&mut self, bytes: Vec<u8>, cx: &mut Context<Self>) {
        self.phase = Phase::Reading;
        cx.notify();
        let work = cx
            .background_executor()
            .spawn(async move { decode_qr(&bytes) });
        cx.spawn(async move |this, cx| {
            let text = work.await;
            let _ = this.update(cx, |this, cx| match text.as_deref().and_then(parse) {
                Some(code) => {
                    this.phase = Phase::Confirm(code);
                    cx.notify();
                }
                None => this.invalid(cx),
            });
        })
        .detach();
    }

    fn send(&mut self, code: TvCode, cx: &mut Context<Self>) {
        let Some(token) = session::raw_token() else {
            self.phase = Phase::Failed(code, t("login_required").to_string());
            cx.notify();
            return;
        };
        self.phase = Phase::Sending(code.clone());
        cx.notify();
        let body = serde_json::json!({ "uuid": code.uuid, "key": code.code }).to_string();
        let request = rt::spawn(async move {
            let reply = rt::http()
                .send(
                    Endpoint::LinkTvDevice {
                        token: format!("Bearer {token}"),
                        body,
                    }
                    .request(),
                )
                .await;
            match reply {
                Ok(r) if r.is_success() => Ok(()),
                Ok(r) => Err(if r.body.trim().is_empty() {
                    format!("HTTP {}", r.status)
                } else {
                    format!("HTTP {}: {}", r.status, short(&r.body))
                }),
                Err(e) => Err(e.to_string()),
            }
        });
        cx.spawn(async move |this, cx| {
            let result = request.await.unwrap_or_else(|| Err("cancelled".into()));
            let _ = this.update(cx, |this, cx| {
                this.phase = match result {
                    Ok(()) => Phase::Sent,
                    Err(e) => {
                        log::warn!("approving the TV sign-in failed: {e}");
                        Phase::Failed(code, e)
                    }
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn reset(&mut self, cx: &mut Context<Self>) {
        self.phase = Phase::Entry(None);
        cx.notify();
    }
}

/// A server message cut to one readable line.
fn short(body: &str) -> String {
    let message = serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| {
            v.get("message")
                .and_then(|m| m.as_str())
                .map(str::to_string)
        })
        .unwrap_or_else(|| body.trim().to_string());
    message.chars().take(160).collect()
}

impl Render for TvApprove {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let head = div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .child(t("tv_qr_login")),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme::muted())
                    .child(t("tv_approve_hint")),
            );
        let body =
            match &self.phase {
                Phase::Entry(_) | Phase::Reading => {
                    let reading = matches!(self.phase, Phase::Reading);
                    let note = match &self.phase {
                        Phase::Entry(Some(note)) => Some(note.clone()),
                        _ => None,
                    };
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(theme::S2))
                        .child(Input::new(&self.input).h(px(34.)))
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(px(theme::S2))
                                .child(
                                    widgets::button_icon(
                                        "tv-paste",
                                        Some("copy"),
                                        t("tv_approve_paste"),
                                    )
                                    .on_click(
                                        cx.listener(|this, _, window, cx| this.paste(window, cx)),
                                    ),
                                )
                                .child(
                                    widgets::button_icon(
                                        "tv-image",
                                        Some("image"),
                                        t("tv_approve_open_image"),
                                    )
                                    .on_click(cx.listener(|this, _, _, cx| this.pick_file(cx))),
                                )
                                .when(reading, |d| d.child(ui::spinner("tv-reading", 16.))),
                        )
                        .when_some(note, |d, note| d.child(widgets::error_note(note)))
                        .into_any_element()
                }
                Phase::Confirm(code) | Phase::Sending(code) | Phase::Failed(code, _) => {
                    let sending = matches!(self.phase, Phase::Sending(_));
                    let error = match &self.phase {
                        Phase::Failed(_, e) => Some(tf("request_failed", &[e])),
                        _ => None,
                    };
                    let to_send = code.clone();
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(theme::S3))
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme::muted())
                                .child(t("qr_confirm_instruction")),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap(px(4.))
                                .py(px(theme::S3))
                                .rounded(px(theme::R_CARD))
                                .bg(theme::ink(0.06))
                                .border_1()
                                .border_color(theme::edge())
                                .child(widgets::caps_label(t("code_label")))
                                .child(
                                    div()
                                        .text_size(px(28.))
                                        .font_weight(FontWeight::BOLD)
                                        .font_family(theme::FONT_MONO)
                                        .text_color(theme::accent())
                                        .child(code.code.clone()),
                                ),
                        )
                        .when_some(error, |d, e| d.child(widgets::error_note(e)))
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap(px(theme::S2))
                                .child(
                                    widgets::ghost_button("tv-cancel", None, t("cancel"))
                                        .on_click(cx.listener(|this, _, _, cx| this.reset(cx))),
                                )
                                .child(if sending {
                                    widgets::busy_button("tv-sending", t("confirm"))
                                } else {
                                    widgets::primary_button_icon(
                                        "tv-confirm",
                                        Some("check"),
                                        t("confirm"),
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| this.send(to_send.clone(), cx),
                                    ))
                                }),
                        )
                        .into_any_element()
                }
                Phase::Sent => div()
                    .flex()
                    .items_center()
                    .gap(px(theme::S2))
                    .child(div().flex_1().child(widgets::notice(
                        "circle-check",
                        theme::accent(),
                        t("request_sent"),
                    )))
                    .child(
                        widgets::ghost_button("tv-again", Some("qr-code"), t("tv_approve_another"))
                            .on_click(cx.listener(|this, _, _, cx| this.reset(cx))),
                    )
                    .into_any_element(),
            };
        div()
            .flex()
            .flex_col()
            .gap(px(theme::S3))
            .py(px(theme::S3))
            .child(head)
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_and_queries() {
        let want = Some(TvCode {
            uuid: "a1-b2".into(),
            code: "XY12".into(),
        });
        assert_eq!(
            parse("https://kick.com/tv/login?uuid=a1-b2&code=XY12"),
            want
        );
        assert_eq!(parse("?uuid=a1-b2&code=XY12"), want);
        assert_eq!(parse("  code=XY12&uuid=a1-b2  "), want);
        assert_eq!(
            parse("https://kick.com/tv/login?uuid=a1%2Db2&code=XY12#x"),
            want
        );
        assert_eq!(parse("https://kick.com/tv/login?uuid=a1-b2"), None);
        assert_eq!(parse("hello"), None);
    }

    #[test]
    fn reads_a_qr_picture() {
        let link = "https://kick.com/tv/login?uuid=1234&code=ABCD";
        let code = qrcode::QrCode::new(link.as_bytes()).unwrap();
        let width = code.width();
        let colors = code.to_colors();
        let scale = 8u32;
        let border = 4u32;
        let side = (width as u32 + border * 2) * scale;
        let picture = image::GrayImage::from_fn(side, side, |x, y| {
            let (cx, cy) = (
                (x / scale) as i64 - border as i64,
                (y / scale) as i64 - border as i64,
            );
            let dark = cx >= 0
                && cy >= 0
                && (cx as usize) < width
                && (cy as usize) < width
                && colors[cy as usize * width + cx as usize] == qrcode::Color::Dark;
            image::Luma([if dark { 0 } else { 255 }])
        });
        let mut png = Vec::new();
        image::DynamicImage::ImageLuma8(picture)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        assert_eq!(decode_qr(&png).as_deref(), Some(link));
    }
}
