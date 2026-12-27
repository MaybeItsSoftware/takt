//! Automations: rules Takt runs itself (docs/automations-plan.md).
//!
//! An automation is **when** (a trigger), **then** (one or more actions) and
//! a **mode**: `once` fires one time, `every` each time its trigger comes.
//!
//! ```json
//! { "name": "USTM to 45 minutes", "mode": "once",
//!   "when": { "at": "2026-12-16T00:00" },
//!   "then": [ { "daily_set": { "daily": "829B…", "title": "Write USTM for 45 minutes",
//!                              "estimate_minutes": 45 } } ] }
//! ```
//!
//! Triggers:
//!
//! - `{"at": "YYYY-MM-DDTHH:MM"}`, local time; with `"every_days": N` it
//!   repeats from then.
//! - `{"task_completed": {"task" | "under" | "in_list" | "in_folder": id}}`.
//!
//! Actions: `daily_set`, `task_create`, `task_update`. Strings in an action
//! fired by a completed task may name it: `{task.title}`, `{task.id}`,
//! `{task.parent}`, `{task.list}`.
//!
//! Time triggers are fired by [`reconcile`], on the apps' background tick,
//! each firing its own undo step "Automation: <name>". Task triggers fire
//! inside the write that completed the task ([`task_completed`], from
//! `tasks::set_status`), so the completion and what it set off undo
//! together. Each firing leaves a row in `automation_firings` whose id is
//! derived from the automation and the firing's key, as is the id of every
//! task an action makes, so two devices that fire the same thing write the
//! same rows and sync merges them.

use std::cell::Cell;

use chrono::{Duration, NaiveDate, NaiveDateTime, TimeZone, Utc};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::CoreError;
use crate::time::{parse_stored, stored};

/// How late a one-off may fire unseen. Later than this it turns itself off
/// with the reason, and fires once turned back on.
pub const LATE_LIMIT_MS: i64 = 7 * 24 * 3600 * 1000;

/// How many automations one write may set off, each by the one before.
pub const MAX_CHAIN: u32 = 5;

/// How many actions one automation may take.
const MAX_ACTIONS: usize = 20;

thread_local! {
    /// How deep in a chain of task triggers the current write is.
    static CHAIN: Cell<u32> = const { Cell::new(0) };
}

