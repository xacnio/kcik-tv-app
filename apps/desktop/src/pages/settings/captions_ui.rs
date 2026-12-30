//! Settings › Captions: automatic captions on or off, how they're made (speech models, per-language
//! models, instant words, spoken language, GPU), their size, and model downloads.

use super::{SettingsPage, block, field, row, segmented};
use crate::player::captions::{self, Status};
use crate::system::i18n::{t, tf};
use crate::player::models::{self, Pack, State};
use crate::player::player_prefs::{self, GameMode, TranslateEngine, TranslateShow};
use crate::{system::storage, ui::theme, player::translate, player::translate_local, ui::widgets};
use gpui::{
    AnyElement, ClickEvent, Context, Entity, IntoElement, ParentElement, SharedString, Styled,
    Subscription, Window, div, prelude::*, px,
};
use gpui_component::Disableable;
use gpui_component::input::{InputEvent, InputState};
use gpui_component::switch::Switch;
use std::time::Duration;

/// Translation fields: an OpenAI-compatible server's URL and model, and an engine's API key (masked, sealed
/// in the vault).
pub(super) struct TranslateUi {
    url: Entity<InputState>,
    model: Entity<InputState>,
    key: Entity<InputState>,
    /// What the last key entry did: saved, or refused (the vault is locked).
    key_note: Option<(SharedString, bool)>,
}

impl TranslateUi {
    pub(super) fn new(
        window: &mut Window,
        cx: &mut Context<SettingsPage>,
    ) -> (TranslateUi, Vec<Subscription>) {
        let prefs = player_prefs::get();
        let url = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("http://localhost:11434/v1")
                .default_value(prefs.translate_api_url.clone())
        });
        let model = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("gemma3:4b")
                .default_value(prefs.translate_api_model.clone())
        });
        let key = cx.new(|cx| InputState::new(window, cx).masked(true));
        let mut subs = Vec::new();
        for (input, set) in [
            (
                &url,
                (|p: &mut player_prefs::PlayerPrefs, v: String| p.translate_api_url = v)
                    as fn(&mut player_prefs::PlayerPrefs, String),
            ),
            (&model, |p, v| p.translate_api_model = v),
        ] {
            subs.push(cx.subscribe_in(
                input,
                window,
                move |_, input, event: &InputEvent, _, cx| {
                    if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                        let value = input.read(cx).value().trim().to_owned();
                        player_prefs::update(|p| set(p, value));
                        translate::reset();
                        cx.notify();
                    }
                },
            ));
        }
        subs.push(cx.subscribe_in(
            &key,
            window,
            |page, input, event: &InputEvent, window, cx| {
                if !matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    return;
                }
                let value = input.read(cx).value().trim().to_owned();
                if value.is_empty() {
                    return;
                }
                let engine = player_prefs::get().translate_engine;
                page.translate.key_note = Some(if translate::set_key(engine, &value) {
                    (t("translate_key_saved"), true)
                } else {
                    (t("translate_key_locked"), false)
                });
                input.update(cx, |input, cx| input.set_value("", window, cx));
                cx.notify();
            },
        ));
        (
            TranslateUi {
                url,
                model,
                key,
                key_note: None,
            },
            subs,
        )
    }
}

