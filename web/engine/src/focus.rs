//! Focus, the day's plan, where you are, and the review.

use crate::engine::{Answer, Fail, Id, Open, Timer, args, elapsed_seconds, now_ms};
use crate::views::Facts;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use takt_core::conditions::{self, ConditionsSaid};
use takt_core::focus::{Candidate, FocusContext, Unavailable};
use takt_core::focus_context::StoredFocusContext;
use takt_core::progress::{self, CompletedDayKind, StaleFocusOutcome};
use takt_core::records::TaskRow;
use takt_core::review::{ReviewAwardPoints, ReviewTimelineBlock};
use takt_core::rows::{ConditionRow, SessionRow, WorkBlockRow};
use takt_core::shaping::{self, FocusDeferral};

/// The block lengths the Mac and Android start with.
const WORK_SECONDS: i64 = 25 * 60;
const BREAK_SECONDS: i64 = 5 * 60;
/// When a day is over, for a block left paused overnight: Android's
/// `DayBoundary.DEFAULT_ROLLOVER_HOUR`.
const ROLLOVER_HOUR: u8 = 4;
/// How far back "Done" looks: the phones' five weeks.
const DONE_DAYS: i64 = 35;
const DONE_LIMIT: i64 = 500;

/// `None` when the call isn't one of these.
pub(crate) fn call(open: &Open, method: &str, value: Value) -> Option<Answer> {
    Some(match method {
        "view.focus" => open.focus_view(),
        "view.timer" => open.timer_view(),
        "view.review.day" => args(value).and_then(|day| open.review_day(day)),
        "view.review.progress" => args(value).and_then(|span| open.review_progress(span)),
        "view.review.done" => open.review_done(),
        "focus.begin" => args(value).and_then(|begin| open.begin(begin)),
        "focus.hold" => args(value).and_then(|held| open.hold(held)),
        "focus.finish" => args(value).and_then(|finish| open.finish(finish)),
        "focus.settle" => open.settle_stale(),
        "day.move" => args(value).and_then(|to| open.day_move(to)),
        "day.shift" => args(value).and_then(|to| open.day_shift(to)),
        "daily.place" => args(value).and_then(|to| open.daily_place(to)),
        "task.defer" => args(value).and_then(|to| open.defer(to)),
        "task.logTime" => args(value).and_then(|log| open.log_time(log)),
        "focus.pin" => args(value).and_then(|pin| open.pin(pin)),
        "focus.unpin" => args(value).and_then(|task: Id| {
            open.core.unpin_task(task.id, now_ms())?;
            Ok(Value::Null)
        }),
        "focus.resetOrder" => open
            .core
            .clear_focus_order(now_ms())
            .map(|()| Value::Null)
            .map_err(Fail::from),
        "context.switch" => args(value).and_then(|switch| open.switch_condition(switch)),
        "context.clear" => open.change_context(|context| {
            context.condition_ids.clear();
            context.off_ids.clear();
            context.suggested_ids.clear();
        }),
        "context.restore" => open.change_context(|context| {
            context.condition_ids = std::mem::take(&mut context.suggested_ids);
        }),
        "context.mode" => args(value).and_then(|mode: Mode| {
            if !matches!(mode.mode.as_str(), "progress" | "finish") {
                return Err(Fail::new("badCall", "no such mode"));
            }
            open.change_context(|context| context.mode = mode.mode)
        }),
        "context.until" => args(value).and_then(|until: Until| {
            open.change_context(|context| context.available_until_ms = until.at_ms)
        }),
        _ => return None,
    })
}

