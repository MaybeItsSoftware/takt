//! Progress lenses (`Build` vs `Sustain`), multi-horizon progress
//! (`Today`, `This Week`, `This Month`, `Goal`), and external metric recording
//! for dailies (`v43_daily_lenses_and_metrics`).
//!
//! All calculations run purely from `dailies` and `daily_contributions`, so
//! every client (desktop, CLI, MCP, iOS, Android) computes identical numbers.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Datelike, Duration, NaiveDate, TimeZone};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};

use crate::CoreError;
use crate::dailies::{day_key, workspace_daily_is_due};
use crate::lists::new_id;
use crate::periodic;
use crate::time::{parse_stored, stored};

/// Default decay half-life for the `Sustain` lens (hours): 48 hours matches
/// biological neuromuscular/rehab adaptation decay between sessions.
pub const DEFAULT_HALF_LIFE_HOURS: i64 = 48;

/// Fraction of remaining headroom charged by one `Sustain` completion.
const SUSTAIN_CHARGE_ALPHA: f64 = 0.55;

/// Number of calendar days shown in `recent_bricks` (oldest first).
pub const RECENT_BRICK_DAYS: usize = 14;

/// How a daily's progress is framed and visualised.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, uniffi::Enum)]
pub enum DailyLens {
    /// Cumulative output: permanent bricks, lifetime sessions/time, and
    /// cumulative metrics (words, pages) toward targets.
    #[default]
    Build,
    /// Infinite-horizon equilibrium: decaying biological/habit signal with
    /// optional finite training blocks.
    Sustain,
}

impl DailyLens {
    pub fn as_str(self) -> &'static str {
        match self {
            DailyLens::Build => "build",
            DailyLens::Sustain => "sustain",
        }
    }

    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "sustain" => DailyLens::Sustain,
            _ => DailyLens::Build,
        }
    }
}

/// JSON stored in `dailies.metricSourceJSON` binding a daily to a plugin or
/// external metric provider.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MetricSource {
    /// Provider identifier: `"obsidian_words"`, `"markdown_words"`,
    /// `"beat_words"`, `"beat_pages"`, `"google_doc_words"`,
    /// `"google_doc_pages"`, `"apple_pages_words"`, `"apple_pages_pages"`,
    /// `"external"`, or `"manual"`.
    pub provider: String,
    /// Optional explicit URL or filesystem path; `None` resolves from the
    /// task's first matching external link (`externalLinksJSON`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// Whether reaching `metric_daily_target` ticks the daily automatically.
    /// Defaults to `false` so ticking stays deliberate.
    #[serde(default)]
    pub auto_complete: bool,
    /// Provider-specific configuration, kept opaque to the core schema.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<serde_json::Value>,
}

impl MetricSource {
    pub fn parse(json: &str) -> Option<Self> {
        serde_json::from_str(json).ok()
    }

    pub fn to_json(&self) -> Result<String, CoreError> {
        serde_json::to_string(self).map_err(|e| CoreError::InvalidMetric {
            detail: format!("invalid metric source: {e}"),
        })
    }
}

/// Progress within one calendar horizon (`Today`, `This Week`, `This Month`).
#[derive(Debug, Clone, PartialEq, Default, uniffi::Record)]
pub struct HorizonProgress {
    pub sessions_done: i64,
    pub sessions_scheduled: i64,
    pub seconds_logged: i64,
    /// Sum of `metricDelta` logged in this horizon when the daily tracks a metric.
    pub metric_done: Option<f64>,
    /// Explicit target for this horizon, or derived from `metric_daily_target * sessions_scheduled`.
    pub metric_target: Option<f64>,
}

/// Computed progress snapshot for one daily at a point in time.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct DailyProgressSnapshot {
    pub daily_id: String,
    pub lens: DailyLens,
    pub half_life_hours: i64,
    pub metric_unit: Option<String>,
    pub metric_source_json: Option<String>,
    pub today: HorizonProgress,
    pub this_week: HorizonProgress,
    pub this_month: HorizonProgress,
    /// True when `this_week` / `this_month` use rolling 7-day / 30-day windows
    /// (Sustain and pure session-rhythm dailies, matching the 7-day squares).
    /// False when they use calendar Mon–Sun / calendar month (Build dailies
    /// with quantitative targets/goals).
    #[uniffi(default = false)]
    pub rolling_horizons: bool,
    pub total_sessions: i64,
    pub total_seconds: i64,
    pub latest_metric_value: Option<f64>,
    pub metric_goal: Option<f64>,
    /// Last 14 calendar days ending today, oldest first:
    /// `0` = empty, `1` = completed, `2` = skipped.
    pub recent_bricks: Vec<u8>,
    /// True when today's metric delta has reached `metric_daily_target` and
    /// today has not been ticked yet.
    pub ready_to_bank: bool,
    /// Current `Sustain` equilibrium in `[0.0, 1.0]`.
    pub signal_now: f64,
    /// Projected `Sustain` equilibrium in `[0.0, 1.0]` if ticked right now.
    pub signal_if_done: f64,
    /// Days since the most recent completed day (`0` = today, `1` = yesterday).
    pub days_since_last: Option<i64>,
    pub block_done: Option<i64>,
    pub block_target: Option<i64>,
    pub block_days_left: Option<i64>,
    pub today_note: Option<String>,
}

