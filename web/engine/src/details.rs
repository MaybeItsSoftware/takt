//! Everything the details pane writes beyond a task's plain fields, and conditions.

use crate::engine::{Answer, Open};
use serde_json::Value;

/// `None` when the call isn't one of these.
pub(crate) fn call(open: &Open, method: &str, value: Value) -> Option<Answer> {
    let _ = (open, value);
    match method {
        _ => None,
    }
}