impl SettingsPage {
    pub(super) fn captions_rows(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let prefs = player_prefs::get();
        let status = captions::status();
        // While game mode watches for a game, this page shows what it sees.
        let watching = prefs.caption_game_mode == GameMode::Auto;
        if models::downloading()
            || storage::busy()
            || watching
            || matches!(status, Status::Starting)
        {
            self.tick_captions(cx);
        }
        let mut rows = Vec::new();
        rows.push(row(
            t("captions_auto_title"),
            Some(t("captions_auto_hint")),
            Switch::new("captions-on")
                .checked(prefs.captions)
                .on_click(|on, window, _| {
                    let on = *on;
                    player_prefs::update(|p| p.captions = on);
                    captions::retry();
                    window.refresh();
                }),
        ));
        if let Some(note) = status_note(&status, prefs.captions) {
            rows.push(div().pb(px(theme::S3)).child(note).into_any_element());
        }

        let chosen = captions::chosen_model();
        let mut speech = div().flex().flex_col().flex_1().min_w_0();
        for (ix, m) in kciktv_captions::MODELS.iter().enumerate() {
            speech = speech.child(model_entry(
                ("caption-model", ix),
                Pack::Speech(m),
                speech_name(m.id).into(),
                format!("{} · {} MB", model_label(m.id), m.size_mb).into(),
                Some((m.id == chosen.id, move |_: &mut gpui::App| {
                    player_prefs::update(|p| p.caption_model = m.id.into());
                    captions::retry();
                })),
            ));
        }
        rows.push(block(
            t("captions_model"),
            Some(t("captions_model_hint")),
            speech,
        ));
        rows.push(block(
            t("captions_by_language"),
            Some(t("captions_by_language_hint")),
            by_language(&prefs.caption_models),
        ));
        rows.push(block(
            t("captions_instant"),
            Some(t("captions_instant_hint")),
            instant_models(prefs.caption_instant),
        ));

        rows.push(row(
            t("captions_language"),
            Some(t("captions_language_hint")),
            language_button(&prefs.caption_language),
        ));

        let gpu = captions::gpu_available();
        rows.push(row(
            t("captions_gpu"),
            Some(if gpu {
                t("captions_gpu_hint")
            } else {
                t("captions_gpu_missing")
            }),
            Switch::new("captions-gpu")
                .checked(prefs.caption_gpu && gpu)
                .disabled(!gpu)
                .on_click(|on, window, _| {
                    let on = *on;
                    player_prefs::update(|p| p.caption_gpu = on);
                    captions::retry();
                    window.refresh();
                }),
        ));
        rows.push(row(
            t("captions_game_mode"),
            Some(t("captions_game_mode_hint")),
            segmented(
                "captions-game-mode",
                prefs.caption_game_mode,
                vec![
                    (GameMode::Auto, t("captions_game_mode_auto")),
                    (GameMode::On, t("captions_game_mode_on")),
                    (GameMode::Off, t("captions_game_mode_off")),
                ],
                |mode, window, _| {
                    player_prefs::update(|p| p.caption_game_mode = mode);
                    captions::retry();
                    window.refresh();
                },
            ),
        ));
        let seen = match (prefs.caption_game_mode, crate::system::gaming::detected()) {
            (GameMode::Auto, Some(game)) => Some(widgets::notice(
                "circle-check",
                theme::accent(),
                tf("captions_game_detected", &[&game]),
            )),
            (GameMode::Auto, None) => Some(widgets::notice(
                "captions",
                theme::muted(),
                t("captions_game_none"),
            )),
            (GameMode::On, _) => Some(widgets::notice(
                "circle-check",
                theme::accent(),
                t("captions_game_forced"),
            )),
            (GameMode::Off, _) => None,
        };
        if let Some(seen) = seen {
            rows.push(div().pb(px(theme::S3)).child(seen).into_any_element());
        }
        rows.extend(self.caption_look_rows());
        rows.extend(self.translate_rows(cx));
        rows
    }

