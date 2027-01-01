//! Everything the details pane reads and writes beyond a task's plain
//! fields, and conditions: what they are, what they provide, what each day
//! starts with, and the places tasks are tied to.

use crate::engine::{Answer, EditTask, Fail, Id, Open, args, given, now_ms, unknown};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use takt_core::agent_instructions::AgentInstructionKind;
use takt_core::assignment::shared_member_name;
use takt_core::board_rules::matrix_quadrant;
use takt_core::commitments::{Commitment, CommitmentDraft, CommitmentSchedule};
use takt_core::conditions::{condition_categories, condition_sections};
use takt_core::dailies::DailyEdit;
use takt_core::daily_progress::DailyProgressConfig;
use takt_core::day_start::DayStartSettings;
use takt_core::habits::HabitDraft;
use takt_core::recurrence::{PeriodicCadence, commitment_rule_text, periodic_cadence};
use takt_core::rows::{ConditionRow, DailyRow};
use takt_core::sync::spaces::SharedListMember;
use takt_core::tasks::NewTask;

/// How many stretches of logged work the pane lists, newest first.
const WORK_SHOWN: usize = 100;

const DAY_NAMES: [&str; 7] = [
    "sunday",
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
];

/// An edit to a repeating task, and what it means for the turns after.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EditTurn {
    #[serde(flatten)]
    edit: EditTask,
    /// Moved onto its next turn: keep a one-off copy there as well.
    #[serde(default)]
    keep_both: bool,
    /// A new title is this turn's alone.
    #[serde(default)]
    this_turn: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Blocker {
    id: String,
    blocker_id: String,
}

