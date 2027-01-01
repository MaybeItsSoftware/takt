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

    // Its time cleared, then set again: original events are never moved or
    // deleted by Takt.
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
        Some((NOW + HOUR, NOW + 2 * HOUR))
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
    let seeds = std::env::var("TAKT_SYNC_SEEDS").map_or(4u64, |s| s.parse().unwrap());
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
            if link.is_takts_own() {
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
        // Nor did one appointment become two tasks, nor was an original event
        // ever renamed or moved.
        for id in &made_there {
            let patches: Vec<&str> = w
                .google
                .sent
                .iter()
                .filter(|r| r.method == "PATCH" && r.url == event_url(CALENDAR, id))
                .filter_map(|r| r.body.as_deref())
                .collect();
            for body in &patches {
                assert!(
                    only_tags(body),
                    "seed {seed}: Takt patched original event {id}: {body}"
                );
            }
            let tags: HashSet<_> = patches.into_iter().collect();
            assert!(tags.len() <= 1, "seed {seed}: {id} was imported again");
        }
    }
}

#[test]
fn past_takt_events_are_kept_and_unlinked_in_every_case() {
    // 1. Switch to Google Task mode (incremental, then full pass).
    {
        let mut w = World::new(false, true);
        let task = w.task("Past call", NOW + HOUR);
        let event = google_calendar_event_id(task.clone());
        w.settle();
        assert_eq!(w.google.standing(), [event.as_str()]);

        // Advance time past the event's end (NOW + 90 min).
        w.google.now_ms = NOW + 2 * HOUR;
        w.core
            .set_google_calendar_task_events(false, w.google.now_ms)
            .unwrap();
        w.settle();
        assert_eq!(w.google.standing(), [event.as_str()]);
        assert!(w.core.google_calendar_linked_task_ids().unwrap().is_empty());

        // A later full pass still never deletes the past event.
        w.google.forget_feeds();
        w.settle();
        assert_eq!(w.google.standing(), [event.as_str()]);
    }

    // 2. Cancelled, deleted, archived, and time-cleared tasks.
    for case in ["cancel", "delete", "archive", "clear"] {
        let mut w = World::new(false, true);
        let task = w.task("Past work", NOW + HOUR);
        let event = google_calendar_event_id(task.clone());
        w.settle();
        assert_eq!(w.google.standing(), [event.as_str()]);

        w.google.now_ms = NOW + 2 * HOUR;
        match case {
            "cancel" => w
                .core
                .set_status(
                    task.clone(),
                    "cancelled".into(),
                    w.google.now_ms,
                    LONDON.into(),
                )
                .unwrap(),
            "delete" => {
                w.core.delete_task(task.clone()).unwrap();
            }
            "archive" => {
                w.core
                    .lock()
                    .execute(
                        "UPDATE tasks SET archivedAt = ?1 WHERE id = ?2",
                        params![stored(w.google.now_ms), task],
                    )
                    .unwrap();
            }
            "clear" => w.schedule(&task, None),
            _ => unreachable!(),
        }
        w.settle();
        assert_eq!(w.google.standing(), [event.as_str()], "case {case}");
        assert!(
            w.core.google_calendar_linked_task_ids().unwrap().is_empty(),
            "case {case}"
        );
        w.google.forget_feeds();
        w.settle();
        assert_eq!(w.google.standing(), [event.as_str()], "full pass {case}");
    }
}

