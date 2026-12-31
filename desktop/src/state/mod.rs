//! What the window shows and where the keyboard is, held in memory.
//!
//! The Swift app's `WorkspaceViewModel`, rebuilt around one rule it never
//! kept: a write patches what is held, and only another process's write
//! (`data_version`) reads a scope again. Each concern is its own file:
//! `sidebar` the left dock's rows and cursor, `outline` the task rows,
//! `navigation` where you are, `commands` what each catalogue command does.

pub mod actions;
pub mod adopt;
pub mod agent;
pub mod ask;
pub mod board;
pub mod capture;
pub mod celebration;
pub mod checkvist;
pub mod columns;
pub mod commands;
pub mod commitment_form;
pub mod conditions;
pub mod context_menu;
pub mod date_edit;
pub mod details;
pub mod docks;
pub mod drag;
pub mod engines;
pub mod focus;
pub mod focus_prompt;
pub mod forms;
pub mod google;
pub mod inspector;
pub mod inspector_container;
pub mod integrations;
pub mod library;
pub mod links;
pub mod log_edit;
pub mod markdown;
pub mod matrix;
pub mod mcp_clients;
pub mod menubar;
pub mod metrics;
pub mod navigation;
pub mod notes_editor;
pub mod outline;
pub mod pickers;
pub mod places;
pub mod plugins;
pub mod prefs;
pub mod reminders;
pub mod repeat;
pub mod review;
pub mod rules;
pub mod settings;
pub mod sharing;
pub mod sidebar;
pub mod store;
pub mod today;
pub mod typed;

use crate::keys::{Bindings, Sequence};
use outline::OutlineRow;
use prefs::Prefs;
use sidebar::SidebarRow;
use std::collections::HashSet;
use store::Store;
use takt_core::filter_lists::FilterListRow;
use takt_core::keymap::CommandSurface;
use takt_core::records::{FolderRow, ListRow, OutlineItem, TaskRow};

/// Where you are: what the main pane draws its tasks from.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Scope {
    /// One list, or a task inside it entered as though it were a list.
    List {
        list_id: String,
        entered: Option<String>,
    },
    /// Every active list.
    Everything,
    /// A folder's lists, its sub-folders' included.
    Folder(String),
    /// A saved filter list's matches.
    FilterList(String),
    /// The day's plan and what to do next, from every list. A list like any
    /// other: the outline draws it as the plan, the board and the matrix
    /// draw its tasks as cards.
    Today,
}

/// How the main pane draws the scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    Board,
    Outline,
    Matrix,
    /// The Places plugin's; only while it is on.
    Map,
}

impl ViewMode {
    pub fn title(self) -> &'static str {
        match self {
            ViewMode::Board => "Board",
            ViewMode::Outline => "Outline",
            ViewMode::Matrix => "Matrix",
            ViewMode::Map => "Map",
        }
    }
}

/// Which region has the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Region {
    Sidebar,
    Tasks,
    Inspector,
    /// The right dock's Conditions tab.
    Conditions,
    /// The bottom dock's done rail.
    Done,
    /// The bottom dock's timeline.
    Timeline,
    /// The left dock's agent panel.
    Agent,
}

/// Something drawn over the panes that owns the keyboard while it is up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Overlay {
    CommandPalette,
    ListNavigator,
    Search,
    KeyboardReference,
    /// A choice about one thing: where it goes, what it waits on.
    Picker(pickers::Picker),
    /// What the app knows about itself: files, problems, timings.
    Diagnostics,
    Settings,
}