#[derive(Deserialize)]
struct Titled {
    id: String,
    title: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Waiting {
    id: String,
    on: Option<String>,
    follow_up_at_ms: Option<i64>,
    every_days: Option<u32>,
}

#[derive(Deserialize)]
struct Needs {
    id: String,
    groups: Vec<Vec<String>>,
}

#[derive(Deserialize)]
struct Link {
    id: String,
    url: String,
    title: Option<String>,
}

#[derive(Deserialize)]
struct Times {
    id: String,
    times: Option<i64>,
}

#[derive(Deserialize)]
struct Quadrant {
    id: String,
    /// In reading order, as the core numbers them; none takes it off.
    quadrant: Option<u32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Assign {
    id: String,
    account_id: Option<String>,
}

#[derive(Deserialize)]
struct Context {
    id: String,
    text: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Often {
    id: String,
    weekdays: Vec<u32>,
    interval_days: Option<i64>,
}

/// What of a habit's options changed; the rest stays as it is.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Habit {
    id: String,
    placement: Option<String>,
    drops_at_day_end: Option<bool>,
    expiry: Option<String>,
    expires_at_ms: Option<i64>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Goal {
    id: String,
    #[serde(deserialize_with = "given")]
    unit: Option<Option<String>>,
    #[serde(deserialize_with = "given")]
    daily: Option<Option<f64>>,
    #[serde(deserialize_with = "given")]
    weekly: Option<Option<f64>>,
    #[serde(deserialize_with = "given")]
    monthly: Option<Option<f64>>,
    #[serde(deserialize_with = "given")]
    total: Option<Option<f64>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Commit {
    /// The task worked on.
    id: String,
    /// The commitment being changed; absent for a new one.
    commitment_id: Option<String>,
    title: String,
    weekdays: Vec<u32>,
    interval_days: Option<i64>,
    expires_at_ms: Option<i64>,
    stacks: bool,
}

#[derive(Deserialize)]
struct NewCondition {
    name: String,
    category: Option<String>,
}

#[derive(Deserialize)]
struct EditCondition {
    id: String,
    name: Option<String>,
    archived: Option<bool>,
}

#[derive(Deserialize)]
struct FileCondition {
    id: String,
    category: Option<String>,
}

#[derive(Deserialize)]
struct Shift {
    id: String,
    by: i64,
}

#[derive(Deserialize)]
struct ShiftCategory {
    category: Option<String>,
    by: i64,
}

#[derive(Deserialize)]
struct RenameCategory {
    from: Option<String>,
    to: Option<String>,
}

#[derive(Deserialize)]
struct Merge {
    from: String,
    into: String,
}

#[derive(Deserialize)]
struct Provides {
    id: String,
    provides: Vec<String>,
}

#[derive(Deserialize)]
struct Device {
    id: String,
    kind: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct DayStart {
    resets: Option<bool>,
    hour: Option<i32>,
    condition_ids: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NewPlace {
    /// A name, with or without a map link or coordinates.
    text: String,
    task_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TaskPlace {
    id: String,
    place_id: String,
    on: bool,
}

/// `None` when the call isn't one of these.
pub(crate) fn call(open: &Open, method: &str, value: Value) -> Option<Answer> {
    Some(match method {
        "view.task" => args::<Id>(value).and_then(|task| detail(open, &task.id)),
        "view.clash" => args(value).and_then(|edit| clash(open, edit)),
        "view.conditions" => conditions(open),
        "view.conditionTasks" => {
            args::<Id>(value).and_then(|condition| condition_tasks(open, condition.id))
        }
        "view.places" => places(open),
        _ => match method.split('.').next() {
            Some(
                "turn" | "blocker" | "waiting" | "needs" | "link" | "times" | "matrix" | "assign"
                | "context" | "habit" | "commitment" | "condition" | "category" | "dayStart"
                | "place",
            ) => write(open, method, value),
            _ => return None,
        },
    })
}

fn write(open: &Open, method: &str, value: Value) -> Answer {
    let core = &open.core;
    let now = now_ms();
    let zone = || open.zone.clone();
    match method {
        "turn.edit" => edit_turn(open, args(value)?)?,
        // A repeating task's turn is cancelled, which makes the next; a
        // daily's day is set aside. As the Mac's delete offers.
        "turn.skip" => {
            let task: Id = args(value)?;
            if core.daily_for_task(task.id.clone())?.is_some() {
                core.skip_daily_today(task.id, now, zone())?;
            } else {
                core.set_status(task.id, "cancelled".into(), now, zone())?;
            }
        }
        "turn.stop" => {
            let task: Id = args(value)?;
            if core.commitment(task.id.clone())?.is_some() {
                core.stop_commitment(task.id, now, zone())?;
            } else {
                core.archive_daily(task.id, now)?;
            }
        }
        "blocker.add" => {
            let blocker: Blocker = args(value)?;
            core.add_task_blocker(blocker.id, blocker.blocker_id, now)?;
        }
        "blocker.make" => {
            let blocker: Titled = args(value)?;
            let task = core
                .task(blocker.id.clone())?
                .ok_or_else(|| Fail::new("gone", "That task has gone."))?;
            let made = core.create_task_blocker(
                blocker.id.clone(),
                NewTask {
                    list_id: task.list_id,
                    title: blocker.title,
                    parent_task_id: task.parent_task_id,
                    kind: "task".into(),
                    adjacent_task_id: Some(blocker.id),
                    above: true,
                    ..Default::default()
                },
                now,
            )?;
            return Ok(json!(made));
        }
        "blocker.remove" => {
            let blocker: Blocker = args(value)?;
            core.remove_task_blocker(blocker.id, blocker.blocker_id)?;
        }
        "waiting.set" => {
            let waiting: Waiting = args(value)?;
            core.set_waiting(
                waiting.id,
                waiting.on,
                waiting.follow_up_at_ms,
                waiting.every_days,
                now,
            )?;
        }
        "needs.set" => {
            let needs: Needs = args(value)?;
            let groups = needs.groups.into_iter().filter(|group| !group.is_empty());
            core.set_task_requirements(needs.id, groups.collect(), now)?;
        }
        "needs.copyDown" => {
            let task: Id = args(value)?;
            core.apply_planning_to_descendants(task.id, now, zone())?;
        }
        "link.add" => {
            let link: Link = args(value)?;
            let url = takt_core::links::link_from_text(link.url)
                .filter(|url| !url.to_ascii_lowercase().starts_with("file:"))
                .ok_or_else(|| {
                    Fail::new(
                        "refused",
                        "Paste a whole address, such as https://example.com.",
                    )
                })?;
            let title = link.title.filter(|title| !title.trim().is_empty());
            core.add_task_link(link.id, url, title, None, now)?;
        }
        "link.remove" => {
            let link: Link = args(value)?;
            core.remove_task_link(link.id, link.url, now)?;
        }
        "times.set" => {
            let times: Times = args(value)?;
            core.set_times_target(times.id, times.times, now)?;
        }
        "matrix.set" => {
            let place: Quadrant = args(value)?;
            // 1 and 0, as the boards write a side of an axis.
            let urgency = place.quadrant.map(|at| i64::from(at == 0 || at == 2));
            let importance = place.quadrant.map(|at| i64::from(at == 0 || at == 1));
            core.set_matrix_position(place.id, urgency, importance, now)?;
        }
        "assign.set" => {
            let assign: Assign = args(value)?;
            core.assign_task(assign.id, assign.account_id, now)?;
        }
        "context.task" => {
            let context: Context = args(value)?;
            core.set_task_agent_context(context.id, context.text.trim().into(), false, now)?;
        }
        "context.list" => {
            let context: Context = args(value)?;
            core.set_agent_instructions(
                AgentInstructionKind::List,
                Some(context.id),
                context.text.trim().into(),
                false,
                now,
            )?;
        }
        "habit.often" => {
            let often: Often = args(value)?;
            let daily = daily_of(open, &often.id)?;
            core.update_daily(
                daily.id,
                DailyEdit {
                    weekdays: Some(often.weekdays),
                    set_interval: true,
                    interval_days: often.interval_days,
                    set_target: false,
                    target_seconds: None,
                },
                now,
            )?;
            core.reconcile_habits(now, zone())?;
        }
        "habit.set" => set_habit(open, args(value)?)?,
        "habit.goal" => {
            let goal: Goal = args(value)?;
            let daily = daily_of(open, &goal.id)?;
            core.set_daily_progress_config(
                daily.id,
                DailyProgressConfig {
                    set_metric_unit: goal.unit.is_some(),
                    metric_unit: goal.unit.flatten(),
                    set_metric_daily_target: goal.daily.is_some(),
                    metric_daily_target: goal.daily.flatten(),
                    set_metric_weekly_target: goal.weekly.is_some(),
                    metric_weekly_target: goal.weekly.flatten(),
                    set_metric_monthly_target: goal.monthly.is_some(),
                    metric_monthly_target: goal.monthly.flatten(),
                    set_metric_goal: goal.total.is_some(),
                    metric_goal: goal.total.flatten(),
                    ..Default::default()
                },
                now,
            )?;
        }
        "commitment.save" => {
            let commit: Commit = args(value)?;
            let rule = commitment_rule_text(CommitmentSchedule {
                weekdays: commit.weekdays,
                interval_days: commit.interval_days,
            });
            let made = core.save_commitment(
                commit.id,
                CommitmentDraft {
                    title: commit.title,
                    rule,
                    expires_at_ms: commit.expires_at_ms,
                    stacks_missed: commit.stacks,
                },
                commit.commitment_id,
                now,
                zone(),
            )?;
            return Ok(json!(made));
        }
        "commitment.stop" => {
            let task: Id = args(value)?;
            core.stop_commitment(task.id, now, zone())?;
        }
        "condition.add" => {
            let condition: NewCondition = args(value)?;
            let made = core.create_condition_in_category(
                open.workspace()?,
                condition.name,
                condition.category,
                now,
            )?;
            return Ok(json!(made));
        }
        "condition.edit" => {
            let edit: EditCondition = args(value)?;
            let held = condition_of(open, &edit.id)?;
            core.save_condition(
                edit.id,
                edit.name.unwrap_or(held.name),
                held.is_location,
                edit.archived.unwrap_or(held.is_archived),
                now,
            )?;
        }
        "condition.file" => {
            let file: FileCondition = args(value)?;
            core.set_condition_category(file.id, file.category, now)?;
        }
        "condition.shift" => {
            let shift: Shift = args(value)?;
            core.move_condition(shift.id, shift.by, now)?;
        }
        "condition.merge" => {
            let merge: Merge = args(value)?;
            return Ok(json!(core.merge_conditions(merge.from, merge.into, now)?));
        }
        "condition.provides" => {
            let provides: Provides = args(value)?;
            core.set_condition_provides(provides.id, provides.provides, now)?;
        }
        "condition.device" => {
            let device: Device = args(value)?;
            core.set_condition_device_kind(device.id, device.kind, now)?;
        }
        "category.shift" => {
            let shift: ShiftCategory = args(value)?;
            core.move_condition_category(open.workspace()?, shift.category, shift.by, now)?;
        }
        "category.rename" => {
            let rename: RenameCategory = args(value)?;
            core.rename_condition_category(open.workspace()?, rename.from, rename.to, now)?;
        }
        "dayStart.set" => {
            let change: DayStart = args(value)?;
            let held = core.day_start_settings()?;
            core.set_day_start_settings(
                DayStartSettings {
                    resets: change.resets.unwrap_or(held.resets),
                    hour: change.hour.unwrap_or(held.hour),
                    condition_ids: change.condition_ids.unwrap_or(held.condition_ids),
                    last_reset_day: held.last_reset_day,
                },
                now,
                zone(),
            )?;
        }
        "place.add" => {
            let place: NewPlace = args(value)?;
            let (name, spot) = match takt_core::places::read_spot(&place.text) {
                Some((name, spot)) => (name, Some(spot)),
                None => (place.text.trim().to_string(), None),
            };
            if name.trim().is_empty() {
                return Err(Fail::new("refused", "Name the place as well."));
            }
            core.add_place(name.trim(), spot, place.task_id.as_deref(), now)?;
        }
        "place.delete" => {
            let place: Id = args(value)?;
            core.delete_place(&place.id, now)?;
        }
        "place.tie" => {
            let tie: TaskPlace = args(value)?;
            core.set_task_place(&tie.id, &tie.place_id, tie.on, now)?;
        }
        _ => return Err(unknown(method)),
    }
    Ok(Value::Null)
}

fn daily_of(open: &Open, task_id: &str) -> Result<DailyRow, Fail> {
    open.core
        .daily_for_task(task_id.to_string())?
        .filter(|daily| daily.archived_at_ms.is_none())
        .ok_or_else(|| Fail::new("gone", "That isn’t a daily any more."))
}

fn condition_of(open: &Open, id: &str) -> Result<ConditionRow, Fail> {
    open.core
        .condition(id.to_string())?
        .ok_or_else(|| Fail::new("gone", "That condition has gone."))
}

/// Saves an edit and, in the same step to undo, what it means for the
/// repeat: a copy kept on the day it landed on, or a title for one turn.
fn edit_turn(open: &Open, turn: EditTurn) -> Result<(), Fail> {
    let core = &open.core;
    let id = turn.edit.id.clone();
    let before = core.editor_snapshot(id.clone())?;
    open.edit_task(turn.edit)?;
    let after = core.editor_snapshot(id.clone())?;
    if after == before {
        return Ok(());
    }
    if turn.keep_both {
        core.add_occurrence_copy(after.clone(), now_ms(), open.zone.clone())?;
    }
    if after.title != before.title && before.metadata.recurrence_rule.is_some() {
        let kept = turn.this_turn.then_some(before.title);
        core.keep_series_title(id, kept, now_ms())?;
    }
    Ok(())
}

/// Whether an edit's dates land a repeating task on its own next turn.
fn clash(open: &Open, edit: EditTask) -> Answer {
    let (_, next) = open.edited(edit)?;
    let clash = open.core.editor_recurrence_clash(next, open.zone.clone())?;
    Ok(json!(clash.map(|clash| json!({
        "nextTurnMs": clash.next_turn_ms,
        "movedToMs": clash.moved_to_ms,
    }))))
}

/// The habit form's save: a daily with a column each turn lands in.
fn set_habit(open: &Open, habit: Habit) -> Result<(), Fail> {
    let core = &open.core;
    let daily = daily_of(open, &habit.id)?;
    let task = core
        .task(habit.id.clone())?
        .ok_or_else(|| Fail::new("gone", "That task has gone."))?;
    let expiry = habit.expiry.unwrap_or(daily.expiry_rule);
    core.save_habit(
        HabitDraft {
            title: task.title,
            weekdays: weekdays(daily.active_weekdays_mask),
            interval_days: daily.interval_days,
            drops_at_day_end: habit.drops_at_day_end.unwrap_or(daily.drops_at_day_end),
            // A habit's length and its day's worth are one number.
            estimate_seconds: daily.target_seconds.or(task.estimate_seconds),
            expires_at_ms: (expiry == "date")
                .then_some(habit.expires_at_ms.or(daily.expires_at_ms))
                .flatten(),
            expiry_rule: expiry,
            placement: habit
                .placement
                .or(daily.placement_column)
                .unwrap_or_else(|| "today".into()),
            source_task_id: daily.source_task_id,
        },
        Some(habit.id),
        now_ms(),
        open.zone.clone(),
    )?;
    Ok(())
}

fn weekdays(mask: i64) -> Vec<u32> {
    (1..=7).filter(|day| mask & (1 << (day - 1)) != 0).collect()
}

/// A rule as the Mac's repeat selector writes it, so that two spellings of
/// one rhythm read as one.
fn plain_rule(rule: &str) -> Option<String> {
    Some(match periodic_cadence(rule.to_string())? {
        PeriodicCadence::Days { count: 1 } => "daily".into(),
        PeriodicCadence::Days { count } => format!("every {count} days"),
        PeriodicCadence::Weeks { count: 1 } => "weekly".into(),
        PeriodicCadence::Weeks { count } => format!("every {count} weeks"),
        PeriodicCadence::Weekdays => "weekdays".into(),
        PeriodicCadence::Weekday { weekday } => {
            format!("every {}", DAY_NAMES[(weekday as usize + 6) % 7])
        }
    })
}

fn member(member: &SharedListMember) -> Value {
    json!({
        "id": member.account_id,
        "name": shared_member_name(member.clone()),
        "you": member.you,
    })
}

fn commitment(one: &Commitment) -> Value {
    json!({
        "taskId": one.task_id,
        "parentId": one.parent_task_id,
        "title": one.title,
        "weekdays": one.schedule.weekdays,
        "intervalDays": one.schedule.interval_days,
        "expiresAtMs": one.expires_at_ms,
        "stacks": one.stacks_missed,
    })
}

/// A requirement with each member named, and whether it must not hold.
fn groups(groups: &[Vec<String>], names: &HashMap<String, String>) -> Value {
    groups
        .iter()
        .map(|group| {
            group
                .iter()
                .map(|member| {
                    let id = member.trim_start_matches('!');
                    json!({
                        "id": id,
                        "name": names.get(id).map_or("a deleted condition", String::as_str),
                        "not": member.starts_with('!'),
                    })
                })
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>()
        .into()
}

/// A task in full: `views::task`, and everything only the pane shows.
fn detail(open: &Open, id: &str) -> Answer {
    let core = &open.core;
    let own = || id.to_string();
    let mut answer = crate::views::task(open, id)?;
    let task = core
        .task(own())?
        .ok_or_else(|| Fail::new("gone", "That task has gone."))?;
    let editor = core.editor_snapshot(own())?;
    let planning = editor.planning.unwrap_or_default();
    let meta = core.metadata(own())?;
    let names: HashMap<String, String> = core
        .conditions(open.workspace()?)?
        .into_iter()
        .map(|condition| (condition.id, condition.name))
        .collect();
    let facts = core.task_work_facts(own())?;
    let mut work = core.work_blocks_for_task(own())?;
    work.sort_by_key(|block| std::cmp::Reverse(block.recorded_at_ms));
    let titled = |tasks: Vec<takt_core::records::TaskRow>| -> Vec<Value> {
        tasks
            .into_iter()
            .map(
                |task| json!({ "id": task.id, "title": task.title, "done": task.status != "open" }),
            )
            .collect()
    };
    let daily = core
        .daily_for_task(own())?
        .filter(|daily| daily.archived_at_ms.is_none());
    let source = match daily
        .as_ref()
        .and_then(|daily| daily.source_task_id.clone())
    {
        Some(source) => core.task(source)?.map(|task| task.title),
        None => None,
    };
    let progress = match &daily {
        Some(daily) => core
            .daily_progress_snapshots(vec![daily.id.clone()], now_ms(), open.zone.clone())?
            .into_iter()
            .next(),
        None => None,
    };
    let sharing = core.task_sharing(own())?;
    let key = format!("{}/root", task.list_id);
    let columns = core
        .board_columns(
            key.clone(),
            vec![task.list_id.clone()],
            now_ms(),
            open.zone.clone(),
        )?
        .columns;
    let column = meta.as_ref().and_then(|meta| meta.kanban_column.clone());
    let side = |value: Option<i64>| value.map(|value| value.clamp(-1, 1) as i32);
    let quadrant = meta
        .as_ref()
        .and_then(|meta| matrix_quadrant(side(meta.matrix_urgency), side(meta.matrix_importance)));
    let list_context = core
        .agent_instructions()?
        .into_iter()
        .find(|one| {
            one.kind == AgentInstructionKind::List
                && one.id.as_deref() == Some(task.list_id.as_str())
        })
        .map(|one| one.text)
        .unwrap_or_default();
    let places = core.places()?;
    let tied: HashSet<String> = core.task_place_ids(&places, id)?;
    let own_commitment = core.commitment(own())?;

    let more = json!({
        "waitsFor": titled(core.task_blockers(own())?),
        "blocks": titled(core.tasks_blocked_by(own())?),
        "groups": groups(&planning.requirement_groups.unwrap_or_default(), &names),
        "inherited": core.inherited_requirements(own())?.iter().map(|from| json!({
            "listName": from.list_name,
            "groups": groups(&from.groups, &names),
        })).collect::<Vec<_>>(),
        "followUpAtMs": meta.as_ref().and_then(|meta| meta.waiting_follow_up_at_ms),
        "followUpEveryDays": meta.as_ref().and_then(|meta| meta.waiting_follow_up_every_days),
        "repeatRule": editor.metadata.recurrence_rule.as_deref().and_then(plain_rule),
        "minimumBlockSeconds": planning.minimum_block_seconds,
        "singleSitting": planning.requires_single_sitting == Some(true),
        "createdAtMs": task.created_at_ms,
        "completedAtMs": task.completed_at_ms,
        "loggedSeconds": facts.logged_seconds,
        "work": work.iter().take(WORK_SHOWN).map(|block| json!({
            "id": block.id, "seconds": block.seconds, "atMs": block.recorded_at_ms,
        })).collect::<Vec<_>>(),
        "descendants": facts.subtasks,
        "quadrant": quadrant,
        "board": {
            "key": key,
            "columns": columns.iter().map(|column| json!({
                "id": column.id, "title": column.title,
            })).collect::<Vec<_>>(),
            "column": column,
        },
        "sharing": sharing.map(|sharing| json!({
            "members": sharing.members.iter().map(member).collect::<Vec<_>>(),
            "assignee": sharing.assignee.as_ref().map(member),
            "createdBy": sharing.created_by.as_ref().map(member),
            "completedBy": sharing.completed_by.as_ref().map(member),
        })),
        "agentContext": core.task_agent_context(own())?,
        "listContext": list_context,
        "places": places.all.iter().filter(|place| tied.contains(&place.id)).map(|place| json!({
            "id": place.id, "name": place.name,
        })).collect::<Vec<_>>(),
        "commitment": own_commitment.as_ref().map(commitment),
        "commitments": core.commitments(own())?.iter().map(commitment).collect::<Vec<_>>(),
        "progress": progress.map(|progress| {
            let span = |one: &takt_core::daily_progress::HorizonProgress| json!({
                "done": one.sessions_done,
                "scheduled": one.sessions_scheduled,
                "seconds": one.seconds_logged,
                "metricDone": one.metric_done,
                "metricTarget": one.metric_target,
            });
            json!({
                "rolling": progress.rolling_horizons,
                "today": span(&progress.today),
                "week": span(&progress.this_week),
                "month": span(&progress.this_month),
                "sessions": progress.total_sessions,
                "seconds": progress.total_seconds,
                "unit": progress.metric_unit,
                "latest": progress.latest_metric_value,
                "goal": progress.metric_goal,
                "recent": progress.recent_bricks,
            })
        }),
        "habit": daily.map(|daily| json!({
            "placement": daily.placement_column,
            "dropsAtDayEnd": daily.drops_at_day_end,
            "expiry": daily.expiry_rule,
            "expiresAtMs": daily.expires_at_ms,
            "source": source,
            "unit": daily.metric_unit,
            "daily": daily.metric_daily_target,
            "weekly": daily.metric_weekly_target,
            "monthly": daily.metric_monthly_target,
            "total": daily.metric_goal,
        })),
    });
    if let (Value::Object(row), Value::Object(more)) = (&mut answer, more) {
        row.extend(more);
    }
    Ok(answer)
}

/// Every condition under its heading, as the core arranges them, and what
/// each day starts with.
fn conditions(open: &Open) -> Answer {
    let core = &open.core;
    let workspace = open.workspace()?;
    let all = core.conditions(workspace.clone())?;
    let usage: HashMap<String, u32> = core
        .condition_usage(workspace)?
        .into_iter()
        .map(|usage| (usage.condition_id, usage.open_tasks))
        .collect();
    let draw = |condition: &ConditionRow| {
        json!({
            "id": condition.id,
            "name": condition.name,
            "provides": condition.provides,
            "device": condition.device_kind,
            "openTasks": usage.get(&condition.id).copied().unwrap_or(0),
        })
    };
    let (archived, live): (Vec<ConditionRow>, Vec<ConditionRow>) =
        all.into_iter().partition(|condition| condition.is_archived);
    let start = core.day_start_settings()?;
    Ok(json!({
        "categories": condition_categories(live.clone()),
        "sections": condition_sections(live).iter().map(|section| json!({
            "category": section.category,
            "title": section.title,
            "exclusive": section.is_exclusive,
            "device": section.is_device,
            "conditions": section.conditions.iter().map(draw).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "archived": archived.iter().map(draw).collect::<Vec<_>>(),
        "dayStart": {
            "resets": start.resets,
            "hour": start.hour,
            "conditionIds": start.condition_ids,
        },
    }))
}

fn condition_tasks(open: &Open, id: String) -> Answer {
    Ok(open
        .core
        .tasks_requiring_condition(open.workspace()?, id)?
        .into_iter()
        .map(|task| {
            json!({
                "id": task.task_id, "title": task.title, "listName": task.list_name,
            })
        })
        .collect())
}

fn places(open: &Open) -> Answer {
    let core = &open.core;
    let places = core.places()?;
    let mut tasks: HashMap<&str, Vec<Value>> = HashMap::new();
    let open_tasks = core.open_tasks_at_places(&places)?;
    for (task, at) in &open_tasks {
        for place in at {
            tasks
                .entry(place.as_str())
                .or_default()
                .push(json!({ "id": task.id, "title": task.title }));
        }
    }
    Ok(places
        .all
        .iter()
        .map(|place| {
            json!({
                "id": place.id,
                "name": place.name,
                "latitude": place.spot.map(|spot| spot.latitude),
                "longitude": place.spot.map(|spot| spot.longitude),
                "tasks": tasks.get(place.id.as_str()).cloned().unwrap_or_default(),
            })
        })
        .collect())
}
