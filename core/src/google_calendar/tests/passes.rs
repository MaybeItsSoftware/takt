//! Whole passes against [`FakeGoogle`]: what the calendar and the workspace
//! hold afterwards, rather than what one request looked like.

use super::fake::{CALENDAR, FakeGoogle, Fault, Passed};
use super::*;

const LONDON: &str = "Europe/London";
const MINUTE: i64 = 60 * 1000;

struct World {
    core: Arc<CoreWorkspace>,
    inbox: String,
    google: FakeGoogle,
}

impl World {
    fn new(import: bool, task_events: bool) -> Self {
        let (core, inbox) = open();
        enable(&core, import);
        core.set_google_calendar_task_events(task_events, NOW - 4 * HOUR)
            .unwrap();
        World {
            core,
            inbox,
            google: FakeGoogle::new(NOW),
        }
    }

    fn task(&self, title: &str, start: i64) -> String {
        add(&self.core, &self.inbox, title, Some(start), None)
    }

    fn try_pass(&mut self) -> Option<Passed> {
        self.google.now_ms += MINUTE;
        self.google.pass(&self.core, LONDON)
    }

    fn pass(&mut self) -> Passed {
        self.try_pass().expect("the pass goes through")
    }

    /// Passes until one has nothing to do; more than a few is a loop.
    fn settle(&mut self) {
        for _ in 0..6 {
            if self.pass() == Passed::default() {
                return;
            }
        }
        panic!("the two sides never settle");
    }

    fn start(&self, id: &str) -> Option<i64> {
        self.core
            .editor_snapshot(id.into())
            .unwrap()
            .planning
            .and_then(|p| p.start_at_ms)
    }

    fn title(&self, id: &str) -> String {
        self.core.task(id.into()).unwrap().unwrap().title
    }

    fn schedule(&self, id: &str, start: Option<i64>) {
        self.core
            .schedule_task(id.into(), start, self.google.now_ms, LONDON.into())
            .unwrap();
    }

    /// An edit saved from the inspector.
    fn edit(&self, id: &str, change: impl FnOnce(&mut editor::EditorSnapshot)) {
        let baseline = self.core.editor_snapshot(id.into()).unwrap();
        let mut edit = baseline.clone();
        change(&mut edit);
        journal::journalled(&mut self.core.lock(), "Edit Task", |tx| {
            editor::save_editor(tx, &edit, &baseline, self.google.now_ms, LONDON)
        })
        .unwrap();
    }

    fn rename(&self, id: &str, title: &str) {
        self.edit(id, |edit| edit.title = title.into());
    }

    fn complete(&self, id: &str) {
        self.core
            .set_status(
                id.into(),
                "completed".into(),
                self.google.now_ms,
                LONDON.into(),
            )
            .unwrap();
    }

    fn open_titles(&self) -> Vec<String> {
        let mut titles: Vec<String> = local_tasks(&self.core.lock(), Tz::Europe__London)
            .unwrap()
            .into_iter()
            .map(|t| t.title)
            .collect();
        titles.sort();
        titles
    }

    fn choose(&self, calendar: Option<&str>) {
        let mut settings = self.core.google_calendar_settings().unwrap();
        settings.calendar_id = calendar.map(str::to_string);
        self.core
            .set_google_calendar_settings(settings, self.google.now_ms)
            .unwrap();
    }
}

#[test]
fn nothing_is_sent_until_a_calendar_is_chosen() {
    let (core, inbox) = open();
    add(&core, &inbox, "Write", Some(NOW + HOUR), None);
    core.set_google_calendar_task_events(true, NOW).unwrap();
    let mut google = FakeGoogle::new(NOW);
    assert_eq!(google.pass(&core, LONDON), Some(Passed::default()));
    assert!(google.sent.is_empty());
}