/// A text field in a row, open for typing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Editing {
    /// Renaming a task in place.
    TaskTitle {
        task_id: String,
    },
    /// A new task, drafted in place below, above or under `anchor`.
    NewTask {
        list_id: String,
        parent_id: Option<String>,
        /// Inserted after this sibling; at the start when absent.
        after: Option<String>,
    },
    /// A new card, drafted below the selected card in its board column
    /// (at the foot when none is), or in a matrix quadrant (`None`: the
    /// unplaced ones).
    NewCard {
        list_id: String,
        place: board::CardPlace,
        /// The card it goes below, in the same column and list.
        after: Option<String>,
    },
    /// Renaming a list or folder in the sidebar.
    SidebarName {
        row_id: String,
    },
    /// A new list or folder, named in the sidebar.
    NewList {
        folder_id: Option<String>,
    },
    NewFolder {
        parent_id: Option<String>,
    },
    /// A board column's name, new or renamed.
    ColumnName(columns::ColumnName),
    /// A filter list's or a rule column's rules, as text.
    Rules(columns::RulesTarget),
    /// The Conditions tab's free time, typed.
    ConditionTime,
    /// A condition's name; none for a new one.
    ConditionName(Option<String>),
    /// A condition category's new name; the category, none for "Other".
    CategoryName(Option<String>),
    /// The agent panel's message box.
    AgentMessage,
    /// The note on the focus prompt.
    FocusNote,
    /// A global shortcut, recorded from the next key pressed.
    Hotkey(crate::platform::hotkeys::Hotkey),
    /// One answer typed into a sheet: an email, a password, a server.
    Ask(ask::Ask),
    /// A field of the inspector, by its stop.
    InspectorField {
        task_id: String,
        stop: &'static str,
    },
    /// A calendar open under the inspector's start or due row: the day the
    /// keyboard is on and the time it would be set at.
    Date(date_edit::DateEdit),
    /// The repeat selector open under the inspector's repeat row.
    Repeat(repeat::RepeatEdit),
    /// The "Commit periodically" form: `App::commitment_form` holds it,
    /// so a key that changes it doesn't reopen the title field.
    Commitment,
    /// The minute selector open under the inspector's Log time row.
    Log(log_edit::LogEdit),
    /// The Markdown editor, over the window: `App::notes_editor` says what
    /// it edits.
    NotesEditor,
}

pub struct App {
    pub store: Store,
    pub bindings: Bindings,
    pub sequence: Sequence,
    pub prefs: Prefs,

    // What the sidebar is made of.
    pub folders: Vec<FolderRow>,
    pub lists: Vec<ListRow>,
    pub archived_lists: Vec<ListRow>,
    pub nested_lists: Vec<OutlineItem>,
    pub filter_lists: Vec<FilterListRow>,
    pub task_counts: std::collections::HashMap<String, i64>,
    /// The lists shared with other accounts, read with the sidebar.
    pub shared_list_ids: std::collections::HashSet<String>,
    /// The prioritised lists, most important first: the sidebar's
    /// Priorities, and the order Up next leads each column with.
    pub prioritised_list_ids: Vec<String>,
    pub sidebar_rows: Vec<SidebarRow>,
    /// A right-click menu, while one is open.
    pub context_menu: Option<context_menu::ContextMenu>,
    pub sidebar_cursor: Option<String>,

    // Where you are.
    pub scope: Scope,
    pub view_mode: ViewMode,
    pub region: Region,
    pub overlay: Option<Overlay>,
    pub editing: Option<Editing>,
    pub back_stack: Vec<String>,
    pub forward_stack: Vec<String>,
    walking_history: bool,

