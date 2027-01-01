//! What each screen draws, as JSON: the core's reads, joined up the way the
//! Mac app joins them (`desktop/src/state/{today,board,outline}.rs`, which
//! can't be linked here: they are part of the GPUI app).

use crate::engine::{Answer, Fail, Id, Open, args, elapsed_seconds, now_ms, tally};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use takt_core::board_columns::BoardColumn;
use takt_core::focus::{FocusContext, Unavailable};
use takt_core::ranking::Blocked;
use takt_core::records::{ListRow, TaskRow};
use takt_core::rows::MetadataRow;

/// How many of what to do next Today shows below the day, as the Mac does.
const LADDER: u32 = 8;

/// What a list, board or outline is of.
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum Scope {
    Everything,
    #[serde(rename_all = "camelCase")]
    List {
        list_id: String,
        /// A nested list, or any task, opened as a list of its own.
        entered: Option<String>,
    },
    Filter {
        id: String,
    },
}

#[derive(Deserialize)]
struct Search {
    query: String,
}

pub(crate) fn view(open: &Open, name: &str, value: Value) -> Answer {
    open.workspace()?;
    match name {
        "sidebar" => sidebar(open),
        "today" => today(open),
        "scope" => scope(open, args(value)?),
        "board" => board(open, args(value)?),
        "task" => task(open, &args::<Id>(value)?.id),
        "search" => search(open, args(value)?),
        "capture" => {
            #[derive(Deserialize)]
            struct Typed {
                text: String,
            }
            let typed: Typed = args(value)?;
            let now = now_ms();
            let parts = takt_core::capture::capture_parse(typed.text, now, open.zone.clone());
            Ok(json!({
                "title": parts.title,
                "problem": parts.problem,
                "labels": takt_core::capture::capture_detail_labels(parts, now, open.zone.clone()),
            }))
        }
        _ => Err(Fail::new("badCall", format!("no such view: {name}"))),
    }
}

/// What a row says about a task beyond the task itself, read once for all
/// the rows of a view.
pub(crate) struct Facts {
    pub meta: HashMap<String, MetadataRow>,
    pub blocked: HashSet<String>,
    /// Tasks with a live daily, and whether today is ticked (absent when it
    /// isn't due today).
    pub dailies: HashMap<String, Option<bool>>,
    pub lists: HashMap<String, ListRow>,
    pub workspace: String,
}

impl Facts {
    pub(crate) fn read(open: &Open, ids: Vec<String>) -> Result<Facts, Fail> {
        let core = &open.core;
        let workspace = open.workspace()?;
        let mut dailies: HashMap<String, Option<bool>> = core
            .all_dailies()?
            .into_iter()
            .map(|daily| (daily.task_id, None))
            .collect();
        for due in core.dailies_on(now_ms(), open.zone.clone())? {
            let done = due
                .contribution
                .is_some_and(|day| day.completed_at_ms.is_some());
            dailies.insert(due.task.id, Some(done));
        }
        Ok(Facts {
            meta: core
                .metadata_for_tasks(ids)?
                .into_iter()
                .map(|meta| (meta.task_id.clone(), meta))
                .collect(),
            blocked: core.blocked_task_ids()?.into_iter().collect(),
            dailies,
            lists: core
                .lists(workspace.clone(), true)?
                .into_iter()
                .map(|list| (list.id.clone(), list))
                .collect(),
            workspace,
        })
    }

    pub(crate) fn row(&self, task: &TaskRow) -> Map<String, Value> {
        let meta = self.meta.get(&task.id);
        let due_day = meta
            .and_then(|meta| meta.planning_json.as_deref())
            .and_then(|text| takt_core::planning::Planning::from_json(text).ok())
            .and_then(|planning| planning.due_date);
        let tags: Vec<String> = meta
            .and_then(|meta| serde_json::from_str(&meta.tags_json).ok())
            .unwrap_or_default();
        let list = self.lists.get(&task.list_id);
        let daily = self.dailies.get(&task.id);
        let row = json!({
            "id": task.id,
            "title": task.title,
            "status": task.status,
            "parentId": task.parent_task_id,
            "listId": task.list_id,
            "listName": list.map(|list| &list.name),
            "listColor": list.and_then(|list| list.color_hex.as_ref()),
            "isList": task.item_kind.as_deref() == Some("list"),
            "hasNotes": !task.notes.trim().is_empty(),
            "dueAtMs": task.due_at_ms,
            "dueDay": due_day,
            "startAtMs": meta.and_then(|meta| meta.start_at_ms),
            "estimateSeconds": task.estimate_seconds,
            "priority": meta.and_then(|meta| meta.priority),
            "tags": tags,
            "repeats": meta.is_some_and(|meta| meta.recurrence_rule.is_some()),
            "waitingOn": meta.and_then(|meta| meta.waiting_on.as_ref()),
            "blocked": self.blocked.contains(&task.id),
            "daily": daily.is_some(),
            "dailyDone": daily.copied().flatten(),
            "timesTarget": meta.and_then(|meta| meta.times_target),
            "timesDone": meta.map(|meta| meta.times_done),
        });
        match row {
            Value::Object(map) => map,
            _ => Map::new(),
        }
    }
}

