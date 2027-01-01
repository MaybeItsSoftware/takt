//! The overlays drawn over the panes, Zed's way: one at a time, at the top,
//! a query field over a ranked list. The command palette, the list
//! navigator (the file finder), search and the keyboard reference.
//!
//! Ranking is the core's (`palette`), as on every other client.

use crate::keys::Bindings;
use crate::state::sidebar::RowKind;
use crate::state::typed::{Typed, read};
use crate::state::{App, Overlay, Region};
use crate::text_field::TextField;
use takt_core::keymap::{CommandEntry, CommandSurface};
use takt_core::palette::{PaletteCandidate, palette_rank, palette_rank_commands};

/// What picking a row does.
#[derive(Debug, Clone, PartialEq)]
pub enum Pick {
    Command(String),
    /// A command typed in full: `due fri`, `tag errand`.
    Typed(String),
    /// Puts text in the palette's field to be finished, and leaves it up.
    Fill(String),
    Place(RowKind),
    Task {
        id: String,
        list_id: String,
    },
    /// A picker's row.
    Choice(crate::state::pickers::Picker, crate::state::pickers::Choice),
    Setting(String),
    Nothing,
}

#[derive(Debug, Clone)]
pub struct Item {
    pub title: String,
    pub detail: String,
    pub keys: String,
    pub pick: Pick,
}

#[derive(Default)]
pub struct OverlayState {
    pub field: TextField,
    pub items: Vec<Item>,
    pub index: usize,
}

const SEARCH_LIMIT: i64 = 60;

impl OverlayState {
    pub fn refresh(&mut self, app: &App) {
        let query = self.field.text.clone();
        self.items = match app.overlay {
            Some(Overlay::CommandPalette) => commands(app, &query),
            Some(Overlay::ListNavigator) => places(app, &query),
            Some(Overlay::Search) => search(app, &query),
            Some(Overlay::KeyboardReference) => reference(app, &query),
            Some(Overlay::Settings) => settings(app, &query),
            Some(Overlay::Diagnostics) => app
                .diagnostics_rows()
                .into_iter()
                .filter(|(title, detail)| {
                    let q = query.to_lowercase();
                    q.is_empty()
                        || title.to_lowercase().contains(&q)
                        || detail.to_lowercase().contains(&q)
                })
                .map(|(title, detail)| Item {
                    title,
                    detail,
                    keys: String::new(),
                    pick: Pick::Nothing,
                })
                .collect(),
            Some(Overlay::Picker(ref picker)) => app
                .picker_rows(picker, &query)
                .into_iter()
                .map(|row| Item {
                    title: row.title,
                    detail: row.detail,
                    keys: row.keys,
                    pick: Pick::Choice(picker.clone(), row.choice),
                })
                .collect(),
            None => Vec::new(),
        };
        self.index = self.index.min(self.items.len().saturating_sub(1));
    }

    pub fn reset(&mut self) {
        *self = OverlayState::default();
    }

    pub fn step(&mut self, by: i64) {
        let count = self.items.len();
        if count > 0 {
            self.index = (self.index as i64 + by).rem_euclid(count as i64) as usize;
        }
    }

    /// Return on a row that only fills the field. True when it did.
    pub fn fill(&mut self, app: &App) -> bool {
        let Some(Pick::Fill(text)) = self.picked() else {
            return false;
        };
        self.field = TextField::new(&text);
        self.index = 0;
        self.refresh(app);
        true
    }

    pub fn picked(&self) -> Option<Pick> {
        self.items.get(self.index).map(|item| item.pick.clone())
    }
}

