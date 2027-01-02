//! The app around the work: commands, keys, history, themes, reminders and export.

use crate::engine::{Answer, Fail, Id, Open, args, now_ms, unknown};
use crate::views::{Facts, live};
use chrono::{DateTime, NaiveDate};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use takt_core::board_columns::TODAY_COLUMN_ID;
use takt_core::command::{self, NamedHours, PaletteCommand};
use takt_core::export::ExportFormat;
use takt_core::keymap::{self, CommandEntry, CommandSurface, SurfaceKeys};
use takt_core::palette::{self, PaletteCandidate};
use takt_core::reminders::ReminderSettings;
use takt_core::tasks::NewTask;
use takt_core::theme::color::{contrast_ratio, hex_string, mix, rgba};
use takt_core::theme::loader::{self, CoreThemeFileSource};
use takt_core::theme::merge::CoreThemeFileOutcome;
use takt_core::theme::model::{
    CoreThemeAppearance, CoreThemeColor, CoreThemeIssueSeverity, CoreThemePlatform,
    CoreThemeSpecification,
};
use takt_core::theme::{self, builtins};

/// `None` when the call isn't one of these.
pub(crate) fn call(open: &Open, method: &str, value: Value) -> Option<Answer> {
    Some(match method {
        "view.find" => parsed(value, |find| search(open, find)),
        "view.palette" => parsed(value, |typed| find(open, typed)),
        "view.keymap" => parsed(value, |file: Keymap| Ok(commands(&file.text))),
        "view.key" => parsed(value, |key: Key| {
            keymap::keymap_normalized_key(key.key)
                .map(|key| json!(key))
                .map_err(|why| Fail::new("refused", why.to_string()))
        }),
        "view.history" => history(open),
        "view.reminders" => parsed(value, |asked| reminders(open, asked)),
        "view.theme" => parsed(value, |choice| drawn(open, choice)),
        "view.themes" => themes(open),
        "view.themeFile" => parsed(value, |theme: Id| theme_file(open, &theme.id)),
        "view.export" => parsed(value, |export| exported(open, export)),
        "view.conditionNames" => condition_names(open),
        "view.diagnostics" => diagnostics(open),
        "typed.run" => parsed(value, |typed| run_typed(open, typed)),
        "history.goTo" => parsed(value, |step: Id| go_to_step(open, &step.id)),
        "theme.choose" => parsed(value, |choice| choose_theme(open, choice)),
        "theme.import" => parsed(value, |file| import_theme(open, file)),
        "theme.remove" => parsed(value, |theme: Id| {
            Ok(json!(open.core.delete_theme(theme.id)?))
        }),
        "task.create" => parsed(value, |task| create(open, task)),
        _ => return None,
    })
}

fn parsed<T: serde::de::DeserializeOwned>(
    value: Value,
    answer: impl FnOnce(T) -> Answer,
) -> Answer {
    answer(args(value)?)
}

// MARK: - Search

#[derive(Deserialize)]
struct Find {
    query: String,
    #[serde(default)]
    finished: bool,
    #[serde(default)]
    archived: bool,
}

fn search(open: &Open, find: Find) -> Answer {
    if find.query.trim().is_empty() {
        return Ok(json!([]));
    }
    let hits = open.core.search_tasks(
        open.workspace()?,
        find.query,
        find.finished,
        find.archived,
        50,
    )?;
    let facts = Facts::read(open, hits.iter().map(|hit| hit.task.id.clone()).collect())?;
    Ok(hits
        .iter()
        .map(|hit| {
            let mut row = facts.row(&hit.task);
            row.insert("snippet".into(), json!(hit.notes_snippet));
            Value::Object(row)
        })
        .collect())
}

// MARK: - The command palette

/// What the browser can run, and what is typed.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Palette {
    query: String,
    /// The catalogue's commands the browser has a way to run now.
    commands: Vec<String>,
    #[serde(default)]
    recents: Vec<String>,
    #[serde(default)]
    keymap: String,
}

/// How many of each kind a query shows; tasks are a search of their own.
const COMMAND_LIMIT: usize = 8;
const PLACE_LIMIT: usize = 6;

/// The Mac's commands, and the two the phones name that the Mac reaches
/// another way.
fn catalogue() -> Vec<CommandEntry> {
    let mut entries = keymap::workspace_command_catalog();
    entries.extend(
        palette::phone_palette_commands()
            .into_iter()
            .filter(|entry| ["phoneHistory", "phoneSettings"].contains(&entry.id.as_str())),
    );
    entries
}