pub(crate) fn live(list: &ListRow) -> bool {
    !list.is_archived && list.completed_at_ms.is_none()
}

fn sidebar(open: &Open) -> Answer {
    let core = &open.core;
    let workspace = open.workspace()?;
    let (lists, away): (Vec<ListRow>, Vec<ListRow>) = core
        .lists(workspace.clone(), true)?
        .into_iter()
        .partition(live);
    let index =
        core.sidebar_index_with_open_counts(lists.iter().map(|list| list.id.clone()).collect())?;
    // How much is archived or completed, and so drawn elsewhere.
    let shelved = away.len() + index.archived_nested_lists.len();
    let nested = index.nested_lists;
    let counts = tally(index.open_counts);
    let shared: HashMap<String, bool> = core
        .shared_lists()?
        .into_iter()
        .map(|shared| (shared.list_id.clone(), shared.is_owner()))
        .collect();
    Ok(json!({
        "folders": core.folders(workspace.clone())?.iter().map(|folder| json!({
            "id": folder.id, "name": folder.name, "parentId": folder.parent_folder_id,
        })).collect::<Vec<_>>(),
        "lists": lists.iter().map(|list| json!({
            "id": list.id,
            "name": list.name,
            "color": list.color_hex,
            "folderId": list.folder_id,
            "inbox": list.system_role.as_deref() == Some("inbox"),
            "open": counts.get(&list.id).copied().unwrap_or(0),
            "shared": shared.contains_key(&list.id),
            "owned": shared.get(&list.id).copied().unwrap_or(true),
        })).collect::<Vec<_>>(),
        "priorities": core.prioritised_lists(workspace.clone())?.iter().map(|list| &list.id)
            .collect::<Vec<_>>(),
        "shelved": shelved,
        "nested": nested.iter().map(|item| json!({
            "id": item.task.id,
            "name": item.task.title,
            "listId": item.task.list_id,
            "depth": item.depth,
            "open": counts.get(&item.task.id).copied().unwrap_or(0),
            "pinned": item.task.is_promoted == Some(true) && item.task.status == "open",
            "done": item.task.status != "open",
        })).collect::<Vec<_>>(),
        "filters": core.filter_lists(workspace)?.iter().map(|filter| json!({
            "id": filter.id, "name": filter.name, "color": filter.color_hex,
        })).collect::<Vec<_>>(),
        "undo": core.undoable_label()?,
        "redo": core.redoable_label()?,
    }))
}

/// "needs" a task that a condition rules out where you are: what it needs
/// and what it must be away from, for the browser to word.
pub(crate) fn needs(groups: &[Vec<String>], names: &HashMap<String, String>) -> Value {
    Value::Array(
        groups
            .iter()
            .map(|group| {
                let away = group.iter().all(|member| member.starts_with('!'));
                let members: Vec<&str> = group
                    .iter()
                    .map(|member| {
                        let id = member.trim_start_matches('!');
                        names.get(id).map_or("a deleted condition", String::as_str)
                    })
                    .collect();
                json!({ "away": away, "names": members })
            })
            .collect(),
    )
}

fn missing_conditions(blocked: &Blocked) -> Option<&Vec<Vec<String>>> {
    blocked.reasons.iter().find_map(|reason| match reason {
        Unavailable::MissingConditions { groups } => Some(groups),
        _ => None,
    })
}