#[derive(Deserialize)]
struct Mode {
    mode: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Until {
    at_ms: Option<i64>,
}

#[derive(Deserialize)]
struct SwitchCondition {
    id: String,
    /// Absent for the other way from how it stands.
    on: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Begin {
    id: String,
    /// Absent for a timer, which has no length and counts up.
    seconds: Option<i64>,
    break_seconds: Option<i64>,
    /// Starts it though it is ruled out now.
    #[serde(default)]
    anyway: bool,
}

#[derive(Deserialize)]
struct Hold {
    timer: Timer,
    /// Asked by the clock, not the person: nothing when it is paused
    /// already, since whatever paused it has the question.
    #[serde(default)]
    auto: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Finish {
    timer: Timer,
    /// Taken when the block was held: deciding isn't work.
    seconds: i64,
    multiplier: Option<f64>,
    note: Option<String>,
    then: Then,
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "camelCase")]
enum Then {
    /// The task is completed, and the queue moves on.
    Done,
    /// The task stays open, and the queue moves on.
    Keep,
    /// The task stays open and a break starts.
    Break,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DayMove {
    id: String,
    before_id: Option<String>,
}

#[derive(Deserialize)]
struct Shift {
    id: String,
    by: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Defer {
    id: String,
    to: To,
    /// What to do when a repeating task lands on its own next turn.
    clash: Option<OnClash>,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "camelCase")]
enum To {
    Hour,
    Afternoon,
    Tomorrow,
    NextWeek,
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "camelCase")]
enum OnClash {
    Move,
    /// Moves it, and leaves a copy that doesn't repeat in its place.
    KeepBoth,
}

#[derive(Deserialize)]
struct LogTime {
    id: String,
    seconds: i64,
}

#[derive(Deserialize)]
struct Pin {
    id: String,
    /// Places up (negative) or down the ladder from where it is.
    by: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Day {
    /// Any moment of the day.
    at_ms: i64,
}

#[derive(Deserialize)]
struct Span {
    days: u32,
}

/// The timer as every screen draws it.
pub(crate) fn timer(open: &Open, session: &SessionRow, now: i64) -> Result<Value, Fail> {
    let core = &open.core;
    let task = match &session.active_task_id {
        Some(id) => core.task(id.clone())?,
        None => None,
    };
    let queue: Vec<Value> = core
        .focus_queue(session.id.clone())?
        .into_iter()
        .filter(|entry| entry.item.state == "queued")
        .filter(|entry| Some(&entry.item.task_id) != session.active_task_id.as_ref())
        .map(|entry| {
            json!({
                "id": entry.task.id,
                "title": entry.task.title,
                "plannedSeconds": entry.item.planned_seconds,
                "openEnded": entry.item.open_ended,
            })
        })
        .collect();
    Ok(json!({
        "sessionId": session.id,
        "blockId": session.active_block_id,
        "taskId": session.active_task_id,
        "title": task.map(|task| task.title),
        "onBreak": session.phase == "onBreak",
        "paused": session.paused_at_ms.is_some(),
        "elapsedSeconds": elapsed_seconds(session, now),
        "workSeconds": session.work_duration_seconds,
        "breakSeconds": session.break_duration_seconds,
        "breakEndsAtMs": session.break_ends_at_ms,
        "openEnded": session.open_ended,
        "queued": queue.len(),
        "queue": queue,
        "asOfMs": now,
    }))
}

/// A reason a task can't be worked on now, in words.
fn objection(reason: &Unavailable, names: &HashMap<String, String>) -> Value {
    match reason {
        Unavailable::StartsLater { at_ms } => json!({ "kind": "startsLater", "atMs": at_ms }),
        Unavailable::MissingConditions { groups } => {
            json!({ "kind": "conditions", "needs": crate::views::needs(groups, names) })
        }
        Unavailable::InsufficientTime { seconds } => {
            json!({ "kind": "time", "seconds": seconds })
        }
        Unavailable::NeedsEstimate => json!({ "kind": "needsEstimate" }),
        Unavailable::ExpiredWindow => json!({ "kind": "expired" }),
        Unavailable::DailyNotScheduled => json!({ "kind": "dailyNotScheduled" }),
        Unavailable::DailyAlreadyMet => json!({ "kind": "dailyMet" }),
    }
}

/// A note added to the end of a task's notes, stamped with the day: the
/// Mac's `appended_note`.
fn appended_note(notes: &str, note: &str, now: i64, zone: &str) -> String {
    let zone: chrono_tz::Tz = zone.parse().unwrap_or(chrono_tz::UTC);
    let stamp = chrono::DateTime::from_timestamp_millis(now)
        .unwrap_or_default()
        .with_timezone(&zone)
        .format("%-d %b");
    let entry = format!("{stamp} — {note}");
    let existing = notes.trim_end();
    if existing.is_empty() {
        entry
    } else {
        format!("{existing}\n\n{entry}")
    }
}

impl Open {
    fn all_conditions(&self) -> Result<Vec<ConditionRow>, Fail> {
        Ok(self.core.conditions(self.workspace()?)?)
    }