fn find(open: &Open, typed: Palette) -> Answer {
    let query = typed.query.trim().to_string();
    let bare = query.is_empty();
    let runs: HashSet<&str> = typed.commands.iter().map(String::as_str).collect();
    let resolved =
        keymap::keymap_resolve(keymap::keymap_parse(typed.keymap).bindings, catalogue()).commands;
    let offered: Vec<CommandEntry> = resolved
        .into_iter()
        .filter(|entry| runs.contains(entry.id.as_str()))
        .collect();
    let by_id: HashMap<String, CommandEntry> = offered
        .iter()
        .map(|entry| (entry.id.clone(), entry.clone()))
        .collect();
    let commands: Vec<Value> =
        palette::palette_rank_commands(query.clone(), offered, typed.recents)
            .iter()
            .filter_map(|id| by_id.get(id))
            .take(if bare { usize::MAX } else { COMMAND_LIMIT })
            .map(command_json)
            .collect();

    let (rows, candidates): (Vec<Value>, Vec<PaletteCandidate>) = places(open)?.into_iter().unzip();
    let places: Vec<Value> = palette::palette_rank(query.clone(), candidates)
        .into_iter()
        .take(if bare { usize::MAX } else { PLACE_LIMIT })
        .filter_map(|at| rows.get(at as usize).cloned())
        .collect();
    Ok(json!({
        "commands": commands,
        "places": places,
        "typed": if bare { Value::Null } else { read_typed(&query, &open.zone) },
    }))
}

/// Everywhere a palette can go: Everything, the filter lists, then every
/// live list with its folder, and the lists nested in it with theirs.
fn places(open: &Open) -> Result<Vec<(Value, PaletteCandidate)>, Fail> {
    let core = &open.core;
    let workspace = open.workspace()?;
    let place = |value: Value, title: &str, detail: &str| {
        (
            value,
            PaletteCandidate {
                title: title.into(),
                detail: detail.into(),
                keys: Vec::new(),
                boost: 0,
            },
        )
    };
    let mut places = vec![place(
        json!({ "kind": "everything", "id": "everything", "name": "Everything", "detail": "" }),
        "Everything",
        "All active lists",
    )];
    for filter in core.filter_lists(workspace.clone())? {
        places.push(place(
            json!({ "kind": "filter", "id": filter.id, "name": filter.name,
                "detail": "Filter", "color": filter.color_hex }),
            &filter.name,
            "Filter",
        ));
    }
    let folders: HashMap<String, String> = core
        .folders(workspace.clone())?
        .into_iter()
        .map(|folder| (folder.id, folder.name))
        .collect();
    let lists: Vec<_> = core
        .lists(workspace, false)?
        .into_iter()
        .filter(live)
        .collect();
    let nested = core
        .sidebar_index_with_open_counts(lists.iter().map(|list| list.id.clone()).collect())?
        .nested_lists;
    for list in lists {
        let folder = list
            .folder_id
            .as_ref()
            .and_then(|id| folders.get(id))
            .map_or("", String::as_str);
        places.push(place(
            json!({ "kind": "list", "id": list.id, "name": list.name,
                "detail": folder, "color": list.color_hex }),
            &list.name,
            folder,
        ));
        for item in nested.iter().filter(|item| item.task.list_id == list.id) {
            places.push(place(
                json!({ "kind": "nested", "id": item.task.id, "listId": list.id,
                    "name": item.task.title, "detail": list.name, "color": list.color_hex }),
                &item.task.title,
                &list.name,
            ));
        }
    }
    Ok(places)
}

// MARK: - Typed commands

#[derive(Deserialize)]
struct Typed {
    text: String,
    /// The task it is about: the one open beside the list.
    task: Option<String>,
}

/// A `due` or `start` command's words: a day, or a moment.
enum When {
    Day { text: String, start_ms: i64 },
    Moment(i64),
}

/// A `due` command's words as the core answers them: a day, a moment with
/// its offset, or what it was given when it can't be read.
fn resolved(raw: &str, zone: &str) -> String {
    command::resolve_due_date(raw.into(), now_ms(), zone.into(), NamedHours::default())
}

fn moment(text: &str) -> Option<i64> {
    DateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S %z")
        .ok()
        .map(|moment| moment.timestamp_millis())
}

/// A day's first moment, where the person is.
fn day_start_ms(day: &str, zone: &str) -> Option<i64> {
    NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()?;
    moment(&resolved(&format!("{day} midnight"), zone))
}

fn when(raw: &str, zone: &str) -> Option<When> {
    let text = resolved(raw, zone);
    match day_start_ms(&text, zone) {
        Some(start_ms) => Some(When::Day { text, start_ms }),
        None => moment(&text).map(When::Moment),
    }
}