/// One automation as stored, with what a list shows about it.
#[derive(Debug, Clone, PartialEq)]
pub struct Automation {
    pub id: String,
    pub workspace_id: String,
    pub name: String,
    pub mode: String,
    pub when: Value,
    pub then: Vec<Value>,
    pub enabled: bool,
    pub allow_late: bool,
    pub disabled_reason: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

impl Automation {
    /// The automation with what it has done and will do, for a list.
    pub fn to_json(&self, connection: &Connection, zone: &str, now_ms: i64) -> Value {
        let fired = firings(connection, &self.id).unwrap_or_default();
        let next = if self.enabled {
            next_at(self, &fired, zone, now_ms)
        } else {
            None
        };
        json!({
            "id": self.id,
            "name": self.name,
            "mode": self.mode,
            "when": self.when,
            "then": self.then,
            "enabled": self.enabled,
            "disabled_reason": self.disabled_reason,
            "done": self.mode == "once" && !fired.is_empty(),
            "times_fired": fired.len(),
            "last_fired_at": fired.iter().map(|f| f.1.clone()).max(),
            "next_at": next,
            "summary": describe(connection, self),
        })
    }
}

/// A trigger, parsed.
#[derive(Debug, Clone, PartialEq)]
enum Trigger {
    At {
        at: NaiveDateTime,
        every_days: Option<i64>,
    },
    TaskCompleted {
        scope: String,
        id: String,
    },
}

const SCOPES: [&str; 4] = ["task", "under", "in_list", "in_folder"];
const ACTIONS: [&str; 3] = ["daily_set", "task_create", "task_update"];

fn invalid(detail: impl Into<String>) -> CoreError {
    CoreError::InvalidAutomation {
        detail: detail.into(),
    }
}

/// `YYYY-MM-DDTHH:MM` (seconds allowed) or a bare date, which is midnight.
fn parse_local(text: &str) -> Option<NaiveDateTime> {
    let text = text.trim();
    for format in ["%Y-%m-%dT%H:%M", "%Y-%m-%dT%H:%M:%S", "%Y-%m-%d %H:%M"] {
        if let Ok(at) = NaiveDateTime::parse_from_str(text, format) {
            return Some(at);
        }
    }
    NaiveDate::parse_from_str(text, "%Y-%m-%d")
        .ok()
        .and_then(|day| day.and_hms_opt(0, 0, 0))
}

fn local_text(at: NaiveDateTime) -> String {
    at.format("%Y-%m-%dT%H:%M").to_string()
}

/// `at` in `zone` as epoch milliseconds; a time a clock change skips is
/// taken as the first moment after it.
fn local_ms(at: NaiveDateTime, zone: &str) -> i64 {
    let tz = crate::periodic::zone(zone);
    tz.from_local_datetime(&at)
        .earliest()
        .or_else(|| {
            tz.from_local_datetime(&(at + Duration::hours(1)))
                .earliest()
        })
        .map(|moment| moment.timestamp_millis())
        .unwrap_or_else(|| at.and_utc().timestamp_millis())
}

/// Today's date in `zone`.
fn local_today(now_ms: i64, zone: &str) -> NaiveDate {
    let tz = crate::periodic::zone(zone);
    Utc.timestamp_millis_opt(now_ms)
        .single()
        .unwrap_or_else(Utc::now)
        .with_timezone(&tz)
        .date_naive()
}

fn parse_trigger(when: &Value) -> Result<Trigger, CoreError> {
    let Some(object) = when.as_object() else {
        return Err(invalid(
            "`when` must be an object: {\"at\": …} or {\"task_completed\": …}.",
        ));
    };
    if let Some(at) = object.get("at") {
        let at = at.as_str().and_then(parse_local).ok_or_else(|| {
            invalid("`when.at` must be a local date and time, like 2026-12-16T09:00.")
        })?;
        let every_days = match object.get("every_days") {
            None | Some(Value::Null) => None,
            Some(value) => Some(
                value
                    .as_i64()
                    .filter(|days| (1..=366).contains(days))
                    .ok_or_else(|| invalid("`when.every_days` must be 1 to 366."))?,
            ),
        };
        return Ok(Trigger::At { at, every_days });
    }
    if let Some(scope) = object.get("task_completed") {
        let scope = scope.as_object().ok_or_else(|| {
            invalid("`when.task_completed` must be an object such as {\"in_list\": id}.")
        })?;
        let mut found = SCOPES.iter().filter_map(|name| {
            scope
                .get(*name)
                .and_then(Value::as_str)
                .map(|id| (*name, id))
        });
        let (name, id) = found.next().ok_or_else(|| {
            invalid("`when.task_completed` names one of task, under, in_list or in_folder.")
        })?;
        if found.next().is_some() {
            return Err(invalid(
                "`when.task_completed` names only one of task, under, in_list or in_folder.",
            ));
        }
        return Ok(Trigger::TaskCompleted {
            scope: name.to_string(),
            id: id.trim().to_string(),
        });
    }
    Err(invalid("`when` needs \"at\" or \"task_completed\"."))
}

fn exists(connection: &Connection, table: &str, id: &str) -> Result<bool, CoreError> {
    Ok(connection.query_row(
        &format!("SELECT EXISTS(SELECT 1 FROM {table} WHERE id = ?1)"),
        [id],
        |row| row.get(0),
    )?)
}

/// Whether `text` is filled in from the task that fired it.
fn is_placeholder(text: &str) -> bool {
    text.contains("{task.")
}

fn action_parts(action: &Value) -> Result<(&str, &Map<String, Value>), CoreError> {
    let object = action
        .as_object()
        .filter(|object| object.len() == 1)
        .ok_or_else(|| invalid("Each action is one of {\"daily_set\": …}, {\"task_create\": …} or {\"task_update\": …}."))?;
    let (name, body) = object.iter().next().expect("one entry");
    if !ACTIONS.contains(&name.as_str()) {
        return Err(invalid(format!(
            "{name} is not an action; use daily_set, task_create or task_update."
        )));
    }
    let body = body
        .as_object()
        .ok_or_else(|| invalid(format!("{name} takes an object.")))?;
    Ok((name.as_str(), body))
}

fn text<'a>(body: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    body.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|t| !t.is_empty())
}

/// Checks the shape of every action, and that what each names exists, unless
/// it is filled in from a task trigger.
fn check_actions(
    connection: &Connection,
    then: &[Value],
    task_trigger: bool,
) -> Result<(), CoreError> {
    if then.is_empty() {
        return Err(invalid("`then` needs at least one action."));
    }
    if then.len() > MAX_ACTIONS {
        return Err(invalid(format!(
            "An automation takes at most {MAX_ACTIONS} actions."
        )));
    }
    let named = |id: &str| task_trigger && is_placeholder(id);
    if !task_trigger
        && then
            .iter()
            .any(|action| action.to_string().contains("{task."))
    {
        return Err(invalid(
            "{task.…} only means something when a completed task fires the automation.",
        ));
    }
    for action in then {
        let (name, body) = action_parts(action)?;
        for key in [
            "estimate_minutes",
            "priority",
            "start_in_days",
            "due_in_days",
        ] {
            if let Some(value) = body.get(key)
                && !value.is_null()
                && value.as_i64().is_none()
            {
                return Err(invalid(format!("{name}.{key} must be a whole number.")));
            }
        }
        if let Some(priority) = body.get("priority").and_then(Value::as_i64)
            && priority != 0
            && !crate::tasks::is_priority(priority)
        {
            return Err(invalid("priority is 1 to 4, -4 to -1, or 0 to clear it."));
        }
        if let Some(status) = text(body, "status")
            && !matches!(status, "open" | "completed" | "cancelled")
        {
            return Err(invalid("status is open, completed or cancelled."));
        }
        match name {
            "daily_set" => {
                let daily = text(body, "daily").ok_or_else(|| {
                    invalid("daily_set needs `daily`, a daily's id or its task's.")
                })?;
                if !named(daily) && find_daily(connection, daily)?.is_none() {
                    return Err(CoreError::MissingDaily { id: daily.into() });
                }
                let changes = [
                    "title",
                    "estimate_minutes",
                    "metric_daily_target",
                    "metric_weekly_target",
                    "metric_monthly_target",
                    "metric_goal",
                ];
                if !changes.iter().any(|key| body.contains_key(*key)) {
                    return Err(invalid(
                        "daily_set changes at least one of title, estimate_minutes, metric_daily_target, metric_weekly_target, metric_monthly_target or metric_goal.",
                    ));
                }
            }
            "task_create" => {
                text(body, "title").ok_or_else(|| invalid("task_create needs a `title`."))?;
                let list = text(body, "list");
                let parent = text(body, "parent");
                if list.is_none() && parent.is_none() {
                    return Err(invalid("task_create needs a `list` or a `parent`."));
                }
                if let Some(list) = list
                    && !named(list)
                    && !exists(connection, "task_lists", list)?
                {
                    return Err(CoreError::MissingList { id: list.into() });
                }
                if let Some(parent) = parent
                    && !named(parent)
                    && !exists(connection, "tasks", parent)?
                {
                    return Err(CoreError::MissingTask { id: parent.into() });
                }
            }
            _ => {
                let task =
                    text(body, "task").ok_or_else(|| invalid("task_update needs `task`."))?;
                if !named(task) && !exists(connection, "tasks", task)? {
                    return Err(CoreError::MissingTask { id: task.into() });
                }
                let changes = [
                    "title",
                    "column",
                    "status",
                    "priority",
                    "start_in_days",
                    "due_in_days",
                ];
                if !changes.iter().any(|key| body.contains_key(*key)) {
                    return Err(invalid(
                        "task_update changes at least one of title, column, status, priority, start_in_days or due_in_days.",
                    ));
                }
            }
        }
    }
    Ok(())
}

