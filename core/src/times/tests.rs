use rusqlite::Connection;

use super::*;
use crate::journal::{journalled, undo};
use crate::schema::migrate;

const T: &str = "2024-01-01 00:00:00.000";
/// Wednesday 11 March 2026, 10:00 UTC.
const NOW: i64 = 1_773_223_200_000;
const DAY: i64 = 86_400_000;

fn workspace() -> Connection {
    let mut connection = Connection::open_in_memory().unwrap();
    connection
        .execute_batch("PRAGMA foreign_keys = ON")
        .unwrap();
    migrate(&mut connection).unwrap();
    connection
        .execute_batch(&format!(
            "INSERT INTO workspaces (id, name, createdAt, updatedAt) VALUES ('w', 'Mine', '{T}', '{T}');
             INSERT INTO task_lists (id, workspaceId, name, sortOrder, createdAt, updatedAt)
               VALUES ('l', 'w', 'Inbox', 0, '{T}', '{T}');
             INSERT INTO tasks (id, listId, title, sortOrder, createdAt, updatedAt)
               VALUES ('pushups', 'l', 'Push-ups', 0, '{T}', '{T}');"
        ))
        .unwrap();
    connection
}

fn set_times(connection: &mut Connection, times: Option<i64>) {
    journalled(connection, "Set Times", |tx| {
        set_times_target(tx, "pushups", times, NOW)
    })
    .unwrap();
}

fn complete(connection: &mut Connection, now: i64) {
    journalled(connection, "Complete", |tx| {
        crate::tasks::set_status(tx, "pushups", "completed", now, "UTC")
    })
    .unwrap();
}

fn state(connection: &Connection) -> (String, i64) {
    connection
        .query_row(
            "SELECT t.status, COALESCE(m.timesDone, 0) FROM tasks t
             LEFT JOIN task_metadata m ON m.taskId = t.id WHERE t.id = 'pushups'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap()
}

#[test]
fn a_task_done_three_times_counts_two_completions_and_completes_on_the_third() {
    let mut connection = workspace();
    set_times(&mut connection, Some(3));
    assert_eq!(times_target(&connection, "pushups").unwrap(), Some(3));
    complete(&mut connection, NOW);
    assert_eq!(state(&connection), ("open".into(), 1));
    complete(&mut connection, NOW);
    assert_eq!(state(&connection), ("open".into(), 2));
    complete(&mut connection, NOW);
    assert_eq!(state(&connection), ("completed".into(), 0));
}

#[test]
fn undo_takes_back_one_count() {
    let mut connection = workspace();
    set_times(&mut connection, Some(2));
    complete(&mut connection, NOW);
    assert_eq!(state(&connection), ("open".into(), 1));
    undo(&mut connection).unwrap();
    assert_eq!(state(&connection), ("open".into(), 0));
}

#[test]
fn once_and_none_complete_at_the_first_tick() {
    let mut connection = workspace();
    complete(&mut connection, NOW);
    assert_eq!(state(&connection).0, "completed");

    let mut connection = workspace();
    set_times(&mut connection, Some(1));
    assert_eq!(times_target(&connection, "pushups").unwrap(), None);
    complete(&mut connection, NOW);
    assert_eq!(state(&connection).0, "completed");
}

#[test]
fn lowering_the_target_below_the_count_leaves_it_one_short_and_clearing_resets() {
    let mut connection = workspace();
    set_times(&mut connection, Some(5));
    for _ in 0..3 {
        complete(&mut connection, NOW);
    }
    set_times(&mut connection, Some(2));
    assert_eq!(state(&connection), ("open".into(), 1));
    set_times(&mut connection, None);
    assert_eq!(state(&connection), ("open".into(), 0));
    set_times(&mut connection, Some(500));
    assert_eq!(
        times_target(&connection, "pushups").unwrap(),
        Some(MAXIMUM_TIMES)
    );
}

#[test]
fn a_daily_done_twice_a_day_completes_the_day_on_its_second_tick_and_starts_again_tomorrow() {
    let mut connection = workspace();
    set_times(&mut connection, Some(2));
    let daily = journalled(&mut connection, "Make Daily", |tx| {
        crate::dailies::make_daily(tx, "pushups", &[], None, None, NOW)
    })
    .unwrap();
    let tick = |connection: &mut Connection, now: i64| {
        journalled(connection, "Tick", |tx| {
            crate::dailies::log_contribution(tx, &daily, 0, true, now, "UTC")
        })
        .unwrap();
    };
    let day = |connection: &Connection, now: i64| -> (i64, bool) {
        connection
            .query_row(
                "SELECT timesDone, completedAt IS NOT NULL FROM daily_contributions
                 WHERE dailyId = ?1 AND dayKey = ?2",
                params![daily, crate::dailies::day_key(now, "UTC")],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap_or((0, false))
    };
    tick(&mut connection, NOW);
    assert_eq!(day(&connection, NOW), (1, false));
    tick(&mut connection, NOW + 60_000);
    assert_eq!(day(&connection, NOW), (2, true));
    // A third tick on a finished day changes nothing.
    tick(&mut connection, NOW + 120_000);
    assert_eq!(day(&connection, NOW), (2, true));
    tick(&mut connection, NOW + DAY);
    assert_eq!(day(&connection, NOW + DAY), (1, false));
    journalled(&mut connection, "Untick", |tx| {
        crate::dailies::clear_contribution(tx, &daily, NOW, "UTC")
    })
    .unwrap();
    assert_eq!(day(&connection, NOW), (0, false));
}

#[test]
fn the_metadata_row_carries_the_target_and_count() {
    let mut connection = workspace();
    set_times(&mut connection, Some(4));
    complete(&mut connection, NOW);
    let row = crate::rows::metadata(&connection, "pushups")
        .unwrap()
        .unwrap();
    assert_eq!((row.times_target, row.times_done), (Some(4), 1));
}