/// The day's headings, in the order it is read: Android's `DaySectionKind`.
const SECTIONS: [(&str, &str); 6] = [
    ("running", "Running"),
    ("planned", "Planned"),
    ("overdue", "Overdue"),
    ("dueToday", "Due today"),
    ("startsToday", "Starts today"),
    ("ranked", "Nothing planned: the top of the ranking"),
];

/// The day, the dailies still owed, what to do next and what a condition
/// rules out. The day is read as the Android app reads it (`DayShaping.build`
/// in `ui/today/DayModel.kt`): the core's plan under its reasons, or the head
/// of the ranking when nothing is planned; a daily the day already holds is
/// not listed again; and the core's forecast over the day's open tasks.
fn today(open: &Open) -> Answer {
    let core = &open.core;
    let workspace = open.workspace()?;
    let now = now_ms();
    let held = core
        .focus_context(workspace.clone())?
        .map(|stored| takt_core::focus_context::focus_context_in_force(stored, now))
        .unwrap_or_default();
    let next = core.next_up(
        now,
        open.zone.clone(),
        FocusContext {
            condition_ids: held.condition_ids.clone(),
            ends_at_ms: held.available_until_ms,
            mode: held.mode,
        },
        None,
        Some(LADDER),
    )?;
    let owed = core.dailies_on(now, open.zone.clone())?;
    let names: HashMap<String, String> = core
        .conditions(workspace)?
        .into_iter()
        .map(|condition| (condition.id, condition.name))
        .collect();
    let session = core
        .active_focus_session()?
        .filter(|session| session.phase != "finished");
    let running: Option<&str> = session
        .as_ref()
        .filter(|session| session.phase == "running")
        .and_then(|session| session.active_task_id.as_deref());

    let mut ids: Vec<String> = next.day_plan.iter().map(|entry| entry.id.clone()).collect();
    ids.extend(next.ranked.iter().map(|one| one.candidate.id.clone()));
    ids.extend(next.blocked.iter().map(|one| one.candidate.id.clone()));
    let mut tasks: HashMap<String, TaskRow> = core
        .tasks_by_id(ids)?
        .into_iter()
        .map(|task| (task.id.clone(), task))
        .collect();
    for daily in &owed {
        tasks.insert(daily.task.id.clone(), daily.task.clone());
    }
    let facts = Facts::read(open, tasks.keys().cloned().collect())?;
    let progress: HashMap<String, _> = core
        .daily_progress_snapshots(
            owed.iter().map(|daily| daily.daily.id.clone()).collect(),
            now,
            open.zone.clone(),
        )?
        .into_iter()
        .map(|progress| (progress.daily_id.clone(), progress))
        .collect();
    let logged: HashMap<String, i64> = core
        .logged_work()?
        .into_iter()
        .map(|work| (work.task_id, work.seconds))
        .collect();

    let ticked = |one: &takt_core::rows::DayDaily| {
        one.contribution
            .as_ref()
            .is_some_and(|day| day.completed_at_ms.is_some())
    };
    let owed_by_task: HashMap<&str, &takt_core::rows::DayDaily> = owed
        .iter()
        .map(|daily| (daily.task.id.as_str(), daily))
        .collect();
    let needed: HashMap<&str, Value> = next
        .blocked
        .iter()
        .filter_map(|one| {
            Some((
                one.candidate.id.as_str(),
                needs(missing_conditions(one)?, &names),
            ))
        })
        .collect();
    let draw = |id: &str, reason: &str, explanation: Option<&str>| -> Option<Value> {
        let mut row = facts.row(tasks.get(id)?);
        row.insert("reason".into(), json!(reason));
        row.insert("explanation".into(), json!(explanation));
        row.insert("needs".into(), needed.get(id).cloned().unwrap_or_default());
        row.insert(
            "loggedSeconds".into(),
            json!(logged.get(id).copied().unwrap_or(0)),
        );
        if let Some(one) = owed_by_task.get(id) {
            let snapshot = progress.get(&one.daily.id);
            row.insert(
                "progress".into(),
                json!({
                    "dailyId": one.daily.id,
                    "secondsLogged": one.contribution.as_ref().map_or(0, |day| day.seconds_logged),
                    "targetSeconds": one.daily.target_seconds,
                    "timesDone": one.contribution.as_ref().map_or(0, |day| day.times_done),
                    "recent": snapshot.map(|p| p.recent_bricks.clone()),
                    "metricUnit": one.daily.metric_unit,
                    "metricDone": snapshot.and_then(|p| p.today.metric_done),
                    "metricTarget": snapshot.and_then(|p| p.today.metric_target),
                    "latestMetric": snapshot.and_then(|p| p.latest_metric_value),
                }),
            );
        }
        Some(Value::Object(row))
    };

    let entries: Vec<(&str, &str, Option<&str>)> = if next.day_plan.is_empty() {
        next.ranked
            .iter()
            .take(LADDER as usize)
            .map(|one| {
                (
                    one.candidate.id.as_str(),
                    "ranked",
                    one.explanation.as_deref(),
                )
            })
            .collect()
    } else {
        next.day_plan
            .iter()
            .map(|entry| (entry.id.as_str(), entry.reason.as_str(), None))
            .collect()
    };

    let mut shown: HashSet<&str> = HashSet::new();
    let mut sections: Vec<Vec<Value>> = vec![Vec::new(); SECTIONS.len()];
    let mut forecast = Vec::new();
    for (id, reason, explanation) in entries {
        // Finished is finished: a daily met today leaves the day as a
        // completed task does, unless it is the one being timed.
        if owed_by_task.get(id).is_some_and(|one| ticked(one)) && running != Some(id) {
            continue;
        }
        if shown.contains(id) {
            continue;
        }
        let Some(row) = draw(id, reason, explanation) else {
            continue;
        };
        shown.insert(id);
        // A block's time is stored when it ends, so the one running is added.
        let live = match &session {
            Some(session) if running == Some(id) => elapsed_seconds(session, now),
            _ => 0,
        };
        forecast.push(takt_core::shaping::DayForecastEntry {
            estimate_seconds: tasks[id].estimate_seconds,
            logged_seconds: logged.get(id).copied().unwrap_or(0) + live,
        });
        // The one being timed is Running, whatever else put it in the day.
        let under = if running == Some(id) {
            "running"
        } else {
            reason
        };
        let at = SECTIONS
            .iter()
            .position(|(kind, _)| *kind == under)
            .unwrap_or(1);
        sections[at].push(row);
    }
    let forecast = takt_core::shaping::day_forecast(forecast, now);

    let mut dailies = Vec::new();
    let mut done = Vec::new();
    for one in &owed {
        let id = one.task.id.as_str();
        let bucket = if ticked(one) {
            &mut done
        } else if shown.contains(id) {
            continue;
        } else {
            &mut dailies
        };
        bucket.extend(draw(id, "daily", None));
        shown.insert(id);
    }
    let ladder: Vec<Value> = next
        .ranked
        .iter()
        .filter(|one| !shown.contains(one.candidate.id.as_str()))
        .take(LADDER as usize)
        .filter_map(|one| draw(&one.candidate.id, &one.reason, one.explanation.as_deref()))
        .collect();
    let ruled_out: Vec<Value> = next
        .blocked
        .iter()
        .filter(|one| {
            missing_conditions(one).is_some() && !shown.contains(one.candidate.id.as_str())
        })
        .filter_map(|one| draw(&one.candidate.id, "conditions", None))
        .collect();

    let timer = match &session {
        Some(session) => {
            let task = match &session.active_task_id {
                Some(id) => core.task(id.clone())?,
                None => None,
            };
            let queued = core
                .focus_queue(session.id.clone())?
                .into_iter()
                .filter(|entry| entry.item.state == "queued")
                .filter(|entry| Some(&entry.item.task_id) != session.active_task_id.as_ref())
                .count();
            Some(json!({
                "sessionId": session.id,
                "blockId": session.active_block_id,
                "taskId": session.active_task_id,
                "title": task.map(|task| task.title),
                "onBreak": session.phase == "onBreak",
                "paused": session.paused_at_ms.is_some(),
                "elapsedSeconds": elapsed_seconds(session, now),
                "workSeconds": session.work_duration_seconds,
                "openEnded": session.open_ended,
                "queued": queued,
                "asOfMs": now,
            }))
        }
        None => None,
    };

    Ok(json!({
        "sections": SECTIONS
            .iter()
            .zip(sections)
            .filter(|(_, rows)| !rows.is_empty())
            .map(|((kind, title), rows)| json!({ "kind": kind, "title": title, "rows": rows }))
            .collect::<Vec<_>>(),
        "forecast": {
            "estimatedSeconds": forecast.estimated_seconds,
            "loggedSeconds": forecast.logged_seconds,
            "remainingSeconds": forecast.remaining_seconds,
            "unestimatedCount": forecast.unestimated_count,
            "finishAtMs": forecast.finish_at_ms,
        },
        "timer": timer,
        "dailies": dailies,
        "ladder": ladder,
        "ruledOut": ruled_out,
        "done": done,
        "holding": held.condition_ids.iter().filter_map(|id| names.get(id)).collect::<Vec<_>>(),
    }))
}

