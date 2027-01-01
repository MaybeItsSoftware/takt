//! Lists, folders, filters, sharing, and the outline's, board's and matrix's own writes.

mod columns;
mod matrix;
mod outline;
mod rules;
mod sharing;

use crate::engine::{Answer, Fail, Id, Open, args, now_ms, tally};
use crate::views::live;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use takt_core::CoreError;
use takt_core::conditions::{requirement_condition_id, requirement_is_negated, requirement_member};
use takt_core::lists::ListSettings;
use takt_core::records::ListRow;

#[derive(Deserialize)]
struct Switch {
    id: String,
    on: bool,
}

#[derive(Deserialize)]
struct Named {
    id: String,
    name: String,
}

#[derive(Deserialize)]
struct By {
    id: String,
    by: i32,
}

/// Where a list or folder goes: above `before_id`, or last, in `folder_id`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Place {
    id: String,
    before_id: Option<String>,
    folder_id: Option<String>,
}

#[derive(Deserialize)]
struct Priority {
    id: String,
    /// 1 the most important; absent for none.
    position: Option<i64>,
}

#[derive(Deserialize)]
struct Kind {
    id: String,
    kind: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Settings {
    id: String,
    name: String,
    color: Option<String>,
    folder_id: Option<String>,
    root_id: Option<String>,
}

/// One thing a list needs: any of its conditions, or to be away from them.
#[derive(Deserialize)]
struct Need {
    away: bool,
    ids: Vec<String>,
}

#[derive(Deserialize)]
struct Needs {
    id: String,
    needs: Vec<Need>,
}

/// `None` when the call isn't one of these.
pub(crate) fn call(open: &Open, method: &str, value: Value) -> Option<Answer> {
    for part in [
        outline::call,
        columns::call,
        matrix::call,
        rules::call,
        sharing::call,
    ] {
        if let Some(answer) = part(open, method, value.clone()) {
            return Some(answer);
        }
    }
    match method {
        "view.shelf" => Some(shelf(open)),
        "view.list" => Some(args(value).and_then(|list: Id| list_settings(open, &list.id))),
        "view.folder" => Some(args(value).and_then(|folder: Id| parents(open, folder.id))),
        _ => write(open, method, value),
    }
}

fn done(result: Result<(), CoreError>) -> Answer {
    result?;
    Ok(Value::Null)
}

fn write(open: &Open, method: &str, value: Value) -> Option<Answer> {
    let core = &open.core;
    let now = now_ms();
    Some(match method {
        "list.restore" => {
            args(value).and_then(|list: Id| done(core.set_list_archived(list.id, false, now)))
        }
        "list.delete" => args(value).and_then(|list: Id| {
            let gone = core.delete_list(list.id)?;
            Ok(json!({ "tasks": gone.tasks_deleted }))
        }),
        "list.complete" => {
            args(value).and_then(|to: Switch| done(core.set_list_completed(to.id, to.on, now)))
        }
        "list.place" => args(value)
            .and_then(|to: Place| done(core.place_list(to.id, to.before_id, to.folder_id, now))),
        "list.shift" => {
            args(value).and_then(|to: By| done(core.move_list_within_folder(to.id, to.by, now)))
        }
        "list.prioritise" => args(value)
            .and_then(|to: Priority| done(core.set_list_priority(to.id, to.position, now))),
        "list.save" => args(value).and_then(|settings: Settings| save_list(open, settings)),
        "list.needs" => args(value).and_then(|needs: Needs| {
            let groups = needs
                .needs
                .into_iter()
                .filter(|need| !need.ids.is_empty())
                .map(|need| {
                    need.ids
                        .into_iter()
                        .map(|id| requirement_member(id, need.away))
                        .collect()
                })
                .collect();
            core.set_list_requirements(needs.id, groups, now)?;
            Ok(Value::Null)
        }),
        // A list becomes a task in the Inbox, its tasks beneath it.
        "list.toTask" => {
            args(value).and_then(|list: Id| Ok(json!(core.convert_list_to_task(list.id, now)?)))
        }
        "folder.rename" => args(value)
            .and_then(|folder: Named| done(core.rename_folder(folder.id, folder.name, now))),
        "folder.delete" => args(value).and_then(|folder: Id| done(core.delete_folder(folder.id))),
        "folder.place" => args(value)
            .and_then(|to: Place| done(core.place_folder(to.id, to.before_id, to.folder_id, now))),
        "folder.shift" => {
            args(value).and_then(|to: By| done(core.move_folder_within_siblings(to.id, to.by, now)))
        }
        "task.kind" => {
            args(value).and_then(|to: Kind| done(core.set_item_kind(to.id, to.kind, now)))
        }
        // The branch leaves its list and becomes one in the sidebar.
        "task.extract" => args(value)
            .and_then(|task: Id| Ok(json!(core.move_task_to_folder(task.id, None, now)?))),
        "nested.pin" => args(value)
            .and_then(|to: Switch| done(core.set_nested_list_promoted(to.id, to.on, now))),
        "nested.archive" => args(value)
            .and_then(|to: Switch| done(core.set_nested_list_archived(to.id, to.on, now))),
        _ => return None,
    })
}

fn listed(open: &Open, id: &str) -> Result<ListRow, Fail> {
    open.core
        .list(id.to_string())?
        .ok_or_else(|| Fail::new("gone", "That list has gone."))
}

/// What is out of the sidebar: archived lists, nested ones too, and
/// completed ones.
fn shelf(open: &Open) -> Answer {
    let core = &open.core;
    let lists = core.lists(open.workspace()?, true)?;
    let ids = lists.iter().map(|list| list.id.clone()).collect();
    let index = core.sidebar_index_with_open_counts(ids)?;
    let counts = tally(index.open_counts);
    let names: HashMap<&str, &str> = lists
        .iter()
        .map(|list| (list.id.as_str(), list.name.as_str()))
        .collect();
    let mut away: Vec<&ListRow> = lists.iter().filter(|list| !live(list)).collect();
    away.sort_by_key(|list| std::cmp::Reverse(list.updated_at_ms));
    Ok(json!({
        "lists": away.iter().map(|list| json!({
            "id": list.id,
            "name": list.name,
            "color": list.color_hex,
            "archived": list.is_archived,
            "completed": list.completed_at_ms.is_some(),
            "open": counts.get(&list.id).copied().unwrap_or(0),
        })).collect::<Vec<_>>(),
        "nested": index.archived_nested_lists.iter().map(|task| json!({
            "id": task.id,
            "name": task.title,
            "listName": names.get(task.list_id.as_str()),
        })).collect::<Vec<_>>(),
    }))
}

fn list_settings(open: &Open, id: &str) -> Answer {
    let core = &open.core;
    let list = listed(open, id)?;
    let roots = core.visible_root_candidates(id.to_string())?;
    Ok(json!({
        "id": list.id,
        "name": list.name,
        "color": list.color_hex,
        "folderId": list.folder_id,
        "inbox": list.system_role.as_deref() == Some("inbox"),
        "rootId": list.visible_root_task_id,
        "roots": roots.iter().map(|task| json!({ "id": task.id, "title": task.title }))
            .collect::<Vec<_>>(),
        "needs": list.requirement_groups.iter().map(|group| json!({
            "away": group.iter().all(|member| requirement_is_negated(member.clone())),
            "ids": group.iter().map(|member| requirement_condition_id(member.clone()))
                .collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "conditions": core.conditions(open.workspace()?)?.iter().map(|condition| json!({
            "id": condition.id,
            "name": condition.name,
            "archived": condition.is_archived,
        })).collect::<Vec<_>>(),
    }))
}

fn save_list(open: &Open, settings: Settings) -> Answer {
    let list = listed(open, &settings.id)?;
    done(open.core.save_list_settings(
        settings.id,
        ListSettings {
            name: settings.name,
            colour_hex: settings.color,
            folder_id: settings.folder_id,
            is_archived: list.is_archived,
            visible_root_task_id: settings.root_id,
        },
        now_ms(),
    ))
}

/// Where a folder can go: anywhere but inside itself.
fn parents(open: &Open, id: String) -> Answer {
    Ok(json!({
        "parents": open.core.valid_parent_folders(id)?.iter().map(|folder| json!({
            "id": folder.id, "name": folder.name,
        })).collect::<Vec<_>>(),
    }))
}
