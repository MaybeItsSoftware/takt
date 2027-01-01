//! The pickers: an overlay whose rows are choices about one thing, typed
//! into the way the palette is. Where a task or list goes, what a task
//! waits on, its links, a sidebar row's icon. The Swift app drew each as
//! its own sheet (`WorkspaceOverlayHost`); here they share the palette's
//! query and list, and only what a row means differs.

use super::store::now_ms;
use super::{App, Overlay, Region, Scope};
use takt_core::palette::{PaletteCandidate, palette_rank};
use takt_core::tasks::NewTask;

/// What the picker is choosing for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Picker {
    /// Where a task (or a nested list, which is a task) goes.
    MoveTask {
        task_id: String,
    },
    /// Where a sidebar list goes: a folder, the top level, or into a list.
    MoveList {
        list_id: String,
    },
    /// A task for `task_id` to wait on, or a new one typed.
    Blocker {
        task_id: String,
    },
    /// An address to link, or one of the task's links to open or remove.
    Link {
        task_id: String,
    },
    /// `who, when, every n days`.
    Waiting {
        task_id: String,
    },
    /// A sidebar row's icon: a list, a nested list, a folder.
    Icon {
        row_id: String,
    },
    /// Where you are: a place, or anywhere.
    Place,
    /// The Places plugin's: where a task can be done, staying open while
    /// you tick, or with no task a place to go to or add.
    Places {
        task_id: Option<String>,
    },
    /// The conditions a task needs; stays open while you tick.
    TaskConditions {
        task_id: String,
    },
    /// The conditions every task in a standalone list needs; stays open.
    ListConditions {
        list_id: String,
    },
    /// Which kind of device a condition means, if any.
    DeviceKind {
        condition_id: String,
    },
    /// What a condition switches on while it holds; stays open.
    Provides {
        condition_id: String,
    },
    /// The category a condition is filed under, or a new one typed.
    Category {
        condition_id: String,
    },
    /// The condition another is merged into.
    Merge {
        from: String,
    },
    /// The conditions each day starts with; stays open.
    DayStart,
    Theme,
    /// Light, dark, or as the system is.
    Appearance,
    /// The list quick capture lands in.
    CaptureList,
    /// The Google calendar timed tasks are mirrored to.
    GoogleCalendar,
    /// Deleting a daily or repeating task: skip this instance vs. stop/delete all.
    DeleteRecurring {
        task_id: String,
        title: String,
        is_daily: bool,
        is_commitment: bool,
    },
}

impl Picker {
    /// Whether picking a row leaves the picker open for the next.
    pub fn stays_open(&self) -> bool {
        matches!(
            self,
            Picker::TaskConditions { .. }
                | Picker::Places { task_id: Some(_) }
                | Picker::ListConditions { .. }
                | Picker::Provides { .. }
                | Picker::DayStart
        )
    }
}

/// One row's meaning.
#[derive(Debug, Clone, PartialEq)]
pub enum Choice {
    TaskToList(String),
    TaskUnder {
        list_id: String,
        parent: String,
    },
    TaskToFolder(Option<String>),
    ListToFolder(Option<String>),
    ListInto(String),
    AddBlocker(String),
    NewBlocker(String),
    RemoveBlocker(String),
    AddLink(String),
    /// A row that only says something, such as why Drive found nothing.
    Nothing,
    /// A vault note or folder, or a Drive file: linked with its name.
    AddNamedLink {
        url: String,
        title: String,
        mime_type: Option<String>,
    },
    /// Google's Drive Picker, in the browser, for files to link.
    PickDrive,
    OpenLink(String),
    RemoveLink(String),
    Waiting(String),
    StopWaiting,
    Icon(String),
    Place(Option<String>),
    /// The task tied to a place on the map, or untied.
    TogglePlace {
        id: String,
        on: bool,
    },
    /// A place added: at a spot, or any of the name.
    NewPlace {
        name: String,
        spot: Option<takt_core::places::Spot>,
    },
    /// A place whose spot is to be clicked on the map.
    PutPlace(String),
    ShowPlace(String),
    /// A condition the task needs (or, negated, needs not to hold).
    Requirement {
        condition_id: String,
        negated: bool,
    },
    /// A new condition, typed, that the task then needs.
    NewRequirement(String),
    Provide(String),
    Category(Option<String>),
    /// The device kind a condition means, or none.
    DeviceKind(Option<String>),
    MergeInto(String),
    DayStartCondition(String),
    Theme(String),
    Appearance(String),
    CaptureList(Option<String>),
    GoogleCalendar(Option<String>),
    SkipInstance,
    StopRecurring,
    DeleteAllOccurrences,
}

/// A row: title, detail, the key hint, and what picking it does.
pub struct Row {
    pub title: String,
    pub detail: String,
    pub keys: String,
    pub choice: Choice,
}

fn row(title: impl Into<String>, detail: impl Into<String>, choice: Choice) -> Row {
    Row {
        title: title.into(),
        detail: detail.into(),
        keys: String::new(),
        choice,
    }
}

