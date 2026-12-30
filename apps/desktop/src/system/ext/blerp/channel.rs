//! One channel's Blerp, alive with its watch page: soundboard lookup, points, the button, and the watch-time
//! points ticker (Android's `startBlerpEarnTicker`): one tick per `standardMS` of live playing time
//! ([`ChannelShared::watching`](crate::system::ext::ChannelShared)), honouring Blerp's cooldown.

use super::panel::PanelState;
use super::session;
use crate::system::ext::{ButtonState, ChannelCtx};
use crate::system::rt;
use gpui::Context;
use kciktv_core::api_blerp::{self as api, BlerpChannel as ChannelInfo, EarnResult};
use std::time::{Duration, Instant};

/// How often the channel checks Blerp (points, the countdown).
const STEP: Duration = Duration::from_secs(2);
/// A failed lookup of the channel's Blerp page is retried after this long.
const LOOKUP_RETRY: Duration = Duration::from_secs(60);

pub struct BlerpChannel {
    pub(super) ctx: ChannelCtx,
    pub(super) info: Option<ChannelInfo>,
    /// The session generation the channel was asked with.
    asked: Option<u64>,
    asking: bool,
    retry_at: Option<Instant>,
    /// The last points report taken from Blerp's page (the sign-in popup).
    report_seq: u64,
    /// Live watching counted toward the next tick, ms.
    watched_ms: u64,
    /// The next tick is due after this much watching (0: the channel's cadence).
    next_ms: u64,
    failures: u32,
    earning: bool,
    last_step: Instant,
    pub(super) panel: PanelState,
}

/// What a step wants done off the UI thread.
enum Job {
    Lookup {
        slug: String,
        cookies: Option<String>,
        generation: u64,
    },
    Earn {
        owner: String,
        cookies: String,
    },
}

