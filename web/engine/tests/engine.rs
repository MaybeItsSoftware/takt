//! The engine as the browser drives it, against a stand-in for the sync
//! server that merges with the server's own rule (`takt-sync-rules`).

use serde_json::{Value, json};
use std::collections::BTreeMap;
use takt_sync_rules::merge::{self, Change, Op, Outcome, StoredRow};
use takt_sync_rules::wire::{PushRequest, WireOp};
use takt_web_engine::Engine;

const ZONE: &str = "Europe/London";

#[derive(Default)]
struct Server {
    rows: BTreeMap<(String, String), (i64, StoredRow)>,
    seq: i64,
}

impl Server {
    fn push(&mut self, body: &str) {
        let request: PushRequest = serde_json::from_str(body).unwrap();
        for change in request.changes {
            let key = (change.table.clone(), change.id.clone());
            let op = match change.op {
                WireOp::Delete => Op::Delete,
                WireOp::Upsert => Op::Upsert(change.values.unwrap_or_default()),
            };
            let change = Change {
                table: change.table,
                id: change.id,
                op,
                hlc: change.hlc,
            };
            let stored = self.rows.get(&key).map(|(_, row)| row);
            if let Outcome::Changed(row) = merge::merge(stored, &change, uuid::Uuid::nil()) {
                self.seq += 1;
                self.rows.insert(key, (self.seq, row));
            }
        }
    }

    fn changes(&self, since: i64) -> String {
        let mut rows: Vec<_> = self
            .rows
            .iter()
            .filter(|(_, (seq, _))| *seq > since)
            .collect();
        rows.sort_by_key(|(_, (seq, _))| *seq);
        let rows: Vec<Value> = rows
            .into_iter()
            .map(|((table, id), (_, row))| {
                json!({
                    "table": table, "id": id, "deleted": row.deleted, "values": row.data,
                    "hlc": merge::row_hlc(&row.col_hlc, row.deleted_hlc.as_deref()),
                })
            })
            .collect();
        json!({ "rows": rows, "cursor": self.seq, "hasMore": false, "spaces": [] }).to_string()
    }
}

struct Browser {
    engine: Engine,
    path: std::path::PathBuf,
}

impl Browser {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("takt-web-{}-{name}.sqlite", uuid::Uuid::new_v4()));
        let mut browser = Browser {
            engine: Engine::default(),
            path,
        };
        browser.open();
        let id = browser.call("sync.newDeviceId", Value::Null);
        browser.call(
            "sync.pair",
            json!({ "id": id, "serverUrl": "https://sync.test" }),
        );
        browser
    }

    fn open(&mut self) {
        self.engine = Engine::default();
        let path = self.path.to_string_lossy().to_string();
        self.call(
            "open",
            json!({ "path": path, "zone": ZONE, "deviceKind": "laptop" }),
        );
    }

    fn try_call(&mut self, method: &str, args: Value) -> Result<Value, String> {
        self.engine.call(method, args).map_err(|fail| fail.message)
    }

    fn call(&mut self, method: &str, args: Value) -> Value {
        self.try_call(method, args)
            .unwrap_or_else(|error| panic!("{method}: {error}"))
    }

    fn push(&mut self, server: &mut Server) {
        loop {
            let batch = self.call("sync.preparePush", Value::Null);
            if batch.is_null() {
                break;
            }
            server.push(batch["body"].as_str().unwrap());
            self.call("sync.finishPush", batch);
        }
    }

    fn pull(&mut self, server: &Server) {
        let since = self.call("sync.state", Value::Null)["cursor"]
            .as_i64()
            .unwrap();
        self.call("sync.beginPull", Value::Null);
        self.call("sync.addPage", json!({ "text": server.changes(since) }));
        self.call("sync.applyPull", Value::Null);
    }

    fn cycle(&mut self, server: &mut Server) {
        if self.call("sync.state", Value::Null)["needsSnapshot"] == json!(true) {
            self.call("sync.snapshot", Value::Null);
            self.pull(server);
            self.push(server);
        } else {
            self.push(server);
            self.pull(server);
        }
    }

    fn inbox(&mut self) -> String {
        let lists = self.call("view.sidebar", Value::Null)["lists"].clone();
        let inbox = lists
            .as_array()
            .unwrap()
            .iter()
            .find(|list| list["inbox"] == json!(true))
            .cloned()
            .expect("an inbox");
        inbox["id"].as_str().unwrap().to_string()
    }

    fn rows(&mut self, list: &str) -> Vec<Value> {
        self.call("view.scope", json!({ "kind": "list", "listId": list }))["rows"]
            .as_array()
            .unwrap()
            .clone()
    }

    fn titles(&mut self, list: &str) -> Vec<String> {
        self.rows(list)
            .iter()
            .map(|row| row["title"].as_str().unwrap().to_string())
            .collect()
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        for suffix in ["", "-wal", "-shm", "-journal"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", self.path.to_string_lossy()));
        }
    }
}

