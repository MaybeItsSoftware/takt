use rusqlite::{Connection, OptionalExtension};

use super::*;
use crate::journal::{journalled, undo, undoable_label};
use crate::schema::migrate;

const T: &str = "2024-01-01 00:00:00.000";
const NOW: i64 = 1_718_452_800_000;

fn workspace() -> Connection {
    let mut connection = Connection::open_in_memory().unwrap();
    connection
        .execute_batch("PRAGMA foreign_keys = ON")
        .unwrap();
    migrate(&mut connection).unwrap();
    connection
        .execute_batch(&format!(
            "INSERT INTO workspaces (id, name, createdAt, updatedAt) VALUES ('w', 'Mine', '{T}', '{T}');
             INSERT INTO task_lists (id, workspaceId, folderId, name, sortOrder, isArchived, systemRole, createdAt, updatedAt) VALUES
               ('app', 'w', NULL, 'App', 0, 0, NULL, '{T}', '{T}'),
               ('home', 'w', NULL, 'Home', 1, 0, NULL, '{T}', '{T}');
             INSERT INTO tasks (id, listId, parentTaskId, title, notes, status, sortOrder, itemKind, createdAt, updatedAt) VALUES
               ('a', 'app', NULL, 'A', '', 'open', 0, 'task', '{T}', '{T}'),
               ('b', 'app', NULL, 'B', '', 'open', 1, 'task', '{T}', '{T}'),
               ('c', 'app', NULL, 'C', '', 'open', 2, 'task', '{T}', '{T}'),
               ('other', 'home', NULL, 'Other', '', 'open', 0, 'task', '{T}', '{T}');
             INSERT INTO task_metadata (taskId, priority, tagsJSON, externalLinksJSON, kanbanColumn, updatedAt) VALUES
               ('a', NULL, '[]', '[]', 'this-week', '{T}'),
               ('b', NULL, '[]', '[]', 'in-progress', '{T}'),
               ('other', NULL, '[]', '[]', 'this-week', '{T}');"
        ))
        .unwrap();
    connection
}

fn filed(connection: &Connection, task: &str) -> Option<String> {
    connection
        .query_row(
            "SELECT kanbanColumn FROM task_metadata WHERE taskId = ?1",
            [task],
            |row| row.get(0),
        )
        .optional()
        .unwrap()
        .flatten()
}

fn ids(connection: &Connection, key: &str) -> Vec<String> {
    layout(connection, key)
        .unwrap()
        .0
        .into_iter()
        .map(|c| c.id)
        .collect()
}

fn apply(connection: &mut Connection, key: &str, id: &str) -> Result<u32, CoreError> {
    journalled(connection, "Apply Template", |tx| {
        apply_board_template(tx, key, id, NOW)
    })
}

#[test]
fn the_build_queue_template_keeps_the_ids_automations_use() {
    let template = &board_templates(&workspace()).unwrap()[0];
    let columns: Vec<_> = template
        .columns
        .iter()
        .map(|c| (c.id.as_str(), c.title.as_str()))
        .collect();
    assert_eq!(
        columns,
        [
            ("backlog", "To do"),
            ("in-progress", "Building"),
            ("waiting-on", "Test me"),
            ("blocked", "Blocked"),
        ]
    );
    assert!(template.built_in);
}

#[test]
fn applying_moves_cards_from_removed_columns_to_the_first_and_undoes_in_one_step() {
    let mut connection = workspace();
    let before = ids(&connection, "app/root");
    let moved = apply(&mut connection, "app/root", BUILD_QUEUE_TEMPLATE_ID).unwrap();

    assert_eq!(moved, 1);
    assert_eq!(filed(&connection, "a").as_deref(), Some("backlog"));
    assert_eq!(filed(&connection, "b").as_deref(), Some("in-progress"));
    assert_eq!(filed(&connection, "c"), None);
    assert_eq!(filed(&connection, "other").as_deref(), Some("this-week"));
    assert_eq!(
        ids(&connection, "app/root"),
        ["backlog", "in-progress", "waiting-on", "blocked"]
    );

    assert_eq!(
        undoable_label(&connection).unwrap().as_deref(),
        Some("Apply Template")
    );
    undo(&mut connection).unwrap();
    assert_eq!(filed(&connection, "a").as_deref(), Some("this-week"));
    assert_eq!(ids(&connection, "app/root"), before);
    assert_eq!(undoable_label(&connection).unwrap(), None);
}

#[test]
fn a_saved_board_can_be_applied_to_another_list_and_deleted() {
    let mut connection = workspace();
    apply(&mut connection, "app/root", BUILD_QUEUE_TEMPLATE_ID).unwrap();
    let save = |connection: &mut Connection, name: &str| {
        let tx = connection.transaction().unwrap();
        let id = save_board_template(&tx, "app/root", name, NOW);
        tx.commit().unwrap();
        id
    };
    let id = save(&mut connection, " Mine ").unwrap();
    assert_eq!(save(&mut connection, "mine").unwrap(), id);
    assert!(save(&mut connection, "build QUEUE").is_err());
    assert!(save(&mut connection, "  ").is_err());
    assert_eq!(board_templates(&connection).unwrap().len(), 2);

    assert_eq!(apply(&mut connection, "home/root", &id).unwrap(), 1);
    assert_eq!(filed(&connection, "other").as_deref(), Some("backlog"));

    let tx = connection.transaction().unwrap();
    assert!(delete_board_template(&tx, BUILD_QUEUE_TEMPLATE_ID, NOW).is_err());
    delete_board_template(&tx, &id, NOW).unwrap();
    tx.commit().unwrap();
    assert_eq!(board_templates(&connection).unwrap().len(), 1);
    assert!(apply(&mut connection, "home/root", &id).is_err());
}

#[test]
fn a_template_goes_on_a_list_board_only() {
    let mut connection = workspace();
    assert!(apply(&mut connection, "everything", BUILD_QUEUE_TEMPLATE_ID).is_err());
    assert!(apply(&mut connection, "default", BUILD_QUEUE_TEMPLATE_ID).is_err());
}

#[test]
fn today_and_waiting_cards_stay_planned_and_waiting() {
    let mut connection = workspace();
    connection
        .execute_batch(
            "UPDATE task_metadata SET kanbanColumn = 'today' WHERE taskId = 'a';
             UPDATE task_metadata SET kanbanColumn = 'waiting-on' WHERE taskId = 'b';",
        )
        .unwrap();

    // Build queue has no Today.
    let moved = apply(&mut connection, "app/root", BUILD_QUEUE_TEMPLATE_ID).unwrap();

    assert_eq!(moved, 0);
    assert_eq!(filed(&connection, "a").as_deref(), Some("today"));
    assert_eq!(filed(&connection, "b").as_deref(), Some("waiting-on"));
}
