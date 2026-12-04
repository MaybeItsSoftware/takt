//! Dailies, as the app keeps them: a task with a `dailies` row, ticked by a
//! `daily_contributions` row for the day.
//!
//! These replaced the tools' reads and writes of `dailies.json`, which the
//! app stopped reading when dailies moved into the workspace database; the
//! tools went on listing and adding to a file nothing showed. Every write is
//! the Rust core's (`core/src/dailies.rs`, `core/src/habits.rs`), the same
//! functions the app's habit form and tick call, as one "MCP: …" undo step.

use super::{has_migration, map_core_error};
use crate::error::{Result, ToolError};
use crate::workspace::Workspace;
use chrono::Utc;
use rusqlite::Connection;
use serde_json::{Value, json};
use takt_core::rows::DailyRow;

/// What adds a habit's placement and expiry, which `save_habit` writes.
const HABITS_MIGRATION: &str = "v19_habit_options";

const WEEKDAY_NAMES: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

fn require_habits(connection: &Connection) -> Result<()> {
    if has_migration(connection, HABITS_MIGRATION)? {
        Ok(())
    } else {
        Err(ToolError::new(format!(
            "This workspace predates habits ({HABITS_MIGRATION}). Open an up-to-date Takt \
             once, then try again."
        )))
    }
}

fn zone() -> String {
    iana_time_zone::get_timezone().unwrap_or_else(|_| "UTC".into())
}

/// The days a mask holds, 1 = Sunday.
fn weekdays_of(mask: i64) -> Vec<i64> {
    (1..=7).filter(|day| mask & (1 << (day - 1)) != 0).collect()
}

fn schedule_label(daily: &DailyRow) -> String {
    if let Some(days) = daily.interval_days.filter(|days| *days > 0) {
        return if days == 1 {
            "Every day".into()
        } else {
            format!("Every {days} days")
        };
    }
    match daily.active_weekdays_mask & 127 {
        127 => "Every day".into(),
        0 => "No days".into(),
        mask => weekdays_of(mask)
            .iter()
            .map(|day| WEEKDAY_NAMES[(*day - 1) as usize])
            .collect::<Vec<_>>()
            .join(", "),
    }
}

fn live_daily(connection: &Connection, daily_id: &str) -> Result<DailyRow> {
    takt_core::rows::all_dailies(connection)
        .map_err(map_core_error)?
        .into_iter()
        .find(|daily| daily.id == daily_id)
        .ok_or_else(|| ToolError::new(format!("No daily with id {daily_id}.")))
}

/// Any daily by id, archived or not, with whether it is archived.
fn any_daily(connection: &Connection, daily_id: &str) -> Result<(DailyRow, bool)> {
    let daily = takt_core::rows::daily(connection, daily_id)
        .map_err(map_core_error)?
        .ok_or_else(|| ToolError::new(format!("No daily with id {daily_id}.")))?;
    let archived = daily.archived_at_ms.is_some();
    Ok((daily, archived))
}

fn title_of(connection: &Connection, task_id: &str) -> Result<String> {
    Ok(takt_core::records::task(connection, task_id)
        .map_err(map_core_error)?
        .map(|task| task.title)
        .unwrap_or_default())
}

fn daily_json(connection: &Connection, daily: &DailyRow, archived: bool) -> Result<Value> {
    Ok(json!({
        "id": daily.id,
        "task_id": daily.task_id,
        "title": title_of(connection, &daily.task_id)?,
        "schedule": schedule_label(daily),
        "active_weekdays": weekdays_of(daily.active_weekdays_mask),
        "interval_days": daily.interval_days,
        "archived": archived,
        "lens": daily.lens,
        "half_life_hours": daily.half_life_hours,
        "block_days": daily.block_days,
        "block_target": daily.block_target,
        "metric_unit": daily.metric_unit,
        "metric_daily_target": daily.metric_daily_target,
        "metric_weekly_target": daily.metric_weekly_target,
        "metric_monthly_target": daily.metric_monthly_target,
        "metric_goal": daily.metric_goal,
        "metric_source": daily
            .metric_source_json
            .as_deref()
            .and_then(|s| serde_json::from_str::<Value>(s).ok()),
    }))
}

fn horizon_json(h: &takt_core::daily_progress::HorizonProgress) -> Value {
    json!({
        "sessions_done": h.sessions_done,
        "sessions_scheduled": h.sessions_scheduled,
        "seconds_logged": h.seconds_logged,
        "metric_done": h.metric_done,
        "metric_target": h.metric_target,
    })
}