/// What the palette makes of a typed line, as `desktop/src/state/typed.rs`
/// reads one: a command to offer, why it can't be read, or nothing.
fn read_typed(text: &str, zone: &str) -> Value {
    use PaletteCommand as C;
    let problem =
        |raw: &str, what: &str| json!({ "problem": format!("Couldn’t read “{raw}” as {what}.") });
    let runs = |label: String, needs_task: bool| json!({ "label": label, "needsTask": needs_task });
    match command::palette_command_parse(text.into()) {
        C::Due { raw } => match when(&raw, zone) {
            Some(_) => runs(format!("Due {raw}"), true),
            None => problem(&raw, "a date"),
        },
        C::SetStart { raw } => match when(&raw, zone) {
            Some(_) => runs(format!("Start {raw}"), true),
            None => problem(&raw, "a date"),
        },
        C::SetRecurrence { raw } => {
            if takt_core::recurrence::periodic_cadence(raw.clone()).is_some() {
                runs(format!("Repeat {raw}"), true)
            } else {
                problem(&raw, "a repeat rule")
            }
        }
        C::Tag { tag } => runs(format!("Tag #{tag}"), true),
        C::Untag { tag } => runs(format!("Remove tag #{tag}"), true),
        C::Priority { rank } => runs(format!("Priority {rank}"), true),
        C::PriorityBack => runs("Send to the back".into(), true),
        C::SetTimes { times } => runs(format!("Do it {times} times"), true),
        C::ClearTimes => runs("Do it once".into(), true),
        C::ClearDue => runs("Clear the due date".into(), true),
        C::ClearStart => runs("Clear the start date".into(), true),
        C::ClearRecurrence => runs("Stop it repeating".into(), true),
        C::ClearPriority => runs("Clear the priority".into(), true),
        C::Done => runs("Complete the task".into(), true),
        C::Undone => runs("Reopen the task".into(), true),
        C::Invalidate => runs("Cancel the task".into(), true),
        C::List { query } if !query.is_empty() => runs(format!("Go to list “{query}”"), false),
        // The rest are commands with rows of their own.
        _ => Value::Null,
    }
}

fn run_typed(open: &Open, typed: Typed) -> Answer {
    use PaletteCommand as C;
    let core = &open.core;
    let read = read_typed(&typed.text, &open.zone);
    if let Some(problem) = read["problem"].as_str() {
        return Err(Fail::new("refused", problem));
    }
    let Some(label) = read["label"].as_str() else {
        return Err(Fail::new(
            "refused",
            format!("“{}” isn’t a command.", typed.text),
        ));
    };
    let command = command::palette_command_parse(typed.text);
    if let C::List { query } = command {
        let lists: Vec<_> = core
            .lists(open.workspace()?, false)?
            .into_iter()
            .filter(live)
            .collect();
        let candidates = lists
            .iter()
            .map(|list| PaletteCandidate {
                title: list.name.clone(),
                detail: String::new(),
                keys: Vec::new(),
                boost: 0,
            })
            .collect();
        return palette::palette_rank(query.clone(), candidates)
            .first()
            .and_then(|at| lists.get(*at as usize))
            .map(|list| json!({ "list": list.id }))
            .ok_or_else(|| Fail::new("refused", format!("No list is called “{query}”.")));
    }
    let id = typed
        .task
        .ok_or_else(|| Fail::new("refused", "Open a task first."))?;
    let now = now_ms();
    let edit = |patch: Value| open.write("task.edit", json!({ "id": id, "patch": patch }));
    let status = |status: &str| open.write("task.status", json!({ "id": id, "status": status }));
    let tags =
        || -> Result<Vec<String>, Fail> { Ok(core.editor_snapshot(id.clone())?.metadata.tags) };
    match command {
        C::Done => status("completed")?,
        C::Undone => status("open")?,
        C::Invalidate => status("cancelled")?,
        C::Due { raw } => match when(&raw, &open.zone) {
            Some(When::Day { text, .. }) => edit(json!({ "dueDay": text }))?,
            Some(When::Moment(at)) => edit(json!({ "dueAtMs": at }))?,
            None => Value::Null,
        },
        C::ClearDue => edit(json!({ "dueDay": null, "dueAtMs": null }))?,
        C::SetStart { raw } => {
            let at = match when(&raw, &open.zone) {
                Some(When::Day { start_ms, .. }) => Some(start_ms),
                Some(When::Moment(at)) => Some(at),
                None => None,
            };
            core.schedule_task(id, at, now, open.zone.clone())?;
            Value::Null
        }
        C::ClearStart => {
            core.schedule_task(id, None, now, open.zone.clone())?;
            Value::Null
        }
        C::SetRecurrence { raw } => edit(json!({ "repeat": raw }))?,
        C::ClearRecurrence => edit(json!({ "repeat": null }))?,
        C::Tag { tag } => {
            let mut tags = tags()?;
            if !tags.contains(&tag) {
                tags.push(tag);
            }
            edit(json!({ "tags": tags }))?
        }
        C::Untag { tag } => {
            let mut tags = tags()?;
            tags.retain(|other| *other != tag);
            edit(json!({ "tags": tags }))?
        }
        C::Priority { rank } => edit(json!({ "priority": rank }))?,
        C::PriorityBack => edit(json!({ "priority": -1 }))?,
        C::ClearPriority => edit(json!({ "priority": null }))?,
        C::SetTimes { times } => {
            core.set_times_target(id, Some(times), now)?;
            Value::Null
        }
        C::ClearTimes => {
            core.set_times_target(id, None, now)?;
            Value::Null
        }
        _ => return Err(unknown("typed.run")),
    };
    Ok(json!({ "did": label }))
}