fn pair() -> (Server, Browser, Browser) {
    let mut server = Server::default();
    let mut one = Browser::new("one");
    one.cycle(&mut server);
    one.push(&mut server);
    let mut two = Browser::new("two");
    two.cycle(&mut server);
    (server, one, two)
}

#[test]
fn a_browser_makes_no_workspace_before_the_accounts_has_arrived() {
    let mut browser = Browser::new("early");
    assert!(browser.try_call("view.today", Value::Null).is_err());
    assert!(
        browser
            .try_call("task.add", json!({ "text": "Too soon" }))
            .is_err()
    );
}

#[test]
fn a_second_browser_joins_the_accounts_workspace_rather_than_adding_one() {
    let (server, mut one, mut two) = pair();
    assert_eq!(one.inbox(), two.inbox());
    let workspaces = server
        .rows
        .iter()
        .filter(|((table, _), (_, row))| table == "workspaces" && !row.deleted)
        .count();
    assert_eq!(workspaces, 1);
}

#[test]
fn edits_to_different_fields_of_one_task_both_survive() {
    let (mut server, mut one, mut two) = pair();
    let inbox = one.inbox();
    let id = one.call(
        "task.add",
        json!({ "text": "Write it up 45m #work !1", "listId": inbox }),
    );
    one.cycle(&mut server);
    two.cycle(&mut server);
    let row = two.rows(&inbox)[0].clone();
    assert_eq!(row["title"], "Write it up");
    assert_eq!(row["estimateSeconds"], 45 * 60);
    assert_eq!(row["tags"], json!(["work"]));
    assert_eq!(row["priority"], 1);

    // Both offline: one renames, the other writes notes.
    one.call(
        "task.edit",
        json!({ "id": id, "patch": { "title": "Write it all up" } }),
    );
    two.call(
        "task.edit",
        json!({ "id": id, "patch": { "notes": "Ask Sam first" } }),
    );
    one.cycle(&mut server);
    two.cycle(&mut server);
    one.cycle(&mut server);
    for browser in [&mut one, &mut two] {
        let task = browser.call("view.task", json!({ "id": id }));
        assert_eq!(task["title"], "Write it all up");
        assert_eq!(task["notes"], "Ask Sam first");
        assert_eq!(task["estimateSeconds"], 45 * 60, "untouched");
    }
}

#[test]
fn a_column_this_build_does_not_know_survives_its_edits() {
    let (mut server, mut one, _) = pair();
    let inbox = one.inbox();
    let id = one.call("task.add", json!({ "text": "Future", "listId": inbox }));
    one.cycle(&mut server);
    let key = ("tasks".to_string(), id.as_str().unwrap().to_string());
    let (_, row) = server.rows.get_mut(&key).unwrap();
    row.data.insert("fromTheFuture".into(), json!("kept"));
    one.call(
        "task.edit",
        json!({ "id": id, "patch": { "title": "Renamed" } }),
    );
    one.call("task.toggle", json!({ "id": id }));
    one.cycle(&mut server);
    let (_, row) = &server.rows[&key];
    assert_eq!(row.data["title"], "Renamed");
    assert_eq!(row.data["status"], "completed");
    assert_eq!(row.data["fromTheFuture"], "kept");
}