/// Runs a pick on the app, closing the overlay first so the command lands
/// on the panes.
pub fn apply(app: &mut App, pick: Pick) {
    // A picker you tick through stays up for the next tick.
    if !matches!(&pick, Pick::Choice(picker, _) if picker.stays_open()) {
        app.close_overlay();
    }
    match pick {
        Pick::Typed(input) => app.apply_typed(&input),
        Pick::Command(id) => {
            app.prefs.recent_commands.retain(|other| *other != id);
            app.prefs.recent_commands.insert(0, id.clone());
            app.prefs.recent_commands.truncate(20);
            app.prefs.save();
            app.run(&id, None);
        }
        Pick::Place(kind) => {
            let row = app
                .sidebar_rows
                .iter()
                .find(|row| row.kind == kind)
                .cloned();
            match (row, kind) {
                (Some(row), _) => app.apply_sidebar_cursor(&row),
                (None, RowKind::List(id)) => app.select_list(&id),
                (None, RowKind::Folder(id)) => app.select_folder(&id),
                (None, RowKind::NestedList(id)) => app.select_nested_list(&id),
                (None, RowKind::FilterList(id)) => app.select_filter_list(&id),
                (None, RowKind::Everything) => app.select_everything(),
                (None, RowKind::Today) => app.select_today(),
                (None, RowKind::Heading(_)) => {}
            }
            app.sidebar_cursor = None;
            app.enter_tasks_from_sidebar();
        }
        Pick::Task { id, list_id } => {
            app.select_list(&list_id);
            if app.view_mode != crate::state::ViewMode::Outline {
                app.select_view_mode(crate::state::ViewMode::Outline);
            }
            app.selected_task = Some(id);
            app.region = Region::Tasks;
        }
        Pick::Choice(picker, choice) => {
            let back_to_settings = matches!(
                picker,
                crate::state::pickers::Picker::Theme
                    | crate::state::pickers::Picker::Appearance
                    | crate::state::pickers::Picker::CaptureList
            );
            app.apply_choice(picker, choice);
            if back_to_settings && app.overlay.is_none() {
                app.open_overlay(Overlay::Settings);
            }
        }
        Pick::Setting(id) => app.change_setting(&id),
        // The palette's own, before it gets here (`OverlayState::fill`).
        Pick::Fill(_) | Pick::Nothing => {}
    }
}

/// What `:` offers before a command is typed: the text Return puts in the
/// field, an example of it, and what it does.
const TYPED_EXAMPLES: [(&str, &str, &str); 10] = [
    ("due ", "due tomorrow 9am", "Due date and time"),
    ("start ", "start next monday", "Start date"),
    ("repeat ", "repeat every 2 weeks", "Repeat"),
    ("tag ", "tag errand", "Add a tag"),
    ("untag ", "untag errand", "Remove a tag"),
    ("priority ", "priority 1", "Priority"),
    ("times ", "times 3", "Times before it is done"),
    ("list ", "list groceries", "Go to a list"),
    ("clear due", "clear due", "Remove the due date"),
    ("done", "done", "Complete"),
];

/// The row that runs `input`, a command typed in full.
fn typed_item(app: &App, input: &str, label: String, needs_task: bool) -> Item {
    Item {
        title: label,
        detail: match (needs_task, app.selected_task.is_some()) {
            (true, true) => "on the selection".into(),
            (true, false) => "select a task first".into(),
            (false, _) => String::new(),
        },
        keys: "↩".into(),
        pick: Pick::Typed(input.to_string()),
    }
}

fn note(title: String) -> Item {
    Item {
        title,
        detail: String::new(),
        keys: String::new(),
        pick: Pick::Nothing,
    }
}

/// The palette after `:`: typed commands only.
fn typed_commands(app: &App, input: &str) -> Vec<Item> {
    match read(input, &app.store.zone) {
        Typed::Runs { label, needs_task } => vec![typed_item(app, input, label, needs_task)],
        Typed::Unreadable(why) => vec![note(why)],
        Typed::Not => {
            let typed = input.to_lowercase();
            let examples: Vec<Item> = TYPED_EXAMPLES
                .iter()
                .filter(|(fill, ..)| fill.starts_with(&typed) || typed.starts_with(fill.trim()))
                .map(|(fill, example, does)| Item {
                    title: format!(":{example}"),
                    detail: (*does).into(),
                    keys: String::new(),
                    pick: Pick::Fill(format!(":{fill}")),
                })
                .collect();
            if examples.is_empty() {
                vec![note("Not a typed command".into())]
            } else {
                examples
            }
        }
    }
}