#[test]
fn a_task_and_its_event_follow_each_other() {
    let mut w = World::new(false, true);
    w.google.page_size = 1;
    let write = w.task("Write", NOW + 2 * HOUR);
    let call = w.task("Call", NOW + 4 * HOUR);
    let event = google_calendar_event_id(write.clone());
    assert_eq!(w.pass().written, 2);
    w.settle();

    // Moved there, renamed here, in the same breath: both survive.
    w.google.move_to(&event, NOW + 5 * HOUR, NOW + 6 * HOUR);
    w.rename(&write, "Write it up");
    w.settle();
    assert_eq!(w.start(&write), Some(NOW + 5 * HOUR));
    assert_eq!(w.google.summary(&event), "Write it up");

    // The feed forgets us: the full list changes nothing.
    w.google.forget_feeds();
    w.settle();
    assert_eq!(w.google.standing().len(), 2);

    // Deleted there: the task stays. Deleted here: the event goes.
    w.google.delete(&event);
    w.core.delete_task(call.clone()).unwrap();
    w.settle();
    assert!(w.google.standing().is_empty());
    assert_eq!(w.core.task(write).unwrap().unwrap().status, "open");
}

#[test]
fn a_repeating_event_is_never_made_a_task_nor_deleted() {
    let mut w = World::new(true, false);
    w.google.make_with(
        "weekly",
        "Team meeting",
        NOW + HOUR,
        NOW + 2 * HOUR,
        json!({"recurrence": ["RRULE:FREQ=WEEKLY"]}),
    );
    w.google.make_with(
        "weekly_20270122T090000Z",
        "Team meeting, moved",
        NOW + 170 * HOUR,
        NOW + 171 * HOUR,
        json!({"recurringEventId": "weekly"}),
    );
    w.google
        .make("dentist", "Dentist", NOW + 3 * HOUR, NOW + 4 * HOUR);
    assert_eq!(w.pass().tasks_imported, 1);
    w.settle();
    assert_eq!(w.open_titles(), ["Dentist"]);
    assert_eq!(w.google.standing().len(), 3);
}

#[test]
fn an_event_made_to_repeat_in_google_is_let_go_of() {
    let mut w = World::new(false, true);
    let task = w.task("Water the plants", NOW + 2 * HOUR);
    let event = google_calendar_event_id(task.clone());
    w.settle();
    w.google
        .edit(&event, json!({"recurrence": ["RRULE:FREQ=DAILY"]}));
    // One day's turn is moved: it carries the series' private properties.
    w.google.make_with(
        &format!("{event}_20270117T080000Z"),
        "Water the plants",
        NOW + 60 * HOUR,
        NOW + 61 * HOUR,
        json!({"recurringEventId": event, "extendedProperties": {"private": {"taktTaskId": task}}}),
    );
    w.settle();
    assert_eq!(w.start(&task), Some(NOW + 2 * HOUR));
    // Finishing or deleting one task must not end or tick the series.
    w.core
        .set_status(
            task.clone(),
            "completed".into(),
            w.google.now_ms,
            LONDON.into(),
        )
        .unwrap();
    w.settle();
    assert_eq!(w.google.summary(&event), "Water the plants");
    w.core.delete_task(task).unwrap();
    w.settle();
    assert_eq!(w.google.standing().len(), 2);
}

#[test]
fn a_copy_of_an_event_does_not_take_its_task_over() {
    let mut w = World::new(false, true);
    let task = w.task("Write", NOW + 2 * HOUR);
    let event = google_calendar_event_id(task.clone());
    w.settle();
    // Copies keep the private property that names the task. One sorts
    // before the event and one after, whichever the feed gives last.
    for copy in ["aaaa", "zzzz"] {
        w.google.make_with(
            copy,
            "Write",
            NOW + 9 * HOUR,
            NOW + 10 * HOUR,
            json!({"extendedProperties": {"private": {"taktTaskId": task}}}),
        );
        w.google.edit(&event, json!({"location": copy}));
        w.settle();
        assert_eq!(w.start(&task), Some(NOW + 2 * HOUR), "{copy}");
    }
    w.core.delete_task(task).unwrap();
    w.settle();
    assert_eq!(w.google.standing(), ["aaaa", "zzzz"]);
}