/// The daily `id` names, by its own id or its task's: (daily id, task id).
fn find_daily(connection: &Connection, id: &str) -> Result<Option<(String, String)>, CoreError> {
    Ok(connection
        .query_row(
            "SELECT id, taskId FROM dailies WHERE id = ?1 OR taskId = ?1
             ORDER BY archivedAt IS NOT NULL, id LIMIT 1",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?)
}

/// The mode an automation gets when none is given: a single time fires
/// once, anything that comes round again fires every time.
fn default_mode(trigger: &Trigger) -> &'static str {
    match trigger {
        Trigger::At {
            every_days: None, ..
        } => "once",
        _ => "every",
    }
}

/// Checks an automation's definition, filling in what was left out. Returns
/// (name, mode, when, then).
fn validated(
    connection: &Connection,
    definition: &Value,
) -> Result<(String, String, Value, Vec<Value>), CoreError> {
    let object = definition
        .as_object()
        .ok_or_else(|| invalid("An automation is a JSON object with name, when and then."))?;
    let name = text(object, "name")
        .ok_or_else(|| invalid("An automation needs a `name`."))?
        .to_string();
    let when = object.get("when").cloned().unwrap_or(Value::Null);
    let trigger = parse_trigger(&when)?;
    let when = match &trigger {
        Trigger::At { at, every_days } => {
            let mut when = json!({ "at": local_text(*at) });
            if let Some(days) = every_days {
                when["every_days"] = json!(days);
            }
            when
        }
        Trigger::TaskCompleted { scope, id } => {
            let table = match scope.as_str() {
                "in_list" => "task_lists",
                "in_folder" => "list_folders",
                _ => "tasks",
            };
            if !exists(connection, table, id)? {
                return Err(match table {
                    "task_lists" => CoreError::MissingList { id: id.clone() },
                    "list_folders" => CoreError::MissingFolder { id: id.clone() },
                    _ => CoreError::MissingTask { id: id.clone() },
                });
            }
            json!({ "task_completed": { scope.clone(): id } })
        }
    };
    let mode = match text(object, "mode") {
        None => default_mode(&trigger).to_string(),
        Some(mode @ ("once" | "every")) => mode.to_string(),
        Some(other) => return Err(invalid(format!("mode is once or every, not {other}."))),
    };
    if mode == "every"
        && matches!(
            trigger,
            Trigger::At {
                every_days: None,
                ..
            }
        )
    {
        return Err(invalid(
            "A single time fires once. Add every_days to repeat it.",
        ));
    }
    let then = match object.get("then") {
        Some(Value::Array(actions)) => actions.clone(),
        Some(action @ Value::Object(_)) => vec![action.clone()],
        _ => return Err(invalid("`then` is a list of actions.")),
    };
    check_actions(
        connection,
        &then,
        matches!(trigger, Trigger::TaskCompleted { .. }),
    )?;
    Ok((name, mode, when, then))
}

fn read_row(row: &rusqlite::Row) -> rusqlite::Result<Automation> {
    let when: String = row.get(4)?;
    let then: String = row.get(5)?;
    Ok(Automation {
        id: row.get(0)?,
        workspace_id: row.get(1)?,
        name: row.get(2)?,
        mode: row.get(3)?,
        when: serde_json::from_str(&when).unwrap_or(Value::Null),
        then: serde_json::from_str(&then).unwrap_or_default(),
        enabled: row.get(6)?,
        allow_late: row.get(7)?,
        disabled_reason: row.get(8)?,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
    })
}

const COLUMNS: &str = "id, workspaceId, name, mode, whenJSON, thenJSON, enabled, allowLate, disabledReason, createdAt, updatedAt";

/// Every automation in `workspace_id`, or in every workspace for `None`,
/// oldest first.
pub fn list(
    connection: &Connection,
    workspace_id: Option<&str>,
) -> Result<Vec<Automation>, CoreError> {
    let mut statement = connection.prepare(&format!(
        "SELECT {COLUMNS} FROM automations WHERE ?1 IS NULL OR workspaceId = ?1 ORDER BY createdAt, id"
    ))?;
    let rows = statement
        .query_map([workspace_id], read_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// One automation.
pub fn get(connection: &Connection, id: &str) -> Result<Automation, CoreError> {
    connection
        .query_row(
            &format!("SELECT {COLUMNS} FROM automations WHERE id = ?1"),
            [id],
            read_row,
        )
        .optional()?
        .ok_or_else(|| CoreError::MissingAutomation { id: id.into() })
}

/// Saves a new automation from its definition and returns it.
pub fn create(
    transaction: &Transaction,
    workspace_id: &str,
    definition: &Value,
    now_ms: i64,
) -> Result<Automation, CoreError> {
    if !exists(transaction, "workspaces", workspace_id)? {
        return Err(invalid(format!("No workspace with id {workspace_id}.")));
    }
    let (name, mode, when, then) = validated(transaction, definition)?;
    let id = crate::lists::new_id();
    let now = stored(now_ms);
    transaction.execute(
        "INSERT INTO automations (id, workspaceId, name, mode, whenJSON, thenJSON, enabled, allowLate,
                                  disabledReason, createdAt, updatedAt)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, 0, NULL, ?7, ?7)",
        params![id, workspace_id, name, mode, when.to_string(), Value::Array(then).to_string(), now],
    )?;
    get(transaction, &id)
}

/// Changes an automation: `edit` holds any of name, mode, when, then and
/// enabled. Turning one on again clears why it was off, and lets a one-off
/// missed by more than a week fire.
pub fn update(
    transaction: &Transaction,
    id: &str,
    edit: &Value,
    now_ms: i64,
) -> Result<Automation, CoreError> {
    let current = get(transaction, id)?;
    let edit = edit
        .as_object()
        .ok_or_else(|| invalid("An edit is a JSON object."))?;
    let mut definition = json!({
        "name": current.name,
        "mode": current.mode,
        "when": current.when,
        "then": current.then,
    });
    for key in ["name", "mode", "when", "then"] {
        if let Some(value) = edit.get(key) {
            definition[key] = value.clone();
        }
    }
    // A new trigger chooses its own mode unless one is given with it.
    if edit.contains_key("when") && !edit.contains_key("mode") {
        definition.as_object_mut().expect("object").remove("mode");
    }
    let (name, mode, when, then) = validated(transaction, &definition)?;
    let (enabled, allow_late, reason) = match edit.get("enabled").and_then(Value::as_bool) {
        Some(true) if !current.enabled => (true, true, None),
        Some(true) => (true, current.allow_late, None),
        Some(false) => (false, current.allow_late, None),
        None => (
            current.enabled,
            current.allow_late,
            current.disabled_reason.clone(),
        ),
    };
    transaction.execute(
        "UPDATE automations SET name = ?2, mode = ?3, whenJSON = ?4, thenJSON = ?5, enabled = ?6,
                                allowLate = ?7, disabledReason = ?8, updatedAt = ?9
         WHERE id = ?1",
        params![
            id,
            name,
            mode,
            when.to_string(),
            Value::Array(then).to_string(),
            enabled,
            allow_late,
            reason,
            stored(now_ms)
        ],
    )?;
    get(transaction, id)
}

/// Deletes an automation; what it already did stays.
pub fn delete(transaction: &Transaction, id: &str) -> Result<Automation, CoreError> {
    let current = get(transaction, id)?;
    transaction.execute("DELETE FROM automations WHERE id = ?1", [id])?;
    Ok(current)
}

/// Turns an automation off, saying why.
fn disable(connection: &Connection, id: &str, reason: &str, now_ms: i64) -> Result<(), CoreError> {
    connection.execute(
        "UPDATE automations SET enabled = 0, disabledReason = ?2, updatedAt = ?3 WHERE id = ?1",
        params![id, reason, stored(now_ms)],
    )?;
    Ok(())
}

/// A UUID-shaped id from SHA-256 of `text`, as follow-ups make theirs.
fn derived_id(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    let mut bytes: [u8; 16] = digest[..16]
        .try_into()
        .expect("a digest is longer than 16 bytes");
    bytes[6] = (bytes[6] & 0x0F) | 0x50;
    bytes[8] = (bytes[8] & 0x3F) | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02X}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

/// The firing's id: every device that fires `automation_id` for `key`
/// derives the same one.
pub fn firing_id(automation_id: &str, key: &str) -> String {
    derived_id(&format!("takt.automation:{automation_id}:{key}"))
}

/// Each firing's key and when it fired.
fn firings(
    connection: &Connection,
    automation_id: &str,
) -> Result<Vec<(String, String)>, CoreError> {
    let mut statement = connection
        .prepare("SELECT firingKey, firedAt FROM automation_firings WHERE automationId = ?1")?;
    let rows = statement
        .query_map([automation_id], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

fn has_fired(connection: &Connection, id: &str) -> Result<bool, CoreError> {
    exists(connection, "automation_firings", id)
}

/// The scheduled times of a time trigger due by `now_ms` that have not
/// fired, oldest first: for a repeating one, only those in the last week.
fn due_times(
    automation: &Automation,
    trigger: &Trigger,
    fired: &[(String, String)],
    zone: &str,
    now_ms: i64,
) -> Vec<NaiveDateTime> {
    let Trigger::At { at, every_days } = trigger else {
        return Vec::new();
    };
    let done = |when: &NaiveDateTime| fired.iter().any(|(key, _)| *key == local_text(*when));
    match every_days {
        None => {
            if automation.mode == "once" && !fired.is_empty() {
                return Vec::new();
            }
            if local_ms(*at, zone) <= now_ms && !done(at) {
                vec![*at]
            } else {
                Vec::new()
            }
        }
        Some(days) => {
            if automation.mode == "once" && !fired.is_empty() {
                return Vec::new();
            }
            let step = Duration::days(*days);
            let today = local_today(now_ms, zone);
            let earliest = today - Duration::days(7);
            // Jump to the first turn on or after a week ago.
            let behind = (earliest - at.date()).num_days();
            let mut turn = if behind > 0 {
                *at + Duration::days((behind + days - 1) / days * days)
            } else {
                *at
            };
            let mut due = Vec::new();
            while local_ms(turn, zone) <= now_ms {
                // Turns more than a week old are let go, not caught up.
                if !done(&turn) && now_ms - local_ms(turn, zone) <= LATE_LIMIT_MS {
                    due.push(turn);
                    if automation.mode == "once" {
                        break;
                    }
                }
                turn += step;
            }
            due
        }
    }
}

/// When a time trigger next fires, as a local time; `None` for a task
/// trigger, or one with nothing left to fire.
fn next_at(
    automation: &Automation,
    fired: &[(String, String)],
    zone: &str,
    now_ms: i64,
) -> Option<String> {
    let Ok(Trigger::At { at, every_days }) = parse_trigger(&automation.when) else {
        return None;
    };
    if automation.mode == "once" && !fired.is_empty() {
        return None;
    }
    let pending = due_times(
        automation,
        &Trigger::At { at, every_days },
        fired,
        zone,
        now_ms,
    );
    if let Some(first) = pending.first() {
        return Some(local_text(*first));
    }
    match every_days {
        None => (local_ms(at, zone) > now_ms).then(|| local_text(at)),
        Some(days) => {
            let mut turn = at;
            let today = local_today(now_ms, zone);
            let behind = (today - at.date()).num_days();
            if behind > 0 {
                turn += Duration::days(behind / days * days);
            }
            while local_ms(turn, zone) <= now_ms {
                turn += Duration::days(days);
            }
            Some(local_text(turn))
        }
    }
}

/// A one-line reading: "On 2026-12-16 at 09:00", "Every 7 days from …",
/// "When a task in <list> is completed".
pub fn describe(connection: &Connection, automation: &Automation) -> String {
    let title = |table: &str, column: &str, id: &str| -> String {
        connection
            .query_row(
                &format!("SELECT {column} FROM {table} WHERE id = ?1"),
                [id],
                |row| row.get::<_, String>(0),
            )
            .unwrap_or_else(|_| id.to_string())
    };
    let when = match parse_trigger(&automation.when) {
        Ok(Trigger::At {
            at,
            every_days: None,
        }) => {
            format!("On {} at {}", at.format("%Y-%m-%d"), at.format("%H:%M"))
        }
        Ok(Trigger::At {
            at,
            every_days: Some(1),
        }) => {
            format!(
                "Every day at {} from {}",
                at.format("%H:%M"),
                at.format("%Y-%m-%d")
            )
        }
        Ok(Trigger::At {
            at,
            every_days: Some(days),
        }) => format!(
            "Every {days} days at {} from {}",
            at.format("%H:%M"),
            at.format("%Y-%m-%d")
        ),
        Ok(Trigger::TaskCompleted { scope, id }) => match scope.as_str() {
            "task" => format!("When “{}” is completed", title("tasks", "title", &id)),
            "under" => format!(
                "When a task under “{}” is completed",
                title("tasks", "title", &id)
            ),
            "in_list" => format!(
                "When a task in {} is completed",
                title("task_lists", "name", &id)
            ),
            _ => format!(
                "When a task in the {} folder is completed",
                title("list_folders", "name", &id)
            ),
        },
        Err(_) => "Never (its trigger is not understood)".into(),
    };
    match automation.then.len() {
        1 => format!("{when}: 1 action"),
        count => format!("{when}: {count} actions"),
    }
}

/// The task that fired an automation, for `{task.…}`.
#[derive(Debug, Clone)]
struct Fired {
    id: String,
    title: String,
    parent: Option<String>,
    list: String,
}

fn fill(text: &str, fired: Option<&Fired>) -> String {
    let Some(task) = fired else {
        return text.to_string();
    };
    text.replace("{task.title}", &task.title)
        .replace("{task.id}", &task.id)
        .replace("{task.parent}", task.parent.as_deref().unwrap_or(""))
        .replace("{task.list}", &task.list)
}

fn filled(body: &Map<String, Value>, key: &str, fired: Option<&Fired>) -> Option<String> {
    text(body, key)
        .map(|value| fill(value, fired))
        .filter(|value| !value.trim().is_empty())
}

fn day_text(now_ms: i64, zone: &str, offset: i64) -> String {
    (local_today(now_ms, zone) + Duration::days(offset))
        .format("%Y-%m-%d")
        .to_string()
}

fn day_start_ms(now_ms: i64, zone: &str, offset: i64) -> i64 {
    let day = local_today(now_ms, zone) + Duration::days(offset);
    local_ms(day.and_hms_opt(0, 0, 0).expect("midnight"), zone)
}

/// Sets a task's title and estimate, keeping its notes and deadline.
fn set_title_and_estimate(
    transaction: &Transaction,
    task_id: &str,
    title: Option<&str>,
    estimate_seconds: Option<Option<i64>>,
    now_ms: i64,
    zone: &str,
) -> Result<(), CoreError> {
    if title.is_none() && estimate_seconds.is_none() {
        return Ok(());
    }
    let current = crate::editor::snapshot(transaction, task_id)?;
    crate::editor::update_task(
        transaction,
        task_id,
        title.unwrap_or(&current.title),
        &current.notes,
        current.due_at_ms,
        estimate_seconds.unwrap_or(current.estimate_seconds),
        now_ms,
        zone,
    )
}

fn optional_number(body: &Map<String, Value>, key: &str) -> Option<Option<f64>> {
    body.get(key)
        .map(|value| value.as_f64().filter(|v| *v > 0.0))
}

/// Takes one action. `firing` seeds the ids of what it makes.
fn act(
    transaction: &Transaction,
    action: &Value,
    index: usize,
    firing: &str,
    fired: Option<&Fired>,
    now_ms: i64,
    zone: &str,
) -> Result<(), CoreError> {
    let (name, body) = action_parts(action)?;
    match name {
        "daily_set" => {
            let daily = filled(body, "daily", fired).unwrap_or_default();
            let (daily_id, task_id) =
                find_daily(transaction, &daily)?.ok_or(CoreError::MissingDaily { id: daily })?;
            let estimate = body
                .get("estimate_minutes")
                .map(|value| value.as_i64().filter(|m| *m > 0).map(|m| m * 60));
            let title = filled(body, "title", fired);
            set_title_and_estimate(
                transaction,
                &task_id,
                title.as_deref(),
                estimate,
                now_ms,
                zone,
            )?;
            let daily_target = optional_number(body, "metric_daily_target");
            let weekly = optional_number(body, "metric_weekly_target");
            let monthly = optional_number(body, "metric_monthly_target");
            let goal = optional_number(body, "metric_goal");
            if daily_target.is_some() || weekly.is_some() || monthly.is_some() || goal.is_some() {
                crate::daily_progress::set_progress_config(
                    transaction,
                    &daily_id,
                    &crate::daily_progress::DailyProgressConfig {
                        set_metric_daily_target: daily_target.is_some(),
                        metric_daily_target: daily_target.flatten(),
                        set_metric_weekly_target: weekly.is_some(),
                        metric_weekly_target: weekly.flatten(),
                        set_metric_monthly_target: monthly.is_some(),
                        metric_monthly_target: monthly.flatten(),
                        set_metric_goal: goal.is_some(),
                        metric_goal: goal.flatten(),
                        ..Default::default()
                    },
                    now_ms,
                )?;
            }
        }
        "task_create" => {
            let title = filled(body, "title", fired)
                .ok_or_else(|| invalid("task_create needs a title."))?;
            let parent = filled(body, "parent", fired);
            let list = match (filled(body, "list", fired), parent.as_deref()) {
                (Some(list), _) => list,
                (None, Some(parent)) => transaction
                    .query_row("SELECT listId FROM tasks WHERE id = ?1", [parent], |row| {
                        row.get(0)
                    })
                    .optional()?
                    .ok_or_else(|| CoreError::MissingTask { id: parent.into() })?,
                (None, None) => return Err(invalid("task_create needs a list or a parent.")),
            };
            let id = derived_id(&format!("takt.automation-task:{firing}:{index}"));
            if exists(transaction, "tasks", &id)? {
                // Made already, by another device whose firing sync brought.
                return Ok(());
            }
            let start = body.get("start_in_days").and_then(Value::as_i64);
            crate::tasks::create_task_with_id(
                transaction,
                &crate::tasks::NewTask {
                    list_id: list,
                    title,
                    parent_task_id: parent,
                    kind: "task".into(),
                    notes: filled(body, "notes", fired).unwrap_or_default(),
                    kanban_column: filled(body, "column", fired),
                    start_at_ms: start.map(|days| day_start_ms(now_ms, zone, days)),
                    priority: body
                        .get("priority")
                        .and_then(Value::as_i64)
                        .filter(|p| *p != 0),
                    estimate_seconds: body
                        .get("estimate_minutes")
                        .and_then(Value::as_i64)
                        .map(|m| m * 60),
                    ..Default::default()
                },
                &id,
                now_ms,
                zone,
            )?;
            if let Some(days) = body.get("due_in_days").and_then(Value::as_i64) {
                crate::editor::set_due_day(
                    transaction,
                    &id,
                    Some(&day_text(now_ms, zone, days)),
                    now_ms,
                    zone,
                )?;
            }
        }
        _ => {
            let task = filled(body, "task", fired).unwrap_or_default();
            if !exists(transaction, "tasks", &task)? {
                return Err(CoreError::MissingTask { id: task });
            }
            let title = filled(body, "title", fired);
            set_title_and_estimate(transaction, &task, title.as_deref(), None, now_ms, zone)?;
            if let Some(days) = body.get("start_in_days").and_then(Value::as_i64) {
                crate::editor::schedule_task(
                    transaction,
                    &task,
                    Some(day_start_ms(now_ms, zone, days)),
                    now_ms,
                    zone,
                )?;
            }
            if let Some(days) = body.get("due_in_days").and_then(Value::as_i64) {
                crate::editor::set_due_day(
                    transaction,
                    &task,
                    Some(&day_text(now_ms, zone, days)),
                    now_ms,
                    zone,
                )?;
            }
            if let Some(priority) = body.get("priority").and_then(Value::as_i64) {
                let baseline = crate::editor::snapshot(transaction, &task)?;
                let mut edit = baseline.clone();
                edit.metadata.priority = Some(priority).filter(|p| *p != 0);
                crate::editor::save_editor(transaction, &edit, &baseline, now_ms, zone)?;
            }
            if let Some(column) = body.get("column") {
                let column = column
                    .as_str()
                    .map(|c| fill(c, fired))
                    .filter(|c| !c.trim().is_empty());
                crate::tasks::set_kanban_column(
                    transaction,
                    std::slice::from_ref(&task),
                    column.as_deref(),
                    now_ms,
                )?;
            }
            if let Some(status) = filled(body, "status", fired) {
                crate::tasks::set_status(transaction, &task, &status, now_ms, zone)?;
            }
        }
    }
    Ok(())
}

/// Whether `error` means something an action names has gone, which turns
/// the automation off rather than retrying it on every pass.
fn target_gone(error: &CoreError) -> bool {
    matches!(
        error,
        CoreError::MissingTask { .. }
            | CoreError::MissingDaily { .. }
            | CoreError::MissingList { .. }
            | CoreError::MissingFolder { .. }
            | CoreError::InvalidTaskMove
    )
}

/// Takes every action and records the firing.
fn fire(
    transaction: &Transaction,
    automation: &Automation,
    key: &str,
    fired: Option<&Fired>,
    now_ms: i64,
    zone: &str,
) -> Result<(), CoreError> {
    let firing = firing_id(&automation.id, key);
    for (index, action) in automation.then.iter().enumerate() {
        act(transaction, action, index, &firing, fired, now_ms, zone)?;
    }
    transaction.execute(
        "INSERT OR IGNORE INTO automation_firings (id, automationId, firingKey, firedAt) VALUES (?1, ?2, ?3, ?4)",
        params![firing, automation.id, key, stored(now_ms)],
    )?;
    Ok(())
}

/// One firing a time trigger has due.
struct Due {
    automation: Automation,
    key: String,
}

/// The firings due now, and the one-offs to turn off for being more than a
/// week late, each as `(automation_id, missed_day)`.
type Plan = (Vec<Due>, Vec<(String, String)>);

/// What [`reconcile`] would do now: the firings due, and the one-offs to
/// turn off for being more than a week late, with the day they were missed.
fn plan(connection: &Connection, zone: &str, now_ms: i64) -> Result<Plan, CoreError> {
    let mut due = Vec::new();
    let mut missed = Vec::new();
    for automation in list(connection, None)? {
        if !automation.enabled {
            continue;
        }
        let Ok(trigger @ Trigger::At { .. }) = parse_trigger(&automation.when) else {
            continue;
        };
        let fired = firings(connection, &automation.id)?;
        for when in due_times(&automation, &trigger, &fired, zone, now_ms) {
            let late = now_ms - local_ms(when, zone) > LATE_LIMIT_MS;
            if late && automation.mode == "once" && !automation.allow_late {
                missed.push((automation.id.clone(), when.format("%Y-%m-%d").to_string()));
                break;
            }
            due.push(Due {
                automation: automation.clone(),
                key: local_text(when),
            });
        }
    }
    Ok((due, missed))
}

/// Whether any time trigger has something to do, so a pass can skip the
/// writer when not.
pub fn any_due(connection: &Connection, zone: &str, now_ms: i64) -> Result<bool, CoreError> {
    let (due, missed) = plan(connection, zone, now_ms)?;
    Ok(!due.is_empty() || !missed.is_empty())
}

/// Fires every time trigger that has come due, oldest first, each as its own
/// undo step "Automation: <name>". One whose target has gone, or a one-off
/// more than a week late, is turned off with the reason instead. Returns
/// whether anything changed.
pub fn reconcile(connection: &mut Connection, zone: &str, now_ms: i64) -> Result<bool, CoreError> {
    let (mut due, missed) = plan(connection, zone, now_ms)?;
    if due.is_empty() && missed.is_empty() {
        return Ok(false);
    }
    due.sort_by(|a, b| a.key.cmp(&b.key));
    for (id, day) in &missed {
        let transaction = connection.transaction()?;
        disable(
            &transaction,
            id,
            &format!("Missed on {day}. Turn it on to run it now."),
            now_ms,
        )?;
        transaction.commit()?;
    }
    for item in due {
        let label = format!("Automation: {}", item.automation.name);
        let outcome = crate::journal::journalled(connection, &label, |transaction| {
            // Another device's firing may have arrived since the plan.
            if has_fired(transaction, &firing_id(&item.automation.id, &item.key))? {
                return Ok(());
            }
            fire(transaction, &item.automation, &item.key, None, now_ms, zone)
        });
        if let Err(error) = outcome {
            let reason = if target_gone(&error) {
                format!("Turned off: {error}")
            } else {
                format!("Turned off after an error: {error}")
            };
            let transaction = connection.transaction()?;
            disable(&transaction, &item.automation.id, &reason, now_ms)?;
            transaction.commit()?;
        }
    }
    Ok(true)
}

/// Whether the completed task matches a task trigger's scope.
fn in_scope(
    connection: &Connection,
    scope: &str,
    id: &str,
    task: &Fired,
) -> Result<bool, CoreError> {
    Ok(match scope {
        "task" => task.id == id,
        "in_list" => task.list == id,
        "under" => connection.query_row(
            "WITH RECURSIVE up(id, parentTaskId) AS (
                 SELECT id, parentTaskId FROM tasks WHERE id = ?1
                 UNION ALL SELECT t.id, t.parentTaskId FROM tasks t JOIN up ON t.id = up.parentTaskId)
             SELECT EXISTS(SELECT 1 FROM up WHERE parentTaskId = ?2)",
            params![task.id, id],
            |row| row.get(0),
        )?,
        _ => connection.query_row(
            "WITH RECURSIVE up(id, parentFolderId) AS (
                 SELECT f.id, f.parentFolderId FROM list_folders f
                   JOIN task_lists l ON l.folderId = f.id WHERE l.id = ?1
                 UNION ALL SELECT f.id, f.parentFolderId FROM list_folders f JOIN up ON f.id = up.parentFolderId)
             SELECT EXISTS(SELECT 1 FROM up WHERE id = ?2)",
            params![task.list, id],
            |row| row.get(0),
        )?,
    })
}

/// Fires every task trigger `task_id`'s completion matches, in the same
/// transaction as the completion, so one undo takes both back. An
/// automation that fails is turned off with the reason and the completion
/// stands. A chain longer than [`MAX_CHAIN`] stops, and the automation that
/// would have gone past it is turned off.
pub fn task_completed(
    transaction: &Transaction,
    task_id: &str,
    now_ms: i64,
    zone: &str,
) -> Result<(), CoreError> {
    let task: Option<(Fired, String)> = transaction
        .query_row(
            "SELECT t.id, t.title, t.parentTaskId, t.listId, l.workspaceId
             FROM tasks t JOIN task_lists l ON l.id = t.listId WHERE t.id = ?1",
            [task_id],
            |row| {
                Ok((
                    Fired {
                        id: row.get(0)?,
                        title: row.get(1)?,
                        parent: row.get(2)?,
                        list: row.get(3)?,
                    },
                    row.get(4)?,
                ))
            },
        )
        .optional()?;
    let Some((task, workspace_id)) = task else {
        return Ok(());
    };
    // Cheap when there are none, which is every completion for most people;
    // a database from before automations has none.
    let table: bool = transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'automations')",
        [],
        |row| row.get(0),
    )?;
    let any: bool = table
        && transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM automations WHERE workspaceId = ?1 AND enabled = 1
                             AND whenJSON LIKE '%task_completed%')",
            [&workspace_id],
            |row| row.get(0),
        )?;
    if !any {
        return Ok(());
    }
    let key = format!("{}@{}", task.id, stored(now_ms));
    for automation in list(transaction, Some(&workspace_id))? {
        if !automation.enabled {
            continue;
        }
        let Ok(Trigger::TaskCompleted { scope, id }) = parse_trigger(&automation.when) else {
            continue;
        };
        if !in_scope(transaction, &scope, &id, &task)? {
            continue;
        }
        if automation.mode == "once" && !firings(transaction, &automation.id)?.is_empty() {
            continue;
        }
        if has_fired(transaction, &firing_id(&automation.id, &key))? {
            continue;
        }
        let depth = CHAIN.with(Cell::get);
        if depth >= MAX_CHAIN {
            disable(
                transaction,
                &automation.id,
                &format!(
                    "Turned off: it would have made a chain of more than {MAX_CHAIN} automations."
                ),
                now_ms,
            )?;
            continue;
        }
        transaction.execute_batch("SAVEPOINT automation")?;
        CHAIN.with(|chain| chain.set(depth + 1));
        let outcome = fire(transaction, &automation, &key, Some(&task), now_ms, zone);
        CHAIN.with(|chain| chain.set(depth));
        match outcome {
            Ok(()) => transaction.execute_batch("RELEASE automation")?,
            Err(error) => {
                transaction.execute_batch("ROLLBACK TO automation; RELEASE automation")?;
                disable(
                    transaction,
                    &automation.id,
                    &format!("Turned off: {error}"),
                    now_ms,
                )?;
            }
        }
    }
    Ok(())
}

/// When a firing happened, for tests and lists.
pub fn fired_at(
    connection: &Connection,
    automation_id: &str,
    key: &str,
) -> Result<Option<i64>, CoreError> {
    let at: Option<String> = connection
        .query_row(
            "SELECT firedAt FROM automation_firings WHERE id = ?1",
            [firing_id(automation_id, key)],
            |row| row.get(0),
        )
        .optional()?;
    Ok(at
        .as_deref()
        .and_then(parse_stored)
        .map(|at| at.timestamp_millis()))
}

#[cfg(test)]
#[path = "automations_tests.rs"]
mod tests;
