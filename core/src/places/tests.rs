use rusqlite::Connection;

use super::*;
use crate::schema::{migrate, migrate_through};
use crate::sync::{IncomingRow, apply_remote_rows, pending_changes};

const T: &str = "2024-01-01 00:00:00.000";
const HOME: Spot = Spot {
    latitude: 53.8008,
    longitude: -1.5491,
};

fn filled(connection: &Connection) {
    connection
        .execute_batch(&format!(
            "PRAGMA foreign_keys = ON;
             INSERT INTO workspaces (id, name, createdAt, updatedAt) VALUES ('w', 'Mine', '{T}', '{T}');
             INSERT INTO task_lists (id, workspaceId, name, sortOrder, createdAt, updatedAt, systemRole)
               VALUES ('inbox', 'w', 'Inbox', 0, '{T}', '{T}', 'inbox');
             INSERT INTO tasks (id, listId, title, sortOrder, createdAt, updatedAt)
               VALUES ('a', 'inbox', 'Plasters', 0, '{T}', '{T}'),
                      ('b', 'inbox', 'Post parcel', 1, '{T}', '{T}');"
        ))
        .unwrap();
}

fn workspace() -> Connection {
    let mut connection = Connection::open_in_memory().unwrap();
    migrate(&mut connection).unwrap();
    filled(&connection);
    connection
}

fn titles(connection: &Connection) -> Vec<(String, usize)> {
    open_tasks(connection, &places(connection).unwrap())
        .unwrap()
        .into_iter()
        .map(|(task, ids)| (task.title, ids.len()))
        .collect()
}

#[test]
fn a_task_is_tied_to_a_spot_and_to_any_branch() {
    let mut connection = workspace();
    let tx = connection.transaction().unwrap();
    let home = add_place(&tx, " Home ", Some(HOME), 1).unwrap().unwrap();
    let boots = add_place(&tx, "Boots", None, 1).unwrap().unwrap();
    assert_eq!(
        add_place(&tx, "boots", None, 2).unwrap(),
        Some(boots.clone())
    );
    assert_eq!(add_place(&tx, "  ", None, 2).unwrap(), None);
    set_task_place(&tx, "a", &boots, true, 3).unwrap();
    set_task_place(&tx, "a", &home, true, 3).unwrap();
    set_task_place(&tx, "b", &home, true, 3).unwrap();

    let read = places(&tx).unwrap();
    assert_eq!(
        read.all
            .iter()
            .map(|p| (p.name.as_str(), p.spot))
            .collect::<Vec<_>>(),
        [("Boots", None), ("Home", Some(HOME))]
    );
    assert_eq!(
        titles(&tx),
        [("Plasters".to_string(), 2), ("Post parcel".to_string(), 1)]
    );

    set_task_place(&tx, "a", &home, false, 4).unwrap();
    assert_eq!(titles(&tx)[0], ("Plasters".to_string(), 1));
    delete_place(&tx, &home, 5).unwrap();
    assert_eq!(titles(&tx), [("Plasters".to_string(), 1)]);
    // Added again, any Boots has no memory of a delete it never had, and a
    // deleted place's ties do not come back with it.
    delete_place(&tx, &boots, 6).unwrap();
    add_place(&tx, "Boots", None, 7).unwrap();
    assert!(titles(&tx).is_empty());
}

#[test]
fn only_open_tasks_show_and_a_repeating_task_keeps_its_places() {
    let mut connection = workspace();
    let tx = connection.transaction().unwrap();
    let boots = add_place(&tx, "Boots", None, 1).unwrap().unwrap();
    set_task_place(&tx, "a", &boots, true, 1).unwrap();
    // The next turn of `a`, as closing it writes one.
    tx.execute_batch(&format!(
        "UPDATE tasks SET status = 'completed' WHERE id = 'a';
         INSERT INTO tasks (id, listId, title, sortOrder, createdAt, updatedAt)
           VALUES ('a2', 'inbox', 'Plasters again', 2, '{T}', '{T}');
         INSERT INTO task_metadata (taskId, seriesTaskId, updatedAt) VALUES ('a2', 'a', '{T}');"
    ))
    .unwrap();
    assert_eq!(titles(&tx), [("Plasters again".to_string(), 1)]);
    // Untying the later turn unties the series.
    set_task_place(&tx, "a2", &boots, false, 2).unwrap();
    assert!(titles(&tx).is_empty());
}

