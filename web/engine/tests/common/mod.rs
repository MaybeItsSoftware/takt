//! A browser on the engine and a stand-in for the sync server, which merges
//! with the server's own rule (`takt-sync-rules`).
#![allow(dead_code)]

use serde_json::{Value, json};
use std::collections::BTreeMap;
use takt_sync_rules::merge::{self, Change, Op, Outcome, StoredRow};
use takt_sync_rules::wire::{PushRequest, WireOp};
use takt_web_engine::Engine;

pub const ZONE: &str = "Europe/London";

#[derive(Default)]
pub struct Server {
    pub rows: BTreeMap<(String, String), (i64, StoredRow)>,
    pub seq: i64,
}

impl Server {
    pub fn push(&mut self, body: &str) {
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

    pub fn changes(&self, since: i64) -> String {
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

pub struct Browser {
    pub engine: Engine,
    pub path: std::path::PathBuf,
}

impl Browser {
    pub fn new(name: &str) -> Self {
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

    pub fn open(&mut self) {
        self.engine = Engine::default();
        let path = self.path.to_string_lossy().to_string();
        self.call(
            "open",
            json!({ "path": path, "zone": ZONE, "deviceKind": "laptop" }),
        );
    }

    pub fn try_call(&mut self, method: &str, args: Value) -> Result<Value, String> {
        self.engine.call(method, args).map_err(|fail| fail.message)
    }

    pub fn call(&mut self, method: &str, args: Value) -> Value {
        self.try_call(method, args)
            .unwrap_or_else(|error| panic!("{method}: {error}"))
    }

    pub fn push(&mut self, server: &mut Server) {
        loop {
            let batch = self.call("sync.preparePush", Value::Null);
            if batch.is_null() {
                break;
            }
            server.push(batch["body"].as_str().unwrap());
            self.call("sync.finishPush", batch);
        }
    }

    pub fn pull(&mut self, server: &Server) {
        let since = self.call("sync.state", Value::Null)["cursor"]
            .as_i64()
            .unwrap();
        self.call("sync.beginPull", Value::Null);
        self.call("sync.addPage", json!({ "text": server.changes(since) }));
        self.call("sync.applyPull", Value::Null);
    }

    pub fn cycle(&mut self, server: &mut Server) {
        if self.call("sync.state", Value::Null)["needsSnapshot"] == json!(true) {
            self.call("sync.snapshot", Value::Null);
            self.pull(server);
            self.push(server);
        } else {
            self.push(server);
            self.pull(server);
        }
    }

    pub fn inbox(&mut self) -> String {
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

    pub fn rows(&mut self, list: &str) -> Vec<Value> {
        self.call("view.scope", json!({ "kind": "list", "listId": list }))["rows"]
            .as_array()
            .unwrap()
            .clone()
    }

    pub fn titles(&mut self, list: &str) -> Vec<String> {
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

pub fn pair() -> (Server, Browser, Browser) {
    let mut server = Server::default();
    let mut one = Browser::new("one");
    one.cycle(&mut server);
    one.push(&mut server);
    let mut two = Browser::new("two");
    two.cycle(&mut server);
    (server, one, two)
}