    // The tasks on screen: every row the scope holds, and those drawn.
    /// Blocked, buried, waiting, linked, priority and tags, by task.
    pub details: details::Details,
    /// The Conditions tab: the conditions, what holds, the cursor.
    pub conditions: conditions::Conditions,
    /// The themes and the keymap file, and what in them could not be read.
    pub library: library::Library,
    pub agent: agent::Agent,
    /// Sync with the account's other devices.
    pub sync: crate::sync::Sync,
    /// Quick ask's thread (`aa`), apart from the panel's, and its task.
    pub quick_agent: agent::Agent,
    pub quick_task: Option<String>,
    /// The Google Calendar and Tasks mirrors' worker.
    pub google: google::Google,
    /// What the link picker searches (`links.rs`).
    pub links: links::Links,
    /// Progress metric providers polling linked writing/reading files (`metrics.rs`).
    pub metrics: metrics::Metrics,
    /// The Markdown editor, while it is open (`notes_editor.rs`).
    pub notes_editor: Option<notes_editor::NotesEditor>,
    /// The Places plugin's places, and one being put on the map.
    pub map_places: places::MapPlaces,
    /// When reminders were last read.
    pub reminders_looked_ms: i64,
    /// Text the agent's message box opens with.
    pub agent_draft: Option<String>,
    /// The done rail's cursor.
    pub done_cursor: Option<String>,
    pub timeline: review::Timeline,
    pub progress: review::Progress,
    pub daily_progress_board: Vec<review::DailyProgressEntry>,
    /// `:` typed: the digits so far of a row to jump to.
    pub number_jump: Option<String>,
    pub all_rows: Vec<OutlineRow>,
    pub rows: Vec<OutlineRow>,
    /// The day and the ladder, and whether they want ranking again.
    pub today: today::Today,
    pub today_stale: bool,
    /// Ticked off this visit, kept on screen while finished tasks are hidden.
    pub lingering: HashSet<String>,
    /// When each just-finished task began to linger: it leaves the list
    /// `outline::LINGER_MS` later.
    pub lingering_since: std::collections::HashMap<String, i64>,
    /// Each task's board column and matrix place, from the scope's board read.
    pub placements: std::collections::HashMap<String, outline::Placement>,
    /// A combined scope's cards (every open task) and those its board draws.
    pub combined_cards: Vec<TaskRow>,
    pub board_card_ids: Vec<String>,
    pub board: board::Board,
    /// The running focus session, and a task waiting on "start anyway".
    pub focus_session: Option<takt_core::rows::SessionRow>,
    /// A start held for "start anyway": the task, the kind, and whether
    /// it is inline.
    pub pending_focus: Option<(String, focus::FocusKind, bool)>,
    /// "How did it go?", while it is asked.
    pub focus_prompt: Option<focus_prompt::FocusPrompt>,
    /// What the last focus action did, said for a moment in the pill and
    /// the panel ("Completed … · +2.0 pts today"), with when it was said.
    pub focus_flash: Option<(String, i64)>,
    /// The commitment form, while `Editing::Commitment` is open.
    pub commitment_form: Option<commitment_form::CommitmentForm>,
    /// The block (or break) whose end has been announced.
    pub focus_notified: Option<String>,
    pub focus_checkpointed_at: i64,
    /// A task just finished, and when: drawn in the status bar a moment.
    pub celebration: Option<(String, i64)>,
    /// The rows mid-celebration, by task id, and when each began.
    pub celebrating: std::collections::HashMap<String, i64>,
    /// The settings page, while it is open over the workspace (⌘,).
    /// The Sync page is up as the first-run invitation, so it offers "Not now".
    pub sync_welcome: bool,
    pub settings_page: Option<settings::SettingsPage>,
    /// The floating focus panel asked for (true) or away (false).
    pub wants_panel: Option<bool>,
    /// The running session whose floating pill was hidden via `×` (when
    /// `focus_pill_close` is `hide`). Clears on a new session or collapsing.
    pub pill_dismissed_session: Option<String>,
    /// A linked Drive file to save where the person chooses, from the
    /// link's menu, with the name to suggest: the window asks where, then
    /// the file is fetched.
    pub wants_save_as: Option<(String, String)>,
    /// The quick capture window, asked for.
    pub wants_capture: bool,
    /// The global shortcuts changed and want registering again.
    pub hotkeys_changed: bool,
    /// Shortcuts the system wouldn't register, for diagnostics.
    pub hotkey_problems: Vec<String>,
    /// The done rail: what was finished in the last fortnight, newest first.
    pub done: Vec<TaskRow>,
    pub selected_task: Option<String>,
    pub pending_delete: Option<actions::PendingDelete>,
    /// `f`/`F` waiting for the letter to find (true: forward).
    pub pending_find: Option<bool>,
    pub last_find: Option<(char, bool)>,
    /// Where the cursor starts when a title opens for editing.
    pub edit_cursor: commands::EditCursor,