#[test]
fn an_import_cut_off_half_way_is_not_made_twice() {
    let mut w = World::new(true, false);
    w.google
        .make("dentist", "Dentist", NOW + HOUR, NOW + 2 * HOUR);
    w.google.fault = Some(Box::new(|request| {
        (request.method == "PATCH").then_some(Fault::Offline)
    }));
    assert_eq!(w.try_pass(), None);
    w.try_pass();
    w.google.fault = None;
    w.settle();
    assert_eq!(w.open_titles(), ["Dentist"]);
}

#[test]
fn an_event_dragged_to_all_day_gets_its_time_back() {
    let mut w = World::new(false, true);
    let task = w.task("Write", NOW + 2 * HOUR);
    let event = google_calendar_event_id(task.clone());
    w.settle();
    w.google.edit(
        &event,
        json!({"start": {"dateTime": null, "date": "2027-01-15"},
               "end": {"dateTime": null, "date": "2027-01-16"}}),
    );
    w.settle();
    assert_eq!(
        w.google.times(&event),
        Some((NOW + 2 * HOUR, NOW + 2 * HOUR + DEFAULT_DURATION_MS))
    );
    assert_eq!(w.start(&task), Some(NOW + 2 * HOUR));
}

#[test]
fn a_write_google_refused_is_sent_again() {
    let mut w = World::new(false, true);
    let task = w.task("Write", NOW + 2 * HOUR);
    let event = google_calendar_event_id(task.clone());
    w.settle();
    // Nothing to call the task: Takt's title goes back, but Google is busy.
    w.google.edit(&event, json!({"summary": ""}));
    w.google.fault = Some(Box::new(|request| {
        (request.method == "PATCH").then_some(Fault::Status(503))
    }));
    assert_eq!(w.pass().failures.len(), 1);
    w.google.fault = None;
    w.settle();
    assert_eq!(w.google.summary(&event), "Write");
    assert_eq!(w.title(&task), "Write");

    // Likewise a tick taken off a finished task's event.
    w.core
        .set_status(task, "completed".into(), w.google.now_ms, LONDON.into())
        .unwrap();
    w.settle();
    w.google.edit(&event, json!({"summary": "Write"}));
    w.google.fault = Some(Box::new(|request| {
        (request.method == "PATCH").then_some(Fault::Status(503))
    }));
    w.pass();
    w.google.fault = None;
    w.settle();
    assert_eq!(w.google.summary(&event), "✓ Write");
}

#[test]
fn an_event_made_in_google_outlives_switching_the_sync_off_and_on() {
    for task_events in [false, true] {
        let mut w = World::new(true, task_events);
        w.google
            .make("dentist", "Dentist", NOW + HOUR, NOW + 2 * HOUR);
        w.settle();
        w.choose(None);
        w.pass();
        w.choose(Some(CALENDAR));
        w.settle();
        w.google.edit("dentist", json!({"summary": "Hygienist"}));
        w.settle();
        assert_eq!(
            w.google.standing(),
            ["dentist"],
            "task events {task_events}"
        );
        assert_eq!(w.open_titles(), ["Hygienist"], "task events {task_events}");
    }
}

#[test]
fn takt_deletes_only_the_events_it_made() {
    let mut w = World::new(true, true);
    w.google
        .make("dentist", "Dentist", NOW + HOUR, NOW + 2 * HOUR);
    let ours = w.task("Write", NOW + 3 * HOUR);
    w.settle();
    let task = w
        .core
        .google_calendar_linked_task_ids()
        .unwrap()
        .into_iter()
        .find(|id| id != &ours)
        .unwrap();

    // Its time cleared, then set again: still the one event, moved.
    w.schedule(&task, None);
    w.settle();
    assert_eq!(
        w.google.times("dentist"),
        Some((NOW + HOUR, NOW + 2 * HOUR))
    );
    w.schedule(&task, Some(NOW + 6 * HOUR));
    w.settle();
    assert_eq!(
        w.google.times("dentist"),
        Some((NOW + 6 * HOUR, NOW + 7 * HOUR))
    );

    w.core.delete_task(task).unwrap();
    w.core.delete_task(ours).unwrap();
    w.settle();
    assert_eq!(w.google.standing(), ["dentist"]);
    // And the appointment does not come back as a new task.
    w.google.edit("dentist", json!({"location": "High Street"}));
    w.settle();
    assert!(w.open_titles().is_empty());
}

