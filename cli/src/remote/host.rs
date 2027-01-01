//! The tools the hosted server offers, and what a call does around them.
//!
//! It offers the tools that need only the synced workspace: everything that
//! starts `workspace_`, the agent instructions, the focus reads and the
//! dailies (which live in the workspace's synced `dailies` table). Not the
//! Checkvist tools (there is no Checkvist key here) nor the ones that read
//! or write the Mac's own files — the day log and Checkvist task metadata —
//! since those files live on the Mac and nowhere else. Everything offered is the stdio server's own declaration, word for
//! word, so the two can't drift.

use super::accounts::{Accounts, SyncFail};
use crate::mcp::{ToolHost, call_result, error_result, tool_definitions};
use serde_json::{Map, Value, json};
use uuid::Uuid;

/// Whether the hosted server offers the tool `name`.
pub fn offered(name: &str) -> bool {
    name.starts_with("workspace_")
        || matches!(
            name,
            "agent_instructions_get"
                | "agent_instructions_set"
                | "focus_status"
                | "focus_history"
                | "dailies_list"
                | "daily_add"
                | "daily_update"
                | "daily_tick"
                | "daily_metric_record"
        )
}

/// The tool table as one signed-in account sees it.
pub struct AccountHost<'a> {
    pub accounts: &'a Accounts,
    pub account: Uuid,
    pub token: &'a str,
}

impl ToolHost for AccountHost<'_> {
    fn definitions(&self) -> Vec<Value> {
        tool_definitions()
            .into_iter()
            .filter(|tool| tool["name"].as_str().is_some_and(offered))
            .map(portable_definition)
            .collect()
    }

    fn call_tool(&self, name: &str, arguments: &Map<String, Value>) -> Value {
        if !offered(name) {
            return error_result(
                &format!("Error: Unknown tool: {name}"),
                &json!({ "message": "The hosted Takt server offers the workspace tools; this one needs the Mac." }),
            );
        }
        match self
            .accounts
            .with_workspace(self.account, self.token, |tools| {
                tools.call(name, arguments)
            }) {
            Ok((result, None)) => call_result(result),
            Ok((result, Some(fail))) => {
                // The write is made and will reach the other devices with the
                // next call's cycle; say so rather than hide it.
                super::log(
                    "warn",
                    &format!("push after {name} failed: {}", fail.message()),
                );
                let mut answer = call_result(result);
                if let Some(content) = answer["content"].as_array_mut() {
                    content.push(json!({
                        "type": "text",
                        "text": format!("Note: this change is saved but hasn't reached your other devices yet ({}). It will with the next call.", fail.message()),
                    }));
                }
                answer
            }
            Err(fail) => {
                let title = match &fail {
                    SyncFail::Subscription(_) => "Error: Takt Sync needed",
                    SyncFail::Unauthorized => "Error: Not signed in",
                    SyncFail::Other(_) => "Error: Takt couldn't sync",
                };
                error_result(title, &json!({ "message": fail.message() }))
            }
        }
    }
}

/// Normalises a tool definition for strict remote MCP clients (such as Gemini
/// Connected Apps) whose OpenAPI/protobuf schema validators reject:
/// - `additionalProperties`
/// - multi-type arrays (`["string", "null"]`, `["string", "integer"]`)
/// - `anyOf` / `{"type": "null"}`
/// - object schemas with an empty `properties: {}`
/// - tool descriptions longer than 1024 characters
fn portable_definition(mut tool: Value) -> Value {
    let name = tool["name"].as_str().unwrap_or_default().to_owned();

    // Move verbose filter-rule syntax onto the `rules` property description so
    // tool-level descriptions stay comfortably under 1024 characters.
    if matches!(
        name.as_str(),
        "workspace_filter_list_create"
            | "workspace_filter_list_update"
            | "workspace_board_column_set"
            | "workspace_board_template_apply"
            | "workspace_board_template_save"
    ) {
        if let Some(desc) = tool["description"].as_str().map(str::to_owned)
            && let Some(idx) = desc.find("Each rule is ")
        {
            let (short_desc, rule_help) = desc.split_at(idx);
            tool["description"] = json!(short_desc.trim_end());
            if let Some(rules_obj) = tool["inputSchema"]["properties"]["rules"].as_object_mut() {
                rules_obj.insert("description".into(), json!(rule_help));
            }
        }
    } else if name == "workspace_conditions" {
        tool["description"] = json!(
            "Read conditions (places and circumstances tasks can require, e.g. Home, Campus, \
             Floor space), what each provides, and the current context (which conditions hold, \
             off_for_now, available_minutes, expiry, and day_start reset settings). Reading starts \
             the day first if it changed since the last reset. Pass condition (name or id) to \
             also list open tasks needing it."
        );
    }

    if let Some(schema) = tool.get_mut("inputSchema") {
        sanitize_schema(schema);

        // Tools taking no arguments: strict Gemini validators reject empty
        // `properties: {}` on an `object` schema. Supply a harmless optional
        // boolean matching the tool's existing default output.
        if schema["properties"].as_object().is_some_and(Map::is_empty) {
            let (param_name, param_desc) = match name.as_str() {
                "focus_status" => (
                    "include_queue",
                    "Include the upcoming focus queue (default true).",
                ),
                "workspace_shared_lists" => (
                    "include_members",
                    "Include member emails for each shared list (default true).",
                ),
                "workspace_filter_lists" => (
                    "include_builtin",
                    "Include the built-in Today and Everything filter lists (default true).",
                ),
                _ => ("refresh", "Optional refresh hint (default true)."),
            };
            schema["properties"] = json!({
                param_name: {
                    "type": "boolean",
                    "description": param_desc,
                }
            });
        }

        // `workspace_list_priority_set.position` accepts 0 (or null) to remove
        // priority when flattened from `["integer", "null"]` to `"integer"`.
        if name == "workspace_list_priority_set"
            && let Some(pos) = schema["properties"]["position"].as_object_mut()
        {
            pos.insert("minimum".into(), json!(0));
            pos.insert(
                "description".into(),
                json!("Its place among the prioritised lists, 1 the most important. Pass 0 to un-prioritise it."),
            );
        }

        // `workspace_condition_device_set.device` was `anyOf: [enum, null]`;
        // make it optional so callers omit it (or pass "") to clear.
        if name == "workspace_condition_device_set" {
            if let Some(req) = schema["required"].as_array_mut() {
                req.retain(|v| v.as_str() != Some("device"));
            }
            if let Some(dev) = schema["properties"]["device"].as_object_mut() {
                dev.insert(
                    "description".into(),
                    json!("Device kind: laptop, phone, or tablet. Omit to make it an ordinary condition again."),
                );
            }
        }
    }

    tool
}

