//! Where a dragged row lands in an outline.

use crate::engine::{Answer, Fail, Open, args, now_ms};
use crate::views::{Scope, rows_of};
use serde::Deserialize;
use serde_json::{Value, json};
use takt_core::records::TaskRow;
use takt_core::shaping::{OutlineDropPlan, OutlineDropRow, outline_drop_plan};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Drop {
    scope: Scope,
    /// The rows drawn, top to bottom.
    drawn: Vec<String>,
    id: String,
    /// The row it was dropped above; absent for the end.
    before_id: Option<String>,
    /// Levels it was pulled in (or out, below zero) on the way.
    #[serde(default)]
    pull: i64,
}

struct Landing {
    parent: Option<String>,
    before: Option<String>,
    depth: i64,
}

pub(super) fn call(open: &Open, method: &str, value: Value) -> Option<Answer> {
    Some(match method {
        "view.drop" => args(value).and_then(|drop: Drop| {
            Ok(match land(open, &drop)? {
                Some(to) => json!({ "depth": to.depth, "parentId": to.parent }),
                None => Value::Null,
            })
        }),
        "outline.drop" => args(value).and_then(|drop: Drop| {
            let Some(to) = land(open, &drop)? else {
                return Ok(Value::Null);
            };
            let Scope::List { list_id, .. } = drop.scope else {
                return Ok(Value::Null);
            };
            let core = &open.core;
            let now = now_ms();
            let from = core
                .task(drop.id.clone())?
                .and_then(|task| task.parent_task_id);
            let moves = from != to.parent;
            if moves {
                let top = to.parent.is_none();
                core.move_task(drop.id.clone(), list_id, to.parent, top, now)?;
            }
            // Only siblings can be put in order, so into another's children
            // at a place is two steps to undo, as on the phones.
            match to.before {
                Some(before) => core.move_task_before(drop.id, before, None, now)?,
                None if !moves => core.move_task_within_siblings(drop.id, i32::MAX / 2, now)?,
                None => {}
            }
            Ok(Value::Null)
        }),
        _ => return None,
    })
}

/// Let go straight above or below, it lands where the core says the phones
/// put it. Pulled sideways, it takes the depth it was pulled to, between
/// what the rows above and below allow.
fn land(open: &Open, drop: &Drop) -> Result<Option<Landing>, Fail> {
    let all = rows_of(open, &drop.scope)?;
    let rows: Vec<(TaskRow, i64)> = drop
        .drawn
        .iter()
        .filter_map(|id| all.tasks.iter().find(|(task, _)| &task.id == id).cloned())
        .collect();
    let at = |id: &str| rows.iter().position(|(task, _)| task.id == id);
    let Some(from) = at(&drop.id) else {
        return Ok(None);
    };
    let to = match &drop.before_id {
        Some(before) => match at(before) {
            Some(to) => to,
            None => return Ok(None),
        },
        None => rows.len(),
    };
    let depth = rows[from].1;
    let end = (from + 1..rows.len())
        .find(|&next| rows[next].1 <= depth)
        .unwrap_or(rows.len());
    if to > from && to < end {
        return Ok(None);
    }
    if drop.pull == 0 {
        let plan = outline_drop_plan(
            rows.iter()
                .map(|(task, depth)| OutlineDropRow {
                    depth: (*depth).max(0) as u32,
                    parent_id: task.parent_task_id.clone(),
                    list_id: task.list_id.clone(),
                })
                .collect(),
            from as u32,
            to as u32,
        );
        let beside = |index: usize, before: bool| Landing {
            parent: rows[index].0.parent_task_id.clone(),
            before: before.then(|| rows[index].0.id.clone()),
            depth: rows[index].1,
        };
        return Ok(plan.map(|plan| match plan {
            OutlineDropPlan::Before { target } => beside(target as usize, true),
            OutlineDropPlan::ToEnd => beside(from, false),
            OutlineDropPlan::Reparent { anchor, before } => beside(anchor as usize, before),
        }));
    }

    let left: Vec<usize> = (0..from).chain(end..rows.len()).collect();
    let gap = left.iter().filter(|&&index| index < to).count();
    let above = gap.checked_sub(1).map(|index| left[index]);
    let below = left.get(gap).copied();
    let deepest = above.map_or(0, |index| rows[index].1 + 1);
    let shallowest = below.map_or(0, |index| rows[index].1).min(deepest);
    let wanted = (depth + drop.pull).clamp(shallowest, deepest);
    // The nearest row above that is one level out is what it goes in.
    let parent = left[..gap]
        .iter()
        .rev()
        .copied()
        .find(|&index| rows[index].1 < wanted)
        .map(|index| rows[index].0.id.clone())
        .or_else(|| all.root.clone());
    let first_at = |indices: &[usize], level: i64| {
        indices
            .iter()
            .copied()
            .take_while(|&index| rows[index].1 >= level)
            .find(|&index| rows[index].1 == level)
            .map(|index| rows[index].0.id.clone())
    };
    let before = first_at(&left[gap..], wanted);
    let after: Vec<usize> = (end..rows.len()).collect();
    if parent == rows[from].0.parent_task_id && before == first_at(&after, depth) {
        // Back where it was.
        return Ok(None);
    }
    Ok(Some(Landing {
        parent,
        before,
        depth: wanted,
    }))
}
