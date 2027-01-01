//! The Places plugin in the workspace: which places tasks are tied to, the
//! rows its picker offers, and what the map shows of the scope. The map
//! itself is `crate::places`, and what is stored is the core's
//! (`takt_core::places`).
//!
//! Its commands are its own rather than the catalogue's: the catalogue is
//! shared with the phones, which have no map to go to.

use super::pickers::{Choice, Picker, Row};
use super::plugins::Plugin;
use super::store::now_ms;
use super::{App, Editing, Region, ViewMode};
use crate::places::view::{PlaceRow, title};
use std::cell::RefCell;
use std::collections::HashSet;
use takt_core::places::{Places, Spot, read_spot};
use takt_core::records::TaskRow;

/// Ties the selected task to places: also in a task's menu.
pub const TASK_PLACES: &str = "places:task";
const SHOW_MAP: &str = "places:map";
const ADD_PLACE: &str = "places:add";

/// What the plugin adds to the palette.
const COMMANDS: [(&str, &str); 3] = [
    (SHOW_MAP, "Show as a map"),
    (TASK_PLACES, "Places for the task…"),
    (ADD_PLACE, "Add a place…"),
];

/// A place waiting for its spot to be clicked.
#[derive(Debug, Clone, PartialEq)]
pub struct Putting {
    pub name: String,
    pub task_id: Option<String>,
}

type OpenTasks = Vec<(TaskRow, HashSet<String>)>;

#[derive(Default)]
pub struct MapPlaces {
    pub putting: Option<Putting>,
    /// A place just added, for the map to select.
    pub reveal: Option<String>,
    /// The places and the open tasks tied to them, as of a generation.
    read: RefCell<Option<(u64, Places, OpenTasks)>>,
}

impl App {
    pub fn places_on(&self) -> bool {
        self.plugin_on(Plugin::Places)
    }

    /// Runs `with` on what is stored, read again after any write.
    fn with_places<T>(&self, with: impl FnOnce(&Places, &OpenTasks) -> T) -> T {
        let mut read = self.map_places.read.borrow_mut();
        if read
            .as_ref()
            .is_none_or(|(generation, ..)| *generation != self.generation)
        {
            let places = self.store.core.places().unwrap_or_default();
            let tasks = self
                .store
                .core
                .open_tasks_at_places(&places)
                .unwrap_or_default();
            *read = Some((self.generation, places, tasks));
        }
        let (_, places, tasks) = read.as_ref().expect("just read");
        with(places, tasks)
    }

    /// Whether the workspace has places, which another Mac may have added.
    pub(super) fn has_places(&self) -> bool {
        self.with_places(|places, _| !places.all.is_empty())
    }

    /// Every place, with the scope's open tasks at each.
    pub fn place_rows(&self) -> Vec<PlaceRow> {
        let scope: HashSet<&str> = self
            .all_rows
            .iter()
            .map(|row| &row.task)
            .chain(&self.combined_cards)
            .chain(self.today.rows().map(|row| &row.task))
            .map(|task| task.id.as_str())
            .collect();
        self.with_places(|places, tasks| {
            places
                .all
                .iter()
                .map(|place| PlaceRow {
                    id: place.id.clone(),
                    name: place.name.clone(),
                    spot: place.spot,
                    tasks: tasks
                        .iter()
                        .filter(|(task, at)| {
                            at.contains(&place.id) && scope.contains(task.id.as_str())
                        })
                        .map(|(task, _)| (task.id.clone(), task.title.clone()))
                        .collect(),
                })
                .collect()
        })
    }

    /// The tasks the map lists, for the selection to move within.
    pub(super) fn place_task_ids(&self) -> Vec<String> {
        let mut seen = HashSet::new();
        self.place_rows()
            .into_iter()
            .flat_map(|place| place.tasks)
            .map(|(id, _)| id)
            .filter(|id| seen.insert(id.clone()))
            .collect()
    }

    /// The plugin's commands that can run now: id, title.
    pub fn place_commands(&self) -> impl Iterator<Item = (&'static str, &'static str)> {
        let on = self.places_on();
        let task = self.selected_task.is_some();
        COMMANDS
            .into_iter()
            .filter(move |(id, _)| on && (task || *id != TASK_PLACES))
    }

    /// Runs one of the plugin's commands; false for any other.
    pub(super) fn run_place_command(&mut self, id: &str) -> bool {
        if !COMMANDS.iter().any(|(own, _)| *own == id) {
            return false;
        }
        if !self.places_on() {
            self.message = Some("Places is switched off in Settings.".into());
            return true;
        }
        match id {
            SHOW_MAP => self.show_map(),
            ADD_PLACE => self.open_picker(Picker::Places { task_id: None }),
            _ => {
                if let Some(task_id) = self.selected_task.clone() {
                    self.open_picker(Picker::Places {
                        task_id: Some(task_id),
                    });
                }
            }
        }
        true
    }

    fn show_map(&mut self) {
        self.select_view_mode(ViewMode::Map);
        self.region = Region::Tasks;
    }