impl BlerpChannel {
    pub fn new(ctx: ChannelCtx, cx: &mut Context<Self>) -> Self {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(STEP).await;
                let Ok(job) = this.update(cx, |c, cx| c.step(cx)) else {
                    return;
                };
                let alive = match job {
                    None => Ok(()),
                    Some(Job::Lookup {
                        slug,
                        cookies,
                        generation,
                    }) => {
                        let result = rt::spawn(async move {
                            rt::api().blerp_channel(&slug, cookies.as_deref()).await
                        })
                        .await;
                        this.update(cx, |c, cx| c.looked_up(generation, result, cx))
                    }
                    Some(Job::Earn { owner, cookies }) => {
                        let result =
                            rt::spawn(
                                async move { rt::api().blerp_earn(&owner, Some(&cookies)).await },
                            )
                            .await;
                        this.update(cx, |c, cx| c.earned(result, cx))
                    }
                };
                if alive.is_err() {
                    return;
                }
            }
        })
        .detach();
        BlerpChannel {
            ctx,
            info: None,
            asked: None,
            asking: false,
            retry_at: None,
            // A report from before this page belongs to another channel.
            report_seq: session::points_report().map_or(0, |r| r.0),
            watched_ms: 0,
            next_ms: 0,
            failures: 0,
            earning: false,
            last_step: Instant::now(),
            panel: PanelState::default(),
        }
    }

    /// The chat header's button (`None`: the channel has no soundboard).
    pub fn button(&self) -> Option<ButtonState> {
        let c = self.info.as_ref()?;
        Some(super::button_state(
            c.points.filter(|_| !c.points_disabled),
            c.show_manual_button && !c.points_disabled,
        ))
    }

    /// The streamer's Blerp user id (the soundboard's owner).
    pub(super) fn owner(&self) -> Option<String> {
        self.info.as_ref().and_then(|c| c.owner_id.clone())
    }

    /// Refetches the channel's Blerp page now (back from signing in on Blerp's page).
    pub(super) fn refresh_lookup(&mut self, cx: &mut Context<Self>) {
        self.asked = None;
        self.retry_at = None;
        cx.notify();
    }

    /// Points spent or reported elsewhere (a sound played): the button and the panel show them.
    pub(super) fn set_points(&mut self, points: i64, cx: &mut Context<Self>) {
        if let Some(c) = self.info.as_mut() {
            c.points = Some(points);
        }
        cx.notify();
    }

    fn step(&mut self, cx: &mut Context<Self>) -> Option<Job> {
        let now = Instant::now();
        // Time since the last step, capped (a sleeping computer doesn't count).
        let elapsed = now.duration_since(self.last_step).min(STEP * 3).as_millis() as u64;
        self.last_step = now;
        let generation = session::session_generation();
        if self.asked != Some(generation) && !self.asking && self.retry_at.is_none_or(|t| now >= t)
        {
            self.asking = true;
            return Some(Job::Lookup {
                slug: self.ctx.slug.to_string(),
                cookies: session::session(),
                generation,
            });
        }
        // Points Blerp's own page saw (a reward claimed there).
        if let Some((seq, points, manual)) =
            session::points_report().filter(|r| r.0 != self.report_seq)
        {
            self.report_seq = seq;
            if let Some(info) = self.info.as_mut() {
                info.points = Some(points);
                if let Some(manual) = manual {
                    info.show_manual_button = manual;
                }
            }
            cx.notify();
        }
        let info = self.info.as_ref()?;
        let owner = info.owner_id.clone().filter(|_| !info.points_disabled)?;
        if self.earning
            || self.failures >= api::EARN_MAX_FAILURES
            || !self.ctx.shared.watching.get()
        {
            return None;
        }
        // Without a session there is no viewer to credit.
        let cookies = session::session()?;
        self.watched_ms += elapsed;
        let due = if self.next_ms > 0 {
            self.next_ms
        } else {
            info.standard_ms.unwrap_or(api::EARN_INTERVAL_MS)
        };
        if self.watched_ms < due {
            return None;
        }
        self.watched_ms = 0;
        self.earning = true;
        Some(Job::Earn { owner, cookies })
    }

    fn looked_up(
        &mut self,
        generation: u64,
        result: Option<kciktv_core::Result<Option<ChannelInfo>>>,
        cx: &mut Context<Self>,
    ) {
        self.asking = false;
        match result {
            Some(Ok(info)) => {
                // Another owner or another session: the soundboard is refetched when it shows.
                if self.info.as_ref().and_then(|i| i.owner_id.clone())
                    != info.as_ref().and_then(|i| i.owner_id.clone())
                    || self.asked.is_some()
                {
                    self.panel.invalidate();
                }
                self.info = info;
                self.asked = Some(generation);
                self.retry_at = None;
                // A new session: the ticker may try again.
                self.failures = 0;
            }
            Some(Err(e)) => {
                log::debug!("Blerp page of {} failed: {e}", self.ctx.slug);
                self.retry_at = Some(Instant::now() + LOOKUP_RETRY);
            }
            None => self.retry_at = Some(Instant::now() + LOOKUP_RETRY),
        }
        cx.notify();
    }

    fn earned(&mut self, result: Option<EarnResult>, cx: &mut Context<Self>) {
        self.earning = false;
        let standard = self
            .info
            .as_ref()
            .and_then(|c| c.standard_ms)
            .unwrap_or(api::EARN_INTERVAL_MS);
        match result.unwrap_or_else(|| EarnResult::Failed("the runtime stopped".into())) {
            EarnResult::Earned {
                points_incremented,
                total_points,
                interval_ms,
                show_manual_button,
            } => {
                self.failures = 0;
                log::debug!("Blerp: earned {points_incremented:?} points");
                if let Some(c) = self.info.as_mut() {
                    if total_points.is_some() {
                        c.points = total_points;
                    }
                    c.show_manual_button = show_manual_button;
                    if interval_ms.is_some() {
                        c.standard_ms = interval_ms;
                    }
                }
                // The channel's own cadence, when Blerp reports one.
                self.next_ms = interval_ms.unwrap_or(standard);
            }
            EarnResult::TooEarly { retry_after_ms } => {
                self.failures = 0;
                self.next_ms = retry_after_ms + api::EARN_RETRY_MARGIN_MS;
            }
            EarnResult::Failed(e) => {
                self.failures += 1;
                log::warn!(
                    "Blerp points tick failed ({}/{}): {e}",
                    self.failures,
                    api::EARN_MAX_FAILURES
                );
                self.next_ms = standard;
            }
        }
        cx.notify();
    }
}