/// Partial update to a daily's lens, block, targets, and metric source.
/// Fields whose `set_*` flag is `false` keep their stored value.
#[derive(Debug, Clone, Default, PartialEq, uniffi::Record)]
pub struct DailyProgressConfig {
    pub lens: Option<DailyLens>,
    pub set_half_life: bool,
    pub half_life_hours: Option<i64>,
    pub set_block: bool,
    pub block_days: Option<i64>,
    pub block_target: Option<i64>,
    pub set_metric_unit: bool,
    pub metric_unit: Option<String>,
    pub set_metric_daily_target: bool,
    pub metric_daily_target: Option<f64>,
    pub set_metric_weekly_target: bool,
    pub metric_weekly_target: Option<f64>,
    pub set_metric_monthly_target: bool,
    pub metric_monthly_target: Option<f64>,
    pub set_metric_goal: bool,
    pub metric_goal: Option<f64>,
    pub set_metric_source: bool,
    pub metric_source_json: Option<String>,
}

/// Result of recording a metric reading for today.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct MetricRecordOutcome {
    pub contribution_id: String,
    pub metric_value: Option<f64>,
    pub metric_delta: Option<f64>,
    pub ready_to_bank: bool,
    pub auto_completed: bool,
}

#[derive(Debug, Clone)]
struct DailyMeta {
    id: String,
    active_weekdays_mask: i64,
    interval_days: Option<i64>,
    interval_anchor_ms: Option<i64>,
    created_at_ms: i64,
    lens: DailyLens,
    half_life_hours: Option<i64>,
    block_days: Option<i64>,
    block_target: Option<i64>,
    metric_unit: Option<String>,
    metric_daily_target: Option<f64>,
    metric_weekly_target: Option<f64>,
    metric_monthly_target: Option<f64>,
    metric_goal: Option<f64>,
    metric_source_json: Option<String>,
}

#[derive(Debug, Clone)]
struct ContribRecord {
    day_key: String,
    seconds_logged: i64,
    completed_at_ms: Option<i64>,
    skipped_at_ms: Option<i64>,
    metric_value: Option<f64>,
    metric_delta: Option<f64>,
    note: Option<String>,
}

/// Updates a daily's lens, sustain settings, multi-horizon targets, and metric
/// source. Does nothing if the daily does not exist.
pub fn set_progress_config(
    transaction: &Transaction,
    daily_id: &str,
    config: &DailyProgressConfig,
    now_ms: i64,
) -> Result<(), CoreError> {
    let existing = load_daily_meta(transaction, daily_id)?;
    let Some(mut meta) = existing else {
        return Err(CoreError::MissingDaily {
            id: daily_id.to_string(),
        });
    };

    if let Some(lens) = config.lens {
        meta.lens = lens;
    }
    if config.set_half_life {
        meta.half_life_hours = config.half_life_hours.map(|h| h.clamp(6, 24 * 30));
    }
    if config.set_block {
        meta.block_days = config
            .block_days
            .filter(|d| *d > 0)
            .map(|d| d.clamp(1, 365));
        meta.block_target = config
            .block_target
            .filter(|t| *t > 0)
            .map(|t| t.clamp(1, 365));
    }
    if config.set_metric_unit {
        meta.metric_unit = config
            .metric_unit
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
    }
    if config.set_metric_daily_target {
        meta.metric_daily_target = config.metric_daily_target.filter(|v| *v > 0.0);
    }
    if config.set_metric_weekly_target {
        meta.metric_weekly_target = config.metric_weekly_target.filter(|v| *v > 0.0);
    }
    if config.set_metric_monthly_target {
        meta.metric_monthly_target = config.metric_monthly_target.filter(|v| *v > 0.0);
    }
    if config.set_metric_goal {
        meta.metric_goal = config.metric_goal.filter(|v| *v > 0.0);
    }
    if config.set_metric_source {
        if let Some(raw) = config
            .metric_source_json
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if MetricSource::parse(raw).is_none() {
                return Err(CoreError::InvalidMetric {
                    detail: "metric_source_json must be valid MetricSource JSON".into(),
                });
            }
            meta.metric_source_json = Some(raw.to_string());
        } else {
            meta.metric_source_json = None;
        }
    }

    let now = stored(now_ms);
    transaction.execute(
        "UPDATE dailies
         SET lens = ?1,
             halfLifeHours = ?2,
             blockDays = ?3,
             blockTarget = ?4,
             metricUnit = ?5,
             metricDailyTarget = ?6,
             metricWeeklyTarget = ?7,
             metricMonthlyTarget = ?8,
             metricGoal = ?9,
             metricSourceJSON = ?10,
             updatedAt = ?11
         WHERE id = ?12",
        params![
            meta.lens.as_str(),
            meta.half_life_hours,
            meta.block_days,
            meta.block_target,
            meta.metric_unit,
            meta.metric_daily_target,
            meta.metric_weekly_target,
            meta.metric_monthly_target,
            meta.metric_goal,
            meta.metric_source_json,
            now,
            daily_id,
        ],
    )?;
    Ok(())
}