// MARK: - Keys

#[derive(Deserialize)]
struct Keymap {
    /// A keymap file, as the Mac's `keymap.json`; empty for the keys Takt
    /// comes with.
    #[serde(default)]
    text: String,
}

#[derive(Deserialize)]
struct Key {
    key: String,
}

fn surface_json(keys: &[SurfaceKeys]) -> Value {
    Value::Object(
        keys.iter()
            .map(|one| (one.surface.name().to_string(), json!(one.keys)))
            .collect(),
    )
}

fn command_json(entry: &CommandEntry) -> Value {
    json!({
        "id": entry.id,
        "title": entry.title,
        "group": entry.group,
        "keys": entry.keys,
        "surfaceKeys": surface_json(&entry.surface_keys),
        "surface": entry.surface.name(),
        "motion": entry.motion,
        "note": entry.note,
    })
}

/// The catalogue with a keymap file laid over it, and what was wrong with
/// the file.
fn commands(text: &str) -> Value {
    let file = keymap::keymap_parse(text.to_string());
    let shipped = catalogue();
    let resolved = keymap::keymap_resolve(file.bindings, shipped.clone());
    let fixed = keymap::keymap_reads_its_key();
    json!({
        "commands": resolved
            .commands
            .iter()
            .zip(&shipped)
            .map(|(entry, before)| {
                let mut row = command_json(entry);
                row["fixed"] = json!(fixed.contains(&entry.id));
                row["changed"] =
                    json!(entry.keys != before.keys || entry.surface_keys != before.surface_keys);
                row["shippedKeys"] = json!(before.keys);
                row
            })
            .collect::<Vec<_>>(),
        "unbound": surface_json(&resolved.unbound),
        "issues": file
            .issues
            .iter()
            .chain(&resolved.issues)
            .map(|issue| &issue.message)
            .collect::<Vec<_>>(),
        "surfaces": CommandSurface::ALL.map(CommandSurface::name),
    })
}

// MARK: - History

/// As many steps as the Mac's history menu lists.
const STEPS: u32 = 30;

fn history(open: &Open) -> Answer {
    Ok(open
        .core
        .undo_history(STEPS)?
        .iter()
        .map(|step| {
            json!({
                "id": step.id,
                "label": step.label,
                "undone": step.is_undone,
                "changes": step.change_count,
            })
        })
        .collect())
}

/// Back to just after a step, or forward through an undone one: the Mac's
/// `go_to_history_step`, by the step's own id, so a list drawn a moment ago
/// can't land on another.
fn go_to_step(open: &Open, id: &str) -> Answer {
    let core = &open.core;
    let steps = core.undo_history(STEPS)?;
    let at = steps
        .iter()
        .position(|step| step.id == id)
        .ok_or_else(|| Fail::new("gone", "That step has gone from the history."))?;
    if steps[at].is_undone {
        // The undone are listed newest first, and redone from the oldest.
        let count = steps[at..].iter().filter(|step| step.is_undone).count();
        for _ in 0..count {
            core.redo()?;
        }
    } else {
        for _ in 0..steps[..at].iter().filter(|step| !step.is_undone).count() {
            core.undo()?;
        }
    }
    Ok(json!(steps[at].label))
}

// MARK: - Reminders

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Reminding {
    due_time: bool,
    due_today: bool,
    due_today_minute: i32,
    dailies_left: bool,
    dailies_left_minute: i32,
    /// Those after this moment: a little in the past, for one that came due
    /// between two looks.
    from_ms: i64,
}