    /// Translation: on/off, target language, display, and the translator (local model, OpenAI-compatible,
    /// DeepL, Google).
    fn translate_rows(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let prefs = player_prefs::get();
        let mut rows = Vec::new();
        rows.push(row(
            t("translate_title"),
            Some(t("translate_hint")),
            Switch::new("translate-on")
                .checked(prefs.translate)
                .on_click(|on, window, _| {
                    let on = *on;
                    player_prefs::update(|p| p.translate = on);
                    translate::reset();
                    translate_local::retry();
                    window.refresh();
                }),
        ));
        if !prefs.translate {
            return rows;
        }
        rows.push(row(
            t("translate_to"),
            None,
            target_button(&prefs.translate_to),
        ));
        rows.push(row(
            t("translate_show"),
            None,
            segmented(
                "translate-show",
                prefs.translate_show,
                vec![
                    (TranslateShow::Both, t("translate_show_both")),
                    (TranslateShow::Translation, t("translate_show_only")),
                ],
                |show, window, _| {
                    player_prefs::update(|p| p.translate_show = show);
                    window.refresh();
                },
            ),
        ));

        let engine = prefs.translate_engine;
        // Fills the card so the hints wrap; the choices keep their own width.
        let mut body = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(px(10.))
            .child(
                div().flex().child(segmented(
                    "translate-engine",
                    engine,
                    TranslateEngine::ALL
                        .iter()
                        .map(|&e| (e, engine_label(e)))
                        .collect(),
                    |engine, window, _| {
                        player_prefs::update(|p| p.translate_engine = engine);
                        translate::reset();
                        translate_local::retry();
                        window.refresh();
                    },
                )),
            );
        let ui = &self.translate;
        // While the model downloads or loads, sentences wait: not a failure.
        let mut busy = false;
        match engine {
            TranslateEngine::Local => {
                let status = translate_local::status();
                busy = matches!(status, Some(Status::NoModel | Status::Starting));
                if matches!(status, Some(Status::Starting)) || models::downloading() {
                    self.tick_captions(cx);
                }
                body = body.child(local_models(status));
            }
            TranslateEngine::Openai => {
                body = body
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(theme::S3))
                            .child(field(t("translate_api_url"), &ui.url))
                            .child(field(t("translate_api_model"), &ui.model)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::muted())
                            .child(t("translate_openai_hint")),
                    )
                    .child(key_row(engine, ui, t("translate_key_optional")));
            }
            TranslateEngine::Deepl | TranslateEngine::Google => {
                body = body
                    .child(div().text_xs().text_color(theme::muted()).child(t(
                        if engine == TranslateEngine::Deepl {
                            "translate_deepl_hint"
                        } else {
                            "translate_google_hint"
                        },
                    )))
                    .child(key_row(
                        engine,
                        ui,
                        t(if engine == TranslateEngine::Google {
                            "translate_key_optional"
                        } else {
                            "translate_key"
                        }),
                    ));
            }
        }
        if let Some(e) = translate::last_error().filter(|_| !busy) {
            body = body.child(widgets::error_note(tf("translate_failed", &[&e])));
        }
        rows.push(block(
            t("translate_engine"),
            Some(t("translate_engine_hint")),
            body,
        ));
        rows
    }

    /// Redraws the download or start-up state half a second later.
    pub(super) fn tick_captions(&mut self, cx: &mut Context<Self>) {
        if self.captions_tick {
            return;
        }
        self.captions_tick = true;
        cx.spawn(async move |page, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(500))
                .await;
            let _ = page.update(cx, |page, cx| {
                page.captions_tick = false;
                cx.notify();
            });
        })
        .detach();
    }
}

/// Languages with a model of their own, each with a remove button, then one to add another.
fn by_language(chosen: &std::collections::BTreeMap<String, String>) -> gpui::Div {
    let mut list = div().flex().flex_col().gap(px(8.));
    for (ix, (code, id)) in chosen.iter().enumerate() {
        let current = kciktv_captions::model(id).map_or("turbo", |m| m.id);
        let set_code = code.clone();
        let remove_code = code.clone();
        let model = kciktv_captions::model(current);
        list = list.child(
            div()
                .id(("caption-language-model", ix))
                .flex()
                .items_center()
                .gap(px(theme::S3))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_sm()
                                .child(crate::player::player_view::language_name(code)),
                        )
                        .when_some(model.filter(|m| !Pack::Speech(m).installed()), |d, m| {
                            d.child(
                                div()
                                    .text_xs()
                                    .text_color(theme::muted())
                                    .child(tf("captions_model_missing", &[&m.size_mb])),
                            )
                        }),
                )
                .child(segmented(
                    "caption-language-model-pick",
                    current,
                    kciktv_captions::MODELS
                        .iter()
                        .map(|m| (m.id, model_label(m.id)))
                        .collect(),
                    move |id, window, _| {
                        let code = set_code.clone();
                        player_prefs::update(|p| {
                            p.caption_models.insert(code, id.into());
                        });
                        captions::retry();
                        window.refresh();
                    },
                ))
                .child(
                    widgets::icon_button(
                        "caption-language-model-remove",
                        "x",
                        t("captions_language_remove"),
                    )
                    .on_click(move |_: &ClickEvent, window, _| {
                        let code = remove_code.clone();
                        player_prefs::update(|p| {
                            p.caption_models.remove(&code);
                        });
                        captions::retry();
                        window.refresh();
                    }),
                ),
        );
    }
    list.child(div().flex().child(add_language_button(chosen)))
}