/// Records a quantitative reading for `daily_id` on the local day of `now_ms`.
///
/// Supports two modes:
/// - **Cumulative (`value = Some(v)`)**: computes today's delta relative to the
///   most recent prior day's `metricValue`, or seeds today's baseline on first
///   observation so linking an existing 14,000-word draft starts today at `0`.
/// - **Incremental (`delta = Some(d)`, `value = None`)**: adds `d` to today's
///   `metricDelta` and advances `metricValue` if a prior value exists.
///
/// By default (`auto_complete = false`), meeting `metricDailyTarget` sets
/// `ready_to_bank = true` without ticking the daily automatically.
pub fn record_metric_reading(
    transaction: &Transaction,
    daily_id: &str,
    value: Option<f64>,
    delta: Option<f64>,
    note: Option<&str>,
    now_ms: i64,
    zone: &str,
) -> Result<MetricRecordOutcome, CoreError> {
    if value.is_none() && delta.is_none() && note.is_none() {
        return Err(CoreError::InvalidMetric {
            detail: "provide at least one of value, delta, or note".into(),
        });
    }
    let (task_id, daily_target, source_json): (String, Option<f64>, Option<String>) = transaction
        .query_row(
            "SELECT taskId, metricDailyTarget, metricSourceJSON FROM dailies WHERE id = ?1",
            [daily_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?
        .ok_or_else(|| CoreError::MissingDaily {
            id: daily_id.to_string(),
        })?;

    let today = day_key(now_ms, zone);
    let now = stored(now_ms);
    let auto_complete = source_json
        .as_deref()
        .and_then(MetricSource::parse)
        .is_some_and(|s| s.auto_complete);

    struct ExistingToday {
        id: String,
        value: Option<f64>,
        delta: Option<f64>,
        completed_at: Option<String>,
        note: Option<String>,
    }

    let existing_today: Option<ExistingToday> = transaction
        .query_row(
            "SELECT id, metricValue, metricDelta, completedAt, note
                 FROM daily_contributions
                 WHERE dailyId = ?1 AND dayKey = ?2
                 LIMIT 1",
            params![daily_id, today],
            |row| {
                Ok(ExistingToday {
                    id: row.get(0)?,
                    value: row.get(1)?,
                    delta: row.get(2)?,
                    completed_at: row.get(3)?,
                    note: row.get(4)?,
                })
            },
        )
        .optional()?;

    let prior_value: Option<f64> = transaction
        .query_row(
            "SELECT metricValue FROM daily_contributions
             WHERE dailyId = ?1 AND dayKey < ?2 AND metricValue IS NOT NULL
             ORDER BY dayKey DESC
             LIMIT 1",
            params![daily_id, today],
            |row| row.get(0),
        )
        .optional()?
        .flatten();

    let current_today_value = existing_today.as_ref().and_then(|r| r.value);
    let current_today_delta = existing_today.as_ref().and_then(|r| r.delta);
    let already_completed = existing_today
        .as_ref()
        .is_some_and(|r| r.completed_at.is_some());

    let (next_value, next_delta) = match (value, delta) {
        (Some(v), Some(d)) => (Some(v.max(0.0)), Some(d.max(0.0))),
        (Some(v), None) => {
            let v = v.max(0.0);
            // Day-start baseline: latest prior day's reading, else reconstruct
            // today's initial baseline from (today_value - today_delta), else
            // treat this first-ever reading as baseline (delta = 0).
            let baseline =
                prior_value.or_else(|| match (current_today_value, current_today_delta) {
                    (Some(tv), Some(td)) => Some((tv - td).max(0.0)),
                    (Some(tv), None) => Some(tv),
                    _ => None,
                });
            let computed_delta = match baseline {
                Some(base) => (v - base).max(0.0),
                None => 0.0,
            };
            (Some(v), Some(computed_delta))
        }
        (None, Some(d)) => {
            let d = d.max(0.0);
            let new_delta = current_today_delta.unwrap_or(0.0) + d;
            let new_value = current_today_value
                .or(prior_value)
                .map(|base| (base + d).max(0.0));
            (new_value, Some(new_delta))
        }
        (None, None) => (current_today_value, current_today_delta),
    };

    let target_met = daily_target
        .filter(|t| *t > 0.0)
        .is_some_and(|t| next_delta.unwrap_or(0.0) + 1e-9 >= t);
    let should_auto_complete = auto_complete && target_met && !already_completed;
    let cleaned_note = note.map(|n| n.trim().to_string());

    let contribution_id = if let Some(ExistingToday {
        id,
        completed_at,
        note: existing_note,
        ..
    }) = existing_today
    {
        let final_note = match cleaned_note {
            Some(n) if n.is_empty() => None,
            Some(n) => Some(n),
            None => existing_note,
        };
        let final_completed = if should_auto_complete {
            completed_at.or_else(|| Some(now.clone()))
        } else {
            completed_at
        };
        transaction.execute(
            "UPDATE daily_contributions
             SET metricValue = ?1,
                 metricDelta = ?2,
                 note = ?3,
                 completedAt = ?4,
                 timesDone = CASE WHEN ?5 AND completedAt IS NULL AND timesDone = 0 THEN 1 ELSE timesDone END
             WHERE id = ?6",
            params![
                next_value,
                next_delta,
                final_note,
                final_completed,
                should_auto_complete,
                id
            ],
        )?;
        id
    } else {
        let id = new_id();
        let final_note = cleaned_note.filter(|n| !n.is_empty());
        let completed_at = should_auto_complete.then(|| now.clone());
        let times_done = i64::from(should_auto_complete);
        transaction.execute(
            "INSERT INTO daily_contributions
                (id, dailyId, taskId, dayKey, secondsLogged, completedAt, createdAt, timesDone, metricValue, metricDelta, note)
             VALUES (?1, ?2, ?3, ?4, 0, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                id,
                daily_id,
                task_id,
                today,
                completed_at,
                now,
                times_done,
                next_value,
                next_delta,
                final_note
            ],
        )?;
        id
    };

    Ok(MetricRecordOutcome {
        contribution_id,
        metric_value: next_value,
        metric_delta: next_delta,
        ready_to_bank: target_met && !already_completed && !should_auto_complete,
        auto_completed: should_auto_complete,
    })
}

/// Computes `DailyProgressSnapshot` for every requested `daily_id` in one
/// batched read. Unknown ids are omitted.
pub fn progress_for_dailies(
    connection: &Connection,
    daily_ids: &[String],
    now_ms: i64,
    zone: &str,
) -> Result<Vec<DailyProgressSnapshot>, CoreError> {
    if daily_ids.is_empty() {
        return Ok(Vec::new());
    }
    let tz = periodic::zone(zone);
    let now_local = DateTime::from_timestamp_millis(now_ms)
        .unwrap_or_default()
        .with_timezone(&tz);
    let today_date = now_local.date_naive();

    let mut unique: Vec<String> = Vec::with_capacity(daily_ids.len());
    let mut seen = HashSet::new();
    for id in daily_ids {
        if seen.insert(id.clone()) {
            unique.push(id.clone());
        }
    }

    let metas = load_daily_metas(connection, &unique)?;
    let contribs = load_contributions(connection, &unique)?;

    let mut out = Vec::with_capacity(unique.len());
    for id in &unique {
        let Some(meta) = metas.get(id) else {
            continue;
        };
        let rows = contribs.get(id).map(Vec::as_slice).unwrap_or(&[]);
        out.push(compute_snapshot(meta, rows, today_date, now_ms, tz));
    }
    Ok(out)
}

fn compute_snapshot(
    meta: &DailyMeta,
    rows: &[ContribRecord],
    today_date: NaiveDate,
    now_ms: i64,
    tz: chrono_tz::Tz,
) -> DailyProgressSnapshot {
    let today_key = today_date.format("%Y-%m-%d").to_string();
    let anchor_date =
        DateTime::from_timestamp_millis(meta.interval_anchor_ms.unwrap_or(meta.created_at_ms))
            .unwrap_or_default()
            .with_timezone(&tz)
            .date_naive();

    let mask = Some(meta.active_weekdays_mask);
    let interval = meta.interval_days;

    let has_metric = meta.metric_unit.is_some()
        || meta.metric_source_json.is_some()
        || meta.metric_daily_target.is_some()
        || meta.metric_weekly_target.is_some()
        || meta.metric_monthly_target.is_some()
        || meta.metric_goal.is_some()
        || rows
            .iter()
            .any(|r| r.metric_value.is_some() || r.metric_delta.is_some());

    // Sustain dailies and pure session-rhythm dailies use rolling 7d / 30d
    // windows (matching the 7-day squares with zero Monday/1st cliff). Build
    // dailies with quantitative targets/goals use calendar Mon–Sun and calendar
    // month buckets so totals never shrink as older days age out.
    let rolling_horizons = meta.lens == DailyLens::Sustain || !has_metric;

    let (week_start, week_end, month_start, month_end) = if rolling_horizons {
        (
            today_date - Duration::days(6),
            today_date,
            today_date - Duration::days(29),
            today_date,
        )
    } else {
        let days_from_mon = i64::from(today_date.weekday().num_days_from_monday());
        let ws = today_date - Duration::days(days_from_mon);
        let we = ws + Duration::days(6);
        let ms =
            NaiveDate::from_ymd_opt(today_date.year(), today_date.month(), 1).unwrap_or(today_date);
        let next_ms = if today_date.month() == 12 {
            NaiveDate::from_ymd_opt(today_date.year() + 1, 1, 1)
        } else {
            NaiveDate::from_ymd_opt(today_date.year(), today_date.month() + 1, 1)
        }
        .unwrap_or(today_date + Duration::days(31));
        (ws, we, ms, next_ms - Duration::days(1))
    };

    let count_scheduled = |start: NaiveDate, end: NaiveDate| -> i64 {
        start
            .iter_days()
            .take_while(|d| *d <= end)
            .filter(|d| workspace_daily_is_due(mask, interval, anchor_date, *d))
            .count() as i64
    };

    let today_scheduled = i64::from(workspace_daily_is_due(
        mask,
        interval,
        anchor_date,
        today_date,
    ));
    let week_scheduled = count_scheduled(week_start, week_end);
    let month_scheduled = count_scheduled(month_start, month_end);

    let mut total_sessions: i64 = 0;
    let mut total_seconds: i64 = 0;
    let mut latest_metric_value: Option<f64> = None;
    let mut today_done = false;
    let mut today_note: Option<String> = None;

    let mut today_h = HorizonProgress {
        sessions_scheduled: today_scheduled,
        metric_target: meta.metric_daily_target,
        ..Default::default()
    };
    let mut week_h = HorizonProgress {
        sessions_scheduled: week_scheduled,
        metric_target: meta
            .metric_weekly_target
            .or_else(|| meta.metric_daily_target.map(|d| d * week_scheduled as f64)),
        ..Default::default()
    };
    let mut month_h = HorizonProgress {
        sessions_scheduled: month_scheduled,
        metric_target: meta
            .metric_monthly_target
            .or_else(|| meta.metric_daily_target.map(|d| d * month_scheduled as f64)),
        ..Default::default()
    };

    if has_metric {
        today_h.metric_done = Some(0.0);
        week_h.metric_done = Some(0.0);
        month_h.metric_done = Some(0.0);
    }

    let mut by_day: HashMap<NaiveDate, u8> = HashMap::new();
    let mut completed_timestamps: Vec<i64> = Vec::new();
    let mut last_completed_day: Option<NaiveDate> = None;
    let mut completed_dates: Vec<NaiveDate> = Vec::new();

    for row in rows {
        total_seconds += row.seconds_logged.max(0);
        if let Some(v) = row.metric_value {
            latest_metric_value = Some(v);
        }
        let parsed_day = NaiveDate::parse_from_str(&row.day_key, "%Y-%m-%d").ok();
        let completed = row.completed_at_ms.is_some();
        let skipped = row.skipped_at_ms.is_some();

        if completed {
            total_sessions += 1;
            if let Some(day) = parsed_day {
                by_day.insert(day, 1);
                completed_dates.push(day);
                last_completed_day = Some(match last_completed_day {
                    Some(prev) => prev.max(day),
                    None => day,
                });
            }
            if let Some(ts) = row.completed_at_ms.or_else(|| {
                parsed_day.and_then(|d| {
                    tz.from_local_datetime(&d.and_hms_opt(12, 0, 0)?)
                        .earliest()
                        .map(|dt| dt.timestamp_millis())
                })
            }) {
                completed_timestamps.push(ts);
            }
        } else if skipped && let Some(day) = parsed_day {
            by_day.entry(day).or_insert(2);
        }

        if row.day_key == today_key {
            today_done = completed;
            today_note = row.note.clone();
        }

        if let Some(day) = parsed_day {
            let delta = row.metric_delta.unwrap_or(0.0).max(0.0);
            if day == today_date {
                today_h.sessions_done += i64::from(completed);
                today_h.seconds_logged += row.seconds_logged.max(0);
                if has_metric {
                    today_h.metric_done = Some(today_h.metric_done.unwrap_or(0.0) + delta);
                }
            }
            if day >= week_start && day <= week_end {
                week_h.sessions_done += i64::from(completed);
                week_h.seconds_logged += row.seconds_logged.max(0);
                if has_metric {
                    week_h.metric_done = Some(week_h.metric_done.unwrap_or(0.0) + delta);
                }
            }
            if day >= month_start && day <= month_end {
                month_h.sessions_done += i64::from(completed);
                month_h.seconds_logged += row.seconds_logged.max(0);
                if has_metric {
                    month_h.metric_done = Some(month_h.metric_done.unwrap_or(0.0) + delta);
                }
            }
        }
    }

    // Last 14 calendar days ending today, oldest first.
    let mut recent_bricks = Vec::with_capacity(RECENT_BRICK_DAYS);
    let brick_start = today_date - Duration::days((RECENT_BRICK_DAYS - 1) as i64);
    for offset in 0..RECENT_BRICK_DAYS {
        let day = brick_start + Duration::days(offset as i64);
        recent_bricks.push(by_day.get(&day).copied().unwrap_or(0));
    }

    let ready_to_bank = !today_done
        && meta
            .metric_daily_target
            .filter(|t| *t > 0.0)
            .is_some_and(|t| today_h.metric_done.unwrap_or(0.0) + 1e-9 >= t);

    let half_life_hours = meta
        .half_life_hours
        .unwrap_or(DEFAULT_HALF_LIFE_HOURS)
        .max(6);
    let (signal_now, signal_if_done) = compute_sustain_signal(
        &mut completed_timestamps,
        now_ms,
        half_life_hours,
        today_done,
    );

    let days_since_last = last_completed_day.map(|d| (today_date - d).num_days().max(0));

    let (block_done, block_target, block_days_left) =
        if let (Some(block_days), Some(target)) = (meta.block_days, meta.block_target) {
            let block_days = block_days.max(1);
            let elapsed = (today_date - anchor_date).num_days().max(0);
            let cycle_start = anchor_date + Duration::days((elapsed / block_days) * block_days);
            let cycle_end = cycle_start + Duration::days(block_days - 1);
            let done = completed_dates
                .iter()
                .filter(|d| **d >= cycle_start && **d <= today_date)
                .count() as i64;
            let left = (cycle_end - today_date).num_days().max(0) + 1;
            (Some(done), Some(target), Some(left))
        } else {
            (None, None, None)
        };

    DailyProgressSnapshot {
        daily_id: meta.id.clone(),
        lens: meta.lens,
        half_life_hours,
        metric_unit: meta.metric_unit.clone(),
        metric_source_json: meta.metric_source_json.clone(),
        today: today_h,
        this_week: week_h,
        this_month: month_h,
        rolling_horizons,
        total_sessions,
        total_seconds,
        latest_metric_value,
        metric_goal: meta.metric_goal,
        recent_bricks,
        ready_to_bank,
        signal_now,
        signal_if_done,
        days_since_last,
        block_done,
        block_target,
        block_days_left,
        today_note,
    }
}

/// Pure exponential-decay equilibrium computation for `Sustain` dailies.
pub fn compute_sustain_signal(
    completed_timestamps_ms: &mut [i64],
    now_ms: i64,
    half_life_hours: i64,
    already_done_today: bool,
) -> (f64, f64) {
    let half_life_ms = (half_life_hours.max(1) as f64) * 3_600_000.0;
    completed_timestamps_ms.sort_unstable();
    let mut signal = 0.0_f64;
    let mut prev_ms: Option<i64> = None;

    for &ts in completed_timestamps_ms.iter() {
        if ts > now_ms {
            continue;
        }
        if let Some(prev) = prev_ms {
            let dt = (ts - prev).max(0) as f64;
            signal *= 0.5_f64.powf(dt / half_life_ms);
        }
        signal += (1.0 - signal) * SUSTAIN_CHARGE_ALPHA;
        prev_ms = Some(ts);
    }

    if let Some(prev) = prev_ms {
        let dt = (now_ms - prev).max(0) as f64;
        signal *= 0.5_f64.powf(dt / half_life_ms);
    }
    let now_clamped = signal.clamp(0.0, 1.0);
    let if_done = if already_done_today {
        now_clamped
    } else {
        (now_clamped + (1.0 - now_clamped) * SUSTAIN_CHARGE_ALPHA).clamp(0.0, 1.0)
    };
    (now_clamped, if_done)
}

fn load_daily_meta(
    connection: &Connection,
    daily_id: &str,
) -> Result<Option<DailyMeta>, CoreError> {
    let mut map = load_daily_metas(connection, &[daily_id.to_string()])?;
    Ok(map.remove(daily_id))
}

fn load_daily_metas(
    connection: &Connection,
    daily_ids: &[String],
) -> Result<HashMap<String, DailyMeta>, CoreError> {
    let mut out = HashMap::new();
    for chunk in daily_ids.chunks(400) {
        let marks = vec!["?"; chunk.len()].join(", ");
        let sql = format!("SELECT * FROM dailies WHERE id IN ({marks})");
        let mut stmt = connection.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(chunk), |row| {
            let lens_str: String = row.get("lens").unwrap_or_else(|_| "build".into());
            let created_raw: String = row.get("createdAt")?;
            let anchor_raw: Option<String> = row.get("intervalAnchor")?;
            Ok(DailyMeta {
                id: row.get("id")?,
                active_weekdays_mask: row.get("activeWeekdaysMask")?,
                interval_days: row.get("intervalDays")?,
                interval_anchor_ms: anchor_raw
                    .as_deref()
                    .and_then(parse_stored)
                    .map(|dt| dt.timestamp_millis()),
                created_at_ms: parse_stored(&created_raw)
                    .map(|dt| dt.timestamp_millis())
                    .unwrap_or(0),
                lens: DailyLens::parse(&lens_str),
                half_life_hours: row.get("halfLifeHours").unwrap_or(None),
                block_days: row.get("blockDays").unwrap_or(None),
                block_target: row.get("blockTarget").unwrap_or(None),
                metric_unit: row.get("metricUnit").unwrap_or(None),
                metric_daily_target: row.get("metricDailyTarget").unwrap_or(None),
                metric_weekly_target: row.get("metricWeeklyTarget").unwrap_or(None),
                metric_monthly_target: row.get("metricMonthlyTarget").unwrap_or(None),
                metric_goal: row.get("metricGoal").unwrap_or(None),
                metric_source_json: row.get("metricSourceJSON").unwrap_or(None),
            })
        })?;
        for row in rows {
            let meta = row?;
            out.insert(meta.id.clone(), meta);
        }
    }
    Ok(out)
}

fn load_contributions(
    connection: &Connection,
    daily_ids: &[String],
) -> Result<HashMap<String, Vec<ContribRecord>>, CoreError> {
    let mut out: HashMap<String, Vec<ContribRecord>> = HashMap::new();
    for chunk in daily_ids.chunks(400) {
        let marks = vec!["?"; chunk.len()].join(", ");
        let sql = format!(
            "SELECT * FROM daily_contributions WHERE dailyId IN ({marks}) ORDER BY dayKey ASC, createdAt ASC"
        );
        let mut stmt = connection.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(chunk), |row| {
            let daily_id: String = row.get("dailyId")?;
            let completed_raw: Option<String> = row.get("completedAt")?;
            let skipped_raw: Option<String> = row.get("skippedAt").unwrap_or(None);
            Ok((
                daily_id,
                ContribRecord {
                    day_key: row.get("dayKey")?,
                    seconds_logged: row.get("secondsLogged")?,
                    completed_at_ms: completed_raw
                        .as_deref()
                        .and_then(parse_stored)
                        .map(|dt| dt.timestamp_millis()),
                    skipped_at_ms: skipped_raw
                        .as_deref()
                        .and_then(parse_stored)
                        .map(|dt| dt.timestamp_millis()),
                    metric_value: row.get("metricValue").unwrap_or(None),
                    metric_delta: row.get("metricDelta").unwrap_or(None),
                    note: row.get("note").unwrap_or(None),
                },
            ))
        })?;
        for row in rows {
            let (daily_id, record) = row?;
            out.entry(daily_id).or_default().push(record);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dailies::{log_contribution, make_daily, skip_day};
    use crate::journal::{journalled, undo};
    use crate::schema::migrate;

    fn ms(iso: &str) -> i64 {
        DateTime::parse_from_rfc3339(iso)
            .unwrap()
            .timestamp_millis()
    }

    fn workspace() -> (Connection, String) {
        let mut connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch("PRAGMA foreign_keys = ON")
            .unwrap();
        migrate(&mut connection).unwrap();
        let created = stored(ms("2026-11-01T08:00:00Z"));
        connection
            .execute_batch(&format!(
                "INSERT INTO workspaces (id, name, createdAt, updatedAt) VALUES ('w', 'Mine', '{created}', '{created}');
                 INSERT INTO task_lists (id, workspaceId, name, sortOrder, createdAt, updatedAt)
                   VALUES ('l', 'w', 'Habits', 0, '{created}', '{created}');
                 INSERT INTO tasks (id, listId, title, sortOrder, createdAt, updatedAt)
                   VALUES ('t', 'l', 'Write USTM', 0, '{created}', '{created}');"
            ))
            .unwrap();
        let daily_id = journalled(&mut connection, "Make Daily", |tx| {
            make_daily(
                tx,
                "t",
                &[1, 2, 3, 4, 5, 6, 7],
                None,
                Some(300),
                ms("2026-11-01T08:00:00Z"),
            )
        })
        .unwrap();
        (connection, daily_id)
    }

    #[test]
    fn build_lens_tracks_bricks_and_today_week_month_horizons() {
        let (mut connection, daily_id) = workspace();
        // 2026-11-30 is a Monday; let's log in Nov across earlier week + this Monday.
        let days = [
            "2026-11-10T10:00:00Z",
            "2026-11-24T10:00:00Z",
            "2026-11-28T10:00:00Z",
            "2026-11-30T21:00:00Z",
        ];
        for ts in days {
            journalled(&mut connection, "Tick", |tx| {
                log_contribution(tx, &daily_id, 300, true, ms(ts), "UTC")
            })
            .unwrap();
        }
        // Skip 2026-11-29.
        journalled(&mut connection, "Skip", |tx| {
            skip_day(
                tx,
                &daily_id,
                NaiveDate::from_ymd_opt(2026, 11, 29).unwrap(),
                ms("2026-11-29T22:00:00Z"),
            )
        })
        .unwrap();

        let snaps = progress_for_dailies(
            &connection,
            std::slice::from_ref(&daily_id),
            ms("2026-11-30T22:00:00Z"),
            "UTC",
        )
        .unwrap();
        let snap = &snaps[0];
        assert_eq!(snap.lens, DailyLens::Build);
        assert_eq!(snap.total_sessions, 4);
        assert_eq!(snap.total_seconds, 1200);
        assert_eq!(snap.today.sessions_done, 1);
        assert_eq!(snap.today.sessions_scheduled, 1);
        // Pure session Build daily uses rolling 7d (Nov 24..=30 -> 3 done) and rolling 30d (Nov 1..=30 -> 4 done).
        assert!(snap.rolling_horizons);
        assert_eq!(snap.this_week.sessions_done, 3);
        assert_eq!(snap.this_week.sessions_scheduled, 7);
        assert_eq!(snap.this_month.sessions_done, 4);
        assert_eq!(snap.this_month.sessions_scheduled, 30);
        assert_eq!(snap.recent_bricks.len(), 14);
        assert_eq!(snap.recent_bricks[11], 1); // Nov 28 done
        assert_eq!(snap.recent_bricks[12], 2); // Nov 29 skipped
        assert_eq!(snap.recent_bricks[13], 1); // Nov 30 done
        assert_eq!(snap.days_since_last, Some(0));
    }

    #[test]
    fn sustain_lens_decays_and_projects_evening_lift_and_blocks() {
        let (mut connection, daily_id) = workspace();
        journalled(&mut connection, "Config", |tx| {
            set_progress_config(
                tx,
                &daily_id,
                &DailyProgressConfig {
                    lens: Some(DailyLens::Sustain),
                    set_half_life: true,
                    half_life_hours: Some(48),
                    set_block: true,
                    block_days: Some(28),
                    block_target: Some(20),
                    ..Default::default()
                },
                ms("2026-11-01T08:00:00Z"),
            )
        })
        .unwrap();

        // Done on Nov 25, 26, 27; missed 28 and 29; checking at Nov 30 22:00.
        for ts in [
            "2026-11-25T20:00:00Z",
            "2026-11-26T20:00:00Z",
            "2026-11-27T20:00:00Z",
        ] {
            journalled(&mut connection, "Tick", |tx| {
                log_contribution(tx, &daily_id, 300, true, ms(ts), "UTC")
            })
            .unwrap();
        }
        let snaps = progress_for_dailies(
            &connection,
            std::slice::from_ref(&daily_id),
            ms("2026-11-30T22:00:00Z"),
            "UTC",
        )
        .unwrap();
        let snap = &snaps[0];
        assert_eq!(snap.lens, DailyLens::Sustain);
        assert!(snap.signal_now > 0.2 && snap.signal_now < 0.45);
        assert!(snap.signal_if_done > snap.signal_now + 0.3);
        assert_eq!(snap.days_since_last, Some(3));
        // Anchor is Nov 1; 28-day block 0 was Nov 1..=28, block 1 started Nov 29.
        assert_eq!(snap.block_target, Some(20));
        assert_eq!(snap.block_done, Some(0));
        assert_eq!(snap.block_days_left, Some(27));
    }

    #[test]
    fn metric_recording_seeds_baseline_highlights_ready_without_auto_tick_and_undoes() {
        let (mut connection, daily_id) = workspace();
        let source = MetricSource {
            provider: "beat_words".into(),
            target: None,
            auto_complete: false,
            options: None,
        };
        journalled(&mut connection, "Config", |tx| {
            set_progress_config(
                tx,
                &daily_id,
                &DailyProgressConfig {
                    set_metric_unit: true,
                    metric_unit: Some("words".into()),
                    set_metric_daily_target: true,
                    metric_daily_target: Some(200.0),
                    set_metric_weekly_target: true,
                    metric_weekly_target: Some(1200.0),
                    set_metric_goal: true,
                    metric_goal: Some(20000.0),
                    set_metric_source: true,
                    metric_source_json: Some(source.to_json().unwrap()),
                    ..Default::default()
                },
                ms("2026-11-30T09:00:00Z"),
            )
        })
        .unwrap();

        // First observation of an existing 14,000-word manuscript sets baseline (delta = 0).
        let first = journalled(&mut connection, "Metric", |tx| {
            record_metric_reading(
                tx,
                &daily_id,
                Some(14000.0),
                None,
                None,
                ms("2026-11-30T10:00:00Z"),
                "UTC",
            )
        })
        .unwrap();
        assert_eq!(first.metric_value, Some(14000.0));
        assert_eq!(first.metric_delta, Some(0.0));
        assert!(!first.ready_to_bank);
        assert!(!first.auto_completed);

        // User writes 240 words -> ready to bank, NOT auto-completed!
        let second = journalled(&mut connection, "Metric", |tx| {
            record_metric_reading(
                tx,
                &daily_id,
                Some(14240.0),
                None,
                Some("Scene 4"),
                ms("2026-11-30T21:00:00Z"),
                "UTC",
            )
        })
        .unwrap();
        assert_eq!(second.metric_value, Some(14240.0));
        assert_eq!(second.metric_delta, Some(240.0));
        assert!(second.ready_to_bank);
        assert!(!second.auto_completed);

        let snap = &progress_for_dailies(
            &connection,
            std::slice::from_ref(&daily_id),
            ms("2026-11-30T21:05:00Z"),
            "UTC",
        )
        .unwrap()[0];
        assert!(snap.ready_to_bank);
        assert_eq!(snap.today.sessions_done, 0);
        assert_eq!(snap.today.metric_done, Some(240.0));
        assert_eq!(snap.today.metric_target, Some(200.0));
        assert_eq!(snap.this_week.metric_done, Some(240.0));
        assert_eq!(snap.this_week.metric_target, Some(1200.0));
        // Monthly target derived as 200 * 30 = 6000.
        assert_eq!(snap.this_month.metric_target, Some(6000.0));
        assert_eq!(snap.latest_metric_value, Some(14240.0));
        assert_eq!(snap.metric_goal, Some(20000.0));
        assert_eq!(snap.today_note.as_deref(), Some("Scene 4"));

        // Undo reverts the second reading cleanly.
        assert_eq!(undo(&mut connection).unwrap().as_deref(), Some("Metric"));
        let after_undo = &progress_for_dailies(
            &connection,
            std::slice::from_ref(&daily_id),
            ms("2026-11-30T21:05:00Z"),
            "UTC",
        )
        .unwrap()[0];
        assert!(!after_undo.ready_to_bank);
        assert_eq!(after_undo.today.metric_done, Some(0.0));
    }

    #[test]
    fn direct_delta_mode_accumulates_and_respects_opt_in_auto_complete() {
        let (mut connection, daily_id) = workspace();
        let source = MetricSource {
            provider: "external".into(),
            target: None,
            auto_complete: true,
            options: None,
        };
        journalled(&mut connection, "Config", |tx| {
            set_progress_config(
                tx,
                &daily_id,
                &DailyProgressConfig {
                    set_metric_unit: true,
                    metric_unit: Some("pages".into()),
                    set_metric_daily_target: true,
                    metric_daily_target: Some(5.0),
                    set_metric_source: true,
                    metric_source_json: Some(source.to_json().unwrap()),
                    ..Default::default()
                },
                ms("2026-11-30T09:00:00Z"),
            )
        })
        .unwrap();

        let r1 = journalled(&mut connection, "Log", |tx| {
            record_metric_reading(
                tx,
                &daily_id,
                None,
                Some(3.0),
                None,
                ms("2026-11-30T12:00:00Z"),
                "UTC",
            )
        })
        .unwrap();
        assert_eq!(r1.metric_delta, Some(3.0));
        assert!(!r1.auto_completed);

        let r2 = journalled(&mut connection, "Log", |tx| {
            record_metric_reading(
                tx,
                &daily_id,
                None,
                Some(2.5),
                None,
                ms("2026-11-30T22:00:00Z"),
                "UTC",
            )
        })
        .unwrap();
        assert_eq!(r2.metric_delta, Some(5.5));
        assert!(r2.auto_completed);
        assert!(!r2.ready_to_bank);
    }
}