fn reminders(open: &Open, asked: Reminding) -> Answer {
    let settings = ReminderSettings {
        due_time: asked.due_time,
        due_today: asked.due_today,
        due_today_minute: asked.due_today_minute,
        dailies_left: asked.dailies_left,
        dailies_left_minute: asked.dailies_left_minute,
    };
    Ok(open
        .core
        .reminders(settings, asked.from_ms, open.zone.clone(), 2, 64)?
        .iter()
        .map(|one| {
            json!({
                "id": one.id,
                "fireAtMs": one.fire_at_ms,
                "title": one.title,
                "body": one.body,
                "taskId": one.task_id,
            })
        })
        .collect())
}

// MARK: - Themes

/// The synced choice, which every device that hasn't opted out follows.
const THEME_SELECTED: &str = "theme.selected";
const THEME_APPEARANCE: &str = "theme.appearance";

#[derive(Deserialize, Default)]
#[serde(default)]
struct Choice {
    /// A theme, and `light`, `dark` or `system`, for this browser alone;
    /// without them, the choice the devices share.
    selected: Option<String>,
    appearance: Option<String>,
    /// Draws at a phone's sizes.
    phone: bool,
}

fn shared_choice(open: &Open) -> Result<(String, String), Fail> {
    let kept: HashMap<String, String> = open
        .core
        .preferences()?
        .into_iter()
        .filter_map(|row| Some((row.key, row.value?)))
        .collect();
    Ok((
        kept.get(THEME_SELECTED)
            .cloned()
            .unwrap_or_else(|| builtins::DEFAULT_IDENTIFIER.to_string()),
        kept.get(THEME_APPEARANCE)
            .filter(|kept| ["light", "dark"].contains(&kept.as_str()))
            .cloned()
            .unwrap_or_else(|| "system".to_string()),
    ))
}

/// The file name a synced row loads under (`ThemeRows.fileName`).
fn file_name(id: &str, text: &str) -> String {
    let stated = theme::theme_decode(text.as_bytes().to_vec(), "synced.json".into())
        .file
        .and_then(|file| file.identifier)
        .is_some_and(|stated| !stated.trim().is_empty());
    let stem = if stated {
        id
    } else {
        id.strip_prefix(loader::DERIVED_IDENTIFIER_PREFIX)
            .unwrap_or(id)
    };
    format!(
        "{}.{}",
        stem.replace(['/', ':'], "-"),
        loader::FILE_EXTENSION
    )
}

/// The account's own themes: each row's id, and what loading it gave.
fn own_themes(
    open: &Open,
    platform: CoreThemePlatform,
) -> Result<Vec<(String, CoreThemeFileOutcome)>, Fail> {
    let rows = open.core.themes()?;
    let mut ids = HashMap::new();
    let mut sources = Vec::new();
    for row in rows {
        let name = file_name(&row.id, &row.json);
        ids.insert(name.clone(), row.id);
        sources.push(CoreThemeFileSource {
            name,
            data: row.json.into_bytes(),
        });
    }
    Ok(loader::load(&sources, platform, None, None)
        .into_iter()
        .filter_map(|outcome| Some((ids.get(&outcome.source)?.clone(), outcome)))
        .collect())
}

/// Every built-in, the default first, then the account's own that load.
fn available(
    open: &Open,
    platform: CoreThemePlatform,
) -> Result<Vec<CoreThemeSpecification>, Fail> {
    let mut all = builtins::all(platform).to_vec();
    all.sort_by_key(|theme| theme.identifier != builtins::DEFAULT_IDENTIFIER);
    all.extend(
        own_themes(open, platform)?
            .into_iter()
            .filter_map(|(_, outcome)| outcome.specification),
    );
    Ok(all)
}

fn themes(open: &Open) -> Answer {
    let (selected, appearance) = shared_choice(open)?;
    let own = own_themes(open, CoreThemePlatform::Macos)?;
    let swatch = |theme: &CoreThemeSpecification, appearance| {
        let at = |role: &str| hex_string(&theme.palette.color(role, appearance));
        json!([at("paper"), at("altRow"), at("ink"), at("primary")])
    };
    let describe = |theme: &CoreThemeSpecification, row: Option<&String>| {
        json!({
            "id": theme.identifier,
            "name": theme.name,
            "locked": theme.locked_appearance.map(CoreThemeAppearance::raw),
            "light": swatch(theme, CoreThemeAppearance::Light),
            "dark": swatch(theme, CoreThemeAppearance::Dark),
            "row": row,
        })
    };
    let owner: HashMap<&str, &String> = own
        .iter()
        .filter_map(|(row, outcome)| {
            Some((outcome.specification.as_ref()?.identifier.as_str(), row))
        })
        .collect();
    Ok(json!({
        "selected": selected,
        "appearance": appearance,
        "themes": available(open, CoreThemePlatform::Macos)?
            .iter()
            .map(|theme| describe(theme, owner.get(theme.identifier.as_str()).copied()))
            .collect::<Vec<_>>(),
        "broken": own
            .iter()
            .filter(|(_, outcome)| outcome.specification.is_none())
            .map(|(row, outcome)| json!({
                "row": row,
                "name": loader::stem(&outcome.source),
                "why": outcome.skipped_reason,
            }))
            .collect::<Vec<_>>(),
    }))
}