    /// The inspector's row cursor, and its read of the selection keyed by
    /// the task and the write generation.
    pub inspector_cursor: usize,
    /// The keyboard came into the inspector from the sidebar, so it is on
    /// the list or folder there rather than the selected task.
    pub inspecting_container: bool,
    pub inspected: Option<((String, u64), takt_core::editor::EditorSnapshot)>,
    /// Bumped by every write and reload, so caches of what was read know
    /// to read again. Our own writes do not move `data_version`.
    pub generation: u64,

    // The chrome.
    pub undo_label: Option<String>,
    pub redo_label: Option<String>,
    /// The journal's newest step, by id and whether it is undone: what the
    /// status bar's history note is checked against.
    pub history_top: Option<(String, bool)>,
    /// "Undid …" or "Redid …", shown while the history is as that left it.
    pub history_note: Option<(String, Option<(String, bool)>)>,
    /// The matrix's move mode (`v`): the motions nudge the selected task
    /// rather than moving the selection.
    pub matrix_moving: bool,
    /// The sidebar was opened only because `←` went into it from the
    /// tasks; it closes again when the keyboard leaves it.
    pub sidebar_peek: bool,
    pub message: Option<String>,
    /// The `data_version` last read, to tell another process's write.
    pub seen_version: i64,
    /// When the background passes last ran (`engines.rs`), so the
    /// one-second poll runs them every thirty seconds.
    pub engines_ran_ms: i64,
}

impl App {
    pub fn open() -> Result<Self, String> {
        // The Mac is a laptop, so the conditions marked as the laptop hold
        // here by themselves. The core keeps this per process and every
        // check of what holds reads it, so it is said before the workspace
        // is opened and anything is ranked, and the smoke run, which opens
        // the app the same way, says it too.
        takt_core::conditions::set_this_device_kind(Some("laptop".into()));
        let store = Store::open()?;
        let prefs = Prefs::load();
        crate::ui::zoom::set(prefs.zoom);
        let mut app = Self::from_parts(store, prefs);
        crate::google::set_client_secret(&app.google_client_secret());
        app.reload_sidebar();
        app.reload_details();
        app.reload_themes();
        if library::keymap_path().exists() {
            app.reload_keymap();
            app.message = None;
        }
        app.reload_conditions();
        app.reload_focus();
        app.reload_done();
        app.restore_scope();
        app.refresh_history();
        app.adopt_swift_app();
        app.adopt_swift_celebration();
        app.adopt_shared_theme();
        app.adopt_finished_tasks_leave();
        app.seed_plugins();
        app.fold_google_switches();
        app.start_google();
        Ok(app)
    }

    #[cfg(test)]
    pub fn open_for_test(path: &std::path::Path) -> Self {
        let store = Store::open_for_test(path).expect("open test store");
        let mut app = Self::from_parts(store, Prefs::default());
        app.reload_sidebar();
        app.reload_details();
        app.reload_focus();
        app.reload_rows();
        app
    }

