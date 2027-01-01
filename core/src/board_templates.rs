//! Board templates: a named set of columns put on a list's board in one step.
//!
//! One is built in, "Build queue". The rest are saved from a board, and kept
//! as `preferences` rows (`board.template.<id>`, the name and columns as
//! JSON), as places are: every released client already stores and syncs a
//! preference it has no use for, so nothing about the sync format changes. A
//! deleted one is cleared to NULL, and like other preferences saving and
//! deleting are outside the undo journal. Applying one is a board edit and a
//! card move, both journalled, and is one undo step.

use rusqlite::{Connection, Transaction, params};
use serde_json::{Value, json};

use crate::CoreError;
use crate::board_columns::{
    self, BoardColumn, TODAY_COLUMN_ID, WAITING_COLUMN_ID, columns_json, descendants, layout,
    parse_columns, save_layout, scoped, stored_layout,
};
use crate::journal;
use crate::setup::set_preference;
use crate::workspace::CoreWorkspace;

const PREFIX: &str = "board.template.";
/// The built-in template's id.
pub const BUILD_QUEUE_TEMPLATE_ID: &str = "build-queue";

/// A named set of columns.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct BoardTemplate {
    pub id: String,
    pub name: String,
    pub columns: Vec<BoardColumn>,
    /// Comes with Takt, so it cannot be deleted or saved over.
    pub built_in: bool,
}

/// The templates that come with Takt. The column ids are stable: automations
/// file cards by them.
fn built_in() -> Vec<BoardTemplate> {
    let columns = [
        ("backlog", "To do"),
        ("in-progress", "Building"),
        (board_columns::WAITING_COLUMN_ID, "Test me"),
        ("blocked", "Blocked"),
    ]
    .iter()
    .map(|(id, title)| BoardColumn {
        id: (*id).into(),
        title: (*title).into(),
        rules: None,
    })
    .collect();
    vec![BoardTemplate {
        id: BUILD_QUEUE_TEMPLATE_ID.into(),
        name: "Build queue".into(),
        columns,
        built_in: true,
    }]
}

/// The built-in templates, then the saved ones by name.
pub fn board_templates(connection: &Connection) -> Result<Vec<BoardTemplate>, CoreError> {
    let mut statement = connection.prepare(
        "SELECT substr(key, length(?1) + 1), value FROM preferences
         WHERE substr(key, 1, length(?1)) = ?1 AND value IS NOT NULL",
    )?;
    let rows = statement.query_map(params![PREFIX], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    let mut saved = Vec::new();
    for row in rows {
        let (id, value) = row?;
        // One that does not read (a newer build's, say) is left alone.
        let Ok(value) = serde_json::from_str::<Value>(&value) else {
            continue;
        };
        let name = value.get("name").and_then(Value::as_str);
        let columns = value
            .get("columns")
            .and_then(|columns| parse_columns(&columns.to_string()));
        if let (Some(name), Some(columns)) = (name, columns) {
            saved.push(BoardTemplate {
                id,
                name: name.to_string(),
                columns,
                built_in: false,
            });
        }
    }
    saved.sort_by(|a, b| (a.name.to_lowercase(), &a.id).cmp(&(b.name.to_lowercase(), &b.id)));
    let mut all = built_in();
    all.extend(saved);
    Ok(all)
}

fn refused(detail: impl Into<String>) -> CoreError {
    CoreError::ColumnRefused {
        detail: detail.into(),
    }
}

fn template(connection: &Connection, id: &str) -> Result<BoardTemplate, CoreError> {
    board_templates(connection)?
        .into_iter()
        .find(|template| template.id == id)
        .ok_or_else(|| refused("That template is not here any more."))
}

/// Saves the columns of board `key` as a template called `name`, replacing
/// the saved one of that name. Returns its id.
pub fn save_board_template(
    transaction: &Transaction,
    key: &str,
    name: &str,
    now_ms: i64,
) -> Result<String, CoreError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(CoreError::EmptyName);
    }
    let lowered = name.to_lowercase();
    let existing = board_templates(transaction)?
        .into_iter()
        .find(|template| template.name.to_lowercase() == lowered);
    let id = match existing {
        Some(template) if template.built_in => {
            return Err(refused(format!(
                "“{}” comes with Takt. Save under another name.",
                template.name
            )));
        }
        Some(template) => template.id,
        None => uuid::Uuid::new_v4().to_string(),
    };
    let (columns, _) = layout(transaction, key)?;
    let columns: Value = serde_json::from_str(&columns_json(&columns))
        .map_err(|error| refused(error.to_string()))?;
    let value = json!({ "name": name, "columns": columns }).to_string();
    set_preference(transaction, &format!("{PREFIX}{id}"), Some(&value), now_ms)?;
    Ok(id)
}