/// The theme in force, as the browser's style sheet takes it.
fn drawn(open: &Open, choice: Choice) -> Answer {
    let platform = if choice.phone {
        CoreThemePlatform::Ios
    } else {
        CoreThemePlatform::Macos
    };
    let (shared, appearance) = shared_choice(open)?;
    let selected = choice.selected.unwrap_or(shared);
    let theme = available(open, platform)?
        .into_iter()
        .find(|theme| theme.identifier == selected)
        // One this account doesn't have yet is the default until it does.
        .unwrap_or_else(|| builtins::default_theme(platform).clone());
    let structure = &theme.structure;
    let type_ = &structure.typography;
    let face = |face: &takt_core::theme::model::CoreThemeFontFace| json!({ "families": face.families, "design": face.design });
    Ok(json!({
        "id": theme.identifier,
        "appearance": theme
            .locked_appearance
            .map(|locked| locked.raw().to_string())
            .or(choice.appearance)
            .unwrap_or(appearance),
        "locked": theme.locked_appearance.map(CoreThemeAppearance::raw),
        "light": colours(&theme, CoreThemeAppearance::Light),
        "dark": colours(&theme, CoreThemeAppearance::Dark),
        "radius": structure.radius.control,
        "fonts": {
            "body": face(&type_.body),
            "display": face(&type_.display),
            "mono": face(&type_.mono),
        },
        "sizes": {
            "text": type_.body_size,
            "small": type_.scale.caption,
            "title": type_.scale.title,
        },
    }))
}

/// Body text's contrast, and a control's edge.
const LEGIBLE: f64 = 4.5;
const VISIBLE: f64 = 3.0;

/// `color` moved no further than it has to be towards `ink`, then black or
/// white, to stand out from every one of `behind`. Themes may state words
/// fainter than a page should have them (`docs/themes.md`, the audit).
fn standing_out(
    color: CoreThemeColor,
    ink: CoreThemeColor,
    behind: &[CoreThemeColor],
    ratio: f64,
) -> CoreThemeColor {
    let clear = |color: &CoreThemeColor| {
        behind
            .iter()
            .all(|under| contrast_ratio(color, under) >= ratio)
    };
    let black = rgba(0., 0., 0., 1.);
    let white = rgba(1., 1., 1., 1.);
    let worst = |color: &CoreThemeColor| {
        behind
            .iter()
            .map(|under| contrast_ratio(color, under))
            .fold(f64::INFINITY, f64::min)
    };
    let far = if worst(&black) > worst(&white) {
        black
    } else {
        white
    };
    [ink, far]
        .iter()
        .flat_map(|to| (0..=25).map(move |step| (to, f64::from(step) / 25.)))
        .map(|(to, by)| mix(&color, to, by))
        .find(clear)
        .unwrap_or(far)
}

fn colours(theme: &CoreThemeSpecification, appearance: CoreThemeAppearance) -> Value {
    let appearance = theme.locked_appearance.unwrap_or(appearance);
    let paint = |role: &str| theme.palette.color(role, appearance);
    let paper = paint("paper");
    let solid = |role: &str| takt_core::theme::color::over(paint(role), paper);
    let (raised, panel, hover) = (solid("raised"), solid("altRow"), solid("hover"));
    let selected = theme.palette.chrome("selected", appearance);
    let behind = [paper, raised, panel, hover, selected];
    let ink = standing_out(solid("ink"), solid("ink"), &behind, LEGIBLE);
    let text = |role: &str| standing_out(solid(role), ink, &behind, LEGIBLE);
    // What is drawn in the accent on a selected row is drawn in ink instead
    // (style.css), or a theme's mid-grey selection would darken it everywhere.
    let primary = standing_out(
        solid("primary"),
        ink,
        &[paper, raised, panel, hover],
        LEGIBLE,
    );
    let on_primary = [paper, rgba(1., 1., 1., 1.), rgba(0., 0., 0., 1.)]
        .into_iter()
        .find(|on| contrast_ratio(on, &primary) >= LEGIBLE)
        .unwrap_or(paper);
    let hex = |color: CoreThemeColor| hex_string(&color);
    json!({
        "paper": hex(paper),
        "raised": hex(raised),
        "panel": hex(panel),
        "well": hex(solid("well")),
        "hover": hex(hover),
        "selected": hex(selected),
        "border": hex(solid("border")),
        "hairline": hex(solid("borderMuted")),
        "ink": hex(ink),
        "muted": hex(text("mutedText")),
        "dim": hex(standing_out(solid("dimText"), ink, &[paper, raised], VISIBLE)),
        "primary": hex(primary),
        "on-primary": hex(on_primary),
        "danger": hex(text("danger")),
        "success": hex(solid("success")),
    })
}

