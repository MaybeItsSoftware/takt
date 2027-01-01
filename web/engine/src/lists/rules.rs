//! Filter lists, and the rules they and a board's columns are made of.

use crate::engine::{Answer, Fail, Id, Open, args, now_ms};
use crate::views::{Scope, live};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use takt_core::filter_lists::{
    FilterDefinition, FilterListRow, describe_filter_definition, filter_rule_catalog,
    validate_filter_definition,
};

/// Whose rules the editor opens with.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Of {
    filter_id: Option<String>,
    scope: Option<Scope>,
    column_id: Option<String>,
}

#[derive(Deserialize)]
struct Saved {
    id: Option<String>,
    name: String,
    definition: FilterDefinition,
}

#[derive(Deserialize)]
struct Named {
    id: String,
    name: String,
}

#[derive(Deserialize)]
struct Moved {
    id: String,
    index: u32,
}

#[derive(Deserialize)]
struct Written {
    definition: FilterDefinition,
}

pub(super) fn call(open: &Open, method: &str, value: Value) -> Option<Answer> {
    let core = &open.core;
    let now = now_ms();
    Some(match method {
        "view.rules" => args(value).and_then(|of: Of| editor(open, of)),
        "view.describeRules" => args(value).and_then(|written: Written| read(open, written)),
        "filter.save" => args(value).and_then(|saved: Saved| {
            let row = match saved.id {
                Some(id) => {
                    let old = filter(open, &id)?;
                    core.update_filter_list(
                        id,
                        saved.name,
                        old.icon,
                        old.color_hex,
                        saved.definition,
                        now,
                    )?
                }
                None => core.create_filter_list(
                    open.workspace()?,
                    saved.name,
                    None,
                    None,
                    saved.definition,
                    now,
                )?,
            };
            Ok(json!(row.id))
        }),
        "filter.rename" => args(value).and_then(|to: Named| {
            core.rename_filter_list(to.id, to.name, now)?;
            Ok(Value::Null)
        }),
        "filter.delete" => args(value).and_then(|one: Id| {
            core.delete_filter_list(one.id)?;
            Ok(Value::Null)
        }),
        "filter.move" => args(value).and_then(|to: Moved| {
            core.move_filter_list(to.id, to.index, now)?;
            Ok(Value::Null)
        }),
        _ => return None,
    })
}

fn filter(open: &Open, id: &str) -> Result<FilterListRow, Fail> {
    open.core
        .filter_list(id.to_string())?
        .ok_or_else(|| Fail::new("gone", "That filter has gone."))
}

/// What rules being written would show, or what is wrong with them.
fn read(open: &Open, written: Written) -> Answer {
    let definition = match validate_filter_definition(written.definition) {
        Ok(definition) => definition,
        Err(problem) => return Ok(json!({ "problem": problem.to_string() })),
    };
    let found = open.core.filter_list_tasks(
        open.workspace()?,
        definition.clone(),
        now_ms(),
        open.zone.clone(),
    )?;
    Ok(json!({ "text": describe(open, definition)?, "count": found.len() }))
}

/// The rules in words. Some hold ids, which mean nothing to read, so those
/// are named first.
fn describe(open: &Open, mut definition: FilterDefinition) -> Result<String, Fail> {
    let workspace = open.workspace()?;
    let lists = open.core.lists(workspace.clone(), true)?;
    let folders = open.core.folders(workspace)?;
    let columns = columns(open, None)?;
    for rule in &mut definition.rules {
        let value = rule.value.clone();
        rule.value = match rule.field.as_str() {
            "list" => value
                .split(',')
                .map(|id| {
                    lists
                        .iter()
                        .find(|one| one.id == id)
                        .map_or("a deleted list", |one| one.name.as_str())
                })
                .collect::<Vec<_>>()
                .join(" or "),
            "folder" => folders
                .iter()
                .find(|one| one.id == value)
                .map_or("a deleted folder".into(), |one| one.name.clone()),
            "column" => columns
                .iter()
                .find(|(id, _)| *id == value)
                .map_or(value, |(_, title)| title.clone()),
            _ => value,
        };
    }
    Ok(describe_filter_definition(definition))
}

/// Column ids and titles to choose from, as `scope`'s board has them.
fn columns(open: &Open, scope: Option<&Scope>) -> Result<Vec<(String, String)>, Fail> {
    let (_, board) = super::columns::read(open, scope.unwrap_or(&Scope::Everything))?;
    Ok(board
        .columns
        .into_iter()
        .map(|column| (column.id, column.title))
        .collect())
}

fn editor(open: &Open, of: Of) -> Answer {
    let core = &open.core;
    let workspace = open.workspace()?;
    let (name, definition) = match (&of.filter_id, &of.scope, &of.column_id) {
        (Some(id), ..) => {
            let row = filter(open, id)?;
            (row.name, row.definition)
        }
        (None, Some(scope), Some(id)) => {
            let (_, board) = super::columns::read(open, scope)?;
            let column = board
                .layout
                .into_iter()
                .chain(board.columns)
                .find(|column| &column.id == id)
                .ok_or_else(|| Fail::new("gone", "That column has gone."))?;
            (column.title, column.rules.unwrap_or_default())
        }
        _ => (String::new(), FilterDefinition::default()),
    };
    let lists: Vec<_> = core
        .lists(workspace.clone(), false)?
        .into_iter()
        .filter(live)
        .collect();
    let tasks = core.tasks_in_lists(lists.iter().map(|list| list.id.clone()).collect())?;
    let tags: BTreeSet<String> = core
        .metadata_for_tasks(tasks.into_iter().map(|task| task.id).collect())?
        .iter()
        .flat_map(|meta| serde_json::from_str::<Vec<String>>(&meta.tags_json).unwrap_or_default())
        .collect();
    let named = |id: &str, name: &str| json!({ "id": id, "name": name });
    Ok(json!({
        "name": name,
        "definition": definition,
        "fields": filter_rule_catalog().iter().map(|field| json!({
            "field": field.field,
            "label": field.label,
            "ops": field.ops.iter().map(|op| json!({
                "op": op.op, "label": op.label, "value": op.value_kind,
            })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "lists": lists.iter().map(|one| named(&one.id, &one.name)).collect::<Vec<_>>(),
        "folders": core.folders(workspace)?.iter().map(|one| named(&one.id, &one.name))
            .collect::<Vec<_>>(),
        "columns": columns(open, of.scope.as_ref())?.iter().map(|(id, title)| named(id, title))
            .collect::<Vec<_>>(),
        "tags": tags,
    }))
}