#[test]
fn a_move_the_task_cannot_take_goes_back_even_after_a_refusal() {
    let mut w = World::new(false, true);
    let task = w.task("Write", NOW + 2 * HOUR);
    // A deadline set by hand holds, whatever the start does.
    w.edit(&task, |edit| edit.due_at_ms = Some(NOW + 4 * HOUR));
    let event = google_calendar_event_id(task.clone());
    w.settle();
    w.google.move_to(&event, NOW + 9 * HOUR, NOW + 10 * HOUR);
    w.google.fault = Some(Box::new(|request| {
        (request.method == "PATCH").then_some(Fault::Status(503))
    }));
    assert_eq!(w.pass().failures.len(), 1);
    assert_eq!(w.start(&task), Some(NOW + 2 * HOUR));
    w.google.fault = None;
    w.settle();
    assert_eq!(
        w.google.times(&event),
        Some((NOW + 2 * HOUR, NOW + 2 * HOUR + DEFAULT_DURATION_MS))
    );
}

/// Friday 15 January 2027, midnight in London, which is `NOW`'s day.
const MIDNIGHT: i64 = 1_799_971_200_000;

#[test]
fn a_start_on_a_day_without_a_time_is_no_event() {
    let mut w = World::new(false, true);
    let task = w.task("Plan the trip", MIDNIGHT + 48 * HOUR);
    w.settle();
    assert!(w.google.standing().is_empty());

    // Given a time it gets one; back to a day, the event goes.
    let event = google_calendar_event_id(task.clone());
    w.schedule(&task, Some(MIDNIGHT + 57 * HOUR));
    w.settle();
    assert_eq!(w.google.standing(), [event.as_str()]);
    w.schedule(&task, Some(MIDNIGHT + 72 * HOUR));
    w.settle();
    assert!(w.google.standing().is_empty());

    // Midnight chosen in Google is a time like any other.
    w.schedule(&task, Some(MIDNIGHT + 57 * HOUR));
    w.settle();
    w.google.move_to(
        &event,
        MIDNIGHT + 72 * HOUR,
        MIDNIGHT + 72 * HOUR + 30 * MINUTE,
    );
    w.settle();
    assert_eq!(w.google.standing(), [event.as_str()]);
    assert_eq!(w.start(&task), Some(MIDNIGHT + 72 * HOUR));
}

#[test]
fn a_start_with_a_fraction_of_a_second_is_not_an_edit_in_google() {
    let mut w = World::new(false, true);
    let start = NOW + 2 * HOUR + 789;
    let task = w.task("Write", start);
    assert_eq!(w.pass().written, 1);
    assert_eq!(w.pass(), Passed::default());
    assert_eq!(w.start(&task), Some(start));
}