#[test]
fn an_edit_survives_closing_the_tab_before_it_was_sent() {
    let (mut server, mut one, mut two) = pair();
    let inbox = one.inbox();
    one.call("task.add", json!({ "text": "Unsent", "listId": inbox }));
    one.open();
    assert_eq!(one.titles(&inbox), ["Unsent"]);
    assert!(!one.call("sync.state", Value::Null)["unsentSeq"].is_null());
    one.cycle(&mut server);
    two.cycle(&mut server);
    assert_eq!(two.titles(&inbox), ["Unsent"]);
}

#[test]
fn rows_are_ordered_nested_and_moved_as_the_apps_do() {
    let (mut server, mut one, mut two) = pair();
    let inbox = one.inbox();
    let a = one.call("task.add", json!({ "text": "a", "listId": inbox }));
    let b = one.call("task.add", json!({ "text": "b", "listId": inbox }));
    let c = one.call("task.add", json!({ "text": "c", "listId": inbox }));
    assert_eq!(one.titles(&inbox), ["a", "b", "c"]);
    one.call("task.moveBefore", json!({ "id": c, "beforeId": a }));
    assert_eq!(one.titles(&inbox), ["c", "a", "b"]);
    one.call("task.moveBefore", json!({ "id": c, "beforeId": null }));
    one.call("task.indent", json!({ "id": b, "by": 1 }));
    one.cycle(&mut server);
    two.cycle(&mut server);
    let rows = two.rows(&inbox);
    assert_eq!(two.titles(&inbox), ["a", "b", "c"]);
    assert_eq!(rows[1]["parentId"], a);
    assert_eq!(rows[1]["depth"], 1);
    assert_eq!(rows[0]["children"], 1);

    let list = two.call("list.add", json!({ "name": "Work" }));
    two.call("task.move", json!({ "id": a, "listId": list }));
    assert_eq!(two.titles(&inbox), ["c"]);
    assert_eq!(two.titles(list.as_str().unwrap()), ["a", "b"]);
    assert!(two.call("undo", Value::Null).is_string());
    assert_eq!(two.titles(&inbox), ["a", "b", "c"]);
}

#[test]
fn a_card_goes_to_its_column_on_every_device() {
    let (mut server, mut one, mut two) = pair();
    let inbox = one.inbox();
    let scope = json!({ "kind": "list", "listId": inbox });
    let id = one.call("task.add", json!({ "text": "Card", "listId": inbox }));
    let board = one.call("view.board", scope.clone());
    let column = board["columns"][1]["id"].clone();
    one.call(
        "task.toColumn",
        json!({ "id": id, "key": board["key"], "columnId": column }),
    );
    one.cycle(&mut server);
    two.cycle(&mut server);
    for browser in [&mut one, &mut two] {
        let board = browser.call("view.board", scope.clone());
        assert_eq!(board["columns"][1]["cards"][0]["title"], "Card");
        assert_eq!(board["columns"][0]["cards"], json!([]));
        let everything = browser.call("view.board", json!({ "kind": "everything" }));
        assert_eq!(everything["columns"][1]["cards"][0]["title"], "Card");
    }
}

