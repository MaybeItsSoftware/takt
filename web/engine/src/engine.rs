//! The calls the browser makes: opening the account's workspace, a sync
//! cycle's steps, the reads (`views.rs`) and the writes.

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;
use takt_core::CoreError;
use takt_core::capture;
use takt_core::dailies::DailyEdit;
use takt_core::editor::EditorSnapshot;
use takt_core::focus::FocusContext;
use takt_core::planning::Planning;
use takt_core::rows::SessionRow;
use takt_core::sync::wire::{self, SyncPull};
use takt_core::tasks::NewTask;
use takt_core::workspace::CoreWorkspace;

/// Rows to a push, as every client sends them.
const PUSH_BATCH: u32 = 100;

/// Why a call did nothing: `code` for the browser's code, `message` for the
/// person, which is the core's own sentence where the core refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fail {
    pub code: &'static str,
    pub message: String,
}

impl Fail {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Fail {
            code,
            message: message.into(),
        }
    }
}

impl From<CoreError> for Fail {
    fn from(error: CoreError) -> Self {
        let code = match error {
            CoreError::MissingTask { .. } => "gone",
            _ => "refused",
        };
        Fail::new(code, error.to_string())
    }
}

pub(crate) type Answer = Result<Value, Fail>;

/// The workspace in hand.
pub(crate) struct Open {
    pub core: Arc<CoreWorkspace>,
    pub zone: String,
    /// Absent until the account's rows are here: a browser never makes a
    /// workspace of its own beside one the account already has.
    pub workspace_id: Option<String>,
}

impl Open {
    pub fn workspace(&self) -> Result<String, Fail> {
        self.workspace_id
            .clone()
            .ok_or_else(|| Fail::new("notReady", "Your tasks haven’t arrived yet."))
    }
}

/// A session's clock: what is banked, plus the time since it last started
/// while it runs. `FocusSession.elapsedSeconds(now:)`.
pub(crate) fn elapsed_seconds(session: &SessionRow, now: i64) -> i64 {
    let banked = session.accumulated_seconds.unwrap_or(0).max(0);
    if session.phase != "running"
        || session.paused_at_ms.is_some()
        || session.active_task_id.is_none()
    {
        return banked;
    }
    banked + ((now - session.active_task_started_at_ms) / 1000).max(0)
}

/// The block lengths Android starts with.
const WORK_SECONDS: i64 = 25 * 60;
const BREAK_SECONDS: i64 = 5 * 60;
/// How often the block this browser started has its time banked.
const CHECKPOINT_MS: i64 = 25_000;

#[derive(Default)]
pub struct Engine {
    open: Option<Open>,
    /// The pages of the pull in progress.
    pull: Option<Arc<SyncPull>>,
}

pub(crate) fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as i64)
}

pub(crate) fn args<T: DeserializeOwned>(value: Value) -> Result<T, Fail> {
    serde_json::from_value(value).map_err(|error| Fail::new("badCall", error.to_string()))
}

