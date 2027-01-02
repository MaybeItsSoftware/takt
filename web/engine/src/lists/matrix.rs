//! The matrix: a scope's cards by how urgent and how important they are.

use crate::engine::{Answer, Open, args, now_ms};
use crate::views::{Facts, Scope, rows_of, subtasks};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use takt_core::board_rules::{matrix_arrangement, matrix_quadrant};
use takt_core::records::TaskRow;
use takt_core::rows::MetadataRow;

/// What each quarter is stored as when a task is put in it, as Android does:
/// do now, schedule, delegate, eliminate.
const QUARTERS: [(i64, i64); 4] = [(1, 1), (0, 1), (1, 0), (0, 0)];

#[derive(Deserialize)]
struct Put {
    id: String,
    /// Absent to take it off.
    quarter: Option<usize>,
    /// The quarter's tasks as they should now read.
    #[serde(default)]
    order: Vec<String>,
}

pub(super) fn call(open: &Open, method: &str, value: Value) -> Option<Answer> {
    Some(match method {
        "view.matrix" => args(value).and_then(|scope: Scope| view(open, &scope)),
        "matrix.place" => args(value).and_then(|put: Put| place(open, put)),
        _ => return None,
    })
}

fn view(open: &Open, scope: &Scope) -> Answer {
    let rows = rows_of(open, scope)?;
    let by_id: HashMap<&str, &TaskRow> = rows
        .tasks
        .iter()
        .map(|(task, _)| (task.id.as_str(), task))
        .collect();
    let cards: Vec<&TaskRow> = rows
        .cards
        .iter()
        .filter_map(|id| by_id.get(id.as_str()).copied())
        .collect();
    let facts = Facts::read(open, cards.iter().map(|task| task.id.clone()).collect())?;
    let counts = subtasks(&rows.tasks);
    let axis = |pick: fn(&MetadataRow) -> Option<i64>| -> Vec<Option<i32>> {
        cards
            .iter()
            .map(|task| Some(pick(facts.meta.get(&task.id)?)? as i32))
            .collect()
    };
    let laid = matrix_arrangement(
        axis(|meta| meta.matrix_urgency),
        axis(|meta| meta.matrix_importance),
        axis(|meta| meta.matrix_rank),
    );
    let draw = |indices: &[u32]| -> Vec<Value> {
        indices
            .iter()
            .map(|&index| {
                let task = cards[index as usize];
                let mut row = facts.row(task);
                let (done, total) = counts.get(task.id.as_str()).copied().unwrap_or_default();
                row.insert("childrenDone".into(), json!(done));
                row.insert("children".into(), json!(total));
                Value::Object(row)
            })
            .collect()
    };
    Ok(json!({
        "title": rows.title,
        "unplaced": draw(&laid.unplaced),
        "quarters": laid.quadrants.iter().map(|quarter| draw(quarter)).collect::<Vec<_>>(),
    }))
}

fn place(open: &Open, put: Put) -> Answer {
    let core = &open.core;
    let now = now_ms();
    let Some(&(mut urgency, mut importance)) = put.quarter.and_then(|at| QUARTERS.get(at)) else {
        core.set_matrix_position(put.id, None, None, now)?;
        return Ok(Value::Null);
    };
    // Moved within its quarter, it keeps the exact point the Mac gave it.
    if let Some(meta) = core.metadata_for_tasks(vec![put.id.clone()])?.pop()
        && let (Some(u), Some(i)) = (meta.matrix_urgency, meta.matrix_importance)
        && matrix_quadrant(Some(u as i32), Some(i as i32)).map(|at| at as usize) == put.quarter
    {
        (urgency, importance) = (u, i);
    }
    core.place_in_matrix(put.id, urgency, importance, put.order, now)?;
    Ok(Value::Null)
}
