use rusqlite::Connection;
use serde_json::json;

use super::*;
use crate::journal::{journalled, undo};
use crate::schema::migrate;

const T: &str = "2024-01-01 00:00:00.000";
const ZONE: &str = "UTC";

/// Milliseconds for a UTC time written like a trigger's.
fn at(text: &str) -> i64 {
    local_ms(parse_local(text).unwrap(), ZONE)
}

fn workspace() -> Connection {
    let mut connection = Connection::open_in_memory().unwrap();
    connection
        .execute_batch("PRAGMA foreign_keys = ON")
        .unwrap();
    migrate(&mut connection).unwrap();
    connection
        .execute_batch(&format!(
            "INSERT INTO workspaces (id, name, createdAt, updatedAt) VALUES ('w', 'Mine', '{T}', '{T}');
             INSERT INTO list_folders (id, workspaceId, name, sortOrder, createdAt, updatedAt)
               VALUES ('cs', 'w', 'Computer Science', 0, '{T}', '{T}');
             INSERT INTO task_lists (id, workspaceId, name, sortOrder, createdAt, updatedAt)
               VALUES ('l', 'w', 'Writing', 0, '{T}', '{T}');
             INSERT INTO task_lists (id, workspaceId, folderId, name, sortOrder, createdAt, updatedAt)
               VALUES ('comp', 'w', 'cs', 'COMP0017', 1, '{T}', '{T}');
             INSERT INTO tasks (id, listId, title, sortOrder, estimateSeconds, createdAt, updatedAt) VALUES
               ('musical', 'l', 'The Musical', 0, NULL, '{T}', '{T}'),
               ('ustm', 'l', 'Write USTM for 10 minutes', 1, 600, '{T}', '{T}'),
               ('cw', 'comp', 'Coursework 1', 0, NULL, '{T}', '{T}'),
               ('cw2', 'comp', 'Coursework 2', 1, NULL, '{T}', '{T}');
             UPDATE tasks SET parentTaskId = 'musical' WHERE id = 'ustm';
             INSERT INTO dailies (id, taskId, sortOrder, sourceTaskId, createdAt, updatedAt)
               VALUES ('d-ustm', 'ustm', 0, 'musical', '{T}', '{T}');"
        ))
        .unwrap();
    connection
}

fn make(connection: &mut Connection, definition: serde_json::Value) -> Automation {
    journalled(connection, "New Automation", |tx| {
        create(tx, "w", &definition, at("2026-12-01T00:00"))
    })
    .unwrap()
}

fn ustm_to_45(when: &str) -> serde_json::Value {
    json!({
        "name": "USTM to 45 minutes",
        "when": { "at": when },
        "then": [{ "daily_set": { "daily": "d-ustm", "title": "Write USTM for 45 minutes", "estimate_minutes": 45 } }]
    })
}