/// A scope's tasks before they are laid out: each with its depth, and where
/// it is filed on the board.
pub(crate) struct Rows {
    pub title: String,
    pub key: String,
    pub list_ids: Vec<String>,
    /// What new top-level tasks go under.
    pub root: Option<String>,
    pub tasks: Vec<(TaskRow, i64)>,
    /// The ids drawn as cards.
    pub cards: Vec<String>,
    /// What is beneath each card, where `tasks` is flat.
    pub trees: HashMap<String, Vec<(TaskRow, i64)>>,
}

impl Rows {
    /// The tasks beneath one, its own children at depth 0.
    fn beneath(&self, id: &str) -> Vec<(&TaskRow, i64)> {
        if let Some(tree) = self.trees.get(id) {
            return tree.iter().map(|(task, depth)| (task, *depth)).collect();
        }
        let Some(at) = self.tasks.iter().position(|(task, _)| task.id == id) else {
            return Vec::new();
        };
        let top = self.tasks[at].1;
        self.tasks[at + 1..]
            .iter()
            .take_while(|(_, depth)| *depth > top)
            .map(|(task, depth)| (task, depth - top - 1))
            .collect()
    }
}

pub(crate) fn rows_of(open: &Open, scope: &Scope) -> Result<Rows, Fail> {
    let core = &open.core;
    let workspace = open.workspace()?;
    let every_list = || -> Result<Vec<String>, Fail> {
        Ok(core
            .lists(workspace.clone(), false)?
            .into_iter()
            .filter(live)
            .map(|list| list.id)
            .collect())
    };
    match scope {
        Scope::List { list_id, entered } => {
            let list = core
                .list(list_id.clone())?
                .ok_or_else(|| Fail::new("gone", "That list has gone."))?;
            let title = match entered {
                Some(id) => {
                    core.task(id.clone())?
                        .ok_or_else(|| Fail::new("gone", "That list has gone."))?
                        .title
                }
                None => list.name.clone(),
            };
            let root = match entered {
                Some(id) => Some(id.clone()),
                None => core.visible_root_parent(list_id.clone())?,
            };
            let tasks: Vec<(TaskRow, i64)> = core
                .outline(list_id.clone(), root.clone())?
                .into_iter()
                .map(|item| (item.task, item.depth))
                .collect();
            let top = tasks.iter().map(|(_, depth)| *depth).min().unwrap_or(0);
            Ok(Rows {
                title,
                trees: HashMap::new(),
                key: format!("{list_id}/{}", entered.as_deref().unwrap_or("root")),
                list_ids: vec![list_id.clone()],
                root,
                cards: tasks
                    .iter()
                    .filter(|(_, depth)| *depth == top)
                    .map(|(task, _)| task.id.clone())
                    .collect(),
                tasks: tasks
                    .into_iter()
                    .map(|(task, depth)| (task, depth - top))
                    .collect(),
            })
        }
        Scope::Everything => {
            let list_ids = every_list()?;
            let read = core.combined_board(list_ids.clone(), None)?;
            let rows = takt_core::packed_rows::unpack_task_rows(&read.rows)
                .ok_or_else(|| Fail::new("refused", "The board couldn’t be read."))?;
            let pick = |packed: &[u8]| -> Vec<TaskRow> {
                packed
                    .chunks_exact(4)
                    .filter_map(|four| {
                        let at = u32::from_le_bytes([four[0], four[1], four[2], four[3]]);
                        rows.get(at as usize).cloned()
                    })
                    .collect()
            };
            let numbers = |packed: &[u8]| -> Vec<usize> {
                packed
                    .chunks_exact(4)
                    .map(|four| u32::from_le_bytes([four[0], four[1], four[2], four[3]]) as usize)
                    .collect()
            };
            // Each key is followed by where its rows end.
            let (nodes, depths) = (numbers(&read.tree_rows), numbers(&read.tree_depths));
            let mut trees = HashMap::new();
            let mut from = 0;
            for key in numbers(&read.tree_keys).chunks_exact(2) {
                if let Some(task) = rows.get(key[0]) {
                    let tree: Vec<(TaskRow, i64)> = (from..key[1])
                        .filter_map(|at| {
                            Some((rows.get(*nodes.get(at)?)?.clone(), *depths.get(at)? as i64))
                        })
                        .collect();
                    trees.insert(task.id.clone(), tree);
                }
                from = key[1];
            }
            Ok(Rows {
                title: "Everything".into(),
                trees,
                key: "everything/root".into(),
                list_ids,
                root: None,
                cards: pick(&read.board_cards)
                    .into_iter()
                    .map(|task| task.id)
                    .collect(),
                tasks: pick(&read.cards)
                    .into_iter()
                    .map(|task| (task, 0))
                    .collect(),
            })
        }
        Scope::Filter { id } => {
            let filter = core
                .filter_list(id.clone())?
                .ok_or_else(|| Fail::new("gone", "That filter has gone."))?;
            let tasks = core.filter_list_tasks(
                workspace.clone(),
                filter.definition,
                now_ms(),
                open.zone.clone(),
            )?;
            Ok(Rows {
                title: filter.name,
                trees: HashMap::new(),
                key: "everything/root".into(),
                list_ids: every_list()?,
                root: None,
                cards: tasks.iter().map(|task| task.id.clone()).collect(),
                tasks: tasks.into_iter().map(|task| (task, 0)).collect(),
            })
        }
    }
}

