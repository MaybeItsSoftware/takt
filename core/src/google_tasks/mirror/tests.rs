use super::*;
use crate::google_tasks::{
    GoogleTasksLedgerEntry, GoogleTasksListMapping, GoogleTasksOperation, GoogleTasksRemoteList,
    GoogleTasksRemoteTask, google_tasks_plan,
};
use crate::tasks::NewTask;

const ZONE: &str = "Europe/London";

fn tz() -> Tz {
    crate::periodic::zone(ZONE)
}

fn at(day: &str, hour: u32, minute: u32) -> i64 {
    let day = NaiveDate::parse_from_str(day, "%Y-%m-%d").unwrap();
    tz().from_local_datetime(&day.and_hms_opt(hour, minute, 0).unwrap())
        .single()
        .unwrap()
        .timestamp_millis()
}

fn due(day: &str) -> Option<String> {
    Some(format!("{day}T00:00:00.000Z"))
}

#[test]
fn a_start_time_goes_in_the_title() {
    let start = Some(at("2027-06-14", 18, 0));
    assert_eq!(
        project("Scoliosis", start, None, None, None, tz()),
        ("18:00 \u{b7} Scoliosis".into(), due("2027-06-14"))
    );
    assert_eq!(
        project("Physio", start, Some(5400), None, None, tz()).0,
        "18:00\u{2013}19:30 \u{b7} Physio"
    );
    // An end on another day is not a range.
    assert_eq!(
        project("Night", start, Some(8 * 3600), None, None, tz()).0,
        "18:00 \u{b7} Night"
    );
    // The start is when to do it, ahead of a later deadline.
    assert_eq!(
        project("Essay", start, None, None, Some("2027-06-20"), tz()).1,
        due("2027-06-14")
    );
}

#[test]
fn a_due_time_goes_in_the_title_and_a_day_does_not() {
    let timed = Some(at("2027-06-14", 9, 5));
    assert_eq!(
        project("Call", None, None, timed, None, tz()),
        ("09:05 \u{b7} Call".into(), due("2027-06-14"))
    );
    assert_eq!(
        project("Call", None, None, None, Some("2027-06-14"), tz()),
        ("Call".into(), due("2027-06-14"))
    );
    let midnight = Some(at("2027-06-14", 0, 0));
    assert_eq!(project("Call", None, None, midnight, None, tz()).0, "Call");
    assert_eq!(
        project("Call", midnight, None, None, None, tz()),
        ("Call".into(), due("2027-06-14"))
    );
    // A Checkvist date: midnight UTC, 01:00 in a London summer.
    let imported = Some(at("2027-06-14", 1, 0));
    assert_eq!(
        project("Call", None, None, imported, None, tz()),
        ("Call".into(), due("2027-06-14"))
    );
}

#[test]
fn prefixes_never_stack() {
    let start = Some(at("2027-06-14", 18, 0));
    let once = project("Physio", start, None, None, None, tz()).0;
    assert_eq!(project(&once, start, None, None, None, tz()).0, once);
    assert_eq!(
        project(
            "09:00 \u{b7} 09:00 \u{b7} Physio",
            start,
            None,
            None,
            None,
            tz()
        )
        .0,
        once
    );
    // The title already says it.
    assert_eq!(
        project("Physio 6pm", start, None, None, None, tz()).0,
        "Physio 6pm"
    );
    assert_eq!(strip_timed_title("Chapter 2 \u{b7} notes"), None);
    assert_eq!(strip_timed_title("18:00 \u{b7} "), None);
}

#[test]
fn times_are_read_from_titles() {
    let range = |a, b, c, d| Some(((a, b), Some((c, d))));
    assert_eq!(title_times("Call Sam 14:00–15:00"), range(14, 0, 15, 0));
    assert_eq!(title_times("Call Sam 14:00 - 15:30"), range(14, 0, 15, 30));
    assert_eq!(title_times("Gym 2-3pm"), range(14, 0, 15, 0));
    assert_eq!(title_times("Lecture 9.30am to 11"), range(9, 30, 11, 0));
    assert_eq!(title_times("Dentist 2pm"), Some(((14, 0), None)));
    assert_eq!(title_times("Standup at 09:15."), Some(((9, 15), None)));
    assert_eq!(title_times("Read chapters 2-3"), None);
    assert_eq!(title_times("Pay £20 tonight"), None);
    assert_eq!(title_times("Buy milk"), None);
}

