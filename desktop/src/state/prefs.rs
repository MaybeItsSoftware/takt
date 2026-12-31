//! What the window remembers between launches: its own file, beside the
//! database, so the Swift app's preferences are left as they are.

use super::store::app_support;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    /// `everything`, `today`, `list:<id>`, `folder:<id>`, `filter:<id>`.
    pub scope: String,
    pub view_mode: String,
    pub expanded_folders: HashSet<String>,
    pub folded_tasks: HashSet<String>,
    /// On the board: cards opened past their preview to every subtask
    /// (`.`), and subtask rows opened to their own subtasks, which are
    /// otherwise kept shut.
    pub opened_cards: HashSet<String>,
    pub sidebar_visible: bool,
    /// ⌘+ / ⌘−: how large the window is drawn, 1.0 as designed.
    pub zoom: f32,
    pub sidebar_width: f32,
    pub right_dock_visible: bool,
    pub right_dock_width: f32,
    pub right_dock_tab: String,
    pub bottom_dock_visible: bool,
    pub bottom_dock_tab: String,
    pub hide_completed: bool,
    /// The first-run invitation to sync has been shown.
    pub sync_welcome_seen: bool,
    /// Tasks whose start is still to come, left out.
    pub hide_later: bool,
    /// A sidebar row's icon, by list, nested list or folder id.
    pub icons: HashMap<String, String>,
    /// In a folder, the list a new task lands in.
    pub folder_destinations: HashMap<String, String>,
    /// The Conditions tab's folded headings.
    pub folded_conditions: HashSet<String>,
    pub recent_lists: Vec<String>,
    pub recent_commands: Vec<String>,
    pub theme: String,
    /// `system`, `light` or `dark`.
    pub appearance: String,
    pub confirm_delete: bool,
    /// The list quick capture lands in; the inbox when none.
    pub quick_capture_list: Option<String>,
    pub launch_at_login: bool,
    /// Takt's item in the menu bar. Off, the app stays in the Dock while
    /// its windows are closed, so there is still a way back to it.
    pub show_menu_bar_item: bool,
    /// Points and the end-of-block quality dial. Off by default; enableable
    /// in Settings → Focus.
    pub focus_points: bool,
    pub focus_notifications: bool,
    pub focus_sound: bool,
    /// The focus pill while a block runs (the key predates the pill).
    pub focus_panel: bool,
    /// What `×` on the floating focus pill/panel does while a block runs:
    /// `stop` (stop focus and close) or `hide` (hide pill, keep running).
    pub focus_pill_close: String,
    /// What Return does on the focus panel's task list: `type` (jump straight
    /// into typing to find or add) or `start` (start or queue the task).
    pub focus_panel_enter: String,
    /// The running session started inline (`gf`): its clock shows on the
    /// task's row and in the status bar only, with no pill and no question
    /// at the end. Any other session is focus mode. Kept here so a relaunch
    /// mid-block does not put the pill up.
    pub inline_focus_session: Option<String>,
    pub hotkeys_enabled: bool,
    /// The global shortcuts, spelled as the keymap spells keys; none is off.
    pub hotkey_show_window: Option<String>,
    pub hotkey_focus_panel: Option<String>,
    /// `lists` or `agent`.
    pub left_dock_tab: String,
    /// `claude` or `codex`.
    pub agent_client: String,
    /// A time in the title of a task added in Google Tasks is its start
    /// (Google keeps none of its own). Off by default.
    pub google_tasks_title_times: bool,
    /// The person's own Google OAuth client ID; else the Swift app's.
    pub google_client_id: Option<String>,
    /// The Desktop client's secret, which Google wants on token calls.
    pub google_client_secret: Option<String>,
    /// The map's style (`places::styles`): one of OpenFreeMap's by its id,
    /// or the https address of any other, which only this file can give.
    pub map_style: String,
    pub google_calendar: bool,
    pub google_tasks: bool,
    /// `fold_google_switches` has run: the inner switches above only seed.
    pub google_switches_folded: bool,
    /// Which reminders this Mac shows, and when (minutes after midnight).
    pub remind_due_time: bool,
    pub remind_due_today: bool,
    pub remind_due_today_minute: i32,
    pub remind_dailies_left: bool,
    pub remind_dailies_left_minute: i32,
    /// Reminders up to here have been shown.
    pub reminders_checked_ms: i64,
    /// The Swift app's settings and sign-in were carried over (`adopt.rs`).
    pub adopted_swift: bool,
    /// Vault folders added by hand, beyond the ones Obsidian lists.
    pub links_obsidian_vaults: Vec<String>,
    /// Drive linking is on: the link picker offers Google's Picker and
    /// finds the files picked before by name. The name is from when it
    /// searched all of Drive.
    pub links_drive_search: bool,
    /// The sign-in's restricted Drive scope was pointed out once.
    pub links_drive_legacy_told: bool,
    /// The completion celebration (`celebration::Style`), once chosen or
    /// carried over from the Swift app.
    pub celebration: Option<String>,
    /// A quiet system sound with it.
    pub celebration_sound: bool,
    /// Finished tasks were switched to leaving the list after a few seconds,
    /// as the Swift app always had them, once for every install.
    pub finished_tasks_leave: bool,
    /// This Mac's theme has been written to the synced choice once.
    #[serde(default)]
    pub theme_shared: bool,
    /// Every AI feature off: the agent panel, quick ask, the MCP setup and
    /// the agent's context on tasks are hidden.
    pub ai_off: bool,
    /// Key hints drawn beside the controls that have a key.
    pub hide_key_hints: bool,
    /// Which built-in plugins are on, by `plugins::Plugin::id`; one not
    /// named is seeded at launch from whether it is in use.
    pub plugins: HashMap<String, bool>,
    /// The tasks whose notes are their Obsidian note's file, by the
    /// note's address (`notes_editor`); a task not named keeps its own.
    pub notes_same_as_obsidian: HashMap<String, String>,
    /// The Markdown editor's split: `split`, `edit` or `preview`.
    pub notes_editor_layout: String,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            scope: "today".into(),
            view_mode: "today".into(),
            expanded_folders: HashSet::new(),
            folded_tasks: HashSet::new(),
            opened_cards: HashSet::new(),
            zoom: 1.0,
            sidebar_visible: true,
            sidebar_width: 240.0,
            right_dock_visible: false,
            right_dock_width: 320.0,
            right_dock_tab: "inspector".into(),
            bottom_dock_visible: false,
            bottom_dock_tab: "done".into(),
            hide_completed: true,
            hide_later: false,
            icons: HashMap::new(),
            folder_destinations: HashMap::new(),
            folded_conditions: HashSet::new(),
            recent_lists: Vec::new(),
            recent_commands: Vec::new(),
            theme: super::library::ONE.into(),
            appearance: "system".into(),
            confirm_delete: true,
            quick_capture_list: None,
            launch_at_login: false,
            show_menu_bar_item: true,
            focus_points: false,
            focus_notifications: true,
            focus_sound: true,
            focus_panel: true,
            focus_pill_close: "stop".into(),
            focus_panel_enter: "type".into(),
            inline_focus_session: None,
            hotkeys_enabled: true,
            hotkey_show_window: None,
            hotkey_focus_panel: Some("cmd+ctrl+option+shift+f".into()),
            left_dock_tab: "lists".into(),
            agent_client: "claude".into(),
            google_tasks_title_times: false,
            google_client_id: None,
            google_client_secret: None,
            map_style: crate::places::styles::DEFAULT.into(),
            google_calendar: false,
            google_tasks: false,
            google_switches_folded: false,
            remind_due_time: true,
            remind_due_today: false,
            remind_due_today_minute: 9 * 60,
            remind_dailies_left: false,
            remind_dailies_left_minute: 20 * 60,
            reminders_checked_ms: 0,
            adopted_swift: false,
            links_obsidian_vaults: Vec::new(),
            links_drive_search: false,
            links_drive_legacy_told: false,
            celebration: None,
            celebration_sound: false,
            finished_tasks_leave: false,
            theme_shared: false,
            sync_welcome_seen: false,
            ai_off: false,
            hide_key_hints: false,
            plugins: HashMap::new(),
            notes_same_as_obsidian: HashMap::new(),
            notes_editor_layout: "split".into(),
        }
    }
}

fn path() -> PathBuf {
    std::env::var_os("TAKT_DESKTOP_PREFS")
        .map(PathBuf::from)
        .unwrap_or_else(|| app_support().join("desktop.json"))
}

impl Prefs {
    pub fn load() -> Self {
        std::fs::read(path())
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        if cfg!(test) && std::env::var_os("TAKT_DESKTOP_PREFS").is_none() {
            return;
        }
        if let Ok(bytes) = serde_json::to_vec_pretty(self) {
            let path = path();
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(path, bytes);
        }
    }
}