/// The emoji and glyphs a sidebar row can wear; anything typed is offered
/// too.
pub const ICONS: &[(&str, &str)] = &[
    ("≡", "List"),
    ("📥", "Inbox"),
    ("💼", "Work"),
    ("🎓", "Study"),
    ("🔨", "Projects"),
    ("🏠", "Home"),
    ("❤️", "Health"),
    ("🏃", "Fitness"),
    ("📖", "Reading"),
    ("🎵", "Music"),
    ("⛵", "Sailing"),
    ("⭐", "Goals"),
    ("👥", "People"),
    ("📅", "Plans"),
    ("💡", "Ideas"),
    ("🌿", "Habits"),
    ("✈️", "Travel"),
    ("🎮", "Fun"),
];

/// Ranks `rows` against `query` with the palette's ranking; an empty query
/// keeps their order.
fn ranked(rows: Vec<Row>, query: &str) -> Vec<Row> {
    if query.trim().is_empty() {
        return rows;
    }
    let candidates = rows
        .iter()
        .map(|row| PaletteCandidate {
            title: row.title.clone(),
            detail: row.detail.clone(),
            keys: Vec::new(),
            boost: 0,
        })
        .collect();
    let order = palette_rank(query.into(), candidates);
    let mut slots: Vec<Option<Row>> = rows.into_iter().map(Some).collect();
    order
        .into_iter()
        .filter_map(|ix| slots.get_mut(ix as usize).and_then(Option::take))
        .collect()
}

impl App {
    pub fn open_picker(&mut self, picker: Picker) {
        self.open_overlay(Overlay::Picker(picker));
    }

