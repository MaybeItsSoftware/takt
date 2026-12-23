//! Writes to dailies: the tasks a user commits to on certain days, and the
//! contributions logged against each day.

use chrono::{DateTime, Datelike, NaiveDate};
use rusqlite::{OptionalExtension, Transaction, params};

use crate::CoreError;
use crate::lists::new_id;
use crate::time::stored;

/// A set of weekdays (1 = Sunday through 7 = Saturday, as Foundation counts
/// them) as the bit mask `dailies.activeWeekdaysMask` holds.
/// `WorkspaceDaily.mask(forWeekdays:)`.
pub fn weekday_mask(weekdays: &[u32]) -> i64 {
    weekdays
        .iter()
        .filter(|day| (1..=7).contains(*day))
        .fold(0, |mask, day| mask | (1 << (day - 1)))
}

/// The day a moment falls on in `zone`, as contributions are keyed:
/// `yyyy-MM-dd`. `DailyContribution.dayKey(for:calendar:)`.
pub fn day_key(now_ms: i64, zone: &str) -> String {
    let instant = DateTime::from_timestamp_millis(now_ms).unwrap_or_default();
    instant
        .with_timezone(&crate::periodic::zone(zone))
        .format("%Y-%m-%d")
        .to_string()
}

/// Whether a workspace daily (a task committed to on certain days) is
/// expected on the local day `day`: every `interval_days` from its anchor's
/// day and never before it, or else on the weekdays its mask holds (a missing
/// mask is every day). Archived dailies are the caller's to rule out.
/// `WorkspaceDaily.isDue(on:)`, and what the next-up read asks of each daily.
pub fn workspace_daily_is_due(
    weekdays_mask: Option<i64>,
    interval_days: Option<i64>,
    anchor: NaiveDate,
    day: NaiveDate,
) -> bool {
    if let Some(interval) = interval_days.filter(|interval| *interval > 0) {
        if day < anchor {
            return false;
        }
        return (day - anchor).num_days() % interval == 0;
    }
    let weekday = day.weekday().number_from_sunday();
    weekdays_mask.unwrap_or(127) & (1 << (weekday - 1)) != 0
}

/// Whether a plugin-era daily (the dailies file the day log reads) is
/// expected on the local day `day`.
///
/// Unlike a workspace daily, its cycle extends backwards from the anchor as
/// well as forwards, so the history behind a newly anchored daily is not a
/// run of days it was never due on; and an interval of one (or less) is every
/// day. A cycle and a weekday set are alternatives rather than filters that
/// compose. `weekdays` counts 1 = Sunday; empty is no day at all, as an empty
/// set read back from the file is. `Daily.isDue(on:)`, and the CLI's.
pub fn plugin_daily_is_due(
    archived: bool,
    weekdays: &[u32],
    interval_days: Option<i64>,
    anchor: NaiveDate,
    day: NaiveDate,
) -> bool {
    if archived {
        return false;
    }
    if let Some(interval) = interval_days {
        if interval <= 1 {
            return true;
        }
        return (day - anchor).num_days().rem_euclid(interval) == 0;
    }
    weekdays.contains(&day.weekday().number_from_sunday())
}