    /// The map draws no row to type a title in, so typing one goes to the
    /// outline.
    pub(super) fn leave_map_to_type(&mut self) {
        if self.view_mode == ViewMode::Map
            && matches!(
                self.editing,
                Some(Editing::TaskTitle { .. } | Editing::NewTask { .. } | Editing::NewCard { .. })
            )
        {
            let editing = self.editing.take();
            let selected = self.selected_task.clone();
            self.select_view_mode(ViewMode::Outline);
            self.selected_task = selected;
            self.editing = editing;
        }
    }

    /// With the plugin switched off there is no map to be on. What is
    /// stored stays, for when it is on again and for other devices.
    pub(super) fn close_map(&mut self) {
        self.map_places.putting = None;
        if self.view_mode == ViewMode::Map {
            self.select_view_mode(ViewMode::Outline);
        }
    }

    /// The picker's rows: the places there are, then what the words typed
    /// could be a new one of.
    pub(super) fn places_picker_rows(
        &self,
        task_id: Option<&str>,
        query: &str,
    ) -> (Vec<Row>, Vec<Row>) {
        let row = |title: String, detail: &str, choice: Choice| Row {
            title,
            detail: detail.into(),
            keys: String::new(),
            choice,
        };
        let places = self.with_places(|places, _| places.clone());
        let tied = task_id
            .and_then(|id| self.store.core.task_place_ids(&places, id).ok())
            .unwrap_or_default();
        let existing = places
            .all
            .iter()
            .map(|place| {
                let name = title(&place.name, place.spot.is_none());
                match task_id {
                    Some(_) => {
                        let on = tied.contains(&place.id);
                        row(
                            format!("{} {name}", if on { "☑" } else { "☐" }),
                            "",
                            Choice::TogglePlace {
                                id: place.id.clone(),
                                on: !on,
                            },
                        )
                    }
                    None => row(name, "", Choice::ShowPlace(place.id.clone())),
                }
            })
            .collect();
        let typed = query.trim();
        let mut new = Vec::new();
        if let Some((name, spot)) = read_spot(typed) {
            new.push(if name.is_empty() {
                row(
                    "Type a name beside it".into(),
                    "to add this spot",
                    Choice::Nothing,
                )
            } else {
                row(
                    format!("Add \u{201c}{name}\u{201d}"),
                    "at those coordinates",
                    Choice::NewPlace {
                        name,
                        spot: Some(spot),
                    },
                )
            });
        } else if typed.contains("://") {
            new.push(row(
                "No coordinates in that link".into(),
                "open it and copy the full address",
                Choice::Nothing,
            ));
        } else if !typed.is_empty() {
            let name = strip_any(typed);
            let there = places
                .all
                .iter()
                .any(|place| place.spot.is_none() && place.name.eq_ignore_ascii_case(name));
            let any = (!there && !name.is_empty()).then(|| {
                row(
                    format!("Any {name}"),
                    "whichever is nearest",
                    Choice::NewPlace {
                        name: name.into(),
                        spot: None,
                    },
                )
            });
            let put = row(
                format!("Put \u{201c}{typed}\u{201d} on the map"),
                "then click where it is",
                Choice::PutPlace(typed.into()),
            );
            // "any …" typed says which of the two is meant.
            if name.len() != typed.len() {
                new.extend(any);
            } else {
                new.push(put);
                new.extend(any);
            }
        }
        (existing, new)
    }

    pub(super) fn apply_place_choice(&mut self, task_id: Option<String>, choice: Choice) {
        let now = now_ms();
        match choice {
            Choice::TogglePlace { id, on } => {
                if let Some(task) = task_id {
                    self.write(|s| s.core.set_task_place(&task, &id, on, now));
                }
            }
            Choice::NewPlace { name, spot } => self.add_place(&name, spot, task_id),
            Choice::ShowPlace(id) => {
                self.map_places.reveal = Some(id);
                self.show_map();
            }
            Choice::PutPlace(name) => {
                // The picker stays up while places are ticked; this needs
                // the map under it.
                self.close_overlay();
                self.map_places.putting = Some(Putting { name, task_id });
                self.show_map();
            }
            _ => {}
        }
    }

    fn add_place(&mut self, name: &str, spot: Option<Spot>, task_id: Option<String>) {
        let added = self
            .write(|s| s.core.add_place(name, spot, task_id.as_deref(), now_ms()))
            .flatten();
        if let Some(id) = added {
            self.map_places.reveal = Some(id);
            self.message = Some(format!("Added {}.", title(name.trim(), spot.is_none())));
        }
    }

    /// The map was clicked for the place being put on it.
    pub fn put_place(&mut self, spot: Spot) {
        if let Some(Putting { name, task_id }) = self.map_places.putting.take() {
            self.add_place(&name, Some(spot), task_id);
        }
    }

    pub fn delete_place(&mut self, id: &str) {
        self.write(|s| s.core.delete_place(id, now_ms()));
    }
}