/// Adds a language with the best model; it can be changed in its row.
fn add_language_button(chosen: &std::collections::BTreeMap<String, String>) -> impl IntoElement {
    use gpui_component::Sizable;
    use gpui_component::button::Button;
    use gpui_component::menu::{DropdownMenu, PopupMenuItem};
    let taken: Vec<String> = chosen.keys().cloned().collect();
    Button::new("caption-language-add")
        .outline()
        .small()
        .icon(gpui_component::IconName::Plus)
        .label(t("captions_language_add"))
        .dropdown_menu_with_anchor(gpui::Corner::TopLeft, move |mut menu, _, _| {
            menu = menu.min_w(px(200.)).max_h(px(360.)).scrollable(true);
            for &code in kciktv_captions::LANGUAGES {
                if taken.iter().any(|t| t == code) {
                    continue;
                }
                menu = menu.item(
                    PopupMenuItem::new(crate::player::player_view::language_name(code)).on_click(
                        move |_: &ClickEvent, window: &mut gpui::Window, _: &mut gpui::App| {
                            player_prefs::update(|p| {
                                p.caption_models.insert(code.into(), "turbo".into());
                            });
                            captions::retry();
                            window.refresh();
                        },
                    ),
                );
            }
            menu
        })
}

/// The instant words switch and the streaming models.
fn instant_models(on: bool) -> gpui::Div {
    let mut list =
        div().flex().flex_col().flex_1().min_w_0().child(
            div().flex().pb(px(theme::S1)).child(
                Switch::new("captions-instant")
                    .checked(on)
                    .on_click(|on, window, _| {
                        let on = *on;
                        player_prefs::update(|p| p.caption_instant = on);
                        captions::retry();
                        window.refresh();
                    }),
            ),
        );
    for (ix, model) in kciktv_captions::STREAMING.iter().enumerate() {
        let mut languages: Vec<String> = model
            .languages
            .iter()
            .take(4)
            .map(|&l| crate::player::player_view::language_name(l).to_string())
            .collect();
        if model.languages.len() > 4 {
            languages.push(format!("+{}", model.languages.len() - 4));
        }
        list = list.child(model_entry::<fn(&mut gpui::App)>(
            ("caption-instant-model", ix),
            Pack::Instant(model),
            model.name.into(),
            format!("{} · {} MB", languages.join(", "), model.size_mb).into(),
            None,
        ));
    }
    list
}

/// One model with its actions (download/cancel, use, delete); `pick` is whether it's in use and how to choose it.
fn model_entry<F: Fn(&mut gpui::App) + Clone + 'static>(
    id: (&'static str, usize),
    pack: Pack,
    name: SharedString,
    detail: SharedString,
    pick: Option<(bool, F)>,
) -> AnyElement {
    let state = pack.state();
    let used = pick.as_ref().is_some_and(|p| p.0);
    let mut actions = div().flex().flex_none().items_center().gap(px(theme::S2));
    match &state {
        State::Missing | State::Failed(_) => {
            let choose = pick.as_ref().map(|p| p.1.clone());
            actions = actions.child(
                widgets::button_icon(
                    (id.0, id.1 * 10 + 1),
                    Some("download"),
                    if matches!(state, State::Failed(_)) {
                        t("models_retry")
                    } else {
                        t("models_download")
                    },
                )
                .h(px(28.))
                .on_click(move |_: &ClickEvent, window, cx| {
                    pack.download();
                    // Downloading one picks it once it's there.
                    if let Some(choose) = &choose {
                        choose(cx);
                    }
                    window.refresh();
                }),
            );
        }
        State::Downloading(percent) => {
            actions = actions
                .child(
                    div()
                        .w(px(110.))
                        .h(px(4.))
                        .rounded_full()
                        .bg(theme::edge())
                        .child(
                            div()
                                .h_full()
                                .rounded_full()
                                .bg(theme::accent())
                                .w(gpui::relative(*percent as f32 / 100.)),
                        ),
                )
                .child(
                    div()
                        .w(px(34.))
                        .text_xs()
                        .text_color(theme::muted())
                        .child(format!("{percent}%")),
                )
                .child(
                    widgets::icon_button((id.0, id.1 * 10 + 2), "x", t("models_cancel")).on_click(
                        move |_: &ClickEvent, window, _| {
                            pack.cancel();
                            window.refresh();
                        },
                    ),
                );
        }
        State::Installed => {
            if let Some((false, choose)) = pick.as_ref().map(|(u, f)| (*u, f.clone())) {
                actions = actions.child(
                    widgets::ghost_button((id.0, id.1 * 10 + 3), None, t("models_use"))
                        .h(px(28.))
                        .on_click(move |_: &ClickEvent, window, cx| {
                            choose(cx);
                            window.refresh();
                        }),
                );
            }
            actions = actions.child(
                widgets::icon_button((id.0, id.1 * 10 + 4), "trash-2", t("captions_model_remove"))
                    .on_click(move |_: &ClickEvent, window, _| {
                        pack.remove();
                        window.refresh();
                    }),
            );
        }
    }
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(theme::S3))
        .py(px(theme::S2))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(theme::S2))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .child(name),
                        )
                        .when(used && state == State::Installed, |d| {
                            d.child(
                                div()
                                    .px(px(6.))
                                    .py(px(1.))
                                    .rounded(px(4.))
                                    .border_1()
                                    .border_color(theme::edge_strong())
                                    .text_xs()
                                    .text_color(theme::accent())
                                    .child(t("models_in_use")),
                            )
                        }),
                )
                .child(div().text_xs().text_color(theme::muted()).child(detail))
                .when_some(
                    match &state {
                        State::Failed(e) => Some(e.clone()),
                        _ => None,
                    },
                    |d, e| {
                        d.child(
                            div()
                                .text_xs()
                                .text_color(theme::danger())
                                .child(tf("models_failed", &[&e])),
                        )
                    },
                ),
        )
        .child(actions)
        .into_any_element()
}

