//! Blerp, a native extension: the streamer's soundboard played with channel points, and the points earned while
//! watching (as Blerp's own browser extension and the Android app do).

mod channel;
pub use channel::BlerpChannel;
mod panel;
pub mod session;

use super::{
    Attached, ButtonState, ChannelCtx, Extension, Icon, Kind, Manifest, Opener, Permission,
    Setting, SettingControl,
};
use crate::system::i18n::t;
use gpui::{App, AppContext, SharedString};
use std::rc::Rc;

pub const ID: &str = "blerp";

pub struct Blerp {
    manifest: Manifest,
}

impl Blerp {
    pub fn new() -> Self {
        Blerp {
            manifest: Manifest {
                id: ID.into(),
                name: "Blerp".into(),
                version: env!("CARGO_PKG_VERSION").into(),
                author: "KCIKTV".into(),
                description: t("blerp_desc"),
                homepage: Some("https://blerp.com".into()),
                icon: Icon::App("blerp".into()),
                permissions: vec![
                    Permission::Network("api.blerp.com".into()),
                    Permission::KickSession("blerp.com"),
                    Permission::Currency("Blerp"),
                ],
                kind: Kind::Native,
            },
        }
    }
}

impl Extension for Blerp {
    fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    fn attach(&self, ctx: &ChannelCtx, cx: &mut App) -> Option<Attached> {
        if !session::can_open() {
            return None;
        }
        let entity = cx.new(|cx| channel::BlerpChannel::new(ctx.clone(), cx));
        let read = entity.clone();
        Some(Attached {
            id: ID.into(),
            button: Rc::new(move |cx| read.read(cx).button()),
            opener: Opener::View(entity.into()),
        })
    }

    fn settings(&self) -> Vec<Setting> {
        let signed_in = session::has_session();
        vec![Setting {
            title: t("settings_clear_blerp_auth"),
            description: Some(if signed_in {
                t("settings_clear_blerp_auth_desc")
            } else {
                t("settings_blerp_signed_out")
            }),
            control: if signed_in {
                SettingControl::Button(
                    "log-out",
                    t("settings_clear"),
                    Rc::new(|_| session::forget_session()),
                )
            } else {
                SettingControl::Button(
                    "log-in",
                    t("blerp_sign_in"),
                    Rc::new(|_| session::sign_in(None, None)),
                )
            },
        }]
    }

    fn reset(&self) {
        session::forget_session();
    }
}

/// A button state saying what Blerp has for the viewer here.
fn button_state(points: Option<i64>, manual: bool) -> ButtonState {
    let badge =
        points.map(|p| SharedString::from(kciktv_core::format::format_viewer_count(p.max(0))));
    let tip = match (&badge, manual) {
        (_, true) => t("blerp_manual_tip"),
        (Some(p), false) => crate::system::i18n::tf("blerp_points_tip", &[p]),
        (None, false) => t("blerp_title"),
    };
    ButtonState {
        tip,
        badge,
        lit: manual,
    }
}