/// Tells "leave it alone" (absent) from "clear it" (`null`).
pub(crate) fn given<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OpenArgs {
    path: String,
    zone: String,
    device_kind: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct Id {
    pub id: String,
}

#[derive(Deserialize)]
struct Text {
    text: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pair {
    id: String,
    device_id: Option<String>,
    server_url: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FinishPush {
    through_seq: i64,
    hlc: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AddTask {
    text: String,
    list_id: Option<String>,
    /// Where this browser puts tasks typed in no list, while it is there.
    usual_list_id: Option<String>,
    parent_id: Option<String>,
    after_id: Option<String>,
    #[serde(default)]
    at_top: bool,
    /// Planned for today too, as a task typed on Today is.
    #[serde(default)]
    today: bool,
    board_key: Option<String>,
    column_id: Option<String>,
}

/// The fields of a task's editor that changed, and no others: what is not
/// here keeps whatever another device has given it since it was drawn.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub(crate) struct TaskPatch {
    title: Option<String>,
    notes: Option<String>,
    #[serde(deserialize_with = "given")]
    estimate_seconds: Option<Option<i64>>,
    #[serde(deserialize_with = "given")]
    priority: Option<Option<i64>>,
    tags: Option<Vec<String>>,
    #[serde(deserialize_with = "given")]
    repeat: Option<Option<String>>,
    /// A day, `yyyy-MM-dd`. Replaces a due time, and the other way about.
    #[serde(deserialize_with = "given")]
    due_day: Option<Option<String>>,
    #[serde(deserialize_with = "given")]
    due_at_ms: Option<Option<i64>>,
    #[serde(deserialize_with = "given")]
    start_at_ms: Option<Option<i64>>,
    /// The least worth sitting down to it for.
    #[serde(deserialize_with = "given")]
    minimum_block_seconds: Option<Option<i64>>,
    single_sitting: Option<bool>,
}

#[derive(Deserialize)]
pub(crate) struct EditTask {
    pub id: String,
    patch: TaskPatch,
}

#[derive(Deserialize)]
struct SetStatus {
    id: String,
    status: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MoveTask {
    id: String,
    list_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MoveBefore {
    id: String,
    /// The sibling to go above; absent for the end.
    before_id: Option<String>,
}

#[derive(Deserialize)]
struct By {
    id: String,
    by: i32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ToColumn {
    id: String,
    key: String,
    column_id: String,
    before_id: Option<String>,
}

/// The timer as the page drew it, so a press can't land on a later block.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Timer {
    session_id: String,
    block_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Start {
    id: String,
    break_seconds: Option<i64>,
}

#[derive(Deserialize)]
struct Switch {
    id: String,
    on: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NewList {
    name: String,
    folder_id: Option<String>,
}

#[derive(Deserialize)]
struct EditList {
    id: String,
    name: String,
    color: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DailyArgs {
    task_id: String,
    weekdays: Vec<u32>,
    target_seconds: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Metric {
    daily_id: String,
    value: Option<f64>,
    delta: Option<f64>,
}

impl Engine {
    /// [`Engine::call`] over bytes, as it crosses the boundary.
    pub fn answer(&mut self, request: &[u8]) -> String {
        #[derive(Deserialize)]
        struct Request {
            method: String,
            #[serde(default)]
            args: Value,
        }
        let answer = serde_json::from_slice::<Request>(request)
            .map_err(|error| Fail::new("badCall", error.to_string()))
            .and_then(|request| self.call(&request.method, request.args));
        match answer {
            Ok(value) => json!({ "ok": value }),
            Err(fail) => json!({ "error": { "code": fail.code, "message": fail.message } }),
        }
        .to_string()
    }

    pub fn call(&mut self, method: &str, value: Value) -> Answer {
        if method == "open" {
            return self.open(args(value)?);
        }
        if let Some(step) = method.strip_prefix("sync.") {
            return self.sync(step, value);
        }
        let open = self.opened()?;
        open.workspace()?;
        // Each area has its own file, its reads (`view.…`) beside its writes.
        for area in [
            crate::focus::call,
            crate::lists::call,
            crate::details::call,
            crate::app::call,
            crate::outside::call,
        ] {
            if let Some(answer) = area(open, method, value.clone()) {
                return answer;
            }
        }
        if let Some(view) = method.strip_prefix("view.") {
            return crate::views::view(open, view, value);
        }
        open.write(method, value)
    }

    fn opened(&self) -> Result<&Open, Fail> {
        self.open
            .as_ref()
            .ok_or_else(|| Fail::new("notOpen", "The workspace isn’t open."))
    }

    fn open(&mut self, open: OpenArgs) -> Answer {
        takt_core::conditions::set_this_device_kind(open.device_kind);
        takt_core::schema::migrate_workspace(open.path.clone())?;
        let core = CoreWorkspace::open(open.path)?;
        self.pull = None;
        self.open = Some(Open {
            core,
            zone: open.zone,
            workspace_id: None,
        });
        let paired = self.opened()?.core.sync_state()?;
        if paired.as_ref().is_some_and(|state| !state.needs_snapshot) {
            self.settle()?;
        }
        self.sync("state", Value::Null)
    }

    /// After a pull: which workspace is the account's. An account no device
    /// has made one for yet gets it here, as it would from any app's first
    /// launch; one that has keeps it.
    fn settle(&mut self) -> Result<(), Fail> {
        let open = self
            .open
            .as_mut()
            .ok_or_else(|| Fail::new("notOpen", "The workspace isn’t open."))?;
        open.workspace_id = Some(open.core.bootstrap(now_ms())?);
        Ok(())
    }

    /// The steps of `docs/sync.md`'s "A client sync cycle". The browser runs
    /// them in the order the Mac does and carries the bodies.
    fn sync(&mut self, step: &str, value: Value) -> Answer {
        let core = self.opened()?.core.clone();
        match step {
            "state" => {
                let waiting = core.latest_sync_outbox_seq()?;
                let state = core.sync_state()?;
                Ok(json!({
                    "ready": self.opened()?.workspace_id.is_some(),
                    "deviceId": state.as_ref().map(|s| s.device_id.clone()),
                    "cursor": state.as_ref().map_or(0, |s| s.cursor),
                    "needsSnapshot": state.as_ref().is_none_or(|s| s.needs_snapshot),
                    "recording": state.as_ref().is_some_and(|s| s.is_recording),
                    "lastSyncedAtMs": state.as_ref().and_then(|s| s.last_synced_at_ms),
                    "unsentSeq": waiting,
                }))
            }
            // The body that puts this browser on the account's device list.
            "deviceBody" => {
                let device: Pair = args(value)?;
                let id = device.device_id.unwrap_or_default();
                Ok(json!(wire::sync_register_device_body(
                    id,
                    device.id,
                    "web".into()
                )))
            }
            "newDeviceId" => Ok(json!(uuid::Uuid::new_v4().to_string())),
            "pair" => {
                let pair: Pair = args(value)?;
                core.begin_sync(pair.id, pair.server_url)?;
                Ok(Value::Null)
            }
            "snapshot" => {
                core.enqueue_sync_snapshot(now_ms())?;
                Ok(Value::Null)
            }
            "preparePush" => Ok(match core.prepare_sync_push(PUSH_BATCH, now_ms())? {
                Some(batch) => json!({
                    "body": batch.body,
                    "throughSeq": batch.through_seq,
                    "hlc": batch.hlc,
                }),
                None => Value::Null,
            }),
            "finishPush" => {
                let done: FinishPush = args(value)?;
                core.finish_sync_push(done.through_seq, done.hlc, now_ms())?;
                Ok(Value::Null)
            }
            "beginPull" => {
                self.pull = Some(Arc::new(SyncPull::new()));
                Ok(Value::Null)
            }
            "addPage" => {
                let page: Text = args(value)?;
                let page = self
                    .pull
                    .as_ref()
                    .ok_or_else(|| Fail::new("badCall", "no pull has begun"))?
                    .add_page(page.text)?;
                Ok(json!({ "cursor": page.cursor, "hasMore": page.has_more }))
            }
            "applyPull" => {
                let pull = self
                    .pull
                    .take()
                    .ok_or_else(|| Fail::new("badCall", "no pull has begun"))?;
                let now = now_ms();
                let outcome = core.apply_sync_pull(pull, now, now)?;
                let first = self.opened()?.workspace_id.is_none();
                if outcome.changed || first {
                    self.settle()?;
                }
                Ok(json!({ "changed": outcome.changed || first }))
            }
            // What the core leaves to whichever app is open
            // (`desktop/src/state/engines.rs`).
            "passes" => {
                let open = self.opened()?;
                let workspace = open.workspace()?;
                let (now, zone) = (now_ms(), open.zone.clone());
                let mut changed = core.apply_day_start(workspace, now, zone.clone())?;
                changed |= core.reconcile_habits(now, zone.clone())?;
                changed |= core.reconcile_waiting_follow_ups(now)?;
                changed |= core.reconcile_automations(now, zone)?;
                // Only straight after a pull, and only for the block this
                // browser started: a stale clock written over another
                // device's would win the merge.
                let mut timing = false;
                if let Some(mine) = value.get("timer").and_then(Value::as_str)
                    && let Some(session) = core.active_focus_session()?
                    && session.id == mine
                    && session.phase == "running"
                    && session.paused_at_ms.is_none()
                    && session.active_task_id.is_some()
                {
                    timing = true;
                    let banked = session
                        .checkpoint_at_ms
                        .unwrap_or(session.active_task_started_at_ms);
                    if now - banked >= CHECKPOINT_MS {
                        core.checkpoint_focus_session(session.id, now)?;
                        changed = true;
                    }
                }
                Ok(json!({ "changed": changed, "timing": timing }))
            }
            "failure" => {
                #[derive(Deserialize)]
                struct Answered {
                    status: i32,
                    body: String,
                }
                let answered: Answered = args(value)?;
                Ok(json!(wire::sync_failure_message(
                    answered.status,
                    answered.body
                )))
            }
            "backoff" => {
                #[derive(Deserialize)]
                struct Failures {
                    failures: u32,
                }
                let failed: Failures = args(value)?;
                Ok(json!(wire::sync_backoff_seconds(failed.failures)))
            }
            _ => Err(unknown(step)),
        }
    }
}

pub(crate) fn unknown(method: &str) -> Fail {
    Fail::new("badCall", format!("no such call: {method}"))
}

impl Open {
    pub(crate) fn write(&self, method: &str, value: Value) -> Answer {
        let core = &self.core;
        let now = now_ms();
        let zone = || self.zone.clone();
        self.workspace()?;
        match method {
            "task.add" => self.add_task(args(value)?),
            "task.edit" => {
                let edit: EditTask = args(value)?;
                self.edit_task(edit)
            }
            "task.toggle" => {
                let task: Id = args(value)?;
                self.toggle(&task.id)
            }
            "task.status" => {
                let set: SetStatus = args(value)?;
                core.set_status(set.id, set.status, now, zone())?;
                Ok(Value::Null)
            }
            "task.move" => {
                let to: MoveTask = args(value)?;
                // Under the list's visible root, where the list draws it.
                core.move_task(to.id, to.list_id, None, true, now)?;
                Ok(Value::Null)
            }
            "task.moveBefore" => {
                let to: MoveBefore = args(value)?;
                self.move_before(&to.id, to.before_id)
            }
            "task.shift" => {
                let to: By = args(value)?;
                core.move_task_within_siblings(to.id, to.by, now)?;
                Ok(Value::Null)
            }
            "task.indent" => {
                let to: By = args(value)?;
                if to.by > 0 {
                    core.indent_task(to.id, now)?;
                } else {
                    core.outdent_task(to.id, now)?;
                }
                Ok(Value::Null)
            }
            "task.toColumn" => {
                let to: ToColumn = args(value)?;
                core.move_to_board_column(to.key, vec![to.id.clone()], to.column_id, now, zone())?;
                if let Some(before) = to.before_id {
                    // Only siblings can be put in order; a card from another
                    // list or parent simply joins the column.
                    let place = |id: &str| -> Result<_, Fail> {
                        Ok(core
                            .task(id.to_string())?
                            .map(|task| (task.list_id, task.parent_task_id)))
                    };
                    if place(&to.id)? == place(&before)? {
                        self.move_before(&to.id, Some(before))?;
                    }
                }
                Ok(Value::Null)
            }
            "task.plan" => {
                let plan: Switch = args(value)?;
                core.set_planned_for_today(plan.on, vec![plan.id], now)?;
                Ok(Value::Null)
            }
            "task.delete" => {
                let task: Id = args(value)?;
                core.delete_task(task.id)?;
                Ok(Value::Null)
            }
            "focus.start" => {
                let start: Start = args(value)?;
                self.start_focus(&start.id, start.break_seconds.unwrap_or(BREAK_SECONDS))
            }
            "focus.pause" => {
                let timer: Timer = args(value)?;
                let session = self.timer(&timer)?;
                core.pause_focus_session(session.id, now)?;
                Ok(Value::Null)
            }
            "focus.resume" => {
                let timer: Timer = args(value)?;
                let session = self.timer(&timer)?;
                if session.phase == "onBreak" {
                    core.end_focus_break(session.id, self.held()?, now, zone())?;
                } else {
                    core.resume_focus_session(session.id, now)?;
                }
                Ok(Value::Null)
            }
            // The block in hand is logged and its task completed (a daily is
            // ticked); the queue moves on. Unscored: the web asks nothing.
            "focus.done" => {
                let timer: Timer = args(value)?;
                let session = self.timer(&timer)?;
                self.finish_block(&session, true)?;
                Ok(Value::Null)
            }
            // Android's "End session": the time so far is logged, the task
            // stays open and the queue is dropped.
            "focus.stop" => {
                let timer: Timer = args(value)?;
                let session = self.timer(&timer)?;
                if session.active_task_id.is_some() && session.phase != "onBreak" {
                    self.finish_block(&session, false)?;
                }
                core.finish_focus_session(session.id, now)?;
                Ok(Value::Null)
            }
            "undo" => Ok(json!(core.undo()?)),
            "redo" => Ok(json!(core.redo()?)),
            "list.add" => {
                let list: NewList = args(value)?;
                let made = core.create_list(self.workspace()?, list.name, list.folder_id, now)?;
                Ok(json!(made.id))
            }
            "folder.add" => {
                let folder: NewList = args(value)?;
                let made =
                    core.create_folder(self.workspace()?, folder.name, folder.folder_id, now)?;
                Ok(json!(made.id))
            }
            "list.edit" => {
                let list: EditList = args(value)?;
                core.update_list(list.id, list.name, list.color, now)?;
                Ok(Value::Null)
            }
            "list.archive" => {
                let list: Id = args(value)?;
                core.set_list_archived(list.id, true, now)?;
                Ok(Value::Null)
            }
            "daily.save" => {
                let daily: DailyArgs = args(value)?;
                self.save_daily(daily)
            }
            "daily.stop" => {
                let task: Id = args(value)?;
                core.archive_daily(task.id, now)?;
                Ok(Value::Null)
            }
            "daily.skip" => {
                let task: Id = args(value)?;
                core.skip_daily_today(task.id, now, zone())?;
                Ok(Value::Null)
            }
            "daily.record" => {
                let metric: Metric = args(value)?;
                core.record_daily_metric(
                    metric.daily_id,
                    metric.value,
                    metric.delta,
                    None,
                    now,
                    zone(),
                )?;
                Ok(Value::Null)
            }
            _ => Err(unknown(method)),
        }
    }

    /// A typed task, its trailing words read by the core as every add row's
    /// are: `Write the notes 45m #work @fri !1`.
    fn add_task(&self, add: AddTask) -> Answer {
        let now = now_ms();
        let parts = capture::capture_parse(add.text, now, self.zone.clone());
        if let Some(problem) = parts.problem {
            return Err(Fail::new("refused", problem));
        }
        if parts.title.trim().is_empty() {
            return Err(Fail::new("refused", "A task needs a title."));
        }
        let usual = match add.usual_list_id {
            Some(id) => self.core.list(id)?.filter(crate::views::live),
            None => None,
        };
        let list_id = match add.list_id.or(usual.map(|list| list.id)) {
            Some(id) => id,
            None => {
                self.core
                    .inbox(self.workspace()?)?
                    .ok_or_else(|| Fail::new("gone", "The Inbox is missing."))?
                    .id
            }
        };
        // Filed above a list's visible root, it would never be drawn.
        let parent_task_id = match add.parent_id {
            Some(id) => Some(id),
            None => self.core.visible_root_parent(list_id.clone())?,
        };
        let id = self.core.create_task(
            NewTask {
                list_id,
                title: parts.title,
                parent_task_id,
                kind: "task".into(),
                start_at_ms: parts.start_at_ms,
                due_at_ms: parts.due_at_ms,
                estimate_seconds: parts.estimate_seconds,
                tags: parts.tags,
                priority: parts.priority,
                waiting_on: parts.waiting_on,
                external_links: parts.links,
                at_top: add.at_top,
                adjacent_task_id: add.after_id,
                // With the task, so that one undo takes back both.
                kanban_column: add
                    .today
                    .then(|| takt_core::board_columns::TODAY_COLUMN_ID.into()),
                ..Default::default()
            },
            now,
        )?;
        if let (Some(key), Some(column)) = (add.board_key, add.column_id) {
            self.core.move_to_board_column(
                key,
                vec![id.clone()],
                column,
                now,
                self.zone.clone(),
            )?;
        }
        Ok(json!(id))
    }

    /// Reads the task as it stands, changes what was edited and saves, in
    /// one call: nothing another device wrote meanwhile is put back.
    pub(crate) fn edit_task(&self, edit: EditTask) -> Answer {
        let (baseline, next) = self.edited(edit)?;
        if next != baseline {
            self.core
                .save_editor(next, baseline, now_ms(), self.zone.clone())?;
        }
        Ok(Value::Null)
    }

    /// The task as it stands, and as an edit would leave it.
    pub(crate) fn edited(&self, edit: EditTask) -> Result<(EditorSnapshot, EditorSnapshot), Fail> {
        let baseline = self.core.editor_snapshot(edit.id)?;
        let mut next = baseline.clone();
        let patch = edit.patch;
        if let Some(title) = patch.title {
            next.title = title;
        }
        if let Some(notes) = patch.notes {
            next.notes = notes;
        }
        if let Some(estimate) = patch.estimate_seconds {
            next.estimate_seconds = estimate;
        }
        if let Some(priority) = patch.priority {
            next.metadata.priority = priority;
        }
        if let Some(tags) = patch.tags {
            next.metadata.tags = tags;
        }
        if let Some(repeat) = patch.repeat {
            let repeat = repeat
                .map(|rule| rule.trim().to_string())
                .filter(|rule| !rule.is_empty());
            // The core stores whatever it is given, and a rule no client can
            // read would quietly never repeat.
            if let Some(rule) = &repeat
                && repeat != baseline.metadata.recurrence_rule
                && takt_core::recurrence::periodic_cadence(rule.clone()).is_none()
            {
                return Err(Fail::new(
                    "refused",
                    format!(
                        "“{rule}” isn’t a repeat Takt knows. Try daily, weekdays, every friday or every 2 weeks."
                    ),
                ));
            }
            next.metadata.recurrence_rule = repeat;
        }
        let mut planning: Planning = next.planning.take().unwrap_or_default();
        if let Some(day) = patch.due_day {
            planning.due_date = day;
            next.due_at_ms = None;
        }
        if let Some(at) = patch.due_at_ms {
            planning.due_date = None;
            next.due_at_ms = at;
        }
        if let Some(start) = patch.start_at_ms {
            planning.start_at_ms = start;
        }
        if let Some(least) = patch.minimum_block_seconds {
            planning.minimum_block_seconds = least;
        }
        if let Some(single) = patch.single_sitting {
            planning.requires_single_sitting = Some(single);
        }
        next.planning = planning.normalized();
        Ok((baseline, next))
    }

    /// A tick: a daily due today is ticked (or unticked) for the day and its
    /// task left open; anything else is completed, or opened again. What the
    /// Mac's `x` does (`desktop/src/state/outline.rs`).
    fn toggle(&self, id: &str) -> Answer {
        let now = now_ms();
        let task = self
            .core
            .task(id.to_string())?
            .ok_or_else(|| Fail::new("gone", "That task has gone."))?;
        // Ticking the task being timed finishes its block, as on the phones,
        // so the time is kept and the timer doesn't run on.
        if task.status == "open"
            && let Some(session) = self.core.active_focus_session()?
            && session.phase == "running"
            && session.active_task_id.as_deref() == Some(id)
        {
            let daily = self.finish_block(&session, true)?;
            return Ok(json!({ "done": true, "daily": daily, "timed": true }));
        }
        if task.status == "open" {
            let due = self
                .core
                .dailies_on(now, self.zone.clone())?
                .into_iter()
                .find(|daily| daily.task.id == id);
            if let Some(due) = due {
                let done = due
                    .contribution
                    .is_some_and(|day| day.completed_at_ms.is_some());
                if done {
                    self.core
                        .clear_contribution(due.daily.id, now, self.zone.clone())?;
                } else {
                    self.core
                        .log_contribution(due.daily.id, 0, true, now, self.zone.clone())?;
                }
                return Ok(json!({ "done": !done, "daily": true }));
            }
        }
        let status = if task.status == "open" {
            "completed"
        } else {
            "open"
        };
        self.core
            .set_status(id.to_string(), status.into(), now, self.zone.clone())?;
        Ok(json!({ "done": status == "completed", "daily": false }))
    }

    pub(crate) fn timer(&self, drawn: &Timer) -> Result<SessionRow, Fail> {
        self.core
            .active_focus_session()?
            .filter(|session| {
                session.phase != "finished"
                    && session.id == drawn.session_id
                    && session.active_block_id == drawn.block_id
            })
            .ok_or_else(|| Fail::new("gone", "That timer has moved on."))
    }

    /// Whether what was logged was a daily's day.
    pub(crate) fn finish_block(&self, session: &SessionRow, complete: bool) -> Result<bool, Fail> {
        let now = now_ms();
        let daily = match &session.active_task_id {
            Some(id) => self
                .core
                .dailies_on(now, self.zone.clone())?
                .iter()
                .any(|daily| &daily.task.id == id),
            None => false,
        };
        self.core.finish_focus_block(
            session.id.clone(),
            elapsed_seconds(session, now),
            None,
            complete,
            session.active_block_id.clone(),
            self.held()?,
            now,
            self.zone.clone(),
        )?;
        Ok(daily)
    }

    /// Play on a task, as Android's Today does it: with a session already
    /// going, the task joins its queue.
    fn start_focus(&self, id: &str, rest: i64) -> Answer {
        let now = now_ms();
        if let Some(session) = self
            .core
            .active_focus_session()?
            .filter(|session| session.phase != "finished")
        {
            if session.active_task_id.as_deref() != Some(id) {
                self.core
                    .add_to_focus_queue(session.id.clone(), id.to_string(), None, now)?;
            }
            return Ok(json!({ "sessionId": session.id, "queued": true }));
        }
        let candidate = self
            .core
            .next_up_candidates(now, self.zone.clone())?
            .into_iter()
            .find(|candidate| candidate.id == id);
        let planned = match candidate {
            Some(candidate) => {
                takt_core::focus::suggested_seconds(&candidate, &FocusContext::default(), now)
            }
            None => self
                .core
                .task(id.to_string())?
                .and_then(|task| task.estimate_seconds)
                .unwrap_or(WORK_SECONDS),
        };
        let session = self.core.start_focus_session(
            id.to_string(),
            Some(planned),
            WORK_SECONDS,
            rest.max(60),
            None,
            true,
            now,
            self.zone.clone(),
        )?;
        Ok(json!({ "sessionId": session, "queued": false }))
    }

    pub(crate) fn move_before(&self, id: &str, before: Option<String>) -> Answer {
        let now = now_ms();
        match before {
            Some(before) => {
                self.core
                    .move_task_before(id.to_string(), before, None, now)?;
            }
            None => {
                self.core
                    .move_task_within_siblings(id.to_string(), i32::MAX / 2, now)?;
            }
        }
        Ok(Value::Null)
    }

    fn save_daily(&self, daily: DailyArgs) -> Answer {
        let now = now_ms();
        match self.core.daily_for_task(daily.task_id.clone())? {
            Some(existing) => {
                self.core.update_daily(
                    existing.id,
                    DailyEdit {
                        weekdays: Some(daily.weekdays),
                        set_interval: false,
                        interval_days: None,
                        set_target: true,
                        target_seconds: daily.target_seconds,
                    },
                    now,
                )?;
            }
            None => {
                self.core.make_daily(
                    daily.task_id,
                    daily.weekdays,
                    None,
                    daily.target_seconds,
                    now,
                )?;
            }
        }
        Ok(Value::Null)
    }
}

/// How many of something each key has.
pub(crate) fn tally(counts: Vec<takt_core::sidebar::ListTaskCount>) -> BTreeMap<String, i64> {
    counts
        .into_iter()
        .map(|entry| (entry.list_id, entry.count))
        .collect()
}