fn commands(app: &App, query: &str) -> Vec<Item> {
    if let Some(input) = query.strip_prefix(':') {
        return typed_commands(app, input.trim());
    }
    let mut runnable: Vec<_> = app
        .bindings
        .commands
        .iter()
        .filter(|entry| app.palette_can_run(&entry.id))
        .cloned()
        .collect();
    runnable.extend(app.place_commands().map(|(id, title)| CommandEntry {
        id: id.into(),
        title: title.into(),
        group: "Places".into(),
        keys: Vec::new(),
        surface_keys: Vec::new(),
        surface: CommandSurface::Anywhere,
        motion: false,
        note: None,
    }));
    let ranked = palette_rank_commands(
        query.into(),
        runnable.clone(),
        app.prefs.recent_commands.clone(),
    );
    // A command typed in full needs no `:`, and comes first.
    let typed = match read(query, &app.store.zone) {
        Typed::Runs { label, needs_task } => Some(typed_item(app, query, label, needs_task)),
        Typed::Unreadable(why) if ranked.is_empty() => Some(note(why)),
        _ => None,
    };
    typed
        .into_iter()
        .chain(
            ranked
                .into_iter()
                .filter_map(|id| runnable.iter().find(|entry| entry.id == id))
                .map(|entry| Item {
                    title: entry.title.clone(),
                    detail: entry.group.clone(),
                    keys: entry
                        .keys
                        .first()
                        .map(|key| Bindings::glyphs(key))
                        .unwrap_or_default(),
                    pick: Pick::Command(entry.id.clone()),
                }),
        )
        .collect()
}

/// Every place the sidebar can go: lists, nested lists, folders, filter
/// lists, Everything and Today; most recently visited first.
fn places(app: &App, query: &str) -> Vec<Item> {
    let mut items = vec![
        Item {
            title: "Today".into(),
            detail: String::new(),
            keys: String::new(),
            pick: Pick::Place(RowKind::Today),
        },
        Item {
            title: "Everything".into(),
            detail: String::new(),
            keys: String::new(),
            pick: Pick::Place(RowKind::Everything),
        },
    ];
    for list in &app.lists {
        let folder = list
            .folder_id
            .as_deref()
            .and_then(|id| app.folder(id))
            .map(|folder| folder.name.clone())
            .unwrap_or_default();
        items.push(Item {
            title: list.name.clone(),
            detail: folder,
            keys: String::new(),
            pick: Pick::Place(RowKind::List(list.id.clone())),
        });
    }
    for item in &app.nested_lists {
        let list = app
            .list(&item.task.list_id)
            .map(|list| list.name.clone())
            .unwrap_or_default();
        items.push(Item {
            title: item.task.title.clone(),
            detail: list,
            keys: String::new(),
            pick: Pick::Place(RowKind::NestedList(item.task.id.clone())),
        });
    }
    for folder in &app.folders {
        items.push(Item {
            title: folder.name.clone(),
            detail: "Folder".into(),
            keys: String::new(),
            pick: Pick::Place(RowKind::Folder(folder.id.clone())),
        });
    }
    for filter in &app.filter_lists {
        items.push(Item {
            title: filter.name.clone(),
            detail: "Filter".into(),
            keys: String::new(),
            pick: Pick::Place(RowKind::FilterList(filter.id.clone())),
        });
    }
    let candidates: Vec<PaletteCandidate> = items
        .iter()
        .map(|item| {
            let recent = match &item.pick {
                Pick::Place(RowKind::List(id)) => app
                    .prefs
                    .recent_lists
                    .iter()
                    .position(|other| other == id)
                    .map_or(0, |ix| 100 - ix as i64),
                _ => 0,
            };
            PaletteCandidate {
                title: item.title.clone(),
                detail: item.detail.clone(),
                keys: Vec::new(),
                boost: recent,
            }
        })
        .collect();
    palette_rank(query.into(), candidates)
        .into_iter()
        .filter_map(|ix| items.get(ix as usize).cloned())
        .collect()
}