    /// What was last said about where you are, while it still holds.
    pub(crate) fn said(&self) -> Result<StoredFocusContext, Fail> {
        Ok(self
            .core
            .focus_context(self.workspace()?)?
            .map(|stored| takt_core::focus_context::focus_context_in_force(stored, now_ms()))
            .unwrap_or_default())
    }

    /// What tasks are checked against: everything said to hold, what that
    /// provides, and this device, less what is switched off for now.
    pub(crate) fn held(&self) -> Result<FocusContext, Fail> {
        let said = self.said()?;
        Ok(FocusContext {
            condition_ids: conditions::effective_condition_ids(
                self.all_conditions()?,
                said.condition_ids,
                said.off_ids,
            ),
            // Whichever comes first, as on Android: the time you have, or
            // when what you said stops being trusted.
            ends_at_ms: [said.available_until_ms, said.expires_at_ms]
                .into_iter()
                .flatten()
                .min(),
            mode: said.mode,
        })
    }

    fn change_context(&self, change: impl FnOnce(&mut StoredFocusContext)) -> Answer {
        let mut context = self.said()?;
        change(&mut context);
        self.core
            .save_focus_context(self.workspace()?, context, now_ms())?;
        Ok(Value::Null)
    }

    fn switch_condition(&self, switch: SwitchCondition) -> Answer {
        let conditions = self.all_conditions()?;
        self.change_context(|context| {
            let next = conditions::focus_context_switch(
                conditions,
                ConditionsSaid {
                    condition_ids: std::mem::take(&mut context.condition_ids),
                    off_ids: std::mem::take(&mut context.off_ids),
                },
                switch.id,
                switch.on,
            );
            context.condition_ids = next.condition_ids;
            context.off_ids = next.off_ids;
            context.suggested_ids.clear();
        })
    }

    fn session(&self) -> Result<Option<SessionRow>, Fail> {
        Ok(self
            .core
            .active_focus_session()?
            .filter(|session| session.phase != "finished"))
    }

    /// The timer alone, for the clock that runs on every screen.
    fn timer_view(&self) -> Answer {
        match self.session()? {
            Some(session) => timer(self, &session, now_ms()),
            None => Ok(Value::Null),
        }
    }

    fn points(&self, now: i64) -> Result<takt_core::rows::PointsSummary, Fail> {
        let today = progress::task_progress_interval(1, now, self.zone.clone());
        let week = progress::task_progress_interval(7, now, self.zone.clone());
        Ok(self
            .core
            .focus_points_summary(today.start_ms, today.end_ms, week.start_ms)?)
    }