/// Edits on both sides, answers refused, connections lost, the sync switched
/// off and on, from a fixed seed: once left alone the two agree, nothing is
/// there twice, and no event made in Google was deleted by Takt.
#[test]
fn whatever_happens_the_two_sides_agree_in_the_end() {
    // `TAKT_SYNC_SEEDS=200` looks further than CI has time for.
    let seeds = std::env::var("TAKT_SYNC_SEEDS").map_or(8u64, |s| s.parse().unwrap());
    for seed in 1..=seeds {
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut roll = move |below: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state % below
        };
        let mut w = World::new(true, seed % 4 != 0);
        w.google.page_size = 2;
        let mut tasks: Vec<String> = (0..3)
            .map(|n| w.task(&format!("Task {n}"), NOW + (n + 2) * HOUR))
            .collect();
        let mut made_there: Vec<String> = Vec::new();
        let mut deleted_there: HashSet<String> = HashSet::new();
        for step in 0..60 {
            let at = NOW + (3 + roll(40) as i64) * HOUR + 15 * MINUTE;
            let task = tasks[roll(tasks.len() as u64) as usize].clone();
            let standing: Vec<String> = w.google.standing().iter().map(|s| s.to_string()).collect();
            let event = (!standing.is_empty())
                .then(|| standing[roll(standing.len() as u64) as usize].clone());
            match (roll(14), event) {
                (0, _) => w.schedule(&task, Some(at)),
                (1, _) => w.rename(&task, &format!("Here {step}")),
                (2, _) => w.schedule(&task, None),
                (3, _) => tasks.push(w.task(&format!("New {step}"), at)),
                (4, _) => w.complete(&task),
                (5, _) if tasks.len() > 2 => {
                    w.core.delete_task(task.clone()).unwrap();
                    tasks.retain(|id| id != &task);
                }
                (6, _) => w.google.forget_feeds(),
                (7, _) => {
                    w.choose(None);
                    w.choose(Some(CALENDAR));
                }
                (8, _) => {
                    let id = format!("made{step}");
                    w.google
                        .make(&id, &format!("Meeting {step}"), at, at + 45 * MINUTE);
                    made_there.push(id);
                }
                (9 | 10, Some(event)) => w.google.move_to(&event, at, at + 45 * MINUTE),
                (11, Some(event)) => w
                    .google
                    .edit(&event, json!({"summary": format!("There {step}")})),
                (12, Some(event)) => w.google.edit(
                    &event,
                    json!({"start": {"dateTime": null, "date": "2027-01-17"},
                           "end": {"dateTime": null, "date": "2027-01-18"}}),
                ),
                (13, Some(event)) => {
                    w.google.delete(&event);
                    deleted_there.insert(event);
                }
                _ => {}
            }
            let mut dice = roll(1 << 20) + 1;
            w.google.fault = Some(Box::new(move |_| {
                dice = dice * 48_271 % 0x7FFF_FFFF;
                match dice % 8 {
                    0 => Some(Fault::Status(503)),
                    1 => Some(Fault::Offline),
                    _ => None,
                }
            }));
            w.try_pass();
        }
        w.google.fault = None;
        w.settle();

        for id in &made_there {
            assert!(
                w.google.event(id).is_some() || deleted_there.contains(id),
                "seed {seed}: Takt deleted {id}, which it did not make"
            );
        }
        let linked = links(&w.core.lock(), CALENDAR).unwrap();
        let by_id: HashMap<String, LocalTask> = local_tasks(&w.core.lock(), Tz::Europe__London)
            .unwrap()
            .into_iter()
            .map(|t| (t.id.clone(), t))
            .collect();
        let mut events = HashSet::new();
        for link in linked.iter().filter(|l| !l.detached) {
            let event = &link.event_id;
            assert!(
                events.insert(event.clone()),
                "seed {seed}: {event} has two tasks"
            );
            let task = &by_id[&link.task_id];
            let Some(values) = task.desired() else {
                continue;
            };
            assert_eq!(
                w.google.times(event),
                Some((values.start, values.end)),
                "seed {seed}: {event}"
            );
            assert_eq!(
                w.google.summary(event),
                values.summary(),
                "seed {seed}: {event}"
            );
        }
        // No task has a second event beside the one it is linked to.
        for (id, task) in &by_id {
            let own = google_calendar_event_id(id.clone());
            assert!(
                w.google.event(&own).is_none() || events.contains(&own),
                "seed {seed}: {} has an event nobody follows",
                task.title
            );
        }
        // Nor did one appointment become two tasks.
        for id in &made_there {
            let tags: HashSet<_> = w
                .google
                .sent
                .iter()
                .filter(|r| r.method == "PATCH" && r.url == event_url(CALENDAR, id))
                .filter_map(|r| r.body.as_deref())
                .filter(|body| !body.contains("summary"))
                .collect();
            assert!(tags.len() <= 1, "seed {seed}: {id} was imported again");
        }
    }
}