#[test]
fn original_events_are_never_renamed_moved_ticked_or_written_back() {
    let mut w = World::new(true, true);
    w.google
        .make("dentist", "Dentist", NOW + HOUR, NOW + 2 * HOUR);
    w.settle();
    let task = w.core.google_calendar_linked_task_ids().unwrap()[0].clone();

    // Local rename, move, and completion must not patch the original event.
    w.rename(&task, "Dentist — bring card");
    w.schedule(&task, Some(NOW + 4 * HOUR));
    w.complete(&task);
    w.settle();
    assert_eq!(w.google.summary("dentist"), "Dentist");
    assert_eq!(
        w.google.times("dentist"),
        Some((NOW + HOUR, NOW + 2 * HOUR))
    );

    // A full pass with the unchanged event must NOT overwrite local edits.
    w.google.forget_feeds();
    w.settle();
    assert_eq!(w.title(&task), "Dentist — bring card");
    assert_eq!(w.start(&task), Some(NOW + 4 * HOUR));

    // Google -> task direction still works when the event changes in Google.
    w.google.now_ms += HOUR;
    w.google.edit("dentist", json!({"summary": "Hygienist"}));
    w.google.move_to("dentist", NOW + 6 * HOUR, NOW + 7 * HOUR);
    w.settle();
    assert_eq!(w.title(&task), "Hygienist");
    assert_eq!(w.start(&task), Some(NOW + 6 * HOUR));

    // A refused edit (start past due date) must NOT write back to Google.
    w.edit(&task, |edit| edit.due_at_ms = Some(NOW + 8 * HOUR));
    w.settle();
    w.google.now_ms += HOUR;
    w.google
        .move_to("dentist", NOW + 10 * HOUR, NOW + 11 * HOUR);
    w.settle();
    assert_eq!(w.start(&task), Some(NOW + 6 * HOUR));
    assert_eq!(
        w.google.times("dentist"),
        Some((NOW + 10 * HOUR, NOW + 11 * HOUR))
    );

    // Confirm no PATCH to "dentist" ever touched summary, start, or end.
    for req in w
        .google
        .sent
        .iter()
        .filter(|r| r.method == "PATCH" && r.url == event_url(CALENDAR, "dentist"))
    {
        let body = req.body.as_deref().unwrap_or_default();
        assert!(only_tags(body), "patched: {body}");
    }
}

#[test]
fn switching_between_calendar_event_and_google_task_round_trips_without_duplicates() {
    let mut w = World::new(true, true);
    let workspace = w.core.workspaces().unwrap()[0].id.clone();
    let future_task = w.task("Future call", NOW + 5 * HOUR);
    let past_task = w.task("Past call", NOW + HOUR);
    let future_event = google_calendar_event_id(future_task.clone());
    let past_event = google_calendar_event_id(past_task.clone());
    w.settle();
    assert_eq!(w.google.standing().len(), 2);

    // Advance past `past_task` while `future_task` is still in the future.
    w.google.now_ms = NOW + 2 * HOUR;

    // Switch to Google Task mode: future event is deleted, past event stays,
    // both tasks are unlinked so Google Tasks mirrors them.
    w.core
        .set_google_calendar_task_events(false, w.google.now_ms)
        .unwrap();
    w.settle();
    assert_eq!(w.google.standing(), [past_event.as_str()]);
    assert!(w.core.google_calendar_linked_task_ids().unwrap().is_empty());
    let (_, mirrored, excluded) = w
        .core
        .google_tasks_snapshot_split(&workspace, LONDON)
        .unwrap();
    let mirrored_ids: HashSet<_> = mirrored.iter().map(|t| t.id.as_str()).collect();
    assert!(mirrored_ids.contains(future_task.as_str()));
    assert!(mirrored_ids.contains(past_task.as_str()));
    assert!(excluded.is_empty());

    // Switch back to Calendar event mode: future event is recreated under the
    // same derived id (no duplicate), and both leave Google Tasks once linked.
    w.core
        .set_google_calendar_task_events(true, w.google.now_ms)
        .unwrap();
    w.settle();
    assert_eq!(w.google.standing().len(), 2);
    assert!(w.google.event(&future_event).is_some());
    assert!(w.google.event(&past_event).is_some());
    let (_, mirrored, excluded) = w
        .core
        .google_tasks_snapshot_split(&workspace, LONDON)
        .unwrap();
    assert!(mirrored.is_empty());
    let excluded_ids: HashSet<_> = excluded.iter().map(|t| t.id.as_str()).collect();
    assert!(excluded_ids.contains(future_task.as_str()));
    assert!(excluded_ids.contains(past_task.as_str()));

    // A detached imported event moved in Google Task mode never creates an event.
    w.google
        .make("dentist", "Dentist", NOW + 8 * HOUR, NOW + 9 * HOUR);
    w.settle();
    let imported = w
        .core
        .google_calendar_linked_task_ids()
        .unwrap()
        .into_iter()
        .find(|id| id != &future_task && id != &past_task)
        .unwrap();
    w.google.delete("dentist");
    w.settle();
    w.core
        .set_google_calendar_task_events(false, w.google.now_ms)
        .unwrap();
    w.schedule(&imported, Some(NOW + 12 * HOUR));
    w.settle();
    assert!(
        w.google
            .event(&google_calendar_event_id(imported))
            .is_none()
    );
}

/// Whether a write to an event carries nothing but Takt's own tag.
fn only_tags(body: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| {
            v.as_object()
                .map(|o| o.keys().all(|key| key == "extendedProperties"))
        })
        .unwrap_or(false)
}