/// Changes the choice every device shares.
fn choose_theme(open: &Open, choice: Choice) -> Answer {
    let now = now_ms();
    if let Some(selected) = choice.selected {
        open.core
            .set_preference(THEME_SELECTED.into(), Some(selected), now)?;
    }
    if let Some(appearance) = choice.appearance {
        if !["light", "dark", "system"].contains(&appearance.as_str()) {
            return Err(Fail::new("badCall", "no such appearance"));
        }
        open.core
            .set_preference(THEME_APPEARANCE.into(), Some(appearance), now)?;
    }
    Ok(Value::Null)
}

#[derive(Deserialize)]
struct ThemeText {
    name: String,
    text: String,
}

/// Keeps a theme file, Takt's or Zed's, for every device, under the
/// identifier it loads as; one already kept under that is replaced. A file
/// that doesn't load isn't kept.
fn import_theme(open: &Open, file: ThemeText) -> Answer {
    let name = match file.name.strip_suffix(".json") {
        Some(_) => file.name.clone(),
        None => format!("{}.json", file.name),
    };
    let source = CoreThemeFileSource {
        name: name.clone(),
        data: file.text.clone().into_bytes(),
    };
    // What it extends may be another of the account's own.
    let mut sources: Vec<CoreThemeFileSource> = Vec::new();
    let decoded = theme::theme_decode(file.text.clone().into_bytes(), name.clone()).file;
    let id = decoded.as_ref().map_or_else(
        || {
            format!(
                "{}{}",
                loader::DERIVED_IDENTIFIER_PREFIX,
                loader::stem(&name)
            )
        },
        |decoded| loader::identifier(decoded, &name),
    );
    for row in open.core.themes()? {
        if row.id != id {
            sources.push(CoreThemeFileSource {
                name: format!("kept-{}", file_name(&row.id, &row.json)),
                data: row.json.into_bytes(),
            });
        }
    }
    sources.push(source);
    let outcomes: Vec<CoreThemeFileOutcome> =
        loader::load(&sources, CoreThemePlatform::Macos, None, None)
            .into_iter()
            .filter(|outcome| outcome.source == name)
            .collect();
    let Some(first) = outcomes
        .iter()
        .find_map(|outcome| outcome.specification.as_ref())
    else {
        let why = outcomes
            .first()
            .and_then(|outcome| outcome.issues.first())
            .map(|issue| issue.message.clone());
        return Err(Fail::new(
            "refused",
            why.map_or("That isn’t a theme file.".into(), |why| {
                format!("That theme was {}.", why.trim_end_matches('.'))
            }),
        ));
    };
    open.core.upsert_theme(id, file.text, now_ms())?;
    Ok(json!({
        "id": first.identifier,
        "name": first.name,
        "count": outcomes.iter().filter(|one| one.specification.is_some()).count(),
        "warnings": outcomes
            .iter()
            .flat_map(|outcome| &outcome.issues)
            .filter(|issue| issue.severity != CoreThemeIssueSeverity::Note && !issue.is_audit)
            .map(|issue| &issue.message)
            .collect::<Vec<_>>(),
    }))
}

/// A complete, editable copy of a theme, as the Mac exports one.
fn theme_file(open: &Open, id: &str) -> Answer {
    let mut theme = available(open, CoreThemePlatform::Macos)?
        .into_iter()
        .find(|theme| theme.identifier == id)
        .ok_or_else(|| Fail::new("gone", "That theme has gone."))?;
    let stem = format!(
        "{}-copy",
        theme.identifier.rsplit('.').next().unwrap_or("theme")
    );
    theme.identifier = format!("user.theme.{stem}");
    theme.name = format!("{} copy", theme.name);
    let text = theme::theme_file_encode(theme::theme_file_from_specification(theme, Vec::new()))
        .ok_or_else(|| Fail::new("refused", "That theme couldn’t be written."))?;
    Ok(json!({ "name": format!("{stem}.json"), "text": text }))
}