/// Places reach a client that has never heard of them and are still there
/// once it is updated: v37 is the oldest
/// schema this code can pull into, and has synced preferences since v18.
#[test]
fn a_client_from_before_places_keeps_them_for_its_update() {
    let mut sender = workspace();
    sender
        .execute_batch("UPDATE sync_control SET recording = 1 WHERE id = 0")
        .unwrap();
    let tx = sender.transaction().unwrap();
    let boots = add_place(&tx, "Boots", None, 1).unwrap().unwrap();
    set_task_place(&tx, "a", &boots, true, 1).unwrap();
    tx.commit().unwrap();
    let sent = pending_changes(&sender, 100).unwrap().changes;
    assert_eq!(sent.len(), 2);
    let incoming: Vec<IncomingRow> = sent
        .iter()
        .map(|change| IncomingRow {
            table: change.table.clone(),
            id: change.row_id.clone(),
            deleted: false,
            values: change.values.clone(),
            hlc: Some("h1".into()),
        })
        .collect();

    let mut old = Connection::open_in_memory().unwrap();
    migrate_through(&mut old, Some("v37_shared_lists")).unwrap();
    filled(&old);
    let tx = old.transaction().unwrap();
    assert!(apply_remote_rows(&tx, &incoming, 7, Some("h1"), 2_000).unwrap());
    tx.commit().unwrap();
    migrate(&mut old).unwrap();
    assert_eq!(titles(&old), [("Plasters".to_string(), 1)]);
}

#[test]
fn a_row_that_cannot_be_read_is_left_alone() {
    let mut connection = workspace();
    let tx = connection.transaction().unwrap();
    for (id, value) in [
        ("x", "not json"),
        ("y", r#"{"name":""}"#),
        ("z", r#"{"name":"Far","latitude":200,"longitude":0}"#),
        (
            "ok",
            r#"{"name":"Later","latitude":1,"longitude":2,"radius":50}"#,
        ),
    ] {
        set_preference(&tx, &format!("places.place.{id}"), Some(value), 1).unwrap();
    }
    set_preference(&tx, "places.link.a.gone", Some("1"), 1).unwrap();
    let read = places(&tx).unwrap();
    assert_eq!(read.all.len(), 1);
    assert_eq!(read.all[0].name, "Later");
    assert!(read.links.is_empty());
}

#[test]
fn coordinates_are_read_from_numbers_and_map_links() {
    let at = |text: &str| read_spot(text).map(|(n, s)| (n, s.latitude, s.longitude));
    let named = |name: &str, a, b| Some((name.to_string(), a, b));
    assert_eq!(at("Home 53.8008, -1.5491"), named("Home", 53.8008, -1.5491));
    assert_eq!(at("53.8,-1.5 Home"), named("Home", 53.8, -1.5));
    assert_eq!(
        at("Mum https://www.google.com/maps/place/X/@51.1,-0.1,17z/data=!3m1!3d51.2!4d-0.2"),
        named("Mum", 51.2, -0.2)
    );
    assert_eq!(
        at("https://www.google.com/maps?q=51.5%2C-0.12"),
        named("", 51.5, -0.12)
    );
    assert_eq!(
        at("Gym: https://maps.apple.com/?ll=51.5,-0.12&q=Gym"),
        named("Gym", 51.5, -0.12)
    );
    assert_eq!(
        at("https://www.openstreetmap.org/?mlat=51.5&mlon=-0.12#map=15/50.0/0.0"),
        named("", 51.5, -0.12)
    );
    assert_eq!(
        at("https://www.openstreetmap.org/#map=15/51.5/-0.12"),
        named("", 51.5, -0.12)
    );
    assert_eq!(at("geo:51.5,-0.12"), named("", 51.5, -0.12));
    for nothing in [
        "Boots",
        "12, 14 High Street",
        "Home 95.5, 0.1",
        "https://maps.app.goo.gl/abc",
        "",
    ] {
        assert_eq!(at(nothing), None, "{nothing}");
    }
}