impl Workspace {
    /// The live dailies in the app's order, with whether each shows today,
    /// whether today is ticked, and multi-horizon progress snapshots.
    pub fn dailies_snapshot(&self) -> Result<Value> {
        let connection = self.open()?;
        let now_ms = Utc::now().timestamp_millis();
        let zone = zone();
        let today =
            takt_core::rows::dailies_on(&connection, now_ms, &zone).map_err(map_core_error)?;
        let all = takt_core::rows::all_dailies(&connection).map_err(map_core_error)?;
        let ids: Vec<String> = all.iter().map(|d| d.id.clone()).collect();
        let snapshots: std::collections::HashMap<String, _> =
            takt_core::daily_progress::progress_for_dailies(&connection, &ids, now_ms, &zone)
                .unwrap_or_default()
                .into_iter()
                .map(|s| (s.daily_id.clone(), s))
                .collect();
        let mut dailies = Vec::new();
        for daily in all {
            let shown = today.iter().find(|day| day.daily.id == daily.id);
            let done = shown
                .and_then(|day| day.contribution.as_ref())
                .is_some_and(|c| c.completed_at_ms.is_some());
            let mut item = json!({
                "id": daily.id,
                "task_id": daily.task_id,
                "title": title_of(&connection, &daily.task_id)?,
                "schedule": schedule_label(&daily),
                "due_today": shown.is_some(),
                "done": done,
                "lens": daily.lens,
            });
            if let Some(snap) = snapshots.get(&daily.id)
                && let Some(obj) = item.as_object_mut()
            {
                obj.insert("total_sessions".into(), json!(snap.total_sessions));
                obj.insert("ready_to_bank".into(), json!(snap.ready_to_bank));
                obj.insert("today".into(), horizon_json(&snap.today));
                obj.insert("this_week".into(), horizon_json(&snap.this_week));
                obj.insert("this_month".into(), horizon_json(&snap.this_month));
                if let Some(unit) = &snap.metric_unit {
                    obj.insert("metric_unit".into(), json!(unit));
                }
                if let Some(val) = snap.latest_metric_value {
                    obj.insert("latest_metric_value".into(), json!(val));
                }
                if let Some(goal) = snap.metric_goal {
                    obj.insert("metric_goal".into(), json!(goal));
                }
                if snap.lens == takt_core::daily_progress::DailyLens::Sustain {
                    obj.insert(
                        "signal_now".into(),
                        json!((snap.signal_now * 100.0).round()),
                    );
                    obj.insert(
                        "signal_if_done".into(),
                        json!((snap.signal_if_done * 100.0).round()),
                    );
                    if let (Some(done), Some(target)) = (snap.block_done, snap.block_target) {
                        obj.insert(
                            "block".into(),
                            json!({
                                "done": done,
                                "target": target,
                                "days_left": snap.block_days_left,
                            }),
                        );
                    }
                }
            }
            dailies.push(item);
        }
        Ok(json!({
            "day": takt_core::dailies::day_key(now_ms, &zone),
            "dailies": dailies,
        }))
    }

    /// A new habit, saved as the app's habit form saves one: a task in the
    /// Habits list that lands in Today on the days it is due.
    pub fn add_daily(
        &self,
        title: &str,
        weekdays: Option<Vec<i64>>,
        interval_days: Option<i64>,
    ) -> Result<Value> {
        let title = title.trim();
        if title.is_empty() {
            return Err(ToolError::new("title must not be empty."));
        }
        let weekdays: Vec<u32> = match weekdays {
            Some(days) if !days.is_empty() => days.iter().map(|day| *day as u32).collect(),
            _ => (1..=7).collect(),
        };
        let draft = takt_core::habits::HabitDraft {
            title: title.to_string(),
            weekdays,
            interval_days,
            drops_at_day_end: true,
            estimate_seconds: None,
            expiry_rule: "never".into(),
            expires_at_ms: None,
            placement: "today".into(),
            source_task_id: None,
        };
        self.journalled("Add Daily", |tx, _now| {
            require_habits(tx)?;
            let id = takt_core::habits::save_habit(
                tx,
                &draft,
                None,
                Utc::now().timestamp_millis(),
                &zone(),
            )
            .map_err(map_core_error)?;
            let daily = live_daily(tx, &id)?;
            daily_json(tx, &daily, false)
        })
    }