// MARK: - Export and diagnostics

#[derive(Deserialize)]
struct Export {
    format: String,
}

fn exported(open: &Open, export: Export) -> Answer {
    let format = match export.format.as_str() {
        "markdown" => ExportFormat::Markdown,
        "json" => ExportFormat::Json,
        _ => return Err(Fail::new("badCall", "no such format")),
    };
    open.core
        .export_workspace(open.workspace()?, format, now_ms())?
        .map(|text| json!(text))
        .ok_or_else(|| Fail::new("gone", "There is nothing to export."))
}

/// The conditions a new task can be said to need.
fn condition_names(open: &Open) -> Answer {
    Ok(open
        .core
        .conditions(open.workspace()?)?
        .iter()
        .filter(|condition| !condition.is_archived)
        .map(|condition| {
            json!({
                "id": condition.id,
                "name": condition.name,
                "category": condition.category,
            })
        })
        .collect())
}

/// Counts and sync's own state: nothing anyone has written.
fn diagnostics(open: &Open) -> Answer {
    let core = &open.core;
    let workspace = open.workspace()?;
    let lists = core.lists(workspace.clone(), true)?;
    let sync = core.sync_state()?;
    Ok(json!({
        "zone": open.zone,
        "lists": lists.iter().filter(|list| live(list)).count(),
        "archivedLists": lists.iter().filter(|list| !live(list)).count(),
        "folders": core.folders(workspace.clone())?.len(),
        "filters": core.filter_lists(workspace.clone())?.len(),
        "conditions": core.conditions(workspace)?.len(),
        "dailies": core.all_dailies()?.len(),
        "themes": core.themes()?.len(),
        "deviceId": sync.as_ref().map(|state| &state.device_id),
        "cursor": sync.as_ref().map(|state| state.cursor),
        "lastSyncedAtMs": sync.as_ref().and_then(|state| state.last_synced_at_ms),
        "unsentSeq": core.latest_sync_outbox_seq()?,
    }))
}

// MARK: - The full add form

/// A task made with the add form: what was typed, its trailing words read as
/// on any add line, and what was chosen, which wins over what was typed.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Create {
    text: String,
    list_id: Option<String>,
    #[serde(default)]
    notes: String,
    due_day: Option<String>,
    due_at_ms: Option<i64>,
    start_at_ms: Option<i64>,
    estimate_seconds: Option<i64>,
    priority: Option<i64>,
    #[serde(default)]
    needs: Vec<Vec<String>>,
    #[serde(default)]
    today: bool,
}

fn create(open: &Open, task: Create) -> Answer {
    let core = &open.core;
    let now = now_ms();
    let parts = takt_core::capture::capture_parse(task.text, now, open.zone.clone());
    let chose_dates =
        task.due_day.is_some() || task.due_at_ms.is_some() || task.start_at_ms.is_some();
    if let Some(problem) = parts.problem.filter(|_| !chose_dates) {
        return Err(Fail::new("refused", problem));
    }
    if parts.title.trim().is_empty() {
        return Err(Fail::new("refused", "A task needs a title."));
    }
    let list_id = match task.list_id {
        Some(id) => id,
        None => {
            core.inbox(open.workspace()?)?
                .ok_or_else(|| Fail::new("gone", "The Inbox is missing."))?
                .id
        }
    };
    let due_at_ms = match &task.due_day {
        // A day is how a typed `@fri` is kept too: its first moment.
        Some(day) => Some(
            day_start_ms(day, &open.zone)
                .ok_or_else(|| Fail::new("refused", "That isn’t a day."))?,
        ),
        None => task.due_at_ms.or(parts.due_at_ms),
    };
    let id = core.create_task_requiring(
        NewTask {
            parent_task_id: core.visible_root_parent(list_id.clone())?,
            list_id,
            title: parts.title,
            kind: "task".into(),
            notes: task.notes,
            kanban_column: task.today.then(|| TODAY_COLUMN_ID.into()),
            start_at_ms: task.start_at_ms.or(parts.start_at_ms),
            due_at_ms,
            estimate_seconds: task.estimate_seconds.or(parts.estimate_seconds),
            tags: parts.tags,
            priority: task.priority.or(parts.priority),
            waiting_on: parts.waiting_on,
            external_links: parts.links,
            ..Default::default()
        },
        task.needs,
        now,
        open.zone.clone(),
    )?;
    Ok(json!(id))
}