    fn from_parts(store: Store, prefs: Prefs) -> Self {
        let seen_version = store.core.data_version().unwrap_or_default();
        let sync = crate::sync::Sync::new(store.core.clone());
        App {
            store,
            bindings: Bindings::shipped(),
            sequence: Sequence::default(),
            folders: Vec::new(),
            lists: Vec::new(),
            archived_lists: Vec::new(),
            nested_lists: Vec::new(),
            filter_lists: Vec::new(),
            task_counts: Default::default(),
            shared_list_ids: Default::default(),
            prioritised_list_ids: Vec::new(),
            sidebar_rows: Vec::new(),
            context_menu: None,
            sidebar_cursor: None,
            scope: Scope::Everything,
            view_mode: ViewMode::Outline,
            region: Region::Tasks,
            overlay: None,
            editing: None,
            back_stack: Vec::new(),
            forward_stack: Vec::new(),
            walking_history: false,
            details: Default::default(),
            conditions: Default::default(),
            library: Default::default(),
            agent: Default::default(),
            sync,
            quick_agent: Default::default(),
            quick_task: None,
            google: Default::default(),
            links: Default::default(),
            metrics: Default::default(),
            notes_editor: None,
            map_places: Default::default(),
            reminders_looked_ms: 0,
            agent_draft: None,
            done_cursor: None,
            timeline: Default::default(),
            progress: None,
            daily_progress_board: Vec::new(),
            number_jump: None,
            all_rows: Vec::new(),
            rows: Vec::new(),
            lingering: HashSet::new(),
            lingering_since: Default::default(),
            placements: Default::default(),
            combined_cards: Vec::new(),
            board_card_ids: Vec::new(),
            board: board::Board::default(),
            focus_session: None,
            pending_focus: None,
            focus_prompt: None,
            focus_flash: None,
            commitment_form: None,
            focus_notified: None,
            focus_checkpointed_at: 0,
            celebration: None,
            celebrating: Default::default(),
            settings_page: None,
            sync_welcome: false,
            wants_panel: None,
            pill_dismissed_session: None,
            wants_save_as: None,
            wants_capture: false,
            hotkeys_changed: false,
            hotkey_problems: Vec::new(),
            done: Vec::new(),
            today: today::Today::default(),
            today_stale: true,
            selected_task: None,
            pending_delete: None,
            pending_find: None,
            last_find: None,
            edit_cursor: commands::EditCursor::default(),
            inspector_cursor: 0,
            inspecting_container: false,
            inspected: None,
            generation: 0,
            undo_label: None,
            redo_label: None,
            history_top: None,
            history_note: None,
            matrix_moving: false,
            sidebar_peek: false,
            message: None,
            seen_version,
            engines_ran_ms: 0,
            prefs,
        }
    }

    /// The surface the catalogue resolves keys against.
    pub fn surface(&self) -> CommandSurface {
        match self.region {
            Region::Sidebar => CommandSurface::Sidebar,
            Region::Inspector => CommandSurface::Inspector,
            Region::Conditions => CommandSurface::Conditions,
            Region::Done => CommandSurface::Done,
            Region::Timeline => CommandSurface::Timeline,
            Region::Agent => CommandSurface::Anywhere,
            Region::Tasks => match self.view_mode {
                ViewMode::Outline if self.scope == Scope::Today => CommandSurface::Today,
                ViewMode::Board => CommandSurface::Board,
                ViewMode::Outline => CommandSurface::Outline,
                ViewMode::Matrix => CommandSurface::Matrix,
                // The map has keys of its own (`MapView::key`).
                ViewMode::Map => CommandSurface::Anywhere,
            },
        }
    }

    pub fn list(&self, id: &str) -> Option<&ListRow> {
        self.lists.iter().find(|list| list.id == id)
    }

    pub fn folder(&self, id: &str) -> Option<&FolderRow> {
        self.folders.iter().find(|folder| folder.id == id)
    }

    pub fn inbox(&self) -> Option<&ListRow> {
        self.lists
            .iter()
            .find(|list| list.system_role.as_deref() == Some("inbox"))
    }

    pub fn task(&self, id: &str) -> Option<&TaskRow> {
        self.rows
            .iter()
            .map(|row| &row.task)
            .chain(self.today.rows().map(|row| &row.task))
            .chain(self.nested_lists.iter().map(|item| &item.task))
            .find(|task| task.id == id)
    }

    pub fn selected(&self) -> Option<&TaskRow> {
        self.selected_task.as_deref().and_then(|id| self.task(id))
    }

    /// The list a new task goes in: the scope's, or the inbox.
    pub fn scope_list_id(&self) -> Option<String> {
        match &self.scope {
            Scope::List { list_id, .. } => Some(list_id.clone()),
            Scope::Folder(_) if self.folder_destination().is_some() => self.folder_destination(),
            _ => self
                .selected()
                .map(|task| task.list_id.clone())
                .or_else(|| self.inbox().map(|inbox| inbox.id.clone())),
        }
    }

