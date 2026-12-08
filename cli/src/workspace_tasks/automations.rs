//! Automations: rules Takt runs itself, listed and edited
//! (docs/automations-plan.md).
//!
//! The definitions, their checks and every write are the Rust core's
//! (`core/src/automations.rs`), the same functions the apps run them with.
//! The CLI never fires one: the apps' background pass does, so an
//! automation made here runs once Takt is open on any device.

use super::{has_migration, map_core_error, workspace_row};
use crate::error::{Result, ToolError};
use crate::workspace::Workspace;
use chrono::Utc;
use rusqlite::Connection;
use serde_json::{Value, json};
use takt_core::automations as core;

/// What adds `automations`.
const AUTOMATIONS_MIGRATION: &str = "v44_automations";

fn zone() -> String {
    iana_time_zone::get_timezone().unwrap_or_else(|_| "UTC".into())
}

fn require_automations(connection: &Connection) -> Result<()> {
    if has_migration(connection, AUTOMATIONS_MIGRATION)? {
        return Ok(());
    }
    Err(ToolError::new(format!(
        "This workspace predates automations ({AUTOMATIONS_MIGRATION}). \
         Open an up-to-date Takt once to migrate it."
    )))
}

impl Workspace {
    /// Every automation, oldest first, with when each next fires.
    pub fn automations(&self) -> Result<Value> {
        let connection = self.open()?;
        require_automations(&connection)?;
        let (workspace_id, _) = workspace_row(&connection)?;
        let now = Utc::now().timestamp_millis();
        let zone = zone();
        let rows: Vec<Value> = core::list(&connection, Some(&workspace_id))
            .map_err(map_core_error)?
            .iter()
            .map(|automation| automation.to_json(&connection, &zone, now))
            .collect();
        Ok(json!({ "count": rows.len(), "automations": rows }))
    }

    /// `automations::create`, as one "New Automation" step.
    pub fn create_automation(&self, definition: &Value) -> Result<Value> {
        self.journalled("New Automation", |tx, _now| {
            require_automations(tx)?;
            let (workspace_id, _) = workspace_row(tx)?;
            let now = Utc::now().timestamp_millis();
            let automation =
                core::create(tx, &workspace_id, definition, now).map_err(map_core_error)?;
            Ok(automation.to_json(tx, &zone(), now))
        })
    }

    /// `automations::update`, as one "Edit Automation" step.
    pub fn update_automation(&self, id: &str, edit: &Value) -> Result<Value> {
        if edit.as_object().is_none_or(|edit| edit.is_empty()) {
            return Err(ToolError::new(
                "No updates provided. Pass name, mode, when, then and/or enabled.",
            ));
        }
        self.journalled("Edit Automation", |tx, _now| {
            require_automations(tx)?;
            let now = Utc::now().timestamp_millis();
            let automation = core::update(tx, id, edit, now).map_err(map_core_error)?;
            Ok(automation.to_json(tx, &zone(), now))
        })
    }

    /// `automations::delete`, as one "Delete Automation" step. What it
    /// already did stays.
    pub fn delete_automation(&self, id: &str) -> Result<Value> {
        self.journalled("Delete Automation", |tx, _now| {
            require_automations(tx)?;
            let automation = core::delete(tx, id).map_err(map_core_error)?;
            Ok(json!({ "deleted": { "id": automation.id, "name": automation.name } }))
        })
    }
}