/// Makes a task a daily and returns the daily's id. A task that already has
/// one gets it back, restored if archived and given `target_seconds` if one
/// is passed. Replaces `WorkspaceStore.makeDaily` and its Kotlin copy.
pub fn make_daily(
    transaction: &Transaction,
    task_id: &str,
    weekdays: &[u32],
    interval_days: Option<i64>,
    target_seconds: Option<i64>,
    now_ms: i64,
) -> Result<String, CoreError> {
    let exists: bool = transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM tasks WHERE id = ?1)",
        [task_id],
        |row| row.get(0),
    )?;
    if !exists {
        return Err(CoreError::MissingTask {
            id: task_id.to_string(),
        });
    }
    let now = stored(now_ms);
    let existing: Option<(String, Option<String>, Option<i64>)> = transaction
        .query_row(
            "SELECT id, archivedAt, targetSeconds FROM dailies WHERE taskId = ?1",
            [task_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    if let Some((id, archived_at, current_target)) = existing {
        let target = target_seconds.or(current_target);
        if archived_at.is_some() || current_target != target {
            transaction.execute(
                "UPDATE dailies SET archivedAt = NULL, targetSeconds = ?1, updatedAt = ?2 WHERE id = ?3",
                params![target, now, id],
            )?;
        }
        return Ok(id);
    }
    let sort_order: i64 = transaction.query_row(
        "SELECT COALESCE(MAX(sortOrder), -1) + 1 FROM dailies",
        [],
        |row| row.get(0),
    )?;
    let id = new_id();
    transaction.execute(
        "INSERT INTO dailies (id, taskId, activeWeekdaysMask, intervalDays, intervalAnchor, targetSeconds,
                              sortOrder, archivedAt, createdAt, updatedAt)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL, ?8, ?8)",
        params![
            id,
            task_id,
            weekday_mask(weekdays),
            interval_days,
            interval_days.map(|_| now.clone()),
            target_seconds,
            sort_order,
            now
        ],
    )?;
    Ok(id)
}

/// Archives a task's daily rather than deleting it, so the contributions
/// already logged keep a parent. Nothing to archive is not an error.
/// Replaces `WorkspaceStore.archiveDaily` and its Kotlin copy.
pub fn archive_daily(
    transaction: &Transaction,
    task_id: &str,
    now_ms: i64,
) -> Result<(), CoreError> {
    transaction.execute(
        "UPDATE dailies SET archivedAt = ?1, updatedAt = ?1
         WHERE id = (SELECT id FROM dailies WHERE taskId = ?2 AND archivedAt IS NULL LIMIT 1)",
        params![stored(now_ms), task_id],
    )?;
    Ok(())
}

/// Moves the daily `id` to `position` (0 is first) among the active dailies,
/// the order every client draws them in, renumbering the rest so the order
/// is dense again. A position past the end puts it last. Returns false when
/// the daily is gone or already there.
pub fn move_daily(
    transaction: &Transaction,
    id: &str,
    position: usize,
    now_ms: i64,
) -> Result<bool, CoreError> {
    let mut order: Vec<(String, i64)> = transaction
        .prepare(
            "SELECT id, sortOrder FROM dailies WHERE archivedAt IS NULL ORDER BY sortOrder, createdAt",
        )?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let Some(from) = order.iter().position(|(daily, _)| daily == id) else {
        return Ok(false);
    };
    let to = position.min(order.len() - 1);
    if from == to {
        return Ok(false);
    }
    let moved = order.remove(from);
    order.insert(to, moved);
    let now = stored(now_ms);
    for (index, (daily, sort_order)) in order.iter().enumerate() {
        let index = index as i64;
        if *sort_order != index {
            transaction.execute(
                "UPDATE dailies SET sortOrder = ?1, updatedAt = ?2 WHERE id = ?3",
                params![index, now, daily],
            )?;
        }
    }
    Ok(true)
}

/// Moves the daily `id` into the place `onto` holds, so it lands just
/// before `onto` when it came from below and just after when it came from
/// above: the step a client takes moving a daily past its neighbour on
/// screen, where the dailies already ticked or not due are hidden between.
pub fn move_daily_onto(
    transaction: &Transaction,
    id: &str,
    onto: &str,
    now_ms: i64,
) -> Result<bool, CoreError> {
    let position: Option<i64> = transaction
        .query_row(
            "SELECT COUNT(*) FROM dailies d, dailies o
             WHERE o.id = ?1 AND o.archivedAt IS NULL AND d.archivedAt IS NULL
               AND (d.sortOrder < o.sortOrder
                    OR (d.sortOrder = o.sortOrder AND d.createdAt < o.createdAt))",
            [onto],
            |row| row.get(0),
        )
        .optional()?;
    let exists: bool = transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM dailies WHERE id = ?1 AND archivedAt IS NULL)",
        [onto],
        |row| row.get(0),
    )?;
    match position.filter(|_| exists) {
        Some(position) => move_daily(transaction, id, position as usize, now_ms),
        None => Ok(false),
    }
}

