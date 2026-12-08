//! The background passes the core leaves to whichever app is open, as
//! Android's foreground engines run them (`ForegroundEngines.kt`): start the
//! day once it has changed, put each placed habit in its column for today,
//! make every follow-up that has come due, and fire each automation whose
//! time has come (`automations.rs`). Each pass reads before it writes, so a
//! tick with nothing due never takes the writer.
//!
//! Only an automation's firing is an undo step ("Automation: <name>"): it
//! can change what you already had. When any pass changes something the
//! sidebar, the board, Today and Undo all read the workspace again.

use super::App;
use super::store::now_ms;

/// How often the passes run, as on Android.
const INTERVAL_MS: i64 = 30_000;

impl App {
    /// Runs the passes when thirty seconds have gone by since they last
    /// did (the first call, at launch, always runs them) and reads the
    /// workspace again when they changed anything; whether they did.
    pub fn tick_engines(&mut self) -> bool {
        let now = now_ms();
        if self.engines_ran_ms != 0 && now - self.engines_ran_ms < INTERVAL_MS {
            return false;
        }
        self.engines_ran_ms = now;
        if !self.run_engines(now) {
            return false;
        }
        self.reload_all();
        self.reload_today();
        true
    }

    /// Runs every pass for `now`; a failing pass does not stop the rest.
    /// Whether any of them changed something.
    pub fn run_engines(&mut self, now: i64) -> bool {
        let core = self.store.core.clone();
        let zone = self.store.zone.clone();
        let passes = [
            (
                "start the day",
                core.apply_day_start(self.store.workspace_id.clone(), now, zone.clone()),
            ),
            ("place habits", core.reconcile_habits(now, zone.clone())),
            (
                "make due follow-ups",
                core.reconcile_waiting_follow_ups(now),
            ),
            ("run automations", core.reconcile_automations(now, zone)),
        ];
        let mut changed = false;
        for (what, outcome) in passes {
            match outcome {
                Ok(did) => changed |= did,
                Err(error) => eprintln!("takt: couldn't {what}: {error}"),
            }
        }
        // Our own write: note the version so the poll does not read it all
        // again as another process's.
        self.seen_version = self.store.core.data_version().unwrap_or(self.seen_version);
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_passes_make_a_follow_up_once_its_time_comes() {
        let dir = std::env::temp_dir().join(format!("takt-engines-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut app = App::open_for_test(&dir.join("test.sqlite"));
        let list_id = app.lists[0].id.clone();
        let now = now_ms();
        let draft = app
            .new_task_from("Hear back from Sam", &list_id)
            .expect("draft");
        let task = app.store.core.create_task(draft, now).expect("create");
        // Follow-up times are kept to the minute.
        let due = (now + 5 * 60_000).div_euclid(60_000) * 60_000;
        app.write(|store| {
            store
                .core
                .set_waiting(task.clone(), Some("Sam".into()), Some(due), None, now)
        })
        .expect("set waiting");
        let follow_up = takt_core::waiting::follow_up_task_id(&task, due);

        app.tick_engines();
        assert!(
            app.store.core.task(follow_up.clone()).unwrap().is_none(),
            "not due yet"
        );
        assert!(!app.tick_engines(), "within thirty seconds the tick waits");

        assert!(app.run_engines(due + 1));
        let made = app
            .store
            .core
            .task(follow_up)
            .unwrap()
            .expect("follow-up made");
        assert!(made.title.contains("Sam"), "{}", made.title);
        assert!(!app.run_engines(due + 2), "made once");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
