//! A Google Calendar in memory, for tests: it answers the requests the core
//! builds as the v3 API documents it does, so a whole pass runs against
//! something that keeps state and refuses what Google refuses.
//!
//! What it holds to, because Takt has been caught out by each:
//! * `events.list` without `singleEvents` gives a repeating event once, and
//!   each changed occurrence as an event of its own (`recurringEventId`);
//! * `PATCH` merges objects and removes a field only for `null`, and an event
//!   whose start has both `date` and `dateTime` is `400 Invalid start time.`;
//! * an id stays taken after its event is deleted (`409`), and the event
//!   comes back in the change feed as `cancelled`;
//! * a change feed asked to go on from a forgotten token is `410`.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use super::super::*;

pub const CALENDAR: &str = "takt@group.calendar.google.com";

/// What a request comes to: Google's answer, or a connection that died.
pub enum Fault {
    Status(u16),
    Offline,
}

type Faults = Box<dyn FnMut(&GoogleCalendarHttpRequest) -> Option<Fault>>;

#[derive(Default)]
pub struct FakeGoogle {
    events: BTreeMap<String, Value>,
    /// The change each event was last part of, for the feed.
    changed: BTreeMap<String, u64>,
    seq: u64,
    /// Feeds older than this are forgotten.
    forgotten: u64,
    pub now_ms: i64,
    pub page_size: usize,
    pub sent: Vec<GoogleCalendarHttpRequest>,
    pub fault: Option<Faults>,
}

/// How a pass went, as a client reports it.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Passed {
    pub tasks_updated: u32,
    pub tasks_imported: u32,
    pub written: u32,
    pub failures: Vec<String>,
}

fn merge(into: &mut Value, patch: &Value) {
    let (Some(target), Some(fields)) = (into.as_object_mut(), patch.as_object()) else {
        *into = patch.clone();
        return;
    };
    for (key, value) in fields {
        if value.is_null() {
            target.remove(key);
        } else if value.is_object() {
            merge(
                target
                    .entry(key.clone())
                    .or_insert_with(|| Value::Object(Map::new())),
                value,
            );
        } else {
            target.insert(key.clone(), value.clone());
        }
    }
}

fn refusal(event: &Value) -> Option<&'static str> {
    let whole = |side: &str| {
        let has = |key: &str| event[side].get(key).is_some();
        has("date") != has("dateTime")
    };
    if !whole("start") {
        return Some("Invalid start time.");
    }
    if !whole("end") {
        return Some("Invalid end time.");
    }
    let at = |side: &str| event[side]["dateTime"].as_str().and_then(parse_instant);
    match (at("start"), at("end")) {
        (Some(start), Some(end)) if end < start => Some("The specified time range is empty."),
        _ => None,
    }
}

fn error(status: u16, message: &str) -> (u16, String) {
    (
        status,
        json!({"error": {"code": status, "message": message}}).to_string(),
    )
}

fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            out.push(u8::from_str_radix(&text[at + 1..at + 3], 16).unwrap());
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out).unwrap()
}

impl FakeGoogle {
    pub fn new(now_ms: i64) -> Self {
        FakeGoogle {
            now_ms,
            page_size: 250,
            ..Default::default()
        }
    }

    fn touch(&mut self, id: &str) {
        self.seq += 1;
        self.changed.insert(id.into(), self.seq);
        let updated = rfc3339(self.now_ms);
        if let Some(event) = self.events.get_mut(id) {
            event["updated"] = json!(updated);
        }
    }

    // MARK: What a person does in Google Calendar

    pub fn make(&mut self, id: &str, summary: &str, start: i64, end: i64) {
        self.make_with(id, summary, start, end, json!({}));
    }

    pub fn make_with(&mut self, id: &str, summary: &str, start: i64, end: i64, more: Value) {
        let mut event = json!({
            "id": id, "status": "confirmed", "summary": summary,
            "start": {"dateTime": rfc3339(start)}, "end": {"dateTime": rfc3339(end)},
        });
        merge(&mut event, &more);
        self.events.insert(id.into(), event);
        self.touch(id);
    }

    pub fn edit(&mut self, id: &str, patch: Value) {
        merge(self.events.get_mut(id).unwrap(), &patch);
        assert_eq!(refusal(&self.events[id]), None, "the test's own edit");
        self.touch(id);
    }

    pub fn move_to(&mut self, id: &str, start: i64, end: i64) {
        self.edit(
            id,
            json!({"start": {"dateTime": rfc3339(start), "date": null},
                   "end": {"dateTime": rfc3339(end), "date": null}}),
        );
    }

    pub fn delete(&mut self, id: &str) {
        self.events.get_mut(id).unwrap()["status"] = json!("cancelled");
        self.touch(id);
    }

    /// Every feed so far is too old to go on from.
    pub fn forget_feeds(&mut self) {
        self.seq += 1;
        self.forgotten = self.seq;
    }

    // MARK: What a test looks at

    pub fn event(&self, id: &str) -> Option<&Value> {
        self.events.get(id).filter(|e| e["status"] != "cancelled")
    }

    /// Every event standing, by id.
    pub fn standing(&self) -> Vec<&str> {
        self.events
            .iter()
            .filter(|(_, e)| e["status"] != "cancelled")
            .map(|(id, _)| id.as_str())
            .collect()
    }

    pub fn times(&self, id: &str) -> Option<(i64, i64)> {
        let event = self.event(id)?;
        Some((
            parse_instant(event["start"]["dateTime"].as_str()?)?,
            parse_instant(event["end"]["dateTime"].as_str()?)?,
        ))
    }

    pub fn summary(&self, id: &str) -> &str {
        self.event(id).unwrap()["summary"].as_str().unwrap()
    }

    // MARK: The API