    /// The ladder with its reasons, what rules the rest out, where you are
    /// and the timer: Android's Focus screen.
    fn focus_view(&self) -> Answer {
        let core = &self.core;
        let now = now_ms();
        let context = self.held()?;
        let session = self.session()?;
        let active = session
            .as_ref()
            .and_then(|session| session.active_task_id.clone());
        let next = core.next_up(
            now,
            self.zone.clone(),
            context.clone(),
            active.clone(),
            None,
        )?;
        let all = self.all_conditions()?;
        let names: HashMap<String, String> = all
            .iter()
            .map(|condition| (condition.id.clone(), condition.name.clone()))
            .collect();
        let ids: Vec<String> = next
            .ranked
            .iter()
            .map(|one| one.candidate.id.clone())
            .chain(next.blocked.iter().map(|one| one.candidate.id.clone()))
            .collect();
        let tasks: HashMap<String, TaskRow> = core
            .tasks_by_id(ids.clone())?
            .into_iter()
            .map(|task| (task.id.clone(), task))
            .collect();
        let facts = Facts::read(self, ids)?;
        let draw = |candidate: &Candidate| {
            let mut row = facts.row(tasks.get(&candidate.id)?);
            row.insert(
                "suggestedSeconds".into(),
                json!(takt_core::focus::suggested_seconds(
                    candidate, &context, now
                )),
            );
            row.insert("loggedSeconds".into(), json!(candidate.logged_seconds));
            row.insert("pinned".into(), json!(candidate.focus_rank.is_some()));
            Some(row)
        };
        let ladder: Vec<Value> = next
            .ranked
            .iter()
            .filter(|one| Some(&one.candidate.id) != active.as_ref())
            .filter_map(|one| {
                let mut row = draw(&one.candidate)?;
                // When a condition is why, which one: "Home available now".
                let met: Vec<Vec<String>> = if one.reason == "condition" {
                    one.candidate
                        .requirement_groups
                        .iter()
                        .map(|group| {
                            group
                                .iter()
                                .filter(|member| {
                                    conditions::requirement_group_is_met(
                                        vec![(*member).clone()],
                                        context.condition_ids.clone(),
                                    )
                                })
                                .cloned()
                                .collect()
                        })
                        .collect()
                } else {
                    Vec::new()
                };
                row.insert("reason".into(), json!(one.reason));
                row.insert("explanation".into(), json!(one.explanation));
                row.insert("met".into(), crate::views::needs(&met, &names));
                Some(Value::Object(row))
            })
            .collect();
        let blocked: Vec<Value> = next
            .blocked
            .iter()
            .filter(|one| Some(&one.candidate.id) != active.as_ref())
            .filter_map(|one| {
                let mut row = draw(&one.candidate)?;
                row.insert(
                    "objections".into(),
                    one.reasons
                        .iter()
                        .map(|reason| objection(reason, &names))
                        .collect(),
                );
                Some(Value::Object(row))
            })
            .collect();

        let said = self.said()?;
        let holdings = conditions::condition_holdings(
            all.clone(),
            said.condition_ids.clone(),
            said.off_ids.clone(),
        );
        let on: Vec<String> = holdings
            .iter()
            .filter(|one| one.holds || one.is_off)
            .map(|one| one.condition_id.clone())
            .collect();
        let sections = conditions::available_condition_sections(
            all,
            core.required_condition_ids(self.workspace()?)?,
            on,
        );
        let holding: HashMap<&str, _> = holdings
            .iter()
            .map(|one| (one.condition_id.as_str(), one))
            .collect();
        let named = |ids: &[String]| -> Vec<String> {
            ids.iter().filter_map(|id| names.get(id).cloned()).collect()
        };
        Ok(json!({
            "timer": match &session {
                Some(session) => timer(self, session, now)?,
                None => Value::Null,
            },
            "ladder": ladder,
            "blocked": blocked,
            "pinned": core.has_manual_focus_order()?,
            "points": {
                "today": self.points(now)?.today,
            },
            "context": {
                "mode": said.mode,
                "untilMs": said.available_until_ms,
                "stale": takt_core::focus_context::focus_context_is_stale(
                    said.clone(), now, self.zone.clone()),
                "suggested": named(&said.suggested_ids),
                "sections": sections.iter().map(|section| json!({
                    "title": section.title,
                    "one": section.is_exclusive,
                    "items": section.conditions.iter().map(|condition| {
                        let held = holding.get(condition.id.as_str());
                        json!({
                            "id": condition.id,
                            "name": condition.name,
                            "on": held.is_some_and(|one| one.holds),
                            "off": held.is_some_and(|one| one.is_off),
                            "device": held.is_some_and(|one| one.is_device),
                            "from": held
                                .filter(|one| !one.is_set)
                                .map(|one| named(&one.provided_by))
                                .unwrap_or_default(),
                        })
                    }).collect::<Vec<_>>(),
                })).collect::<Vec<_>>(),
            },
        }))
    }