/// How many of each task's direct subtasks are done, and how many it has.
pub(crate) fn subtasks(tasks: &[(TaskRow, i64)]) -> HashMap<&str, (usize, usize)> {
    let mut counts: HashMap<&str, (usize, usize)> = HashMap::new();
    for (task, _) in tasks {
        if let Some(parent) = task.parent_task_id.as_deref() {
            let entry = counts.entry(parent).or_default();
            entry.1 += 1;
            entry.0 += usize::from(task.status != "open");
        }
    }
    counts
}

fn scope(open: &Open, scope: Scope) -> Answer {
    let rows = rows_of(open, &scope)?;
    let ids: Vec<String> = rows.tasks.iter().map(|(task, _)| task.id.clone()).collect();
    let buried: HashSet<String> = open.core.buried_task_ids(now_ms())?.into_iter().collect();
    let facts = Facts::read(open, ids)?;
    let counts = subtasks(&rows.tasks);
    let headings = match scope {
        Scope::List { .. } => headings(&rows, &facts, &buried),
        _ => HashMap::new(),
    };
    Ok(json!({
        "title": rows.title,
        "root": rows.root,
        "rows": rows.tasks.iter().enumerate().map(|(at, (task, depth))| {
            let mut row = facts.row(task);
            let below = rows.tasks.get(at + 1).is_some_and(|(_, next)| next > depth);
            let (done, total) = counts.get(task.id.as_str()).copied().unwrap_or_default();
            row.insert("heading".into(), json!(headings.get(&at)));
            row.insert("depth".into(), json!(depth));
            row.insert("hasChildren".into(), json!(below));
            row.insert("childrenDone".into(), json!(done));
            row.insert("children".into(), json!(total));
            row.insert("startsLater".into(), json!(buried.contains(&task.id)));
            Value::Object(row)
        }).collect::<Vec<_>>(),
    }))
}

