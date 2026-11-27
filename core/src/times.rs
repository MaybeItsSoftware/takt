//! A task done several times over: "×3" (v42).
//!
//! `task_metadata.timesTarget` is how many times the task is done before it
//! counts as done; none, or 1, is once. A plain task counts its completions
//! in `task_metadata.timesDone`: each one short of the target is counted
//! instead of completing it, and the one that reaches the target completes
//! it and puts the count back to none, so a reopened or recurring task
//! starts again. A daily counts per day instead, in the day's contribution
//! (`dailies::log_contribution`).

use rusqlite::{Connection, OptionalExtension, Transaction, params};

use crate::CoreError;
use crate::time::stored;

/// The most times a task can be asked for.
pub const MAXIMUM_TIMES: i64 = 99;

/// How many times `task_id` is done before it is done, when that is more
/// than once.
pub fn times_target(connection: &Connection, task_id: &str) -> Result<Option<i64>, CoreError> {
    let target: Option<Option<i64>> = connection
        .query_row(
            "SELECT timesTarget FROM task_metadata WHERE taskId = ?1",
            [task_id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(target.flatten().filter(|times| *times > 1))
}

/// Sets how many times `task_id` is done before it is done; none, or 1, is
/// once. Clamped to [`MAXIMUM_TIMES`]. Changing it keeps the count so far,
/// unless the new target is already met, which leaves it one short.
pub fn set_times_target(
    transaction: &Transaction,
    task_id: &str,
    times: Option<i64>,
    now_ms: i64,
) -> Result<(), CoreError> {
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
    let target = times
        .filter(|times| *times > 1)
        .map(|times| times.min(MAXIMUM_TIMES));
    let now = stored(now_ms);
    let updated = transaction.execute(
        "UPDATE task_metadata
         SET timesTarget = ?1,
             timesDone = CASE WHEN ?1 IS NULL THEN 0 ELSE MIN(timesDone, ?1 - 1) END,
             updatedAt = ?2
         WHERE taskId = ?3 AND timesTarget IS NOT ?1",
        params![target, now, task_id],
    )?;
    if updated == 0 && target.is_some() {
        transaction.execute(
            "INSERT OR IGNORE INTO task_metadata (taskId, timesTarget, updatedAt) VALUES (?1, ?2, ?3)",
            params![task_id, target, now],
        )?;
    }
    Ok(())
}

/// Counts a completion of `task_id` instead of completing it, while it is
/// short of its target, and says whether it did. The completion that reaches
/// the target is not counted: the count goes back to none and the caller
/// completes the task.
pub(crate) fn count_instead_of_completing(
    transaction: &Transaction,
    task_id: &str,
    now_ms: i64,
) -> Result<bool, CoreError> {
    let Some(target) = times_target(transaction, task_id)? else {
        return Ok(false);
    };
    let done: i64 = transaction.query_row(
        "SELECT timesDone FROM task_metadata WHERE taskId = ?1",
        [task_id],
        |row| row.get(0),
    )?;
    let now = stored(now_ms);
    if done + 1 < target {
        transaction.execute(
            "UPDATE task_metadata SET timesDone = ?1, updatedAt = ?2 WHERE taskId = ?3",
            params![done + 1, now, task_id],
        )?;
        return Ok(true);
    }
    if done != 0 {
        transaction.execute(
            "UPDATE task_metadata SET timesDone = 0, updatedAt = ?1 WHERE taskId = ?2",
            params![now, task_id],
        )?;
    }
    Ok(false)
}

#[cfg(test)]
mod tests;