    /// Starts a block or a timer on a task, or queues it behind the one
    /// running. What rules the task out is answered rather than overridden,
    /// unless it was asked for anyway.
    fn begin(&self, begin: Begin) -> Answer {
        let now = now_ms();
        let task = self
            .core
            .task(begin.id.clone())?
            .ok_or_else(|| Fail::new("gone", "That task has gone."))?;
        if let Some(session) = self.session()? {
            if session.active_task_id.as_deref() != Some(begin.id.as_str()) {
                match begin.seconds {
                    Some(_) => self.core.add_to_focus_queue(
                        session.id.clone(),
                        begin.id,
                        begin.seconds,
                        now,
                    )?,
                    None => {
                        self.core
                            .add_timer_to_focus_queue(session.id.clone(), begin.id, now)?
                    }
                }
            }
            return Ok(json!({ "sessionId": session.id, "queued": true }));
        }
        let context = self.held()?;
        let candidate = self
            .core
            .next_up_candidates(now, self.zone.clone())?
            .into_iter()
            .find(|candidate| candidate.id == task.id);
        let mut objections: Vec<Value> = Vec::new();
        let mut planned = begin.seconds;
        match &candidate {
            None => objections.push(json!({ "kind": "unavailable" })),
            Some(candidate) => {
                let names: HashMap<String, String> = self
                    .all_conditions()?
                    .into_iter()
                    .map(|condition| (condition.id, condition.name))
                    .collect();
                objections.extend(
                    takt_core::focus::reasons(candidate, &context, now)
                        .iter()
                        // A timer has no length, so what is left doesn't matter.
                        .filter(|reason| {
                            begin.seconds.is_some()
                                || !matches!(
                                    reason,
                                    Unavailable::InsufficientTime { .. }
                                        | Unavailable::NeedsEstimate
                                )
                        })
                        .map(|reason| objection(reason, &names)),
                );
                if !begin.anyway {
                    planned = begin.seconds.map(|seconds| {
                        takt_core::focus::planned_seconds(candidate, Some(seconds), &context, now)
                    });
                }
            }
        }
        if !objections.is_empty() && !begin.anyway {
            return Ok(json!({ "objections": objections }));
        }
        let rest = begin.break_seconds.unwrap_or(BREAK_SECONDS).max(60);
        let session = match planned {
            Some(seconds) => self.core.start_focus_session(
                task.id,
                Some(seconds.max(60)),
                WORK_SECONDS,
                rest,
                Some(context),
                begin.anyway,
                now,
                self.zone.clone(),
            )?,
            None => self.core.start_focus_timer(
                task.id,
                rest,
                Some(context),
                begin.anyway,
                now,
                self.zone.clone(),
            )?,
        };
        Ok(json!({ "sessionId": session, "queued": false, "seconds": planned }))
    }

    /// Stops the clock to ask how the block went, and says what to ask about.
    fn hold(&self, hold: Hold) -> Answer {
        let now = now_ms();
        let session = self.timer(&hold.timer)?;
        let paused = session.paused_at_ms.is_some();
        if session.active_task_id.is_none() || session.phase == "onBreak" || (hold.auto && paused) {
            return Ok(Value::Null);
        }
        let seconds = elapsed_seconds(&session, now);
        if !paused {
            self.core.pause_focus_session(session.id.clone(), now)?;
        }
        Ok(json!({
            "seconds": seconds,
            "wasPaused": paused,
            "timeIsUp": !session.open_ended && seconds >= session.work_duration_seconds,
            "breakSeconds": session.break_duration_seconds,
            "pointsToday": self.points(now)?.today,
        }))
    }

    /// The answer to how a block went.
    fn finish(&self, finish: Finish) -> Answer {
        let now = now_ms();
        let session = self.timer(&finish.timer)?;
        let Some(task_id) = session.active_task_id.clone() else {
            return Err(Fail::new("gone", "That timer has moved on."));
        };
        // Never more than the clock has: the page only hands back what it was given.
        let seconds = finish.seconds.clamp(0, elapsed_seconds(&session, now));
        if let Some(note) = finish.note.as_deref().map(str::trim)
            && !note.is_empty()
        {
            let task = self.core.editor_snapshot(task_id.clone())?;
            let notes = appended_note(&task.notes, note, now, &self.zone);
            self.core.update_task(
                task.task_id,
                task.title,
                notes,
                task.due_at_ms,
                task.estimate_seconds,
                now,
                self.zone.clone(),
            )?;
        }
        let finished = match finish.then {
            Then::Break => self.core.take_focus_break(
                session.id,
                seconds,
                finish.multiplier,
                session.active_block_id,
                now,
                self.zone.clone(),
            )?,
            then => self.core.finish_focus_block(
                session.id,
                seconds,
                finish.multiplier,
                then == Then::Done,
                session.active_block_id,
                self.held()?,
                now,
                self.zone.clone(),
            )?,
        };
        Ok(json!({
            "outcome": finished.outcome,
            "seconds": finished.seconds,
            "points": finish.multiplier.map(|by| progress::focus_score(seconds, by)),
        }))
    }