#[test]
fn ticking_a_daily_logs_the_day_and_leaves_the_task_open() {
    let (mut server, mut one, mut two) = pair();
    let inbox = one.inbox();
    let id = one.call("task.add", json!({ "text": "Stretch", "listId": inbox }));
    one.call(
        "daily.save",
        json!({ "taskId": id, "weekdays": [1, 2, 3, 4, 5, 6, 7], "targetSeconds": null }),
    );
    // With nothing planned the top of the ranking is the day, dailies too.
    let today = one.call("view.today", Value::Null);
    assert_eq!(today["sections"][0]["kind"], "ranked");
    assert_eq!(today["sections"][0]["rows"][0]["title"], "Stretch");
    assert_eq!(today["dailies"], json!([]));
    one.call(
        "task.add",
        json!({ "text": "Ring the bank", "today": true }),
    );
    assert_eq!(
        one.call("view.today", Value::Null)["dailies"][0]["title"],
        "Stretch"
    );
    one.call("task.toggle", json!({ "id": id }));
    one.cycle(&mut server);
    two.cycle(&mut server);
    let today = two.call("view.today", Value::Null);
    assert_eq!(today["dailies"], json!([]));
    assert_eq!(today["done"][0]["title"], "Stretch");
    assert!(
        two.rows(&inbox)
            .iter()
            .any(|row| row["id"] == id && row["status"] == "open")
    );
    // And unticked from the other browser.
    two.call("task.toggle", json!({ "id": id }));
    two.cycle(&mut server);
    one.cycle(&mut server);
    assert_eq!(
        one.call("view.today", Value::Null)["dailies"][0]["title"],
        "Stretch"
    );
}

#[test]
fn today_takes_what_is_planned_and_what_is_typed_there() {
    let (_, mut one, _) = pair();
    let id = one.call(
        "task.add",
        json!({ "text": "Ring the bank", "today": true }),
    );
    let today = one.call("view.today", Value::Null);
    assert_eq!(today["sections"][0]["kind"], "planned");
    assert_eq!(today["sections"][0]["rows"][0]["title"], "Ring the bank");
    assert_eq!(
        one.call("view.task", json!({ "id": id }))["plannedToday"],
        true
    );
    one.call("task.plan", json!({ "id": id, "on": false }));
    // Off the plan, it is only the head of the ranking.
    assert_eq!(
        one.call("view.today", Value::Null)["sections"][0]["kind"],
        "ranked"
    );
}

#[test]
fn a_due_day_and_a_due_time_replace_each_other() {
    let (_, mut one, _) = pair();
    let id = one.call("task.add", json!({ "text": "Tax return" }));
    let edit = |one: &mut Browser, patch: Value| {
        one.call("task.edit", json!({ "id": id, "patch": patch }));
        one.call("view.task", json!({ "id": id }))
    };
    let task = edit(&mut one, json!({ "dueDay": "2099-01-31" }));
    assert_eq!(task["dueDay"], "2099-01-31");
    let at = 4_073_500_800_000_i64;
    let task = edit(&mut one, json!({ "dueAtMs": at }));
    assert_eq!(task["dueDay"], Value::Null);
    assert_eq!(task["dueAtMs"], at);
    let task = edit(&mut one, json!({ "dueAtMs": null }));
    assert_eq!(task["dueAtMs"], Value::Null);
    assert!(
        one.try_call(
            "task.edit",
            json!({ "id": id, "patch": { "repeat": "whenever" } })
        )
        .is_err(),
        "the core refuses a repeat it can't read"
    );
}

#[test]
fn a_deleted_task_goes_everywhere_and_comes_back_on_undo() {
    let (mut server, mut one, mut two) = pair();
    let inbox = one.inbox();
    let id = one.call("task.add", json!({ "text": "Gone", "listId": inbox }));
    one.cycle(&mut server);
    two.cycle(&mut server);
    two.call("task.delete", json!({ "id": id }));
    two.cycle(&mut server);
    one.cycle(&mut server);
    assert!(one.titles(&inbox).is_empty());
    two.call("undo", Value::Null);
    two.cycle(&mut server);
    one.cycle(&mut server);
    assert_eq!(one.titles(&inbox), ["Gone"]);
}

fn section<'a>(today: &'a Value, kind: &str) -> Vec<&'a str> {
    today["sections"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|section| section["kind"] == kind)
        .flat_map(|section| section["rows"].as_array().unwrap())
        .map(|row| row["title"].as_str().unwrap())
        .collect()
}

fn timer(today: &Value) -> Value {
    json!({
        "sessionId": today["timer"]["sessionId"],
        "blockId": today["timer"]["blockId"],
    })
}