fn speech_name(id: &str) -> &'static str {
    match id {
        "base" => "Whisper Base",
        "small" => "Whisper Small",
        _ => "Whisper Large v3 Turbo",
    }
}

fn engine_label(engine: TranslateEngine) -> SharedString {
    match engine {
        TranslateEngine::Local => t("translate_engine_local"),
        TranslateEngine::Openai => t("translate_engine_openai"),
        TranslateEngine::Deepl => "DeepL".into(),
        TranslateEngine::Google => "Google".into(),
    }
}

/// The built-in engine's models and what the engine is doing.
fn local_models(status: Option<Status>) -> gpui::Div {
    let chosen = translate_local::chosen();
    let mut list = div().flex().flex_col();
    for (ix, m) in kciktv_translate::MODELS.iter().enumerate() {
        let label = match m.id {
            "hy-mt2-1.8b" => t("translate_model_fast"),
            "translategemma-4b" => t("translate_model_balanced"),
            _ => t("translate_model_best"),
        };
        list = list.child(model_entry(
            ("translate-model", ix),
            Pack::Translation(m),
            m.name.into(),
            format!("{label} · {} MB", m.size_mb).into(),
            Some((m.id == chosen.id, move |_: &mut gpui::App| {
                player_prefs::update(|p| p.translate_model = m.id.into());
                translate::reset();
                translate_local::retry();
            })),
        ));
    }
    let note = match status {
        Some(Status::NoModel) => Some(widgets::notice(
            "download",
            theme::accent(),
            t("translate_no_model"),
        )),
        Some(Status::Starting) => Some(widgets::notice(
            "loader",
            theme::accent(),
            t("translate_starting"),
        )),
        Some(Status::Ready { gpu }) => Some(widgets::notice(
            "circle-check",
            theme::accent(),
            t(if gpu {
                "translate_ready_gpu"
            } else {
                "translate_ready_cpu"
            }),
        )),
        Some(Status::Failed(e)) => Some(widgets::error_note(tf("translate_failed", &[&e]))),
        Some(Status::Off | Status::NoLightModel) | None => None,
    };
    if let Some(note) = note {
        list = list.child(div().pt(px(theme::S2)).child(note));
    }
    list
}

/// An engine's API key: a masked field (sealed when entered), whether one is kept, and removing it.
fn key_row(engine: TranslateEngine, ui: &TranslateUi, label: SharedString) -> gpui::Div {
    let kept = translate::has_key(engine);
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(div().flex().child(field(label, &ui.key).max_w(px(420.))))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(theme::S2))
                .text_xs()
                .text_color(theme::muted())
                .child(t(if kept {
                    "translate_key_kept"
                } else {
                    "translate_key_none"
                }))
                .when(kept, |d| {
                    d.child(
                        widgets::ghost_button(
                            "translate-key-remove",
                            Some("trash-2"),
                            t("translate_key_remove"),
                        )
                        .h(px(26.))
                        .on_click(move |_: &ClickEvent, window, _| {
                            translate::set_key(engine, "");
                            window.refresh();
                        }),
                    )
                }),
        )
        .when_some(ui.key_note.clone(), |d, (note, ok)| {
            d.child(if ok {
                widgets::notice("circle-check", theme::accent(), note)
            } else {
                widgets::error_note(note)
            })
        })
}