/// The rows that start their siblings' blocked ones, and the ones that start
/// later, which the core orders after the rest. Finished rows aren't counted:
/// hidden or not, they don't change which is which.
fn headings(
    rows: &Rows,
    facts: &Facts,
    buried: &HashSet<String>,
) -> HashMap<usize, &'static str> {
    let open: Vec<usize> = (0..rows.tasks.len())
        .filter(|&at| rows.tasks[at].0.status == "open")
        .collect();
    let mut groups: HashMap<Option<&str>, u32> = HashMap::new();
    let group = open
        .iter()
        .map(|&at| {
            let next = groups.len() as u32;
            *groups
                .entry(rows.tasks[at].0.parent_task_id.as_deref())
                .or_insert(next)
        })
        .collect();
    let flagged = |set: &HashSet<String>| -> Vec<bool> {
        open.iter()
            .map(|&at| set.contains(&rows.tasks[at].0.id))
            .collect()
    };
    let labels = takt_core::shaping::sibling_section_labels(
        group,
        flagged(&facts.blocked),
        flagged(buried),
    );
    let named = |index: u32, name| (open[index as usize], name);
    labels
        .blocked
        .into_iter()
        .map(|index| named(index, "blocked"))
        .chain(labels.buried.into_iter().map(|index| named(index, "later")))
        .collect()
}