    /// Settles a block left paused on an earlier day, once the account's rows
    /// are here: its time is logged, or nothing was worth logging.
    fn settle_stale(&self) -> Answer {
        let outcome = self.core.resolve_stale_focus_session(
            now_ms(),
            self.zone.clone(),
            ROLLOVER_HOUR,
            self.held()?,
        )?;
        Ok(match outcome {
            StaleFocusOutcome::Keep => Value::Null,
            StaleFocusOutcome::Close => json!("logged"),
            StaleFocusOutcome::Discard => json!("ended"),
        })
    }

    /// The day's planned tasks as Today draws them: without the one running,
    /// which stands above them.
    fn planned(&self, now: i64) -> Result<Vec<String>, Fail> {
        let running = self.session()?.and_then(|session| session.active_task_id);
        Ok(self
            .core
            .next_up(now, self.zone.clone(), self.held()?, None, Some(0))?
            .day_plan
            .into_iter()
            .filter(|entry| entry.reason == "planned" && Some(&entry.id) != running.as_ref())
            .map(|entry| entry.id)
            .collect())
    }

    /// Only planned tasks are in an order of their own: one that is here for
    /// its date would be put back where it was (`day_arrangement_moving`).
    fn day_move(&self, to: DayMove) -> Answer {
        let now = now_ms();
        let order = self.planned(now)?;
        let Some(from) = order.iter().position(|id| *id == to.id) else {
            return Err(Fail::new("refused", "Only planned tasks can be arranged."));
        };
        let target = match &to.before_id {
            Some(before) => order
                .iter()
                .position(|id| id == before)
                .map_or(from, |at| if at > from { at - 1 } else { at }),
            None => order.len() - 1,
        };
        self.arrange(to.id, target as i64 - from as i64, order, now)
    }

    fn day_shift(&self, to: Shift) -> Answer {
        let now = now_ms();
        self.arrange(to.id, to.by, self.planned(now)?, now)
    }

    /// A daily goes ahead of another one, or after the last of them. Both are
    /// named by their tasks, which is what Today draws.
    fn daily_place(&self, to: DayMove) -> Answer {
        let all = self.core.all_dailies()?;
        let own = |task: &str| {
            all.iter()
                .find(|daily| daily.task_id == task)
                .map(|daily| daily.id.clone())
                .ok_or_else(|| Fail::new("gone", "That daily has gone."))
        };
        let id = own(&to.id)?;
        let before = to.before_id.as_deref().map(own).transpose()?;
        let rest = all.iter().filter(|daily| daily.id != id);
        let at = match &before {
            Some(before) => rest.take_while(|daily| daily.id != *before).count(),
            None => rest.count(),
        };
        Ok(json!(self.core.move_daily(id, at as u32, now_ms())?))
    }

    fn arrange(&self, id: String, by: i64, order: Vec<String>, now: i64) -> Answer {
        if let Some(order) = shaping::day_arrangement_moving(id, by, order) {
            self.core.arrange_day(order, now)?;
        }
        Ok(Value::Null)
    }