fn sanitize_schema(node: &mut Value) {
    let Some(obj) = node.as_object_mut() else {
        return;
    };

    obj.remove("additionalProperties");

    // Flatten array `type` (e.g. `["string", "null"]` -> `"string"`,
    // `["string", "integer"]` -> `"string"`).
    if let Some(types) = obj.get("type").and_then(Value::as_array) {
        let primary = types
            .iter()
            .filter_map(Value::as_str)
            .find(|t| *t != "null")
            .unwrap_or("string")
            .to_owned();
        obj.insert("type".into(), Value::String(primary));
    }

    // Flatten `anyOf` unions into a single typed schema.
    if let Some(Value::Array(branches)) = obj.remove("anyOf") {
        let non_null: Vec<Value> = branches
            .into_iter()
            .filter(|branch| branch.get("type").and_then(Value::as_str) != Some("null"))
            .collect();
        let chosen = if non_null.len() == 1 {
            non_null.into_iter().next()
        } else {
            // For `requires.items` (`string | string[]`), prefer the array form
            // (`[["Home"], ["Campus", "Library"]]`) which carries all semantics.
            non_null
                .iter()
                .find(|branch| branch.get("type").and_then(Value::as_str) == Some("array"))
                .cloned()
                .or_else(|| non_null.into_iter().next())
        };
        if let Some(Value::Object(branch_fields)) = chosen {
            for (k, v) in branch_fields {
                obj.entry(k).or_insert(v);
            }
        }
    }

    if let Some(props) = obj.get_mut("properties").and_then(Value::as_object_mut) {
        for value in props.values_mut() {
            sanitize_schema(value);
        }
    }
    if let Some(items) = obj.get_mut("items") {
        sanitize_schema(items);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn assert_gemini_compatible_schema(schema: &Value, path: &str) {
        let obj = schema
            .as_object()
            .unwrap_or_else(|| panic!("{path}: schema must be an object"));
        assert!(
            !obj.contains_key("additionalProperties"),
            "{path}: additionalProperties is rejected by strict Gemini validators"
        );
        for forbidden in ["anyOf", "oneOf", "allOf"] {
            assert!(
                !obj.contains_key(forbidden),
                "{path}: {forbidden} is rejected by strict Gemini validators"
            );
        }
        let kind = obj
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("{path}: missing scalar type: {schema}"));
        assert_ne!(kind, "null", "{path}: null type is not valid");
        if kind == "object" {
            let props = obj
                .get("properties")
                .and_then(Value::as_object)
                .unwrap_or_else(|| panic!("{path}: object schema missing properties"));
            assert!(
                !props.is_empty(),
                "{path}: object schema must have non-empty properties"
            );
            for (key, value) in props {
                assert_gemini_compatible_schema(value, &format!("{path}.{key}"));
            }
        }
        if kind == "array" {
            let items = obj
                .get("items")
                .unwrap_or_else(|| panic!("{path}: array schema missing items"));
            assert_gemini_compatible_schema(items, &format!("{path}[]"));
        }
    }

    #[test]
    fn the_hosted_server_offers_the_workspace_tools_and_nothing_that_needs_the_mac() {
        let names: BTreeSet<String> = tool_definitions()
            .iter()
            .filter_map(|tool| tool["name"].as_str())
            .filter(|name| offered(name))
            .map(str::to_owned)
            .collect();
        for wanted in [
            "workspace_tree",
            "workspace_task_add",
            "workspace_task_update",
            "agent_instructions_get",
            "agent_instructions_set",
            "focus_status",
            "dailies_list",
            "daily_add",
            "daily_update",
            "daily_tick",
            "daily_metric_record",
        ] {
            assert!(names.contains(wanted), "{wanted} is offered");
        }
        for withheld in ["task_add", "task_lists", "daily_log_fetch", "task_metadata"] {
            assert!(!names.contains(withheld), "{withheld} is not offered");
        }
    }

    #[test]
    fn every_hosted_tool_schema_is_portable_for_strict_clients() {
        let defs: Vec<Value> = tool_definitions()
            .into_iter()
            .filter(|tool| tool["name"].as_str().is_some_and(offered))
            .map(portable_definition)
            .collect();
        assert!(!defs.is_empty());
        for tool in &defs {
            let name = tool["name"].as_str().expect("tool name");
            assert!(name.len() <= 64, "{name}: name too long");
            let desc = tool["description"].as_str().expect("description");
            assert!(
                !desc.is_empty() && desc.len() <= 1024,
                "{name}: description length {} exceeds 1024",
                desc.len()
            );
            assert_gemini_compatible_schema(&tool["inputSchema"], name);
        }
    }
}