    /// Renames a daily's task, reschedules it, or archives or restores it,
    /// as one undo step.
    #[allow(clippy::too_many_arguments)]
    pub fn update_daily(
        &self,
        daily_id: &str,
        title: Option<&str>,
        weekdays: Option<Vec<i64>>,
        archived: Option<bool>,
        interval_days: Option<i64>,
        position: Option<i64>,
        progress: Option<&takt_core::daily_progress::DailyProgressConfig>,
    ) -> Result<Value> {
        self.journalled("Edit Daily", |tx, _now| {
            let now_ms = Utc::now().timestamp_millis();
            let zone = zone();
            let (daily, was_archived) = any_daily(tx, daily_id)?;
            if let Some(title) = title.map(str::trim).filter(|title| !title.is_empty()) {
                let task = takt_core::records::task(tx, &daily.task_id)
                    .map_err(map_core_error)?
                    .ok_or_else(|| ToolError::new("The daily's task is gone."))?;
                takt_core::editor::update_task(
                    tx,
                    &task.id,
                    title,
                    &task.notes,
                    task.due_at_ms,
                    task.estimate_seconds,
                    now_ms,
                    &zone,
                )
                .map_err(map_core_error)?;
            }
            match archived {
                Some(true) if !was_archived => {
                    takt_core::dailies::archive_daily(tx, &daily.task_id, now_ms)
                        .map_err(map_core_error)?;
                }
                Some(false) if was_archived => {
                    takt_core::dailies::make_daily(tx, &daily.task_id, &[], None, None, now_ms)
                        .map_err(map_core_error)?;
                }
                _ => {}
            }
            let weekdays = weekdays.filter(|days| !days.is_empty());
            if weekdays.is_some() || interval_days.is_some() {
                let edit = takt_core::dailies::DailyEdit {
                    weekdays: weekdays
                        .as_ref()
                        .map(|days| days.iter().map(|day| *day as u32).collect()),
                    // Weekdays end a cycle; an interval starts or re-spaces one.
                    set_interval: true,
                    interval_days,
                    set_target: false,
                    target_seconds: None,
                };
                takt_core::dailies::update_daily(tx, &daily.id, &edit, now_ms)
                    .map_err(map_core_error)?;
            }
            if let Some(position) = position {
                // 1 is first, as a person counts; the core counts from 0.
                let index = usize::try_from(position.saturating_sub(1)).unwrap_or(0);
                takt_core::dailies::move_daily(tx, &daily.id, index, now_ms)
                    .map_err(map_core_error)?;
            }
            if let Some(config) = progress {
                takt_core::daily_progress::set_progress_config(tx, &daily.id, config, now_ms)
                    .map_err(map_core_error)?;
            }
            let (daily, archived) = any_daily(tx, daily_id)?;
            daily_json(tx, &daily, archived)
        })
    }

    /// Records a cumulative or incremental metric reading for today (words,
    /// pages, etc.), leaving ticking manual unless the daily opted into
    /// `auto_complete`.
    pub fn record_daily_metric(
        &self,
        daily_id: &str,
        value: Option<f64>,
        delta: Option<f64>,
        note: Option<&str>,
    ) -> Result<Value> {
        self.journalled("Record Daily Metric", |tx, _now| {
            let now_ms = Utc::now().timestamp_millis();
            let zone = zone();
            let daily = live_daily(tx, daily_id)?;
            let outcome = takt_core::daily_progress::record_metric_reading(
                tx, &daily.id, value, delta, note, now_ms, &zone,
            )
            .map_err(map_core_error)?;
            Ok(json!({
                "id": daily.id,
                "title": title_of(tx, &daily.task_id)?,
                "day": takt_core::dailies::day_key(now_ms, &zone),
                "unit": daily.metric_unit,
                "metric_value": outcome.metric_value,
                "metric_delta": outcome.metric_delta,
                "ready_to_bank": outcome.ready_to_bank,
                "auto_completed": outcome.auto_completed,
            }))
        })
    }

    /// Ticks or un-ticks today, as the app's tick does.
    pub fn set_daily(&self, daily_id: &str, done: bool) -> Result<Value> {
        self.journalled(
            if done { "Tick Daily" } else { "Untick Daily" },
            |tx, _now| {
                let now_ms = Utc::now().timestamp_millis();
                let zone = zone();
                let daily = live_daily(tx, daily_id)?;
                let key = takt_core::dailies::day_key(now_ms, &zone);
                let already: bool = tx
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM daily_contributions
                     WHERE dailyId = ?1 AND dayKey = ?2 AND completedAt IS NOT NULL)",
                        [&daily.id, &key],
                        |row| row.get(0),
                    )
                    .map_err(|error| ToolError::new(format!("Could not read the day: {error}")))?;
                let changed = already != done;
                if changed {
                    if done {
                        takt_core::dailies::log_contribution(tx, &daily.id, 0, true, now_ms, &zone)
                            .map_err(map_core_error)?;
                    } else {
                        takt_core::dailies::clear_contribution(tx, &daily.id, now_ms, &zone)
                            .map_err(map_core_error)?;
                    }
                }
                Ok(json!({
                    "id": daily.id,
                    "title": title_of(tx, &daily.task_id)?,
                    "day": key,
                    "done": done,
                    "changed": changed,
                }))
            },
        )
    }
}