    /// The link picker's placeholder, naming only the sources that are on.
    pub fn link_prompt(&self) -> &'static str {
        if self.plugin_on(super::plugins::Plugin::Obsidian) {
            "Search your Obsidian notes, or paste an address…"
        } else {
            "Paste a web address or a file path…"
        }
    }

    /// The line under the link picker saying what it can do, and what is
    /// switched off.
    pub fn link_help(&self) -> String {
        use super::plugins::Plugin;
        let mut said = vec!["Paste a web address or a file path to link it"];
        if self.plugin_on(Plugin::Obsidian) {
            said.push("type to search Obsidian notes");
        }
        let mut line = said.join(", ") + ".";
        let off: Vec<&str> = [
            (Plugin::Obsidian, "Obsidian"),
            (Plugin::GoogleDrive, "Google Drive"),
        ]
        .into_iter()
        .filter(|(p, _)| !self.plugin_on(*p))
        .map(|(_, name)| name)
        .collect();
        if !off.is_empty() {
            line.push_str(&format!(
                " {} can be switched on in Settings → Plugins.",
                off.join(" and ")
            ));
        }
        line
    }

    /// The placeholder the picker's field shows.
    pub fn picker_prompt(picker: &Picker) -> &'static str {
        match picker {
            Picker::MoveTask { .. } | Picker::MoveList { .. } => "Move to…",
            Picker::Blocker { .. } => "Wait on a task, or type a new one…",
            Picker::Link { .. } => "Paste a web address or a file path…",
            Picker::Waiting { .. } => "Who, when to follow up, every n days…",
            Picker::Icon { .. } => "An icon: search Google's by name, or type an emoji…",
            Picker::Place => "Where are you?",
            Picker::Places { .. } => "Name a place, or paste a map link beside its name…",
            Picker::TaskConditions { .. } => "Conditions it needs: ↩ ticks, !name for not…",
            Picker::ListConditions { .. } => {
                "Conditions every task in it needs: ↩ ticks, !name for not…"
            }
            Picker::DeviceKind { .. } => "The device it means…",
            Picker::Provides { .. } => "What it provides while it holds…",
            Picker::Category { .. } => "File under a category, or type a new one…",
            Picker::Merge { .. } => "Merge into…",
            Picker::DayStart => "What each day starts with…",
            Picker::Theme => "Choose a theme…",
            Picker::Appearance => "Light, dark, or the system's…",
            Picker::CaptureList => "Where quick capture lands…",
            Picker::GoogleCalendar => "The two-way Google calendar…",
            Picker::DeleteRecurring { .. } => "Skip this instance, or delete the whole series…",
        }
    }

    pub fn picker_rows(&self, picker: &Picker, query: &str) -> Vec<Row> {
        match picker {
            Picker::MoveTask { task_id } => self.move_task_rows(task_id, query),
            Picker::MoveList { list_id } => self.move_list_rows(list_id, query),
            Picker::Blocker { task_id } => self.blocker_rows(task_id, query),
            Picker::Link { task_id } => self.link_rows(task_id, query),
            Picker::Waiting { task_id } => self.waiting_rows(task_id, query),
            Picker::Place => {
                let current = self.current_place().map(|p| p.id);
                let rows = std::iter::once(row(
                    "Anywhere",
                    if current.is_none() { "now" } else { "" },
                    Choice::Place(None),
                ))
                .chain(self.places().into_iter().map(|place| {
                    let here = current.as_deref() == Some(place.id.as_str());
                    row(
                        place.name,
                        if here { "now" } else { "" },
                        Choice::Place(Some(place.id)),
                    )
                }))
                .collect();
                ranked(rows, query)
            }
            Picker::Places { task_id } => {
                let (existing, new) = self.places_picker_rows(task_id.as_deref(), query);
                let mut rows = ranked(existing, query);
                rows.extend(new);
                rows
            }
            Picker::TaskConditions { task_id } => self.task_condition_rows(task_id, query),
            Picker::ListConditions { list_id } => {
                let groups = self.list_requirements(list_id);
                self.requirement_rows(&groups, &[], query)
            }
            Picker::DeviceKind { condition_id } => {
                ranked(self.device_kind_rows(condition_id, true), query)
            }
            Picker::Provides { condition_id } => {
                let provides = self
                    .condition(condition_id)
                    .map(|c| c.provides.clone())
                    .unwrap_or_default();
                let rows = self
                    .conditions
                    .all
                    .iter()
                    // Nothing said about where you are can put a device in
                    // your hand, so a device condition is never provided.
                    .filter(|c| {
                        c.id != *condition_id
                            && !c.is_archived
                            && !takt_core::conditions::is_device(c)
                    })
                    .map(|c| {
                        let on = provides.contains(&c.id);
                        row(
                            format!("{} {}", if on { "☑" } else { "☐" }, c.name),
                            takt_core::conditions::effective_category(c).unwrap_or_default(),
                            Choice::Provide(c.id.clone()),
                        )
                    })
                    .collect();
                ranked(rows, query)
            }
            Picker::Category { condition_id } => {
                let mut rows: Vec<Row> = Vec::new();
                let typed = query.trim();
                let categories =
                    takt_core::conditions::condition_categories(self.conditions.all.clone());
                if !typed.is_empty() && !categories.iter().any(|c| c.eq_ignore_ascii_case(typed)) {
                    rows.push(row(
                        format!("New category \u{201c}{typed}\u{201d}"),
                        "",
                        Choice::Category(Some(typed.into())),
                    ));
                }
                let named = categories
                    .into_iter()
                    .map(|c| row(c.clone(), "", Choice::Category(Some(c))))
                    .chain(std::iter::once(row(
                        "No category",
                        "Other",
                        Choice::Category(None),
                    )))
                    // Device is a heading a kind of device files a
                    // condition under, so it is chosen here as well as
                    // from the condition's menu.
                    .chain(self.device_kind_rows(condition_id, false))
                    .collect();
                rows.extend(ranked(named, query));
                rows
            }
            Picker::Merge { from } => {
                let rows = self
                    .conditions
                    .all
                    .iter()
                    .filter(|c| c.id != *from)
                    .map(|c| {
                        row(
                            c.name.clone(),
                            takt_core::conditions::effective_category(c).unwrap_or_default(),
                            Choice::MergeInto(c.id.clone()),
                        )
                    })
                    .collect();
                ranked(rows, query)
            }
            Picker::DayStart => {
                let starts = self
                    .conditions
                    .day_start
                    .as_ref()
                    .map(|d| d.condition_ids.clone())
                    .unwrap_or_default();
                let rows = self
                    .conditions
                    .all
                    .iter()
                    // A device condition holds by itself where it does, so
                    // a day has no need to start with it.
                    .filter(|c| !c.is_archived && !takt_core::conditions::is_device(c))
                    .map(|c| {
                        let on = starts.contains(&c.id);
                        row(
                            format!("{} {}", if on { "☑" } else { "☐" }, c.name),
                            takt_core::conditions::effective_category(c).unwrap_or_default(),
                            Choice::DayStartCondition(c.id.clone()),
                        )
                    })
                    .collect();
                ranked(rows, query)
            }
            Picker::Theme => {
                let current = self.prefs.theme.clone();
                let rows = self
                    .library
                    .themes
                    .iter()
                    .map(|theme| {
                        row(
                            theme.name(),
                            if theme.id() == current {
                                "in force"
                            } else if theme
                                .id()
                                .starts_with(takt_core::theme::zed::IDENTIFIER_PREFIX)
                            {
                                "Zed theme"
                            } else {
                                ""
                            },
                            Choice::Theme(theme.id()),
                        )
                    })
                    .collect();
                ranked(rows, query)
            }
            Picker::GoogleCalendar => {
                let rows =
                    std::iter::once(row("None", "", Choice::GoogleCalendar(None)))
                        .chain(self.google_calendar_choices().into_iter().map(
                            |(id, name, detail)| {
                                row(name, &detail, Choice::GoogleCalendar(Some(id)))
                            },
                        ))
                        .collect();
                ranked(rows, query)
            }
            Picker::DeleteRecurring {
                is_daily,
                is_commitment,
                ..
            } => {
                let mut rows = Vec::new();
                if *is_daily {
                    rows.push(row(
                        "Skip today’s instance",
                        "Sets today aside; daily keeps repeating",
                        Choice::SkipInstance,
                    ));
                    rows.push(row(
                        if *is_commitment {
                            "Stop commitment"
                        } else {
                            "Stop repeating (archive daily)"
                        },
                        "Stops future days and keeps logged history",
                        Choice::StopRecurring,
                    ));
                    rows.push(row(
                        "Delete entire daily",
                        "Permanently removes this task and all history",
                        Choice::DeleteAllOccurrences,
                    ));
                } else {
                    rows.push(row(
                        "Skip this occurrence",
                        "Skips this turn and schedules the next one",
                        Choice::SkipInstance,
                    ));
                    rows.push(row(
                        "Delete entire repeating task",
                        "Permanently removes this task and stops future repeats",
                        Choice::DeleteAllOccurrences,
                    ));
                }
                ranked(rows, query)
            }
            Picker::CaptureList => {
                let rows = std::iter::once(row("Inbox", "", Choice::CaptureList(None)))
                    .chain(
                        self.lists_in_sidebar_order()
                            .into_iter()
                            .map(|id| row(self.list_name(&id), "", Choice::CaptureList(Some(id)))),
                    )
                    .collect();
                ranked(rows, query)
            }
            Picker::Appearance => {
                let rows = ["system", "light", "dark"]
                    .into_iter()
                    .map(|mode| {
                        row(
                            match mode {
                                "light" => "Light",
                                "dark" => "Dark",
                                _ => "As the system is",
                            },
                            if self.prefs.appearance == mode {
                                "in force"
                            } else {
                                ""
                            },
                            Choice::Appearance(mode.into()),
                        )
                    })
                    .collect();
                ranked(rows, query)
            }
            Picker::Icon { .. } => {
                let typed = query.trim();
                let mut rows: Vec<Row> = Vec::new();
                if !typed.is_empty() && typed.chars().count() <= 2 && !typed.is_ascii() {
                    rows.push(row(typed, "Typed", Choice::Icon(typed.into())));
                }
                let icons = ICONS
                    .iter()
                    .map(|(glyph, name)| {
                        row(
                            format!("{glyph}  {name}"),
                            "",
                            Choice::Icon((*glyph).into()),
                        )
                    })
                    .collect();
                rows.extend(ranked(icons, query));
                // Google's Material Symbols: a few to start, then any of
                // the four thousand by name as it is typed.
                let symbols = if typed.is_empty() {
                    crate::material_symbols::SUGGESTED.to_vec()
                } else {
                    crate::material_symbols::search(typed, 80)
                };
                rows.extend(symbols.into_iter().map(|name| {
                    row(
                        crate::material_symbols::label(name),
                        "Google",
                        Choice::Icon(crate::material_symbols::pref_value(name)),
                    )
                }));
                rows
            }
        }
    }

    fn list_name(&self, id: &str) -> String {
        self.list(id).map(|l| l.name.clone()).unwrap_or_default()
    }

    fn move_task_rows(&self, task_id: &str, query: &str) -> Vec<Row> {
        let task = self
            .task(task_id)
            .cloned()
            .or_else(|| self.store.core.task(task_id.into()).ok().flatten());
        let mut rows = Vec::new();
        for id in self.lists_in_sidebar_order() {
            if task
                .as_ref()
                .is_some_and(|t| t.list_id == id && t.parent_task_id.is_none())
            {
                continue;
            }
            let folder = self
                .list(&id)
                .and_then(|l| l.folder_id.as_deref())
                .and_then(|f| self.folder(f))
                .map(|f| f.name.clone())
                .unwrap_or_default();
            rows.push(row(self.list_name(&id), folder, Choice::TaskToList(id)));
        }
        for nested in &self.nested_lists {
            if nested.task.id == task_id {
                continue;
            }
            rows.push(row(
                nested.task.title.clone(),
                format!("in {}", self.list_name(&nested.task.list_id)),
                Choice::TaskUnder {
                    list_id: nested.task.list_id.clone(),
                    parent: nested.task.id.clone(),
                },
            ));
        }
        // A nested list can also leave its list for the sidebar.
        if task
            .as_ref()
            .is_some_and(|t| t.item_kind.as_deref() == Some("list"))
        {
            rows.push(row(
                "Top level",
                "As its own list",
                Choice::TaskToFolder(None),
            ));
            for folder in &self.folders {
                rows.push(row(
                    folder.name.clone(),
                    "As its own list, in the folder",
                    Choice::TaskToFolder(Some(folder.id.clone())),
                ));
            }
        }
        ranked(rows, query)
    }

    fn move_list_rows(&self, list_id: &str, query: &str) -> Vec<Row> {
        let current = self.list(list_id).and_then(|l| l.folder_id.clone());
        let mut rows = Vec::new();
        if current.is_some() {
            rows.push(row(
                "Top level",
                "Out of its folder",
                Choice::ListToFolder(None),
            ));
        }
        for folder in &self.folders {
            if Some(&folder.id) != current.as_ref() {
                rows.push(row(
                    folder.name.clone(),
                    "Folder",
                    Choice::ListToFolder(Some(folder.id.clone())),
                ));
            }
        }
        for id in self.lists_in_sidebar_order() {
            if id != list_id && self.list(&id).is_some_and(|l| l.system_role.is_none()) {
                rows.push(row(
                    self.list_name(&id),
                    "Nest inside, as a list in it",
                    Choice::ListInto(id),
                ));
            }
        }
        ranked(rows, query)
    }

    fn blocker_rows(&self, task_id: &str, query: &str) -> Vec<Row> {
        let mut rows = Vec::new();
        let typed = query.trim();
        if !typed.is_empty() {
            rows.push(row(
                format!("New task \u{201c}{typed}\u{201d}"),
                "Made just above, to do first",
                Choice::NewBlocker(typed.into()),
            ));
            let current_list = self.task(task_id).map(|t| t.list_id.clone());
            let mut hits = self
                .store
                .core
                .search_tasks(
                    self.store.workspace_id.clone(),
                    typed.into(),
                    false,
                    false,
                    120,
                )
                .unwrap_or_default();
            if let Some(ref list_id) = current_list {
                let (mut in_list, mut other): (Vec<_>, Vec<_>) = hits
                    .into_iter()
                    .partition(|hit| hit.task.list_id == *list_id);
                in_list.append(&mut other);
                hits = in_list;
            }
            hits.truncate(40);
            for hit in hits {
                if hit.task.id == task_id {
                    continue;
                }
                rows.push(row(
                    hit.task.title.clone(),
                    self.list_name(&hit.task.list_id),
                    Choice::AddBlocker(hit.task.id.clone()),
                ));
            }
        }
        for blocker in self
            .store
            .core
            .task_blockers(task_id.into())
            .unwrap_or_default()
        {
            let state = if blocker.status == "open" {
                "waits on it"
            } else {
                "done"
            };
            rows.push(row(
                format!("Stop waiting on \u{201c}{}\u{201d}", blocker.title),
                state,
                Choice::RemoveBlocker(blocker.id.clone()),
            ));
        }
        rows
    }

    fn link_rows(&self, task_id: &str, query: &str) -> Vec<Row> {
        let mut rows = Vec::new();
        if let Some(url) = takt_core::links::link_from_text(query.into()) {
            rows.push(row(format!("Link {url}"), "Add", Choice::AddLink(url)));
        } else if let Some(path) = local_path(query) {
            rows.push(row(
                format!("Link {path}"),
                "Add a file",
                Choice::AddLink(path),
            ));
        }
        let (notes, drive, drive_error) = self.link_candidates(query);
        let found = !notes.is_empty() || !drive.is_empty();
        rows.extend(notes.into_iter().chain(drive).map(|c| {
            row(
                c.title.clone(),
                c.subtitle.clone(),
                Choice::AddNamedLink {
                    url: c.url,
                    title: c.title,
                    mime_type: c.mime_type,
                },
            )
        }));
        if let Some(error) = drive_error {
            rows.push(row("Google Drive", error, Choice::Nothing));
        }
        // Whether anything but the Drive row is offered: none means the
        // task's own links are what the query is matched against.
        let offered = !rows.is_empty();
        if self.drive_linking_on() {
            rows.push(row(
                "Choose files from Google Drive\u{2026}",
                "Opens in your browser",
                Choice::PickDrive,
            ));
        }
        if found {
            return rows;
        }
        let links = self
            .store
            .core
            .task_links(task_id.into())
            .unwrap_or_default();
        let existing: Vec<Row> = links
            .iter()
            .flat_map(|link| {
                [
                    row(
                        link.title.clone(),
                        link.url.clone(),
                        Choice::OpenLink(link.url.clone()),
                    ),
                    row(
                        format!("Remove \u{201c}{}\u{201d}", link.title),
                        link.url.clone(),
                        Choice::RemoveLink(link.url.clone()),
                    ),
                ]
            })
            .collect();
        rows.extend(ranked(existing, if offered { "" } else { query }));
        rows
    }

    fn waiting_rows(&self, task_id: &str, query: &str) -> Vec<Row> {
        let mut rows = Vec::new();
        if let Some(reading) = read_waiting(query, &self.store.zone) {
            rows.push(row(
                reading.describe(),
                "Set",
                Choice::Waiting(query.into()),
            ));
        }
        if self.meta(task_id).is_some_and(|m| m.waiting_on.is_some()) {
            rows.push(row(
                "Stop waiting",
                "Take it out of Waiting on",
                Choice::StopWaiting,
            ));
        }
        rows
    }

    fn task_condition_rows(&self, task_id: &str, query: &str) -> Vec<Row> {
        let groups = self
            .store
            .core
            .editor_snapshot(task_id.into())
            .ok()
            .and_then(|s| s.planning)
            .and_then(|p| p.requirement_groups)
            .unwrap_or_default();
        let inherited = self
            .store
            .core
            .inherited_requirements(task_id.into())
            .unwrap_or_default();
        self.requirement_rows(&groups, &inherited, query)
    }

    /// A row for each kind of device a condition can mean, the one it means
    /// marked, and (`with_none`, or when it is one) the way back to an
    /// ordinary condition.
    fn device_kind_rows(&self, condition_id: &str, with_none: bool) -> Vec<Row> {
        use super::conditions::device_title;
        let current = self
            .condition(condition_id)
            .and_then(|c| c.device_kind.clone())
            .filter(|k| !k.trim().is_empty());
        let mut rows = Vec::new();
        if with_none || current.is_some() {
            rows.push(row(
                if current.is_none() {
                    "☑ Not a device"
                } else {
                    "☐ Not a device"
                },
                "An ordinary condition, said to hold or not",
                Choice::DeviceKind(None),
            ));
        }
        for kind in takt_core::conditions::DEVICE_KINDS {
            let on = current.as_deref() == Some(kind);
            let title = device_title(Some(kind));
            rows.push(row(
                format!("{} Device: {title}", if on { "☑" } else { "☐" }),
                format!("Holds by itself on a {}", title.to_lowercase()),
                Choice::DeviceKind(Some(kind.to_string())),
            ));
        }
        rows
    }

    /// The conditions to tick for what something needs, each marked by
    /// what `groups` say of it. What it inherits from its lists is named
    /// beside a condition it does not need itself, since ticking it here
    /// would only repeat it.
    fn requirement_rows(
        &self,
        groups: &[Vec<String>],
        inherited: &[takt_core::conditions::InheritedRequirement],
        query: &str,
    ) -> Vec<Row> {
        use super::conditions::requirement_in;
        let (negated, typed) = match query.trim().strip_prefix('!') {
            Some(rest) => (true, rest.trim()),
            None => (false, query.trim()),
        };
        let mut rows: Vec<Row> = Vec::new();
        let exists = self
            .conditions
            .all
            .iter()
            .any(|c| c.name.eq_ignore_ascii_case(typed));
        if !typed.is_empty() && !exists {
            rows.push(row(
                format!("New condition \u{201c}{typed}\u{201d}"),
                "Made, and needed",
                Choice::NewRequirement(typed.into()),
            ));
        }
        let listed = self
            .conditions
            .all
            .iter()
            .filter(|c| !c.is_archived)
            .map(|c| {
                let mark = match requirement_in(groups, &c.id) {
                    Some(true) => "☒ not",
                    Some(false) => "☑",
                    None => "☐",
                };
                let from = inherited
                    .iter()
                    .find(|i| requirement_in(&i.groups, &c.id).is_some())
                    .filter(|_| mark == "☐")
                    .map(|i| format!("from {}", i.list_name));
                row(
                    format!("{mark} {}", c.name),
                    from.unwrap_or_else(|| {
                        takt_core::conditions::effective_category(c).unwrap_or_default()
                    }),
                    Choice::Requirement {
                        condition_id: c.id.clone(),
                        negated,
                    },
                )
            })
            .collect();
        rows.extend(ranked(listed, typed));
        rows
    }

    /// Picking a row.
    pub fn apply_choice(&mut self, picker: Picker, choice: Choice) {
        let now = now_ms();
        match (picker, choice) {
            (Picker::Place, Choice::Place(place)) => self.set_place(place),
            (Picker::Places { task_id }, choice) => self.apply_place_choice(task_id, choice),
            (
                Picker::TaskConditions { task_id },
                Choice::Requirement {
                    condition_id,
                    negated,
                },
            ) => self.toggle_task_requirement(&task_id, &condition_id, negated),
            (
                Picker::ListConditions { list_id },
                Choice::Requirement {
                    condition_id,
                    negated,
                },
            ) => self.toggle_list_requirement(&list_id, &condition_id, negated),
            (Picker::ListConditions { list_id }, Choice::NewRequirement(name)) => {
                let ws = self.store.workspace_id.clone();
                if let Some(id) =
                    self.write(|s| s.core.create_condition_in_category(ws, name, None, now))
                {
                    self.reload_conditions();
                    self.toggle_list_requirement(&list_id, &id, false);
                }
            }
            (
                Picker::DeviceKind { condition_id } | Picker::Category { condition_id },
                Choice::DeviceKind(kind),
            ) => self.set_condition_device_kind(&condition_id, kind),
            (Picker::TaskConditions { task_id }, Choice::NewRequirement(name)) => {
                let ws = self.store.workspace_id.clone();
                if let Some(id) =
                    self.write(|s| s.core.create_condition_in_category(ws, name, None, now))
                {
                    self.reload_conditions();
                    self.toggle_task_requirement(&task_id, &id, false);
                }
            }
            (Picker::Provides { condition_id }, Choice::Provide(id)) => {
                let mut provides = self
                    .condition(&condition_id)
                    .map(|c| c.provides.clone())
                    .unwrap_or_default();
                if provides.contains(&id) {
                    provides.retain(|other| *other != id);
                } else {
                    provides.push(id);
                }
                self.write(|s| {
                    s.core
                        .set_condition_provides(condition_id.clone(), provides, now)
                });
                self.reload_conditions();
                self.reload_today();
            }
            (Picker::Category { condition_id }, Choice::Category(category)) => {
                self.write(|s| {
                    s.core
                        .set_condition_category(condition_id.clone(), category, now)
                });
                self.reload_conditions();
            }
            (Picker::Merge { from }, Choice::MergeInto(into)) => {
                if self
                    .write(|s| s.core.merge_conditions(from.clone(), into.clone(), now))
                    .is_some()
                {
                    self.conditions.cursor = Some(super::conditions::Row::Condition(into));
                    self.reload_conditions();
                    self.reload_today();
                }
            }
            (Picker::Theme, Choice::Theme(id)) => {
                self.prefs.theme = id;
                self.prefs.save();
                self.share_theme_choice();
            }
            (Picker::GoogleCalendar, Choice::GoogleCalendar(id)) => {
                self.choose_google_calendar(id);
            }
            (Picker::CaptureList, Choice::CaptureList(id)) => {
                self.prefs.quick_capture_list = id;
                self.prefs.save();
            }
            (Picker::Appearance, Choice::Appearance(mode)) => {
                self.prefs.appearance = mode;
                self.prefs.save();
            }
            (Picker::DayStart, Choice::DayStartCondition(id)) => {
                self.toggle_day_start_condition(&id)
            }
            (Picker::MoveTask { task_id }, Choice::TaskToList(list_id)) => {
                if self
                    .write(|s| {
                        s.core
                            .move_task(task_id.clone(), list_id.clone(), None, true, now)
                    })
                    .is_some()
                {
                    self.message = Some(format!("Moved to {}.", self.list_name(&list_id)));
                    self.after_structure_change();
                }
            }
            (Picker::MoveTask { task_id }, Choice::TaskUnder { list_id, parent }) => {
                if self
                    .write(|s| {
                        s.core
                            .move_task(task_id.clone(), list_id, Some(parent), false, now)
                    })
                    .is_some()
                {
                    self.after_structure_change();
                }
            }
            (Picker::MoveTask { task_id }, Choice::TaskToFolder(folder)) => {
                if let Some(list_id) =
                    self.write(|s| s.core.move_task_to_folder(task_id.clone(), folder, now))
                {
                    self.after_structure_change();
                    if matches!(&self.scope, Scope::List { entered: Some(e), .. } if *e == task_id)
                    {
                        self.select_list(&list_id);
                    }
                }
            }
            (Picker::MoveList { list_id }, Choice::ListToFolder(folder)) => {
                if self
                    .write(|s| s.core.move_list(list_id.clone(), folder.clone(), now))
                    .is_some()
                {
                    if let Some(folder) = folder {
                        self.prefs.expanded_folders.insert(folder);
                        self.prefs.save();
                    }
                    self.reload_sidebar();
                }
            }
            (Picker::MoveList { list_id }, Choice::ListInto(into)) => {
                if let Some(task_id) =
                    self.write(|s| s.core.nest_list(list_id.clone(), into.clone(), None, now))
                {
                    self.reload_sidebar();
                    self.select_list(&into);
                    self.selected_task = Some(task_id);
                    self.region = Region::Tasks;
                }
            }
            (Picker::Blocker { task_id }, Choice::AddBlocker(blocker)) => {
                if self
                    .write(|s| {
                        s.core
                            .add_task_blocker(task_id.clone(), blocker.clone(), now)
                    })
                    .is_some()
                {
                    self.message = Some("Now waits on it.".into());
                    self.after_structure_change();
                }
            }
            (Picker::Blocker { task_id }, Choice::NewBlocker(title)) => {
                let Some(task) = self.task(&task_id).cloned() else {
                    return;
                };
                let new = NewTask {
                    list_id: task.list_id.clone(),
                    title,
                    parent_task_id: task.parent_task_id.clone(),
                    kind: "task".into(),
                    adjacent_task_id: Some(task.id.clone()),
                    above: true,
                    ..Default::default()
                };
                if self
                    .write(|s| s.core.create_task_blocker(task_id.clone(), new, now))
                    .is_some()
                {
                    self.after_structure_change();
                }
            }
            (Picker::Blocker { task_id }, Choice::RemoveBlocker(blocker)) => {
                if self
                    .write(|s| s.core.remove_task_blocker(task_id.clone(), blocker))
                    .is_some()
                {
                    self.after_structure_change();
                }
            }
            (Picker::Link { task_id }, Choice::AddLink(url)) => {
                if self
                    .write(|s| s.core.add_task_link(task_id.clone(), url, None, None, now))
                    .is_some()
                {
                    self.patch_details(&task_id);
                    self.message = Some("Linked.".into());
                }
            }
            (
                Picker::Link { task_id },
                Choice::AddNamedLink {
                    url,
                    title,
                    mime_type,
                },
            ) => {
                if self
                    .write(|s| {
                        s.core
                            .add_task_link(task_id.clone(), url, Some(title), mime_type, now)
                    })
                    .is_some()
                {
                    self.patch_details(&task_id);
                    self.message = Some("Linked.".into());
                }
            }
            (Picker::Link { task_id }, Choice::PickDrive) => self.pick_drive(&task_id),
            (Picker::Link { .. }, Choice::OpenLink(url)) => open_address(&url),
            (Picker::Link { task_id }, Choice::RemoveLink(url)) => {
                if self
                    .write(|s| s.core.remove_task_link(task_id.clone(), url, now))
                    .is_some()
                {
                    self.patch_details(&task_id);
                }
            }
            (Picker::Waiting { task_id }, Choice::Waiting(raw)) => {
                let Some(reading) = read_waiting(&raw, &self.store.zone) else {
                    return;
                };
                if self
                    .write(|s| {
                        s.core.set_waiting(
                            task_id.clone(),
                            Some(reading.who.clone()),
                            reading.follow_up_ms,
                            reading.every_days,
                            now,
                        )
                    })
                    .is_some()
                {
                    self.message = Some(format!("Waiting on {}.", reading.who));
                    self.after_structure_change();
                }
            }
            (Picker::Waiting { task_id }, Choice::StopWaiting) => {
                if self
                    .write(|s| s.core.set_waiting(task_id.clone(), None, None, None, now))
                    .is_some()
                {
                    self.after_structure_change();
                }
            }
            (Picker::Icon { row_id }, Choice::Icon(glyph)) => {
                if glyph == "≡" {
                    self.prefs.icons.remove(&row_id);
                } else {
                    self.prefs.icons.insert(row_id, glyph);
                }
                self.prefs.save();
            }
            (
                Picker::DeleteRecurring {
                    task_id,
                    title,
                    is_daily,
                    ..
                },
                Choice::SkipInstance,
            ) => {
                let zone = self.store.zone.clone();
                if is_daily {
                    if self
                        .write(|s| s.core.skip_daily_today(task_id.clone(), now, zone))
                        .is_some()
                    {
                        self.message = Some(format!(
                            "Skipped today’s instance of \u{201c}{title}\u{201d}."
                        ));
                        self.after_structure_change();
                    }
                } else if self
                    .write(|s| {
                        s.core
                            .set_status(task_id.clone(), "cancelled".into(), now, zone)
                    })
                    .is_some()
                {
                    self.message = Some(format!(
                        "Skipped this occurrence of \u{201c}{title}\u{201d}; next turn scheduled."
                    ));
                    self.after_structure_change();
                }
            }
            (
                Picker::DeleteRecurring {
                    task_id,
                    title,
                    is_commitment,
                    ..
                },
                Choice::StopRecurring,
            ) => {
                let zone = self.store.zone.clone();
                let ok = if is_commitment {
                    self.write(|s| s.core.stop_commitment(task_id.clone(), now, zone))
                        .is_some()
                } else {
                    self.write(|s| s.core.archive_daily(task_id.clone(), now))
                        .is_some()
                };
                if ok {
                    self.message = Some(format!(
                        "Stopped repeating \u{201c}{title}\u{201d}; history kept."
                    ));
                    self.after_structure_change();
                }
            }
            (Picker::DeleteRecurring { task_id, .. }, Choice::DeleteAllOccurrences) => {
                self.delete_task(&task_id);
            }
            _ => {}
        }
    }

    /// A write that moved tasks about: the scope, the sidebar and the
    /// details are read again.
    pub fn after_structure_change(&mut self) {
        self.reload_sidebar();
        self.reload_details();
        self.reload_rows();
        self.reload_today();
    }

    /// `taskMove`: the selection, or from the sidebar the row the cursor is
    /// on.
    pub fn begin_move(&mut self) {
        if self.region == Region::Sidebar {
            match self.sidebar_cursor_row().map(|row| row.kind.clone()) {
                Some(super::sidebar::RowKind::List(id))
                    if self.list(&id).is_some_and(|l| l.system_role.is_none()) =>
                {
                    self.open_picker(Picker::MoveList { list_id: id })
                }
                Some(super::sidebar::RowKind::NestedList(id)) => {
                    self.open_picker(Picker::MoveTask { task_id: id })
                }
                _ => {}
            }
            return;
        }
        if let Some(id) = self.selected_task.clone() {
            self.open_picker(Picker::MoveTask { task_id: id });
        }
    }

    /// Opens a picker on the selected task, unless it is a list.
    pub fn pick_for_selected_task(&mut self, make: impl FnOnce(String) -> Picker) {
        match self.selected() {
            Some(task) if task.item_kind.as_deref() != Some("list") => {
                let picker = make(task.id.clone());
                self.open_picker(picker);
            }
            Some(_) => self.message = Some("A list can't do that.".into()),
            None => {}
        }
    }
}