/// The board: the columns the core resolves, each card in its own.
/// `board.rs`'s `layout_board`.
fn board(open: &Open, scope: Scope) -> Answer {
    let core = &open.core;
    let rows = rows_of(open, &scope)?;
    let columns = core.board_columns(
        rows.key.clone(),
        rows.list_ids.clone(),
        now_ms(),
        open.zone.clone(),
    )?;
    let drawn: Vec<BoardColumn> = columns.columns;
    let facts = Facts::read(
        open,
        rows.tasks
            .iter()
            .chain(rows.trees.values().flatten())
            .map(|(task, _)| task.id.clone())
            .collect::<HashSet<_>>()
            .into_iter()
            .collect(),
    )?;
    let placed: HashMap<&str, &str> = columns
        .placements
        .iter()
        .map(|place| (place.task_id.as_str(), place.column_id.as_str()))
        .collect();
    let column_of = |id: &str| -> Option<usize> {
        let column = placed.get(id).copied().or_else(|| {
            facts
                .meta
                .get(id)
                .and_then(|meta| meta.kanban_column.as_deref())
        })?;
        drawn.iter().position(|one| one.id == column)
    };

    let by_id: HashMap<&str, &TaskRow> = rows
        .tasks
        .iter()
        .map(|(task, _)| (task.id.as_str(), task))
        .collect();
    let mut cards: Vec<&TaskRow> = rows
        .cards
        .iter()
        .filter_map(|id| by_id.get(id.as_str()).copied())
        .collect();
    cards.extend(cross_column(&rows, &cards, &column_of));

    let counts = subtasks(&rows.tasks);
    let mut by_column: Vec<Vec<Value>> = vec![Vec::new(); drawn.len()];
    for task in cards {
        let mut row = facts.row(task);
        let (done, total) = counts.get(task.id.as_str()).copied().unwrap_or_default();
        row.insert("childrenDone".into(), json!(done));
        row.insert("children".into(), json!(total));
        row.insert(
            "beneath".into(),
            rows.beneath(&task.id)
                .into_iter()
                .map(|(task, depth)| {
                    let mut row = facts.row(task);
                    row.insert("depth".into(), json!(depth));
                    Value::Object(row)
                })
                .collect(),
        );
        if let Some(column) = by_column.get_mut(column_of(&task.id).unwrap_or(0)) {
            column.push(Value::Object(row));
        }
    }
    Ok(json!({
        "title": rows.title,
        "key": rows.key,
        "root": rows.root,
        "ownColumns": columns.source == "own",
        "columns": drawn.iter().zip(by_column).map(|(column, cards)| json!({
            "id": column.id,
            "title": column.title,
            "rule": column.rules.is_some(),
            "cards": cards,
        })).collect::<Vec<_>>(),
    }))
}

/// Subtasks filed in another column than their card's, which stand as cards
/// of their own there, by the core's rule (`board_cross_column`).
fn cross_column<'a>(
    rows: &'a Rows,
    cards: &[&TaskRow],
    column_of: &impl Fn(&str) -> Option<usize>,
) -> Vec<&'a TaskRow> {
    let index: HashMap<&str, i32> = rows
        .tasks
        .iter()
        .enumerate()
        .map(|(at, (task, _))| (task.id.as_str(), at as i32))
        .collect();
    let is_card: HashSet<&str> = cards.iter().map(|task| task.id.as_str()).collect();
    let parents = rows
        .tasks
        .iter()
        .map(|(task, _)| {
            task.parent_task_id
                .as_deref()
                .and_then(|parent| index.get(parent))
                .copied()
                .unwrap_or(-1)
        })
        .collect();
    let filed = rows
        .tasks
        .iter()
        .map(|(task, _)| column_of(&task.id).map_or(-1, |at| at as i32))
        .collect();
    let eligible = rows
        .tasks
        .iter()
        .map(|(task, _)| {
            !is_card.contains(task.id.as_str()) && task.item_kind.as_deref() != Some("list")
        })
        .collect();
    takt_core::board_rules::board_cross_column(parents, filed, eligible, 0)
        .into_iter()
        .filter_map(|at| rows.tasks.get(at as usize).map(|(task, _)| task))
        .collect()
}