fn task(connection: &Connection, id: &str) -> (String, Option<i64>) {
    connection
        .query_row(
            "SELECT title, estimateSeconds FROM tasks WHERE id = ?1",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap()
}

#[test]
fn a_one_off_fires_once_its_time_comes_as_its_own_undo_step() {
    let mut connection = workspace();
    let automation = make(&mut connection, ustm_to_45("2026-12-16T00:00"));
    assert_eq!(automation.mode, "once", "a single time fires once");

    assert!(!reconcile(&mut connection, ZONE, at("2026-12-15T23:59")).unwrap());
    assert_eq!(
        task(&connection, "ustm"),
        ("Write USTM for 10 minutes".into(), Some(600))
    );

    assert!(reconcile(&mut connection, ZONE, at("2026-12-16T08:00")).unwrap());
    assert_eq!(
        task(&connection, "ustm"),
        ("Write USTM for 45 minutes".into(), Some(2700))
    );
    assert!(
        !reconcile(&mut connection, ZONE, at("2026-12-17T08:00")).unwrap(),
        "once"
    );

    let listed =
        list(&connection, Some("w")).unwrap()[0].to_json(&connection, ZONE, at("2026-12-17T08:00"));
    assert_eq!(listed["done"], json!(true));
    assert_eq!(listed["next_at"], json!(null));

    assert_eq!(
        undo(&mut connection).unwrap().as_deref(),
        Some("Automation: USTM to 45 minutes")
    );
    assert_eq!(task(&connection, "ustm").0, "Write USTM for 10 minutes");
    assert!(
        !reconcile(&mut connection, ZONE, at("2026-12-17T09:00")).unwrap(),
        "undoing a firing does not fire it again"
    );
}

#[test]
fn a_one_off_missed_by_more_than_a_week_waits_to_be_turned_on() {
    let mut connection = workspace();
    let automation = make(&mut connection, ustm_to_45("2026-12-01T00:00"));
    assert!(reconcile(&mut connection, ZONE, at("2026-12-09T00:01")).unwrap());
    let stored = get(&connection, &automation.id).unwrap();
    assert!(!stored.enabled);
    assert_eq!(
        stored.disabled_reason.as_deref(),
        Some("Missed on 2026-12-01. Turn it on to run it now.")
    );
    assert_eq!(task(&connection, "ustm").0, "Write USTM for 10 minutes");

    journalled(&mut connection, "Edit Automation", |tx| {
        update(
            tx,
            &automation.id,
            &json!({ "enabled": true }),
            at("2026-12-09T00:02"),
        )
    })
    .unwrap();
    assert!(reconcile(&mut connection, ZONE, at("2026-12-09T00:03")).unwrap());
    assert_eq!(task(&connection, "ustm").0, "Write USTM for 45 minutes");
}

#[test]
fn a_repeating_time_makes_a_task_each_turn_catching_up_a_week_at_most() {
    let mut connection = workspace();
    let automation = make(
        &mut connection,
        json!({
            "name": "Weekly review",
            "when": { "at": "2026-10-05T09:00", "every_days": 7 },
            "then": [{ "task_create": { "title": "Weekly review", "list": "l", "column": "today" } }]
        }),
    );
    assert_eq!(automation.mode, "every");
    // Two months later: only the turn in the last week fires.
    assert!(reconcile(&mut connection, ZONE, at("2026-12-07T10:00")).unwrap());
    let made: Vec<String> = connection
        .prepare("SELECT id FROM tasks WHERE title = 'Weekly review'")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(made.len(), 1);
    assert_eq!(
        made[0],
        derived_id(&format!(
            "takt.automation-task:{}:0",
            firing_id(&automation.id, "2026-12-07T09:00")
        ))
    );
    assert!(!reconcile(&mut connection, ZONE, at("2026-12-07T11:00")).unwrap());
    let listed = get(&connection, &automation.id).unwrap().to_json(
        &connection,
        ZONE,
        at("2026-12-07T11:00"),
    );
    assert_eq!(listed["next_at"], json!("2026-12-14T09:00"));
    assert!(reconcile(&mut connection, ZONE, at("2026-12-14T09:00")).unwrap());
}

#[test]
fn finishing_a_task_fires_its_automation_in_the_same_undo_step() {
    let mut connection = workspace();
    make(
        &mut connection,
        json!({
            "name": "Review coursework",
            "when": { "task_completed": { "in_folder": "cs" } },
            "then": [{ "task_create": { "title": "Review: {task.title}", "list": "{task.list}", "start_in_days": 3 } }]
        }),
    );
    let now = at("2026-12-07T12:00");
    journalled(&mut connection, "Complete Task", |tx| {
        crate::tasks::set_status(tx, "cw", "completed", now, ZONE)
    })
    .unwrap();
    let (list, start): (String, String) = connection
        .query_row(
            "SELECT t.listId, m.startAt FROM tasks t JOIN task_metadata m ON m.taskId = t.id
             WHERE t.title = 'Review: Coursework 1'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(list, "comp");
    assert_eq!(
        parse_stored(&start).unwrap().timestamp_millis(),
        at("2026-12-10T00:00")
    );

    assert_eq!(
        undo(&mut connection).unwrap().as_deref(),
        Some("Complete Task")
    );
    let left: i64 = connection
        .query_row(
            "SELECT COUNT(*) FROM tasks WHERE title LIKE 'Review:%'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(
        left, 0,
        "one undo takes back the completion and what it set off"
    );

    // A task outside the folder sets nothing off.
    journalled(&mut connection, "Complete Task", |tx| {
        crate::tasks::set_status(tx, "musical", "completed", now, ZONE)
    })
    .unwrap();
    let left: i64 = connection
        .query_row(
            "SELECT COUNT(*) FROM tasks WHERE title LIKE 'Review:%'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(left, 0);
}

#[test]
fn a_chain_stops_past_its_limit_and_turns_the_next_automation_off() {
    let mut connection = workspace();
    // Each completion in the list makes a task and completes it: a loop.
    let looping = make(
        &mut connection,
        json!({
            "name": "Loop",
            "when": { "task_completed": { "in_list": "comp" } },
            "then": [
                { "task_create": { "title": "Again", "list": "comp" } }
            ]
        }),
    );
    let chained = make(
        &mut connection,
        json!({
            "name": "Finish what it made",
            "when": { "task_completed": { "in_list": "comp" } },
            "then": [{ "task_update": { "task": "cw2", "status": "completed" } }]
        }),
    );
    let now = at("2026-12-07T12:00");
    journalled(&mut connection, "Complete Task", |tx| {
        crate::tasks::set_status(tx, "cw", "completed", now, ZONE)
    })
    .unwrap();
    // cw fires both; completing cw2 fires the loop again, then stops: cw2 is done.
    assert!(get(&connection, &looping.id).unwrap().enabled);
    assert!(get(&connection, &chained.id).unwrap().enabled);
    let status: String = connection
        .query_row("SELECT status FROM tasks WHERE id = 'cw2'", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(status, "completed");

    // A real cycle: an automation that reopens and completes its own trigger.
    let cycle = make(
        &mut connection,
        json!({
            "name": "Cycle",
            "when": { "task_completed": { "task": "musical" } },
            "then": [
                { "task_update": { "task": "musical", "status": "open" } },
                { "task_update": { "task": "musical", "status": "completed" } }
            ]
        }),
    );
    journalled(&mut connection, "Complete Task", |tx| {
        crate::tasks::set_status(tx, "musical", "completed", at("2026-12-07T13:00"), ZONE)
    })
    .unwrap();
    let stored = get(&connection, &cycle.id).unwrap();
    assert!(!stored.enabled, "the chain was stopped");
    assert!(stored.disabled_reason.unwrap().contains("chain"));
}

#[test]
fn an_automation_whose_target_has_gone_turns_itself_off() {
    let mut connection = workspace();
    let automation = make(&mut connection, ustm_to_45("2026-12-16T00:00"));
    connection
        .execute("DELETE FROM dailies WHERE id = 'd-ustm'", [])
        .unwrap();
    assert!(reconcile(&mut connection, ZONE, at("2026-12-16T01:00")).unwrap());
    let stored = get(&connection, &automation.id).unwrap();
    assert!(!stored.enabled);
    assert_eq!(
        stored.disabled_reason.as_deref(),
        Some("Turned off: No daily with id d-ustm.")
    );
    assert!(!reconcile(&mut connection, ZONE, at("2026-12-16T02:00")).unwrap());
}

#[test]
fn definitions_are_checked_before_they_are_saved() {
    let mut connection = workspace();
    let refuse = |connection: &mut Connection, definition: serde_json::Value| {
        journalled(connection, "New Automation", |tx| {
            create(tx, "w", &definition, 0)
        })
        .unwrap_err()
        .to_string()
    };
    assert!(
        refuse(
            &mut connection,
            json!({ "when": { "at": "2026-12-16" }, "then": [] })
        )
        .contains("name")
    );
    assert!(refuse(&mut connection, ustm_to_45("next tuesday")).contains("local date"));
    assert_eq!(
        refuse(
            &mut connection,
            json!({ "name": "x", "when": { "at": "2026-12-16" },
                    "then": [{ "daily_set": { "daily": "nope", "title": "y" } }] })
        ),
        "No daily with id nope."
    );
    assert!(
        refuse(
            &mut connection,
            json!({ "name": "x", "when": { "at": "2026-12-16" },
                "then": [{ "task_create": { "title": "{task.title}", "list": "l" } }] })
        )
        .contains("completed task")
    );
    assert!(
        refuse(
            &mut connection,
            json!({ "name": "x", "mode": "every", "when": { "at": "2026-12-16" },
                "then": [{ "task_create": { "title": "y", "list": "l" } }] })
        )
        .contains("every_days")
    );
    assert!(
        refuse(
            &mut connection,
            json!({ "name": "x", "when": { "at": "2026-12-16" }, "then": [{ "launch": {} }] })
        )
        .contains("not an action")
    );
}

#[test]
fn the_firing_id_is_the_same_on_every_device() {
    assert_eq!(
        firing_id("A", "2026-12-16T00:00"),
        firing_id("A", "2026-12-16T00:00")
    );
    assert_ne!(
        firing_id("A", "2026-12-16T00:00"),
        firing_id("B", "2026-12-16T00:00")
    );
    let id = firing_id("A", "k");
    assert_eq!(id.len(), 36);
    assert_eq!(&id[14..15], "5");
}