fn search(app: &App, query: &str) -> Vec<Item> {
    if query.trim().is_empty() {
        return Vec::new();
    }
    let current_list_id = match &app.scope {
        crate::state::Scope::List { list_id, .. } => Some(list_id.as_str()),
        _ => None,
    };
    let preferred_lists: std::collections::HashSet<String> = match &app.scope {
        crate::state::Scope::List { list_id, .. } => std::iter::once(list_id.clone()).collect(),
        crate::state::Scope::Folder(_) => app.scope_list_ids().into_iter().collect(),
        _ => std::collections::HashSet::new(),
    };
    let fetch_limit = if preferred_lists.is_empty() {
        SEARCH_LIMIT
    } else {
        SEARCH_LIMIT * 4
    };
    let mut hits = app
        .store
        .core
        .search_tasks(
            app.store.workspace_id.clone(),
            query.into(),
            true,
            false,
            fetch_limit,
        )
        .unwrap_or_default();
    if !preferred_lists.is_empty() {
        let (mut in_scope, mut other): (Vec<_>, Vec<_>) = hits
            .into_iter()
            .partition(|hit| preferred_lists.contains(&hit.task.list_id));
        in_scope.append(&mut other);
        hits = in_scope;
    }
    hits.truncate(SEARCH_LIMIT as usize);
    hits.into_iter()
        .map(|hit| {
            let list = app
                .list(&hit.task.list_id)
                .map(|list| list.name.clone())
                .unwrap_or_default();
            let current = if current_list_id == Some(hit.task.list_id.as_str()) {
                " · this list"
            } else {
                ""
            };
            let done = if hit.task.status == "open" {
                ""
            } else {
                " · done"
            };
            Item {
                title: hit.task.title.clone(),
                detail: format!("{list}{current}{done}"),
                keys: String::new(),
                pick: Pick::Task {
                    id: hit.task.id.clone(),
                    list_id: hit.task.list_id.clone(),
                },
            }
        })
        .collect()
}

/// The catalogue, every key it answers to, grouped as it is grouped.
fn reference(app: &App, query: &str) -> Vec<Item> {
    let needle = query.trim().to_lowercase();
    app.bindings
        .commands
        .iter()
        .filter(|entry| !entry.keys.is_empty() || !entry.surface_keys.is_empty())
        .filter(|entry| {
            needle.is_empty()
                || entry.title.to_lowercase().contains(&needle)
                || entry.group.to_lowercase().contains(&needle)
                || entry.keys.iter().any(|key| key.contains(&needle))
        })
        .map(|entry| {
            let keys: Vec<String> = entry
                .keys
                .iter()
                .chain(entry.surface_keys.iter().flat_map(|s| s.keys.iter()))
                .map(|key| Bindings::glyphs(key))
                .collect();
            let ported = crate::state::commands::PORTED.contains(&entry.id.as_str());
            Item {
                title: entry.title.clone(),
                detail: if ported {
                    entry.group.clone()
                } else {
                    format!("{} · not yet", entry.group)
                },
                keys: keys.join("  "),
                pick: if app.palette_can_run(&entry.id) {
                    Pick::Command(entry.id.clone())
                } else {
                    Pick::Nothing
                },
            }
        })
        .collect()
}

