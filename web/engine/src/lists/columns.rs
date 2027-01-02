//! Editing a board's columns. A board's layout is saved whole, hidden
//! columns included, as `desktop/src/state/columns.rs` and Android's
//! `BoardShaping` save it.

use crate::engine::{Answer, Fail, Open, args, now_ms};
use crate::views::{Rows, Scope, rows_of};
use serde::Deserialize;
use serde_json::Value;
use takt_core::board_columns::{BoardColumn, BoardColumns};
use takt_core::board_rules::board_column_id;
use takt_core::filter_lists::{FilterDefinition, validate_filter_definition};

#[derive(Deserialize)]
struct Board {
    scope: Scope,
}

#[derive(Deserialize)]
struct Add {
    scope: Scope,
    name: String,
    /// The column it goes after; absent for the end.
    after: Option<String>,
}

#[derive(Deserialize)]
struct Rename {
    scope: Scope,
    id: String,
    name: String,
}

#[derive(Deserialize)]
struct Shift {
    scope: Scope,
    id: String,
    by: i64,
}

#[derive(Deserialize)]
struct One {
    scope: Scope,
    id: String,
}

#[derive(Deserialize)]
struct Rules {
    scope: Scope,
    id: String,
    definition: FilterDefinition,
}

pub(super) fn call(open: &Open, method: &str, value: Value) -> Option<Answer> {
    Some(match method {
        "column.add" => args(value).and_then(|add: Add| {
            let (rows, board) = read(open, &add.scope)?;
            let mut layout = board.layout;
            let taken = layout.iter().chain(&board.columns);
            let id = board_column_id(add.name.clone(), taken.map(|one| one.id.clone()).collect());
            let at = add
                .after
                .and_then(|id| layout.iter().position(|one| one.id == id))
                .map_or(layout.len(), |at| at + 1);
            layout.insert(
                at,
                BoardColumn {
                    id,
                    title: add.name,
                    rules: None,
                },
            );
            save(open, rows, layout, "Add Column")
        }),
        "column.rename" => args(value).and_then(|to: Rename| {
            let (rows, board) = read(open, &to.scope)?;
            let (mut layout, at) = with_drawn(board, &to.id)?;
            layout[at].title = to.name;
            save(open, rows, layout, "Rename Column")
        }),
        "column.shift" => args(value).and_then(|to: Shift| shift(open, to)),
        "column.rules" => args(value).and_then(|to: Rules| {
            let (rows, board) = read(open, &to.scope)?;
            let (mut layout, at) = with_drawn(board, &to.id)?;
            let definition = validate_filter_definition(to.definition)?;
            // With no rules it is a column tasks are filed in again.
            layout[at].rules = (!definition.rules.is_empty()).then_some(definition);
            save(open, rows, layout, "Edit Column Rules")
        }),
        "column.delete" => args(value).and_then(|one: One| delete(open, one)),
        "columns.default" => args(value).and_then(|board: Board| {
            let rows = rows_of(open, &board.scope)?;
            open.core.make_default_board_columns(rows.key)?;
            Ok(Value::Null)
        }),
        "columns.reset" => args(value).and_then(|board: Board| {
            let rows = rows_of(open, &board.scope)?;
            open.core.reset_board_columns(rows.key)?;
            Ok(Value::Null)
        }),
        _ => return None,
    })
}

pub(super) fn read(open: &Open, scope: &Scope) -> Result<(Rows, BoardColumns), Fail> {
    let rows = rows_of(open, scope)?;
    let board = open.core.board_columns(
        rows.key.clone(),
        rows.list_ids.clone(),
        now_ms(),
        open.zone.clone(),
    )?;
    Ok((rows, board))
}

fn save(open: &Open, rows: Rows, layout: Vec<BoardColumn>, label: &str) -> Answer {
    if layout.iter().any(|column| column.title.trim().is_empty()) {
        return Err(Fail::new("refused", "A column needs a name."));
    }
    open.core
        .set_board_columns(rows.key, layout, Vec::new(), None, label.into(), now_ms())?;
    Ok(Value::Null)
}

/// The layout and where `id` is in it. A column drawn only because cards are
/// filed in it joins the layout, as on Android.
fn with_drawn(board: BoardColumns, id: &str) -> Result<(Vec<BoardColumn>, usize), Fail> {
    let mut layout = board.layout;
    if let Some(at) = layout.iter().position(|one| one.id == id) {
        return Ok((layout, at));
    }
    let drawn = board
        .columns
        .into_iter()
        .find(|one| one.id == id)
        .ok_or_else(|| Fail::new("gone", "That column has gone."))?;
    layout.push(drawn);
    let at = layout.len() - 1;
    Ok((layout, at))
}

/// Past its neighbour as drawn, stepping over any hidden between them.
fn shift(open: &Open, to: Shift) -> Answer {
    let (rows, board) = read(open, &to.scope)?;
    let neighbour = board
        .columns
        .iter()
        .position(|one| one.id == to.id)
        .and_then(|at| usize::try_from(at as i64 + to.by).ok())
        .and_then(|at| board.columns.get(at))
        .map(|one| one.id.clone());
    let Some(neighbour) = neighbour else {
        return Ok(Value::Null);
    };
    let mut layout = board.layout;
    for column in board.columns {
        let wanted = column.id == to.id || column.id == neighbour;
        if wanted && !layout.iter().any(|one| one.id == column.id) {
            layout.push(column);
        }
    }
    let Some(from) = layout.iter().position(|one| one.id == to.id) else {
        return Ok(Value::Null);
    };
    let moving = layout.remove(from);
    let beside = layout
        .iter()
        .position(|one| one.id == neighbour)
        .unwrap_or(layout.len());
    layout.insert(if to.by > 0 { beside + 1 } else { beside }, moving);
    save(open, rows, layout, "Move Column")
}

/// Its cards go to the first column tasks are filed in, in the same step.
fn delete(open: &Open, one: One) -> Answer {
    let (rows, board) = read(open, &one.scope)?;
    if board.columns.len() <= 1 {
        return Err(Fail::new("refused", "A board keeps at least one column."));
    }
    let to = board
        .layout
        .iter()
        .chain(&board.columns)
        .find(|column| column.id != one.id && column.rules.is_none())
        .map(|column| column.id.clone());
    if board.layout.iter().any(|column| column.id == one.id) {
        open.core
            .delete_board_column(rows.key, rows.list_ids, one.id, to, now_ms())?;
        return Ok(Value::Null);
    }
    // Drawn only for the cards filed in it, so moving them is removing it.
    let filed = open
        .core
        .metadata_for_tasks(rows.tasks.into_iter().map(|(task, _)| task.id).collect())?
        .into_iter()
        .filter(|meta| meta.kanban_column.as_deref() == Some(one.id.as_str()))
        .map(|meta| meta.task_id)
        .collect();
    open.core.set_kanban_column(filed, to, now_ms())?;
    Ok(Value::Null)
}