#[test]
fn today_is_read_under_its_reasons_with_a_finish_time() {
    let (_, mut one, _) = pair();
    one.call("task.add", json!({ "text": "Plan it 45m", "today": true }));
    one.call("task.add", json!({ "text": "No estimate", "today": true }));
    let late = one.call("task.add", json!({ "text": "Late 1h" }));
    one.call(
        "task.edit",
        json!({ "id": late, "patch": { "dueDay": "2020-01-01" } }),
    );
    let begins = one.call("task.add", json!({ "text": "Begins" }));
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    one.call(
        "task.edit",
        json!({ "id": begins, "patch": { "startAtMs": now } }),
    );

    let today = one.call("view.today", Value::Null);
    assert_eq!(section(&today, "planned").len(), 2);
    assert_eq!(section(&today, "overdue"), ["Late"]);
    assert_eq!(section(&today, "startsToday"), ["Begins"]);
    let forecast = &today["forecast"];
    assert_eq!(forecast["estimatedSeconds"], 105 * 60);
    assert_eq!(forecast["remainingSeconds"], 105 * 60);
    assert_eq!(forecast["loggedSeconds"], 0);
    assert_eq!(forecast["unestimatedCount"], 2);
    let finish = forecast["finishAtMs"].as_i64().unwrap();
    assert!((finish - now - 105 * 60 * 1000).abs() < 60_000);
    assert_eq!(today["timer"], Value::Null);
}

#[test]
fn a_timer_started_here_is_the_same_timer_everywhere() {
    let (mut server, mut one, mut two) = pair();
    let first = one.call("task.add", json!({ "text": "First 45m", "today": true }));
    let second = one.call("task.add", json!({ "text": "Second", "today": true }));
    let started = one.call("focus.start", json!({ "id": first }));
    assert_eq!(started["queued"], false);
    // Pressed again, and on another task: one session, the other queued.
    one.call("focus.start", json!({ "id": first }));
    assert_eq!(
        one.call("focus.start", json!({ "id": second }))["queued"],
        true
    );
    let today = one.call("view.today", Value::Null);
    assert_eq!(section(&today, "running"), ["First"]);
    assert_eq!(today["timer"]["title"], "First");
    assert_eq!(today["timer"]["workSeconds"], 45 * 60);
    assert_eq!(today["timer"]["queued"], 1);

    one.cycle(&mut server);
    two.cycle(&mut server);
    let there = two.call("view.today", Value::Null);
    assert_eq!(there["timer"]["sessionId"], started["sessionId"]);
    assert_eq!(there["timer"]["title"], "First");

    two.call("focus.pause", timer(&there));
    two.cycle(&mut server);
    one.cycle(&mut server);
    let here = one.call("view.today", Value::Null);
    assert_eq!(here["timer"]["paused"], true);
    one.call("focus.resume", timer(&here));

    // Done: the task is completed and the queued one takes over.
    let before = timer(&one.call("view.today", Value::Null));
    one.call("focus.done", before.clone());
    let today = one.call("view.today", Value::Null);
    assert_eq!(today["timer"]["title"], "Second");
    // A button drawn for the block before can't finish this one.
    assert!(one.try_call("focus.done", before).is_err());

    one.call("focus.stop", timer(&today));
    one.cycle(&mut server);
    two.cycle(&mut server);
    let there = two.call("view.today", Value::Null);
    assert_eq!(there["timer"], Value::Null);
    assert_eq!(section(&there, "planned"), ["Second"]);
}

#[test]
fn ticking_the_task_being_timed_finishes_its_block() {
    let (_, mut one, _) = pair();
    let id = one.call("task.add", json!({ "text": "Timed", "today": true }));
    one.call("focus.start", json!({ "id": id }));
    let ticked = one.call("task.toggle", json!({ "id": id }));
    assert_eq!(ticked["timed"], true);
    assert_eq!(
        one.call("view.task", json!({ "id": id }))["status"],
        "completed"
    );
    assert_eq!(
        one.call("view.today", Value::Null)["timer"]["taskId"],
        Value::Null
    );
}