    /// Not now: the task starts later, and leaves today's plan unless it
    /// comes back today. A repeating task put off onto its own next turn is
    /// asked about first, as on the phones.
    fn defer(&self, defer: Defer) -> Answer {
        let now = now_ms();
        let to = match defer.to {
            To::Hour => FocusDeferral::AnHour,
            To::Afternoon => FocusDeferral::ThisAfternoon,
            To::Tomorrow => FocusDeferral::Tomorrow,
            To::NextWeek => FocusDeferral::NextWeek,
        };
        let at = shaping::focus_deferral_date(to, now, self.zone.clone());
        let before = self.core.editor_snapshot(defer.id.clone())?;
        if defer.clash.is_none()
            && let Some(clash) = self.core.recurrence_clash(
                defer.id.clone(),
                before.due_at_ms,
                Some(at),
                self.zone.clone(),
            )?
        {
            return Ok(json!({ "clash": {
                "nextTurnMs": clash.next_turn_ms, "movedToMs": clash.moved_to_ms,
            } }));
        }
        let mut steps = 1;
        if matches!(defer.to, To::Tomorrow | To::NextWeek) && self.planned(now)?.contains(&defer.id)
        {
            steps += 1;
            self.core
                .set_planned_for_today(false, vec![defer.id.clone()], now)?;
        }
        self.core
            .schedule_task(defer.id.clone(), Some(at), now, self.zone.clone())?;
        if defer.clash == Some(OnClash::KeepBoth) {
            let now_at = self.core.editor_snapshot(defer.id)?;
            self.core
                .add_occurrence_copy(now_at, now, self.zone.clone())?;
        }
        Ok(json!({ "atMs": at, "steps": steps }))
    }

    fn log_time(&self, log: LogTime) -> Answer {
        if log.seconds < 60 {
            return Err(Fail::new("refused", "Log a minute or more."));
        }
        self.core
            .log_task_work(log.id, log.seconds, now_ms(), self.zone.clone())?;
        Ok(Value::Null)
    }

    /// Pins a task where it is moved to on the ladder; only it is pinned.
    fn pin(&self, pin: Pin) -> Answer {
        let now = now_ms();
        let running = self.session()?.and_then(|session| session.active_task_id);
        let ladder: Vec<String> = self
            .core
            .next_up(now, self.zone.clone(), self.held()?, running.clone(), None)?
            .ranked
            .into_iter()
            .map(|one| one.candidate.id)
            .filter(|id| Some(id) != running.as_ref())
            .collect();
        let at = ladder
            .iter()
            .position(|id| *id == pin.id)
            .ok_or_else(|| Fail::new("refused", "That task isn’t up next."))?
            as i64;
        let to = (at + pin.by).clamp(0, ladder.len() as i64 - 1);
        self.core.pin_task(pin.id, to, now)?;
        Ok(Value::Null)
    }

    /// One day's blocks laid out on its hours, the time by task, the points
    /// and what was finished: the Mac's timeline (`state/review.rs`).
    fn review_day(&self, day: Day) -> Answer {
        let core = &self.core;
        let now = now_ms();
        let bounds = progress::task_progress_interval(1, day.at_ms, self.zone.clone());
        let rows: Vec<WorkBlockRow> = core.work_blocks_between(bounds.start_ms, bounds.end_ms)?;
        let mut blocks: Vec<ReviewTimelineBlock> = Vec::new();
        let mut drawn: Vec<(Option<String>, String, i64)> = Vec::new();
        for row in &rows {
            blocks.push(ReviewTimelineBlock {
                id: row.id.clone(),
                task_key: row
                    .original_task_id
                    .clone()
                    .or_else(|| row.task_id.clone())
                    .unwrap_or_else(|| row.task_title.clone()),
                seconds: row.seconds,
                ended_at_ms: row.recorded_at_ms,
                is_live: false,
            });
            drawn.push((
                row.task_id.clone(),
                row.task_title.clone(),
                row.recorded_at_ms,
            ));
        }
        if let Some(session) = self.session()?
            && let Some(id) = session.active_task_id.clone()
            && session.phase != "onBreak"
        {
            let title = core.task(id.clone())?.map_or_else(String::new, |t| t.title);
            blocks.push(ReviewTimelineBlock {
                id: session
                    .active_block_id
                    .clone()
                    .unwrap_or_else(|| session.id.clone()),
                task_key: id.clone(),
                seconds: elapsed_seconds(&session, now),
                ended_at_ms: now,
                is_live: true,
            });
            drawn.push((Some(id), title, now));
        }
        let awards: Vec<ReviewAwardPoints> = core
            .focus_awards_between(bounds.start_ms, bounds.end_ms)?
            .into_iter()
            .map(|award| ReviewAwardPoints {
                id: award.id,
                points: award.points,
            })
            .collect();
        let inputs = blocks.clone();
        let shaped =
            takt_core::review::review_timeline(blocks, awards, day.at_ms, now, self.zone.clone());
        // A summary's place is its colour, so a block takes its task's.
        let place: HashMap<&str, usize> = shaped
            .summaries
            .iter()
            .enumerate()
            .map(|(at, summary)| (summary.key.as_str(), at))
            .collect();
        let finished = core.tasks_closed_between(bounds.start_ms, bounds.end_ms)?;
        Ok(json!({
            "startMs": shaped.layout.start_ms,
            "endMs": shaped.layout.end_ms,
            "lanes": shaped.layout.lane_count,
            "totalSeconds": shaped.total_seconds,
            "points": shaped.points,
            "blocks": shaped.layout.placements.iter().map(|at| {
                let index = at.block as usize;
                let (task, title, ended) = &drawn[index];
                json!({
                    "id": inputs[index].id,
                    "taskId": task,
                    "title": title,
                    "seconds": inputs[index].seconds,
                    "endedAtMs": ended,
                    "live": inputs[index].is_live,
                    "offsetMinutes": at.offset_minutes,
                    "minutes": at.minutes,
                    "lane": at.lane,
                    "hue": place.get(inputs[index].task_key.as_str()),
                })
            }).collect::<Vec<_>>(),
            "tasks": shaped.summaries.iter().map(|summary| {
                let (task, title, _) = &drawn[summary.latest as usize];
                json!({
                    "taskId": task, "title": title,
                    "seconds": summary.seconds, "blocks": summary.blocks,
                })
            }).collect::<Vec<_>>(),
            "finished": self.closed(finished)?,
        }))
    }