    /// The list ids a combined scope reads.
    pub fn scope_list_ids(&self) -> Vec<String> {
        match &self.scope {
            Scope::List { list_id, .. } => vec![list_id.clone()],
            Scope::Everything | Scope::FilterList(_) | Scope::Today => {
                self.lists.iter().map(|list| list.id.clone()).collect()
            }
            Scope::Folder(folder_id) => takt_core::sidebar::outline::sidebar_list_ids_in_folder(
                folder_id.clone(),
                self.sidebar_folders(),
                self.sidebar_lists(),
            ),
        }
    }

    /// The scope's name, for the title bar and the tab.
    pub fn scope_title(&self) -> String {
        match &self.scope {
            Scope::Today => "Today".into(),
            Scope::Everything => "Everything".into(),
            Scope::List { list_id, entered } => {
                let list = self
                    .list(list_id)
                    .map(|list| list.name.clone())
                    .unwrap_or_default();
                match entered.as_deref().and_then(|id| self.entered_title(id)) {
                    Some(title) => format!("{list} › {title}"),
                    None => list,
                }
            }
            Scope::Folder(id) => self
                .folder(id)
                .map(|folder| folder.name.clone())
                .unwrap_or_default(),
            Scope::FilterList(id) => self
                .filter_lists
                .iter()
                .find(|filter| &filter.id == id)
                .map(|filter| filter.name.clone())
                .unwrap_or_default(),
        }
    }

    fn entered_title(&self, id: &str) -> Option<String> {
        self.task(id).map(|task| task.title.clone()).or_else(|| {
            self.store
                .core
                .task(id.into())
                .ok()
                .flatten()
                .map(|t| t.title)
        })
    }

    /// Runs a write through the core and, on success, `patch` on what is
    /// held. Errors land in the status bar rather than in a dialog.
    pub fn write<T>(
        &mut self,
        work: impl FnOnce(&Store) -> Result<T, takt_core::CoreError>,
    ) -> Option<T> {
        match work(&self.store) {
            Ok(value) => {
                self.message = None;
                self.generation += 1;
                self.refresh_history();
                // Our own write: note the version so the poll does not take
                // it for another process's.
                self.seen_version = self.store.core.data_version().unwrap_or(self.seen_version);
                Some(value)
            }
            Err(error) => {
                self.message = Some(error.to_string());
                None
            }
        }
    }

    /// The done rail's rows: finished in the last fourteen days.
    pub fn reload_done(&mut self) {
        let since = store::now_ms() - 14 * 24 * 3600 * 1000;
        self.done = self
            .store
            .core
            .completed_tasks_since(since, 300)
            .unwrap_or_default();
    }

    pub fn refresh_history(&mut self) {
        self.undo_label = self.store.core.undoable_label().ok().flatten();
        self.redo_label = self.store.core.redoable_label().ok().flatten();
        self.history_top = self
            .store
            .core
            .undo_history(1)
            .ok()
            .and_then(|steps| steps.into_iter().next())
            .map(|step| (step.id, step.is_undone));
    }

    /// The status bar's note on the history: what ⌘Z or ⇧⌘Z just did while
    /// nothing has happened since, else the most recent thing done.
    pub fn history_status(&self) -> Option<String> {
        match &self.history_note {
            Some((note, top)) if *top == self.history_top => Some(note.clone()),
            _ => self.undo_label.clone(),
        }
    }

    /// Polled about once a second: another process (the CLI, the MCP
    /// server, the Swift app, sync) wrote, so what is held is read again.
    pub fn check_external_writes(&mut self) -> bool {
        let Ok(version) = self.store.core.data_version() else {
            return false;
        };
        if version == self.seen_version {
            return false;
        }
        self.seen_version = version;
        self.reload_all();
        true
    }

    /// Reads the sidebar and the scope again, keeping the cursor and the
    /// selection where they were when they still exist.
    pub fn reload_all(&mut self) {
        self.generation += 1;
        self.reload_focus();
        self.reload_done();
        self.reload_sidebar();
        self.reload_details();
        self.reload_conditions();
        self.reload_rows();
        self.refresh_history();
    }
}