/// Deletes a saved template. Boards it was applied to keep their columns.
pub fn delete_board_template(
    transaction: &Transaction,
    id: &str,
    now_ms: i64,
) -> Result<(), CoreError> {
    if template(transaction, id)?.built_in {
        return Err(refused("A built-in template cannot be deleted."));
    }
    set_preference(transaction, &format!("{PREFIX}{id}"), None, now_ms)?;
    Ok(())
}

/// Gives list board `key` the columns of template `id`. Cards filed in a
/// column the template lacks move to its first column that takes filed cards.
/// Nothing moves out of Today or Waiting on, whose tasks stay planned or
/// waiting; a board without that column draws them in its first. Nothing is
/// deleted. Returns how many cards moved.
pub fn apply_board_template(
    transaction: &Transaction,
    key: &str,
    id: &str,
    now_ms: i64,
) -> Result<u32, CoreError> {
    let Some((list, scope)) = scoped(key) else {
        return Err(refused("A template goes on one list's board."));
    };
    let template = template(transaction, id)?;
    let keeps = |column: &str| template.columns.iter().any(|c| c.id == column);
    let first = template
        .columns
        .iter()
        .find(|column| column.rules.is_none())
        .or_else(|| template.columns.first())
        .ok_or_else(|| refused("A board keeps at least one column."))?;

    let mut statement = transaction.prepare(
        "SELECT t.id, m.kanbanColumn FROM tasks t JOIN task_metadata m ON m.taskId = t.id
         WHERE m.kanbanColumn IS NOT NULL AND t.listId = ?1",
    )?;
    let filed: Vec<(String, String)> = statement
        .query_map([list], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<_, _>>()?;

    let within = match scope {
        "root" => None,
        task => Some(descendants(transaction, task)?),
    };
    let mut moving: Vec<String> = filed
        .into_iter()
        .filter(|(task, column)| {
            !keeps(column)
                && column != TODAY_COLUMN_ID
                && column != WAITING_COLUMN_ID
                && within.as_ref().is_none_or(|within| within.contains(task))
        })
        .map(|(task, _)| task)
        .collect();

    // A board entered on a task beneath this one may have columns of its own.
    // Cards filed in those are on that board, which is not being changed.
    let mut statement = transaction.prepare(
        "SELECT t.id FROM kanban_boards k JOIN tasks t ON k.id = ?1 || '/' || t.id
         WHERE t.listId = ?1",
    )?;
    let entered: Vec<String> = statement
        .query_map([list], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    for task in entered {
        let inside = within.as_ref().is_none_or(|within| within.contains(&task));
        if !inside {
            continue;
        }
        let Some(own) = stored_layout(transaction, &format!("{list}/{task}"))? else {
            continue;
        };
        let beneath = descendants(transaction, &task)?;
        let mut kept = Vec::new();
        for id in &moving {
            let column: String = transaction.query_row(
                "SELECT kanbanColumn FROM task_metadata WHERE taskId = ?1",
                [id],
                |row| row.get(0),
            )?;
            if !(beneath.contains(id) && own.iter().any(|c| c.id == column)) {
                kept.push(id.clone());
            }
        }
        moving = kept;
    }

    let moved = moving.len() as u32;
    if !moving.is_empty() {
        crate::tasks::set_kanban_column(transaction, &moving, Some(&first.id), now_ms)?;
    }
    save_layout(transaction, key, &template.columns)?;
    Ok(moved)
}

#[uniffi::export]
impl CoreWorkspace {
    /// The built-in templates, then the saved ones.
    pub fn board_templates(&self) -> Result<Vec<BoardTemplate>, CoreError> {
        board_templates(&self.read())
    }

    /// Saves a board's columns as a template. Returns its id.
    pub fn save_board_template(
        &self,
        key: String,
        name: String,
        now_ms: i64,
    ) -> Result<String, CoreError> {
        self.unjournalled(|tx| save_board_template(tx, &key, &name, now_ms))
    }

    /// Deletes a saved template.
    pub fn delete_board_template(&self, id: String, now_ms: i64) -> Result<(), CoreError> {
        self.unjournalled(|tx| delete_board_template(tx, &id, now_ms))
    }

    /// Puts a template on a list's board, as one "Apply Template" step.
    /// Returns how many cards moved to the first column.
    pub fn apply_board_template(
        &self,
        key: String,
        template_id: String,
        now_ms: i64,
    ) -> Result<u32, CoreError> {
        journal::journalled(&mut self.lock(), "Apply Template", |tx| {
            apply_board_template(tx, &key, &template_id, now_ms)
        })
    }
}

#[cfg(test)]
mod tests;