/// Everything the details pane shows of one task.
fn task(open: &Open, id: &str) -> Answer {
    let core = &open.core;
    let now = now_ms();
    let task = core
        .task(id.to_string())?
        .ok_or_else(|| Fail::new("gone", "That task has gone."))?;
    let facts = Facts::read(open, vec![task.id.clone()])?;
    let editor = core.editor_snapshot(task.id.clone())?;
    let names: HashMap<String, String> = core
        .conditions(facts.workspace.clone())?
        .into_iter()
        .map(|condition| (condition.id, condition.name))
        .collect();
    let groups = editor
        .planning
        .as_ref()
        .and_then(|planning| planning.requirement_groups.clone())
        .unwrap_or_default();
    let daily = core.daily_for_task(task.id.clone())?;
    let recent = match &daily {
        Some(daily) => core
            .daily_progress_snapshots(vec![daily.id.clone()], now, open.zone.clone())?
            .pop()
            .map(|progress| progress.recent_bricks),
        None => None,
    };
    let planned = core
        .next_up(
            now,
            open.zone.clone(),
            FocusContext::default(),
            None,
            Some(0),
        )?
        .day_plan
        .iter()
        .any(|entry| entry.id == task.id && entry.reason == "planned");
    let children = core.child_tasks(task.list_id.clone(), Some(task.id.clone()))?;
    let child_facts = Facts::read(open, children.iter().map(|task| task.id.clone()).collect())?;
    let parent = match &task.parent_task_id {
        Some(parent) => core.task(parent.clone())?,
        None => None,
    };
    let titled = |tasks: Vec<TaskRow>| -> Vec<Value> {
        tasks
            .into_iter()
            .map(|task| json!({ "id": task.id, "title": task.title }))
            .collect()
    };
    let mut row = facts.row(&task);
    row.insert("notes".into(), json!(editor.notes));
    row.insert("repeat".into(), json!(editor.metadata.recurrence_rule));
    row.insert("plannedToday".into(), json!(planned));
    row.insert("needs".into(), needs(&groups, &names));
    row.insert(
        "parent".into(),
        json!(parent.map(|parent| json!({ "id": parent.id, "title": parent.title }))),
    );
    row.insert(
        "subtasks".into(),
        Value::Array(
            children
                .iter()
                .map(|task| Value::Object(child_facts.row(task)))
                .collect(),
        ),
    );
    row.insert(
        "links".into(),
        core.task_links(task.id.clone())?
            .into_iter()
            .map(|link| json!({ "url": link.url, "title": link.title }))
            .collect(),
    );
    row.insert(
        "waitsFor".into(),
        json!(titled(core.task_blockers(task.id.clone())?)),
    );
    row.insert(
        "dailyPlan".into(),
        json!(daily.map(|daily| json!({
            "id": daily.id,
            "weekdays": (1..=7).filter(|day| daily.active_weekdays_mask & (1 << (day - 1)) != 0)
                .collect::<Vec<i64>>(),
            "intervalDays": daily.interval_days,
            "targetSeconds": daily.target_seconds,
            "metricUnit": daily.metric_unit,
            "recent": recent,
        }))),
    );
    Ok(Value::Object(row))
}

fn search(open: &Open, search: Search) -> Answer {
    if search.query.trim().is_empty() {
        return Ok(json!([]));
    }
    let hits = open
        .core
        .search_tasks(open.workspace()?, search.query, true, false, 50)?;
    let facts = Facts::read(open, hits.iter().map(|hit| hit.task.id.clone()).collect())?;
    Ok(hits
        .iter()
        .map(|hit| {
            let mut row = facts.row(&hit.task);
            row.insert("snippet".into(), json!(hit.notes_snippet));
            Value::Object(row)
        })
        .collect())
}