fn settings(app: &App, query: &str) -> Vec<Item> {
    let rows = app.settings_rows();
    let candidates = rows
        .iter()
        .map(|row| PaletteCandidate {
            title: row.title.clone(),
            detail: row.group.into(),
            keys: Vec::new(),
            boost: 0,
        })
        .collect();
    let order: Vec<usize> = if query.trim().is_empty() {
        (0..rows.len()).collect()
    } else {
        palette_rank(query.into(), candidates)
            .into_iter()
            .map(|ix| ix as usize)
            .collect()
    };
    order
        .into_iter()
        .filter_map(|ix| rows.get(ix))
        .map(|row| Item {
            title: row.title.clone(),
            detail: row.group.into(),
            keys: row.value.clone(),
            pick: Pick::Setting(row.id.clone()),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Days, Local, TimeZone, Timelike};

    /// An app on a throwaway workspace, one task selected, the palette up.
    fn palette(name: &str) -> (App, OverlayState, std::path::PathBuf, String) {
        let dir = std::env::temp_dir().join(format!("takt-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut app = App::open_for_test(&dir.join("test.sqlite"));
        let list = app.lists[0].id.clone();
        let task = app.new_task_from("Book the room", &list).expect("a task");
        let now = crate::state::store::now_ms();
        let id = app.store.core.create_task(task, now).expect("created");
        app.reload_rows();
        app.selected_task = Some(id.clone());
        app.open_overlay(Overlay::CommandPalette);
        (app, OverlayState::default(), dir, id)
    }

    fn type_in(app: &App, state: &mut OverlayState, text: &str) {
        state.field = TextField::new(text);
        state.index = 0;
        state.refresh(app);
    }

    /// Return, as the window does it.
    fn enter(app: &mut App, state: &mut OverlayState) {
        if state.fill(app) {
            return;
        }
        let pick = state.picked().expect("a row");
        state.reset();
        apply(app, pick);
    }

    #[test]
    fn a_typed_due_date_is_set_on_the_selection_with_and_without_the_colon() {
        for (name, typed) in [
            ("typed-colon", ":due tomorrow 9am"),
            ("typed-bare", "due tomorrow 9am"),
        ] {
            let (mut app, mut state, dir, id) = palette(name);
            type_in(&app, &mut state, typed);
            assert_eq!(state.items[0].title, "Due tomorrow 9am");
            enter(&mut app, &mut state);
            let due = app
                .store
                .core
                .editor_snapshot(id)
                .expect("the task")
                .due_at_ms
                .expect("a due moment");
            let due = Local.timestamp_millis_opt(due).unwrap();
            let tomorrow = Local::now().date_naive() + Days::new(1);
            assert_eq!(
                (due.date_naive(), due.hour(), due.minute()),
                (tomorrow, 9, 0)
            );
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn a_colon_lists_the_commands_and_return_fills_one_in() {
        let (mut app, mut state, dir, _) = palette("typed-examples");
        type_in(&app, &mut state, ":");
        assert_eq!(state.items.len(), TYPED_EXAMPLES.len());
        type_in(&app, &mut state, ":du");
        enter(&mut app, &mut state);
        assert_eq!(state.field.text, ":due ");
        assert_eq!(app.overlay, Some(Overlay::CommandPalette));
        type_in(&app, &mut state, ":make tea");
        assert_eq!(state.items[0].pick, Pick::Nothing);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn every_example_is_a_command_that_runs() {
        for (fill, example, _) in TYPED_EXAMPLES {
            assert!(example.starts_with(fill), "{example}");
            assert!(
                matches!(read(example, "Europe/London"), Typed::Runs { .. }),
                "{example}"
            );
        }
    }

    #[test]
    fn a_typed_row_never_hides_the_command_that_was_asked_for() {
        let (app, mut state, dir, _) = palette("typed-shadow");
        for query in ["settings", "start focus"] {
            type_in(&app, &mut state, query);
            assert!(
                matches!(state.items.first().map(|i| &i.pick), Some(Pick::Command(_))),
                "{query}: {:?}",
                state.items.first()
            );
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_unreadable_value_or_no_selection_changes_nothing_and_says_why() {
        let (mut app, mut state, dir, id) = palette("typed-refused");
        type_in(&app, &mut state, ":repeat fortnightly");
        assert_eq!(state.items[0].pick, Pick::Nothing);
        app.apply_typed("repeat fortnightly");
        let task = app.store.core.editor_snapshot(id).expect("the task");
        assert_eq!(task.metadata.recurrence_rule, None);
        app.selected_task = None;
        app.apply_typed("tag errand");
        assert_eq!(app.message.as_deref(), Some("Select a task first."));
        let _ = std::fs::remove_dir_all(dir);
    }
}