/// An absolute or home-relative path to something on disk.
fn local_path(text: &str) -> Option<String> {
    let text = text.trim();
    let expanded = match text.strip_prefix("~/") {
        Some(rest) => format!("{}/{rest}", std::env::var("HOME").ok()?),
        None => text.to_string(),
    };
    (expanded.starts_with('/') && std::path::Path::new(&expanded).exists())
        .then(|| format!("file://{expanded}"))
}

/// Opens an address with whatever the Mac opens it with.
pub fn open_address(url: &str) {
    let _ = std::process::Command::new("/usr/bin/open").arg(url).spawn();
}

/// `Sam, fri 9am, every 3`: who, when to follow up, how often again.
#[derive(Debug, Clone, PartialEq)]
pub struct WaitingReading {
    pub who: String,
    pub follow_up_ms: Option<i64>,
    pub every_days: Option<u32>,
}

impl WaitingReading {
    fn describe(&self) -> String {
        let mut text = format!("Waiting on {}", self.who);
        if let Some(ms) = self.follow_up_ms {
            text.push_str(&format!(
                " · follow up {}",
                super::inspector::format_moment(ms)
            ));
        }
        if let Some(days) = self.every_days {
            text.push_str(&format!(
                " · again every {days} day{}",
                if days == 1 { "" } else { "s" }
            ));
        }
        text
    }
}