/// What [`update_daily`] changes. Each field left `None` keeps what is there;
/// the `set_` flags let a caller clear the interval or the target.
#[derive(Debug, Clone, Default, uniffi::Record)]
pub struct DailyEdit {
    /// Ignored when empty.
    pub weekdays: Option<Vec<u32>>,
    pub set_interval: bool,
    /// Clamped to 1 to 366 days.
    pub interval_days: Option<i64>,
    pub set_target: bool,
    pub target_seconds: Option<i64>,
}

/// A daily's weekday mask, interval, interval anchor and target, as stored.
type DailySchedule = (i64, Option<i64>, Option<String>, Option<i64>);

/// Edits a daily's days, interval and target. A daily that is gone is left
/// alone. Replaces `WorkspaceStore.updateDaily` and its Kotlin copy.
pub fn update_daily(
    transaction: &Transaction,
    id: &str,
    edit: &DailyEdit,
    now_ms: i64,
) -> Result<(), CoreError> {
    let current: Option<DailySchedule> = transaction
        .query_row(
            "SELECT activeWeekdaysMask, intervalDays, intervalAnchor, targetSeconds FROM dailies WHERE id = ?1",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()?;
    let Some((mut mask, mut interval, mut anchor, mut target)) = current else {
        return Ok(());
    };
    let now = stored(now_ms);
    if let Some(weekdays) = edit.weekdays.as_ref().filter(|days| !days.is_empty()) {
        mask = weekday_mask(weekdays);
    }
    if edit.set_interval {
        interval = edit.interval_days.map(|days| days.clamp(1, 366));
        anchor = match interval {
            Some(_) => anchor.or_else(|| Some(now.clone())),
            None => None,
        };
    }
    if edit.set_target {
        target = edit.target_seconds;
    }
    transaction.execute(
        "UPDATE dailies SET activeWeekdaysMask = ?1, intervalDays = ?2, intervalAnchor = ?3,
                            targetSeconds = ?4, updatedAt = ?5
         WHERE id = ?6",
        params![mask, interval, anchor, target, now, id],
    )?;
    Ok(())
}

/// Records progress on a daily for the day `now` falls on in `zone`, adding
/// to whatever is already logged that day. `complete` marks the day's
/// commitment met; a part-finished focus block passes `false`. Returns the
/// contribution's id. Replaces `WorkspaceStore.logContribution` and its
/// Kotlin copy.
///
/// A habit whose missed appearances stack (`dailies.stacksMissedFrom`) pays
/// off its oldest: completing it while an earlier scheduled day is still
/// owed records that day, so each missed one takes a completion of its own.
pub fn log_contribution(
    transaction: &Transaction,
    daily_id: &str,
    seconds: i64,
    complete: bool,
    now_ms: i64,
    zone: &str,
) -> Result<String, CoreError> {
    let task_id: String = transaction
        .query_row(
            "SELECT taskId FROM dailies WHERE id = ?1",
            [daily_id],
            |row| row.get(0),
        )
        .optional()?
        .ok_or_else(|| CoreError::MissingDaily {
            id: daily_id.to_string(),
        })?;
    let today = day_key(now_ms, zone);
    let owed = if complete {
        crate::habits::owed(transaction, daily_id, now_ms, crate::periodic::zone(zone))?
            .first()
            .map(|day| day.format("%Y-%m-%d").to_string())
    } else {
        None
    };
    let key = owed.filter(|day| *day < today).unwrap_or(today);
    let now = stored(now_ms);
    let seconds = seconds.max(0);
    // A daily done several times a day counts its ticks, and only the one
    // that reaches the target completes the day (`times.rs`).
    let target = crate::times::times_target(transaction, &task_id)?.unwrap_or(1);
    let existing: Option<String> = transaction
        .query_row(
            "SELECT id FROM daily_contributions WHERE dailyId = ?1 AND dayKey = ?2",
            params![daily_id, key],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(id) = existing {
        transaction.execute(
            "UPDATE daily_contributions
             SET secondsLogged = secondsLogged + ?1,
                 timesDone = CASE WHEN ?2 AND completedAt IS NULL THEN timesDone + 1 ELSE timesDone END,
                 completedAt = CASE WHEN ?2 AND timesDone + 1 >= ?5 THEN COALESCE(completedAt, ?3)
                                    ELSE completedAt END
             WHERE id = ?4",
            params![seconds, complete, now, id, target],
        )?;
        return Ok(id);
    }
    let id = new_id();
    let completed_at = (complete && target <= 1).then(|| now.clone());
    transaction.execute(
        "INSERT INTO daily_contributions (id, dailyId, taskId, dayKey, secondsLogged, completedAt, createdAt, timesDone)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![id, daily_id, task_id, key, seconds, completed_at, now, i64::from(complete)],
    )?;
    Ok(id)
}

/// Sets the local day `day` aside without doing it: the contribution keyed
/// by it is marked skipped, made if there is none, and nothing is logged. A
/// skipped day is neither done nor owed (`habits.rs` reads it as settled).
pub(crate) fn skip_day(
    transaction: &Transaction,
    daily_id: &str,
    day: NaiveDate,
    now_ms: i64,
) -> Result<(), CoreError> {
    let task_id: String = transaction
        .query_row(
            "SELECT taskId FROM dailies WHERE id = ?1",
            [daily_id],
            |row| row.get(0),
        )
        .optional()?
        .ok_or_else(|| CoreError::MissingDaily {
            id: daily_id.to_string(),
        })?;
    let key = day.format("%Y-%m-%d").to_string();
    let now = stored(now_ms);
    let updated = transaction.execute(
        "UPDATE daily_contributions SET skippedAt = COALESCE(skippedAt, ?1)
         WHERE dailyId = ?2 AND dayKey = ?3",
        params![now, daily_id, key],
    )?;
    if updated == 0 {
        transaction.execute(
            "INSERT INTO daily_contributions (id, dailyId, taskId, dayKey, secondsLogged, completedAt, createdAt, skippedAt)
             VALUES (?1, ?2, ?3, ?4, 0, NULL, ?5, ?5)",
            params![new_id(), daily_id, task_id, key, now],
        )?;
    }
    Ok(())
}

/// Skips the active daily attached to `task_id` for its current showing day
/// (or today in `zone`), leaving the daily open and scheduled for future days.
/// Returns `true` when `task_id` carried an active daily.
pub(crate) fn skip_today_for_task(
    transaction: &Transaction,
    task_id: &str,
    now_ms: i64,
    zone: &str,
) -> Result<bool, CoreError> {
    let daily_id: Option<String> = transaction
        .query_row(
            "SELECT id FROM dailies WHERE taskId = ?1 AND archivedAt IS NULL",
            [task_id],
            |row| row.get(0),
        )
        .optional()?;
    let Some(daily_id) = daily_id else {
        return Ok(false);
    };
    let tz = crate::periodic::zone(zone);
    let day = match crate::habits::showing_day(transaction, &daily_id, now_ms, tz)? {
        Some(day) => day,
        None => DateTime::from_timestamp_millis(now_ms)
            .unwrap_or_default()
            .with_timezone(&tz)
            .date_naive(),
    };
    skip_day(transaction, &daily_id, day, now_ms)?;
    crate::habits::reconcile_habit(transaction, &daily_id, now_ms, tz)?;
    Ok(true)
}

/// Un-ticks the day `day_ms` falls on in `zone`, keeping the time logged,
/// and un-skips it if it was skipped.
/// Replaces `WorkspaceStore.clearContribution` and its Kotlin copy.
pub fn clear_contribution(
    transaction: &Transaction,
    daily_id: &str,
    day_ms: i64,
    zone: &str,
) -> Result<(), CoreError> {
    transaction.execute(
        "UPDATE daily_contributions SET completedAt = NULL, skippedAt = NULL, timesDone = 0
         WHERE dailyId = ?1 AND dayKey = ?2",
        params![daily_id, day_key(day_ms, zone)],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests;
