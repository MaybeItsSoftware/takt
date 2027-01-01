//! Google Calendar and Checkvist, with made-up answers from both.

mod common;

use common::pair;
use serde_json::{Value, json};

const HOUR: i64 = 3_600_000;

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

fn instant(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .unwrap()
        .to_rfc3339()
}

#[test]
fn a_timed_task_becomes_an_event_and_follows_it() {
    let (_, mut one, _) = pair();
    assert_eq!(one.call("calendar.begin", Value::Null), Value::Null);
    one.call(
        "calendar.save",
        json!({ "calendarId": "me", "importEvents": false, "agendaCalendarIds": ["me", "work"],
            "taskEvents": true }),
    );
    let settings = one.call("view.calendarSettings", Value::Null);
    assert_eq!(settings["calendarId"], "me");
    assert_eq!(settings["agendaCalendarIds"], json!(["me", "work"]));

    let at = (now() / 1000) * 1000 + 3 * HOUR;
    let id = one.call(
        "task.create",
        json!({ "text": "Ring Sam", "startAtMs": at }),
    );
    let pass = one.call("calendar.begin", Value::Null);
    assert_eq!(pass["syncToken"], Value::Null);
    let ask = one.call(
        "calendar.request",
        json!({ "read": "changes", "calendarId": "me", "token": "t" }),
    );
    assert!(
        ask["url"]
            .as_str()
            .unwrap()
            .contains("/calendars/me/events")
    );
    assert_eq!(ask["headers"]["Authorization"], "Bearer t");
    let reconcile =
        |pages: Value| json!({ "calendarId": "me", "pages": pages, "full": true, "token": "t" });
    let merged = one.call("calendar.reconcile", reconcile(json!([r#"{"items":[]}"#])));
    let push = merged["pushes"][0].clone();
    assert_eq!(push["kind"], "create");
    assert_eq!(push["taskId"], id);
    let mut answer = push.clone();
    answer["status"] = json!(200);
    answer["body"] = json!(json!({ "id": push["eventId"], "updated": instant(now()) }).to_string());
    assert_eq!(one.call("calendar.pushed", answer)["outcome"], "done");
    // Nothing more to say until one of them changes.
    let event = |title: &str, start: i64| {
        json!({ "items": [{
            "id": push["eventId"], "status": "confirmed", "summary": title,
            "start": { "dateTime": instant(start) },
            "end": { "dateTime": instant(start + HOUR / 2) },
            "updated": instant(now() + 1000),
            "extendedProperties": { "private": { "taktTaskId": id } },
        }], "nextSyncToken": "next" })
        .to_string()
    };
    let same = one.call(
        "calendar.reconcile",
        reconcile(json!([event("Ring Sam", at)])),
    );
    assert_eq!(same["pushes"], json!([]));
    // Moved and renamed in Google.
    let moved = one.call(
        "calendar.reconcile",
        reconcile(json!([event("Ring Sam back", at + HOUR)])),
    );
    assert_eq!(moved["updated"], 1);
    let task = one.call("view.task", json!({ "id": id }));
    assert_eq!(task["title"], "Ring Sam back");
    assert_eq!(task["startAtMs"], at + HOUR);
    // A refused write is said, and left for the next pass.
    let mut refused = push.clone();
    refused["status"] = json!(401);
    refused["body"] = json!("{}");
    assert_eq!(
        one.call("calendar.pushed", refused)["outcome"],
        "unauthorized"
    );

    // The day has the events that aren't tasks.
    let others = json!({ "items": [
        { "id": "a", "status": "confirmed", "summary": "Standup",
          "start": { "dateTime": instant(at) }, "end": { "dateTime": instant(at + HOUR) } },
        { "id": "b", "status": "confirmed", "summary": "Bank holiday",
          "start": { "date": "2027-01-01" }, "end": { "date": "2027-01-02" } },
    ] })
    .to_string();
    let day = one.call(
        "calendar.agenda",
        json!({ "fromMs": at - HOUR, "toMs": at + 9 * HOUR, "pages": [
            { "calendarId": "work", "body": others },
            { "calendarId": "me", "body": event("Ring Sam back", at + HOUR) },
        ] }),
    );
    let titles: Vec<&str> = day
        .as_array()
        .unwrap()
        .iter()
        .map(|one| one["title"].as_str().unwrap())
        .collect();
    assert_eq!(titles, ["Bank holiday", "Standup"]);
}

#[test]
fn checkvist_lists_come_in_once() {
    let (_, mut one, _) = pair();
    let ask = one.call(
        "checkvist.request",
        json!({ "read": "lists", "token": "a b" }),
    );
    assert!(
        ask["url"].as_str().unwrap().ends_with("token=a%20b"),
        "{ask}"
    );
    assert!(ask["headers"].get("X-Client-Token").is_none());
    let lists = one.call(
        "checkvist.lists",
        json!({ "body": r#"[{"id":7,"name":"House"},{"id":8,"name":"Old","archived":true}]"# }),
    );
    assert_eq!(lists, json!([{ "id": "7", "name": "House" }]));
    let body = r#"[{"id":1,"parent_id":0,"content":"Paint","status":0,"position":1},
        {"id":2,"parent_id":1,"content":"Buy brushes","status":1,"position":1}]"#;
    let list = json!({ "id": "7", "name": "House", "body": body });
    let first = one.call("checkvist.import", list.clone());
    assert_eq!(first["added"], 2);
    let again = one.call("checkvist.import", list);
    assert_eq!(again["added"], 0);
    assert_eq!(again["listId"], first["listId"]);
    assert_eq!(
        one.titles(first["listId"].as_str().unwrap()),
        ["Paint", "Buy brushes"]
    );
    assert!(
        one.try_call("checkvist.token", json!({ "body": "{}" }))
            .is_err()
    );
}