    /// None when the connection dies.
    fn answer(&mut self, request: &GoogleCalendarHttpRequest) -> Option<(u16, String)> {
        self.sent.push(request.clone());
        if let Some(fault) = self.fault.as_mut().and_then(|f| f(request)) {
            return match fault {
                Fault::Status(status) => Some(error(status, "Refused.")),
                Fault::Offline => None,
            };
        }
        assert!(
            request
                .headers
                .iter()
                .any(|h| h.name == "Authorization" && h.value == "Bearer token")
        );
        let rest = request
            .url
            .strip_prefix(&events_url(CALENDAR))
            .unwrap_or_else(|| panic!("an address Google does not have: {}", request.url));
        let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
        let query: HashMap<String, String> = query
            .split('&')
            .filter_map(|pair| pair.split_once('='))
            .map(|(key, value)| (key.to_string(), decode(value)))
            .collect();
        let id = decode(path.trim_start_matches('/'));
        let body: Value = request
            .body
            .as_deref()
            .map(|b| serde_json::from_str(b).unwrap())
            .unwrap_or(Value::Null);
        Some(match request.method.as_str() {
            "GET" => self.list(&query),
            "POST" => {
                let id = body["id"].as_str().unwrap().to_string();
                if self.events.contains_key(&id) {
                    return Some(error(409, "The requested identifier already exists."));
                }
                let mut event = json!({"status": "confirmed"});
                merge(&mut event, &body);
                self.keep(&id, event)
            }
            "PATCH" => match self.events.get(&id) {
                None => error(404, "Not Found"),
                Some(event) => {
                    let mut event = event.clone();
                    merge(&mut event, &body);
                    self.keep(&id, event)
                }
            },
            "DELETE" => match self.events.get(&id).map(|e| e["status"] == "cancelled") {
                None => error(404, "Not Found"),
                Some(true) => error(410, "Resource has been deleted"),
                Some(false) => {
                    self.delete(&id);
                    (204, String::new())
                }
            },
            other => panic!("Takt does not send {other}"),
        })
    }

    fn keep(&mut self, id: &str, event: Value) -> (u16, String) {
        if let Some(why) = refusal(&event) {
            return error(400, why);
        }
        self.events.insert(id.into(), event);
        self.touch(id);
        (200, self.events[id].to_string())
    }

    fn list(&self, query: &HashMap<String, String>) -> (u16, String) {
        let since = query
            .get("syncToken")
            .map(|t| t.parse::<u64>().unwrap())
            .unwrap_or(0);
        if query.contains_key("syncToken") && since < self.forgotten {
            return error(
                410,
                "Sync token is no longer valid, a full sync is required.",
            );
        }
        let items: Vec<&Value> = self
            .events
            .iter()
            .filter(|(id, _)| self.changed[*id] > since)
            .map(|(_, event)| event)
            .collect();
        let from = query
            .get("pageToken")
            .map(|t| t.parse::<usize>().unwrap())
            .unwrap_or(0);
        let to = (from + self.page_size).min(items.len());
        let mut page = json!({"items": items[from.min(to)..to]});
        if to < items.len() {
            page["nextPageToken"] = json!(to.to_string());
        } else {
            page["nextSyncToken"] = json!(self.seq.to_string());
        }
        (200, page.to_string())
    }

    /// One pass as every client runs it (`run_pass` in
    /// `desktop/src/google/calendar.rs`, `GoogleCalendarClient.runPass`,
    /// `GoogleCalendarRepository.pass`). None when the connection died and
    /// the pass was given up where it stood.
    pub fn pass(&mut self, core: &CoreWorkspace, zone: &str) -> Option<Passed> {
        let now = self.now_ms;
        let begun = core.google_calendar_begin_pass(now).unwrap();
        let Some(pass) = begun else {
            return Some(Passed::default());
        };
        let calendar = pass.calendar_id;
        let mut sync_token = pass.sync_token;
        let mut events = Vec::new();
        let mut page_token = None;
        let next = loop {
            let request = google_calendar_request(
                GoogleCalendarCall::Changes {
                    calendar_id: calendar.clone(),
                    sync_token: sync_token.clone(),
                    page_token: page_token.clone(),
                },
                "token".into(),
            );
            let (status, body) = self.answer(&request)?;
            if status == 410 {
                core.set_google_calendar_sync_token(calendar.clone(), None, now)
                    .unwrap();
                sync_token = None;
                page_token = None;
                events.clear();
                continue;
            }
            if status != 200 {
                return None;
            }
            let page = google_calendar_events_page(calendar.clone(), body).unwrap();
            events.extend(page.events);
            match page.next_page_token {
                Some(token) => page_token = Some(token),
                None => break page.next_sync_token,
            }
        };
        let reconciled = core
            .google_calendar_reconcile(
                calendar.clone(),
                events,
                sync_token.is_none(),
                "token".into(),
                now,
                zone.into(),
            )
            .unwrap();
        let mut passed = Passed {
            tasks_updated: reconciled.tasks_updated,
            tasks_imported: reconciled.tasks_imported,
            ..Default::default()
        };
        for push in reconciled.pushes {
            let (mut status, mut body) = self.answer(&push.request)?;
            if status == 409
                && let Some(retry) = &push.on_conflict
            {
                (status, body) = self.answer(retry)?;
            }
            match core
                .google_calendar_record_push(push, status, body, now)
                .unwrap()
            {
                GoogleCalendarPushOutcome::Done => passed.written += 1,
                GoogleCalendarPushOutcome::Unauthorized => return None,
                GoogleCalendarPushOutcome::Failed { detail } => passed.failures.push(detail),
            }
        }
        core.set_google_calendar_sync_token(calendar, next, now)
            .unwrap();
        Some(passed)
    }
}