/// "any Boots" is Boots.
fn strip_any(typed: &str) -> &str {
    match typed.split_at_checked(4) {
        Some((any, name)) if any.eq_ignore_ascii_case("any ") => name.trim(),
        _ => typed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_app(name: &str) -> (App, std::path::PathBuf, String) {
        let dir = std::env::temp_dir().join(format!("takt-places-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut app = App::open_for_test(&dir.join("test.sqlite"));
        let list = app.lists[0].id.clone();
        let task = app.new_task_from("Plasters", &list).expect("a task");
        let id = app.store.core.create_task(task, now_ms()).expect("created");
        app.select_list(&list);
        app.selected_task = Some(id.clone());
        app.prefs.plugins.insert("places".into(), true);
        (app, dir, id)
    }

    fn picks(app: &App, task: &str, query: &str) -> Vec<(String, Choice)> {
        let picker = Picker::Places {
            task_id: Some(task.into()),
        };
        app.picker_rows(&picker, query)
            .into_iter()
            .map(|row| (row.title, row.choice))
            .collect()
    }

    #[test]
    fn a_task_is_tied_to_any_branch_and_to_a_spot_put_on_the_map() {
        let (mut app, dir, task) = test_app("tie");
        let picker = Picker::Places {
            task_id: Some(task.clone()),
        };
        let (title, any) = picks(&app, &task, "any Boots").remove(0);
        assert_eq!(title, "Any Boots");
        app.apply_choice(picker.clone(), any);
        assert_eq!(picks(&app, &task, "")[0].0, "☑ Any Boots");

        app.open_picker(picker.clone());
        let (_, put) = picks(&app, &task, "Mum's").remove(0);
        app.apply_choice(picker, put);
        assert_eq!((app.view_mode, app.overlay.clone()), (ViewMode::Map, None));
        app.put_place(Spot::new(53.8, -1.5).unwrap());
        assert_eq!(app.map_places.putting, None);

        let rows = app.place_rows();
        assert_eq!(rows.len(), 2);
        for place in &rows {
            assert_eq!(place.tasks.len(), 1, "{}", place.name);
        }
        assert_eq!(app.visible_ids(), std::slice::from_ref(&task));
        // Finished, it leaves the map; its places are still its own.
        let zone = app.store.zone.clone();
        app.store
            .core
            .set_status(task.clone(), "completed".into(), now_ms(), zone)
            .unwrap();
        app.reload_all();
        assert!(app.place_rows().iter().all(|place| place.tasks.is_empty()));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn what_is_typed_says_what_can_be_added() {
        let (app, dir, task) = test_app("typed");
        let titles = |query: &str| -> Vec<String> {
            picks(&app, &task, query)
                .into_iter()
                .map(|(title, _)| title)
                .collect()
        };
        assert_eq!(
            titles("Boots"),
            ["Put \u{201c}Boots\u{201d} on the map", "Any Boots"]
        );
        assert_eq!(titles("Home 53.8, -1.5"), ["Add \u{201c}Home\u{201d}"]);
        assert_eq!(titles("53.8, -1.5"), ["Type a name beside it"]);
        assert_eq!(
            titles("https://maps.app.goo.gl/x"),
            ["No coordinates in that link"]
        );
        assert!(titles("").is_empty());
        assert_eq!(strip_any("anything"), "anything");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn switched_off_nothing_of_it_is_left_on_screen() {
        let (mut app, dir, _) = test_app("off");
        app.run(SHOW_MAP, None);
        assert_eq!(app.view_mode, ViewMode::Map);
        assert_eq!(app.place_commands().count(), 3);
        app.toggle_plugin(Plugin::Places);
        assert_eq!(app.view_mode, ViewMode::Outline);
        assert_eq!(app.place_commands().count(), 0);
        app.run(SHOW_MAP, None);
        assert_eq!(app.view_mode, ViewMode::Outline);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_maps_style_is_chosen_in_settings_while_places_is_on() {
        let (mut app, dir, _) = test_app("style");
        let style = |app: &App| {
            app.settings_rows()
                .into_iter()
                .find(|row| row.id == "map-style")
                .map(|row| (row.group, row.value))
        };
        assert_eq!(style(&app), Some(("Places", "Liberty".into())));
        app.choose_setting_option("map-style", "dark");
        assert_eq!(style(&app), Some(("Places", "Dark".into())));
        // As the preferences file keeps it, and one written before styles.
        let kept = serde_json::to_string(&app.prefs).unwrap();
        let read: crate::state::prefs::Prefs = serde_json::from_str(&kept).unwrap();
        assert_eq!(read.map_style, "dark");
        let old: crate::state::prefs::Prefs =
            serde_json::from_str(r#"{"map_tiles":"https://example.com/{z}/{x}/{y}.png"}"#).unwrap();
        assert_eq!(old.map_style, "liberty");
        app.toggle_plugin(Plugin::Places);
        assert_eq!(style(&app), None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn renaming_from_the_map_types_in_the_outline() {
        let (mut app, dir, task) = test_app("rename");
        app.run(SHOW_MAP, None);
        app.selected_task = Some(task.clone());
        app.run("taskRename", None);
        assert_eq!(app.view_mode, ViewMode::Outline);
        assert_eq!(app.editing, Some(Editing::TaskTitle { task_id: task }));
        let _ = std::fs::remove_dir_all(dir);
    }
}