pub fn read_waiting(raw: &str, zone: &str) -> Option<WaitingReading> {
    let mut parts = raw.split(',').map(str::trim).filter(|p| !p.is_empty());
    let who = parts.next()?.to_string();
    let mut reading = WaitingReading {
        who,
        follow_up_ms: None,
        every_days: None,
    };
    for part in parts {
        let lower = part.to_lowercase();
        if let Some(rest) = lower.strip_prefix("every") {
            let days = rest
                .trim()
                .trim_end_matches("days")
                .trim_end_matches("day")
                .trim();
            reading.every_days = if days.is_empty() {
                Some(1)
            } else {
                days.parse().ok()
            };
        } else {
            reading.follow_up_ms = super::typed::moment(part, zone);
        }
    }
    Some(reading)
}

/// The repeats the core understands, the current one marked, and what
/// was typed when it reads as one too.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waiting_reads_who_when_and_how_often() {
        let reading = read_waiting("Sam, every 3 days", "Europe/London").unwrap();
        assert_eq!(reading.who, "Sam");
        assert_eq!(reading.every_days, Some(3));
        assert_eq!(reading.follow_up_ms, None);
        let reading = read_waiting("Sam, tomorrow 9am", "Europe/London").unwrap();
        assert!(reading.follow_up_ms.is_some());
        assert!(read_waiting("  ", "UTC").is_none());
    }
}