/// The caption translation target: the app's language, or one from the list.
fn target_button(chosen: &str) -> impl IntoElement {
    use gpui_component::Sizable;
    use gpui_component::button::Button;
    use gpui_component::menu::{DropdownMenu, PopupMenuItem};
    let label = if chosen.is_empty() {
        tf(
            "translate_to_app",
            &[&crate::player::player_view::language_name(&translate::target())],
        )
    } else {
        crate::player::player_view::language_name(chosen)
    };
    let chosen = chosen.to_owned();
    Button::new("translate-to")
        .outline()
        .small()
        .dropdown_caret(true)
        .label(label)
        .dropdown_menu_with_anchor(gpui::Corner::TopRight, move |mut menu, _, _| {
            menu = menu.min_w(px(200.)).max_h(px(360.)).scrollable(true);
            let pick = |code: &'static str| {
                move |_: &ClickEvent, window: &mut gpui::Window, _: &mut gpui::App| {
                    player_prefs::update(|p| p.translate_to = code.into());
                    translate::reset();
                    window.refresh();
                }
            };
            menu = menu.item(
                PopupMenuItem::new(tf(
                    "translate_to_app",
                    &[&crate::player::player_view::language_name(crate::system::i18n::language())],
                ))
                .checked(chosen.is_empty())
                .on_click(pick("")),
            );
            for &code in translate::TARGETS {
                menu = menu.item(
                    PopupMenuItem::new(crate::player::player_view::language_name(code))
                        .checked(chosen == code)
                        .on_click(pick(code)),
                );
            }
            menu
        })
}

fn model_label(id: &str) -> SharedString {
    match id {
        "base" => t("captions_model_fast"),
        "small" => t("captions_model_balanced"),
        _ => t("captions_model_best"),
    }
}

fn status_note(status: &Status, on: bool) -> Option<gpui::Div> {
    if !on {
        return None;
    }
    Some(match status {
        Status::NoModel => widgets::notice("download", theme::accent(), t("captions_need_model")),
        Status::NoLightModel => {
            widgets::notice("download", theme::accent(), t("captions_no_light_model"))
        }
        Status::Ready { .. } if crate::system::gaming::light() => {
            widgets::notice("circle-check", theme::accent(), t("captions_ready_light"))
        }
        Status::Starting => widgets::notice("loader", theme::accent(), t("captions_starting")),
        Status::Ready { gpu: true } => {
            widgets::notice("circle-check", theme::accent(), t("captions_ready_gpu"))
        }
        Status::Ready { gpu: false } => {
            widgets::notice("circle-check", theme::accent(), t("captions_ready_cpu"))
        }
        Status::Failed(e) => widgets::error_note(tf("captions_failed_detail", &[e])),
        Status::Off => widgets::notice("captions", theme::muted(), t("captions_idle")),
    })
}

/// The spoken language: auto-detect, or one from the list.
fn language_button(chosen: &str) -> impl IntoElement {
    use gpui_component::Sizable;
    use gpui_component::button::Button;
    use gpui_component::menu::{DropdownMenu, PopupMenuItem};
    let label = if chosen == "auto" {
        t("captions_auto")
    } else {
        crate::player::player_view::language_name(chosen)
    };
    let chosen = chosen.to_owned();
    Button::new("caption-language")
        .outline()
        .small()
        .dropdown_caret(true)
        .label(label)
        .dropdown_menu_with_anchor(gpui::Corner::TopRight, move |mut menu, _, _| {
            menu = menu.min_w(px(200.)).max_h(px(360.)).scrollable(true);
            let pick = |code: &'static str| {
                move |_: &ClickEvent, window: &mut gpui::Window, _: &mut gpui::App| {
                    player_prefs::update(|p| p.caption_language = code.into());
                    window.refresh();
                }
            };
            menu = menu.item(
                PopupMenuItem::new(t("captions_auto"))
                    .checked(chosen == "auto")
                    .on_click(pick("auto")),
            );
            for &code in kciktv_captions::LANGUAGES {
                menu = menu.item(
                    PopupMenuItem::new(crate::player::player_view::language_name(code))
                        .checked(chosen == code)
                        .on_click(pick(code)),
                );
            }
            menu
        })
}