struct Fixture {
    core: std::sync::Arc<CoreWorkspace>,
    workspace: String,
    list: String,
    path: std::path::PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("takt-mirror-{name}-{}.sqlite", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let text = path.to_string_lossy().into_owned();
        crate::schema::migrate_workspace(text.clone()).unwrap();
        let core = CoreWorkspace::open(text).unwrap();
        let workspace = core.bootstrap(NOW).unwrap();
        let list = core
            .create_list(workspace.clone(), "L".into(), None, NOW)
            .unwrap()
            .id;
        Fixture {
            core,
            workspace,
            list,
            path,
        }
    }

    fn add(&self, title: &str, start_at_ms: Option<i64>) -> String {
        self.core
            .create_task(
                NewTask {
                    list_id: self.list.clone(),
                    title: title.into(),
                    kind: "task".into(),
                    start_at_ms,
                    ..Default::default()
                },
                NOW,
            )
            .unwrap()
    }

    fn mirrored(&self, id: &str) -> GoogleTasksLocalTask {
        let (_, tasks) = self
            .core
            .google_tasks_snapshot(&self.workspace, ZONE)
            .unwrap();
        tasks.into_iter().find(|t| t.id == id).unwrap()
    }

    fn adopt(&self, title: &str, day: Option<&str>, read_titles: bool) -> (String, bool) {
        let id = self.add(title, None);
        let payload = GoogleTasksPayload {
            title: title.into(),
            notes: String::new(),
            due: day.and_then(due),
            is_completed: false,
            parent_remote_id: None,
        };
        let landed = self
            .core
            .google_tasks_land_adopted(&id, &payload, read_titles, NOW, ZONE);
        (id, landed)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// 2027-01-01T00:00:00Z.
const NOW: i64 = 1_798_761_600_000;

#[test]
fn a_typed_prefix_comes_in_as_a_start_and_leaves_the_title() {
    let f = Fixture::new("prefix");
    let (id, landed) = f.adopt(
        "18:00\u{2013}19:30 \u{b7} Physio",
        Some("2027-03-14"),
        false,
    );
    assert!(landed);
    let saved = f.core.editor_snapshot(id.clone()).unwrap();
    assert_eq!(saved.title, "Physio");
    let planning = saved.planning.unwrap();
    assert_eq!(planning.start_at_ms, Some(at("2027-03-14", 18, 0)));
    assert_eq!(planning.due_date.as_deref(), Some("2027-03-14"));
    assert_eq!(saved.estimate_seconds, Some(90 * 60));
    assert_eq!(saved.due_at_ms, None);
    // It goes back to Google exactly as it was typed.
    let back = f.mirrored(&id);
    assert_eq!(back.title, "18:00\u{2013}19:30 \u{b7} Physio");
    assert_eq!(back.due, due("2027-03-14"));
}

#[test]
fn a_date_alone_comes_in_as_a_day_not_a_noon_time() {
    let f = Fixture::new("day");
    let (id, _) = f.adopt("Buy milk", Some("2027-03-14"), true);
    let back = f.mirrored(&id);
    assert_eq!(back.title, "Buy milk");
    assert_eq!(back.due, due("2027-03-14"));
}

#[test]
fn a_time_in_prose_is_a_start_only_when_asked() {
    let f = Fixture::new("prose");
    let (on, _) = f.adopt("Call Sam 2pm", Some("2027-03-14"), true);
    let (off, _) = f.adopt("Call Sam 3pm", Some("2027-03-14"), false);
    let start = |id: String| {
        f.core
            .editor_snapshot(id)
            .unwrap()
            .planning
            .and_then(|p| p.start_at_ms)
    };
    assert_eq!(start(on.clone()), Some(at("2027-03-14", 14, 0)));
    assert_eq!(start(off), None);
    assert_eq!(f.mirrored(&on).title, "Call Sam 2pm");
}

#[test]
fn a_prefix_without_a_day_is_left_in_the_title() {
    let f = Fixture::new("undated");
    let (id, landed) = f.adopt("18:00 \u{b7} Someday", None, false);
    assert!(!landed);
    assert_eq!(
        f.core.editor_snapshot(id).unwrap().title,
        "18:00 \u{b7} Someday"
    );
}

#[test]
fn a_midnight_prefix_is_left_in_the_title() {
    let f = Fixture::new("midnight");
    let day = "2027-03-14";
    for read_titles in [false, true] {
        let (id, landed) = f.adopt("00:00 \u{b7} Flight", Some(day), read_titles);
        assert!(landed);
        let saved = f.core.editor_snapshot(id.clone()).unwrap();
        assert_eq!(saved.title, "00:00 \u{b7} Flight");
        let planning = saved.planning.unwrap();
        assert_eq!(planning.due_date.as_deref(), Some(day));
        if !read_titles {
            assert_eq!(planning.start_at_ms, None);
        }
        let back = f.mirrored(&id);
        assert_eq!(back.title, "00:00 \u{b7} Flight");
        assert_eq!(back.due, due(day));
    }
    let (id, landed) = f.adopt("00:00\u{2013}01:00 \u{b7} Flight", Some(day), false);
    assert!(landed);
    let saved = f.core.editor_snapshot(id.clone()).unwrap();
    assert_eq!(saved.title, "00:00\u{2013}01:00 \u{b7} Flight");
    assert_eq!(f.mirrored(&id).title, "00:00\u{2013}01:00 \u{b7} Flight");
}

#[test]
fn a_skipped_clock_change_time_moves_later() {
    // London springs forward on 2027-03-28: 01:00 GMT jumps to 02:00 BST.
    let f = Fixture::new("spring");
    let day = "2027-03-28";
    let (id, landed) = f.adopt("01:30 \u{b7} Physio", Some(day), false);
    assert!(landed);
    let saved = f.core.editor_snapshot(id.clone()).unwrap();
    assert_eq!(saved.title, "Physio");
    assert_eq!(saved.planning.unwrap().start_at_ms, Some(at(day, 2, 30)));
    assert_eq!(f.mirrored(&id).title, "02:30 \u{b7} Physio");

    let (range_id, landed) = f.adopt("01:30\u{2013}02:00 \u{b7} Physio", Some(day), false);
    assert!(landed);
    let saved = f.core.editor_snapshot(range_id).unwrap();
    assert_eq!(saved.title, "Physio");
    assert_eq!(saved.planning.unwrap().start_at_ms, Some(at(day, 2, 30)));
    assert_eq!(saved.estimate_seconds, Some(1800));

    // A range keeps its written length when its start is skipped, and is
    // measured in real time when only its end is.
    for (typed, start, seconds) in [
        ("01:15\u{2013}02:30 \u{b7} Physio", at(day, 2, 15), 75 * 60),
        ("00:30\u{2013}01:30 \u{b7} Physio", at(day, 0, 30), 60 * 60),
    ] {
        let (id, _) = f.adopt(typed, Some(day), false);
        let saved = f.core.editor_snapshot(id).unwrap();
        assert_eq!(saved.planning.unwrap().start_at_ms, Some(start));
        assert_eq!(saved.estimate_seconds, Some(seconds));
    }
}

/// The whole round trip: a task mirrored before times were shown is updated
/// in place, once, and Takt's title is never touched.
#[test]
fn an_already_mirrored_task_is_updated_once_in_place() {
    let f = Fixture::new("upgrade");
    let id = f.add("Scoliosis", Some(at("2027-03-14", 18, 0)));
    let task = f.mirrored(&id);
    let remote = |title: &str, due: Option<String>| GoogleTasksRemoteTask {
        id: "r".into(),
        list_id: "rl".into(),
        parent_id: None,
        title: title.into(),
        notes: String::new(),
        due,
        is_completed: false,
        is_deleted: false,
    };
    let plan = |pushed: &str, pushed_due: Option<String>| {
        google_tasks_plan(
            vec![GoogleTasksLocalList {
                id: f.list.clone(),
                name: "L".into(),
            }],
            vec![f.mirrored(&id)],
            vec![GoogleTasksRemoteList {
                id: "rl".into(),
                title: "L".into(),
            }],
            vec![remote(pushed, pushed_due.clone())],
            vec![GoogleTasksLedgerEntry {
                local_id: id.clone(),
                remote_id: "r".into(),
                remote_list_id: "rl".into(),
                pushed_title: pushed.into(),
                pushed_notes: String::new(),
                pushed_due,
                pushed_completed: false,
            }],
            vec![GoogleTasksListMapping {
                local_list_id: f.list.clone(),
                remote_list_id: "rl".into(),
            }],
        )
    };
    let upgrade = plan("Scoliosis", None);
    assert!(upgrade.conflicts.is_empty());
    assert!(matches!(
        upgrade.operations.as_slice(),
        [GoogleTasksOperation::UpdateTask { payload, .. }]
            if payload.title == "18:00 \u{b7} Scoliosis" && payload.due == due("2027-03-14")
    ));
    assert!(plan(&task.title, task.due.clone()).operations.is_empty());
    assert_eq!(
        f.core.editor_snapshot(id.clone()).unwrap().title,
        "Scoliosis"
    );
}
