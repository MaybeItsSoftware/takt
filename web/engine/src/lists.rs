//! Lists, folders, filters, sharing, and the outline's, board's and matrix's own writes.

use crate::engine::{Answer, Open};
use serde_json::Value;

/// `None` when the call isn't one of these.
pub(crate) fn call(open: &Open, method: &str, value: Value) -> Option<Answer> {
    let _ = (open, value);
    match method {
        _ => None,
    }
}