    /// Rows for tasks that are done, with when, and only those that are still here.
    fn closed(&self, tasks: Vec<TaskRow>) -> Result<Vec<Value>, Fail> {
        let facts = Facts::read(self, tasks.iter().map(|task| task.id.clone()).collect())?;
        Ok(tasks
            .iter()
            .map(|task| {
                let mut row = facts.row(task);
                row.insert("completedAtMs".into(), json!(task.completed_at_ms));
                Value::Object(row)
            })
            .collect())
    }

    fn review_progress(&self, span: Span) -> Answer {
        let now = now_ms();
        let days = span.days.clamp(1, 366);
        let read = self.core.review_progress(days, now, self.zone.clone())?;
        let points = self.points(now)?;
        let totals = self.core.work_progress(now, self.zone.clone(), 2)?;
        Ok(json!({
            "days": read.days.iter().map(|day| json!({
                "startMs": day.day_start_ms,
                "finished": day.completed,
                "added": day.added,
                "focusMinutes": day.focus_minutes,
            })).collect::<Vec<_>>(),
            "finished": read.total_completed,
            "added": read.total_added,
            "focusMinutes": read.focus_minutes,
            "bestDay": read.best_day,
            "pointsToday": points.today,
            "pointsWeek": points.last_7_days,
            "pointsEver": points.all_time,
            "weekFinished": totals.week_completed,
            "weekSeconds": totals.week_seconds,
        }))
    }

    fn review_done(&self) -> Answer {
        let now = now_ms();
        let since = progress::task_progress_interval(DONE_DAYS as u32, now, self.zone.clone());
        let tasks = self
            .core
            .completed_tasks_since(since.start_ms, DONE_LIMIT)?;
        let at: Vec<i64> = tasks
            .iter()
            .map(|task| task.completed_at_ms.unwrap_or(0))
            .collect();
        let rows = self.closed(tasks)?;
        let days = progress::group_completed_work(at, now, self.zone.clone());
        let seen: HashSet<u32> = days.iter().flat_map(|day| day.items.clone()).collect();
        debug_assert_eq!(seen.len(), rows.len());
        Ok(days
            .iter()
            .map(|day| {
                json!({
                    "startMs": day.day_start_ms,
                    "kind": match day.kind {
                        CompletedDayKind::Today => "today",
                        CompletedDayKind::Yesterday => "yesterday",
                        _ => "earlier",
                    },
                    "rows": day.items.iter()
                        .filter_map(|at| rows.get(*at as usize))
                        .collect::<Vec<_>>(),
                })
            })
            .collect())
    }
}
