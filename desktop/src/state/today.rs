//! Today: the day's plan and the ladder of what to do next, from every
//! list, ranked by the core (`next_up`).
//!
//! Ranking reads the whole workspace, about 20 ms, so it runs on GPUI's
//! background executor (`compute`) and is swapped in when it lands. The
//! main thread only marks it stale.

use super::App;
use super::store::now_ms;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use takt_core::daily_progress::{DailyLens, DailyProgressSnapshot};
use takt_core::focus::FocusContext;
use takt_core::records::TaskRow;
use takt_core::workspace::CoreWorkspace;

/// How many of the ladder's head the Mac shows below the day.
const LADDER_LIMIT: u32 = 8;

#[derive(Debug, Clone)]
pub struct DayRow {
    pub task: TaskRow,
    /// Why it is in the day ("planned", "overdue", "dueToday", …) or on the
    /// ladder ("priority", "dueSoon", …).
    pub reason: String,
    pub explanation: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Today {
    pub day: Vec<DayRow>,
    /// Every daily still owed today, planned or not, unless it is the one
    /// being timed.
    pub dailies: Vec<DayRow>,
    /// What is on the day or owed as a daily but starts later: its start
    /// time has not come, so it waits here, soonest first, rather than
    /// sitting greyed among what can be done now. A daily whose conditions
    /// do not hold where you are ("needs Home") waits here too, after the
    /// timed ones.
    pub later: Vec<DayRow>,
    pub ladder: Vec<DayRow>,
    /// Each daily due today, by its task: ticking that task logs the day
    /// rather than finishing it.
    pub daily_by_task: HashMap<String, DailyToday>,
    /// Dailies already banked today, so evening completions stay visibly banked
    /// instead of vanishing.
    pub banked_today: Vec<BankedDaily>,
    /// The minute this was ranked in: when the clock moves on, the day is
    /// ranked again, so a start arriving or midnight passing shows.
    pub ranked_minute: i64,
    pub ladder_count: u64,

    /// Tasks a condition rules out where you are (not dailies, which wait in
    /// Later), each saying what it needs. Folded away under a heading
    /// unless `show_ruled_out`, so you can open them and work one anyway.
    pub ruled_out: Vec<DayRow>,
    /// Whether the ruled-out tasks are drawn, and walked by the keys. Kept
    /// when the day is ranked again.
    pub show_ruled_out: bool,
}

/// One daily already ticked today, shown in the compact "Banked today" strip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BankedDaily {
    pub task_id: String,
    pub title: String,
    pub summary: String,
}

/// A daily due today: which it is, and whether today is ticked.
#[derive(Debug, Clone, PartialEq)]
pub struct DailyToday {
    pub daily_id: String,
    pub done: bool,
    /// Today's ticks toward a daily done several times a day.
    pub times_done: i64,
    /// Multi-horizon progress (`Build` / `Sustain`, Today / Week / Month / Goal).
    pub progress: Option<DailyProgressSnapshot>,
}

impl Today {
    /// Each row of `old` that is lingering and missing from `self`, put
    /// back in its section at the place it had.
    pub fn keep_lingering(&mut self, old: &Today, lingering: &HashSet<String>) {
        if lingering.is_empty() {
            return;
        }
        let present: HashSet<String> = self.rows().map(|row| row.task.id.clone()).collect();
        for (section, before) in [
            (&mut self.day, &old.day),
            (&mut self.dailies, &old.dailies),
            (&mut self.later, &old.later),
            (&mut self.ladder, &old.ladder),
        ] {
            for (at, row) in before.iter().enumerate() {
                if lingering.contains(&row.task.id) && !present.contains(&row.task.id) {
                    section.insert(at.min(section.len()), row.clone());
                }
            }
        }
    }

    /// Drops the finished rows among `ids`, whose lingering is over.
    pub fn let_go(&mut self, ids: &[String]) -> bool {
        let before = self.rows().count();
        for section in [
            &mut self.day,
            &mut self.dailies,
            &mut self.later,
            &mut self.ladder,
            &mut self.ruled_out,
        ] {
            section.retain(|row| row.task.status == "open" || !ids.contains(&row.task.id));
        }
        self.rows().count() != before
    }

    pub fn rows(&self) -> impl Iterator<Item = &DayRow> {
        self.day
            .iter()
            .chain(self.dailies.iter())
            .chain(self.later.iter())
            .chain(self.ladder.iter())
            .chain(self.ruled_out.iter().filter(|_| self.show_ruled_out))
    }
}

/// The day and the ladder, read and ranked. Safe off the main thread: the
/// core serialises on its own handles.
pub fn compute(
    core: Arc<CoreWorkspace>,
    workspace_id: String,
    zone: String,
) -> Result<Today, String> {
    let now = now_ms();
    let stored = core
        .focus_context(workspace_id.clone())
        .map_err(|e| e.to_string())?
        .map(|stored| takt_core::focus_context::focus_context_in_force(stored, now))
        .unwrap_or_default();
    let context = FocusContext {
        condition_ids: stored.condition_ids,
        ends_at_ms: stored.available_until_ms,
        mode: stored.mode,
    };
    let next = core
        .next_up(now, zone.clone(), context, None, Some(LADDER_LIMIT))
        .map_err(|e| e.to_string())?;
    let mut ids: Vec<String> = next.day_plan.iter().map(|entry| entry.id.clone()).collect();
    ids.extend(next.ranked.iter().map(|scored| scored.candidate.id.clone()));
    let tasks: HashMap<String, TaskRow> = core
        .tasks_by_id(ids)
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|task| (task.id.clone(), task))
        .collect();
    let day: Vec<DayRow> = next
        .day_plan
        .iter()
        .filter_map(|entry| {
            Some(DayRow {
                task: tasks.get(&entry.id)?.clone(),
                reason: entry.reason.clone(),
                explanation: None,
            })
        })
        .collect();
    let owed = core
        .dailies_on(now, zone.clone())
        .map_err(|e| e.to_string())?;
    let owed_ids: Vec<String> = owed.iter().map(|d| d.daily.id.clone()).collect();
    let progress_by_daily: HashMap<String, DailyProgressSnapshot> = core
        .daily_progress_snapshots(owed_ids, now, zone.clone())
        .unwrap_or_default()
        .into_iter()
        .map(|snap| (snap.daily_id.clone(), snap))
        .collect();
    let daily_by_task: HashMap<String, DailyToday> = owed
        .iter()
        .map(|daily| {
            (
                daily.task.id.clone(),
                DailyToday {
                    daily_id: daily.daily.id.clone(),
                    done: daily
                        .contribution
                        .as_ref()
                        .is_some_and(|c| c.completed_at_ms.is_some()),
                    times_done: daily.contribution.as_ref().map_or(0, |c| c.times_done),
                    progress: progress_by_daily.get(&daily.daily.id).cloned(),
                },
            )
        })
        .collect();
    let banked_today: Vec<BankedDaily> = owed
        .iter()
        .filter(|daily| {
            daily
                .contribution
                .as_ref()
                .is_some_and(|c| c.completed_at_ms.is_some())
        })
        .map(|daily| {
            let summary = progress_by_daily
                .get(&daily.daily.id)
                .map(banked_summary)
                .unwrap_or_default();
            BankedDaily {
                task_id: daily.task.id.clone(),
                title: daily.task.title.clone(),
                summary,
            }
        })
        .collect();
    let done_today = |id: &str| daily_by_task.get(id).is_some_and(|d| d.done);
    // Every daily due today is drawn in the dailies section, planned or
    // not, so the habits sit together rather than split across the day;
    // only the one being timed stays in the day.
    let day: Vec<DayRow> = day
        .into_iter()
        .filter(|row| row.reason == "running" || !daily_by_task.contains_key(&row.task.id))
        .collect();
    let in_day: HashSet<String> = day.iter().map(|row| row.task.id.clone()).collect();
    let dailies: Vec<DayRow> = owed
        .into_iter()
        .filter(|daily| !done_today(&daily.task.id) && !in_day.contains(&daily.task.id))
        .map(|daily| DayRow {
            task: daily.task,
            reason: "daily".into(),
            explanation: None,
        })
        .collect();
    let waiting = waiting_on_conditions(&core, &workspace_id, &next.blocked, &daily_by_task)?;
    let (day, dailies, later) = split_later(&core, day, dailies, &waiting, now)?;
    let shown: HashSet<String> = day
        .iter()
        .chain(dailies.iter())
        .chain(later.iter())
        .map(|row| row.task.id.clone())
        .collect();
    let ladder = next
        .ranked
        .iter()
        .filter(|scored| !shown.contains(&scored.candidate.id))
        .take(LADDER_LIMIT as usize)
        .filter_map(|scored| {
            Some(DayRow {
                task: tasks.get(&scored.candidate.id)?.clone(),
                reason: scored.reason.clone(),
                explanation: scored.explanation.clone(),
            })
        })
        .collect();
    let ruled_out =
        ruled_out_by_conditions(&core, &workspace_id, &next.blocked, &daily_by_task, &shown)?;
    Ok(Today {
        day,
        dailies,
        later,
        ladder,
        daily_by_task,
        banked_today,
        ranked_minute: now / 60_000,
        ladder_count: next.ranked_count,
        ruled_out,
        show_ruled_out: false,
    })
}

/// Short label for the "Banked today" footer strip.
pub fn banked_summary(snap: &DailyProgressSnapshot) -> String {
    match snap.lens {
        DailyLens::Sustain => format!("{}%", (snap.signal_now * 100.0).round() as i64),
        DailyLens::Build => {
            if let Some(delta) = snap.today.metric_done.filter(|d| *d > 0.0) {
                let unit = short_unit(snap.metric_unit.as_deref());
                format!("+{}{unit}", format_metric_number(delta))
            } else if snap.total_sessions > 0 {
                format!("#{}", snap.total_sessions)
            } else {
                String::new()
            }
        }
    }
}

/// Compact human number for words/pages chips: `14300` → `14.3k`, `1.5` → `1.5`, `200` → `200`.
pub fn format_metric_number(value: f64) -> String {
    let abs = value.abs();
    if abs >= 10_000.0 {
        let k = value / 1000.0;
        let rounded = (k * 10.0).round() / 10.0;
        if (rounded - rounded.round()).abs() < 1e-6 {
            format!("{}k", rounded.round() as i64)
        } else {
            format!("{rounded:.1}k")
        }
    } else if (value - value.round()).abs() < 0.05 {
        format!("{}", value.round() as i64)
    } else {
        format!("{value:.1}")
    }
}

pub fn short_unit(unit: Option<&str>) -> &'static str {
    match unit.map(|u| u.trim().to_ascii_lowercase()).as_deref() {
        Some("words" | "word" | "w") => "w",
        Some("pages" | "page" | "p") => "p",
        Some("minutes" | "minute" | "min" | "m") => "m",
        Some("lines" | "line") => "L",
        _ => "",
    }
}

/// The day, the dailies and Later.
type Sections = (Vec<DayRow>, Vec<DayRow>, Vec<DayRow>);

/// Each daily due today that a condition rules out where you are, by its
/// task, with what it needs: "needs Home", "needs Gym or Home", "away from
/// Uni". Read from the ranking's blocked list, so it agrees with the ladder.
fn waiting_on_conditions(
    core: &CoreWorkspace,
    workspace_id: &str,
    blocked: &[takt_core::ranking::Blocked],
    dailies: &HashMap<String, DailyToday>,
) -> Result<HashMap<String, String>, String> {
    let groups: Vec<(&str, &Vec<Vec<String>>)> = blocked
        .iter()
        .filter(|entry| dailies.contains_key(&entry.candidate.id))
        .filter_map(|entry| {
            entry.reasons.iter().find_map(|reason| match reason {
                takt_core::focus::Unavailable::MissingConditions { groups } => {
                    Some((entry.candidate.id.as_str(), groups))
                }
                _ => None,
            })
        })
        .collect();
    if groups.is_empty() {
        return Ok(HashMap::new());
    }
    let names: HashMap<String, String> = core
        .conditions(workspace_id.to_string())
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|condition| (condition.id, condition.name))
        .collect();
    Ok(groups
        .into_iter()
        .map(|(task, groups)| (task.to_string(), needs_label(groups, &names)))
        .collect())
}

/// The tasks, not dailies, that a condition rules out where you are, in the
/// ranking's order, each explained by what it needs.
fn ruled_out_by_conditions(
    core: &CoreWorkspace,
    workspace_id: &str,
    blocked: &[takt_core::ranking::Blocked],
    dailies: &HashMap<String, DailyToday>,
    shown: &HashSet<String>,
) -> Result<Vec<DayRow>, String> {
    let wanted: Vec<(&str, &Vec<Vec<String>>)> = blocked
        .iter()
        .filter(|entry| {
            !dailies.contains_key(&entry.candidate.id) && !shown.contains(&entry.candidate.id)
        })
        .filter_map(|entry| {
            entry.reasons.iter().find_map(|reason| match reason {
                takt_core::focus::Unavailable::MissingConditions { groups } => {
                    Some((entry.candidate.id.as_str(), groups))
                }
                _ => None,
            })
        })
        .collect();
    if wanted.is_empty() {
        return Ok(Vec::new());
    }
    let names: HashMap<String, String> = core
        .conditions(workspace_id.to_string())
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|condition| (condition.id, condition.name))
        .collect();
    let mut tasks: HashMap<String, TaskRow> = core
        .tasks_by_id(wanted.iter().map(|(id, _)| id.to_string()).collect())
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|task| (task.id.clone(), task))
        .collect();
    Ok(wanted
        .into_iter()
        .filter_map(|(id, groups)| {
            Some(DayRow {
                task: tasks.remove(id)?,
                reason: "conditions".into(),
                explanation: Some(needs_label(groups, &names)),
            })
        })
        .collect())
}

/// "needs Home", "needs Gym or Home · away from Uni": each group a task
/// needs met, its members named.
fn needs_label(groups: &[Vec<String>], names: &HashMap<String, String>) -> String {
    groups
        .iter()
        .map(|group| {
            let negated = group.iter().all(|member| member.starts_with('!'));
            let members: Vec<&str> = group
                .iter()
                .map(|member| {
                    let id = member.trim_start_matches('!');
                    names.get(id).map_or(id, String::as_str)
                })
                .collect();
            if negated {
                format!("away from {}", members.join(" or "))
            } else {
                format!("needs {}", members.join(" or "))
            }
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

/// Takes the rows whose start is still to come out of the day and the
/// dailies, into Later, soonest first, each saying when it starts, and
/// after them the dailies `waiting` on a condition, saying what they need.
/// The one being timed stays where it is.
fn split_later(
    core: &CoreWorkspace,
    day: Vec<DayRow>,
    dailies: Vec<DayRow>,
    waiting: &HashMap<String, String>,
    now: i64,
) -> Result<Sections, String> {
    let ids: Vec<String> = day
        .iter()
        .chain(dailies.iter())
        .map(|row| row.task.id.clone())
        .collect();
    let starts: HashMap<String, i64> = core
        .metadata_for_tasks(ids)
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter_map(|meta| Some((meta.task_id, meta.start_at_ms.filter(|at| *at > now)?)))
        .collect();
    let mut later: Vec<(i64, DayRow)> = Vec::new();
    let mut keep = |rows: Vec<DayRow>| -> Vec<DayRow> {
        rows.into_iter()
            .filter_map(|mut row| match starts.get(&row.task.id) {
                Some(&at) if row.reason != "running" => {
                    let when = starts_label(at, now);
                    row.explanation = Some(if row.reason == "daily" {
                        format!("daily · {when}")
                    } else {
                        when
                    });
                    later.push((at, row));
                    None
                }
                _ => Some(row),
            })
            .collect()
    };
    let day = keep(day);
    let dailies = keep(dailies);
    let (dailies, mut needing): (Vec<DayRow>, Vec<DayRow>) = dailies
        .into_iter()
        .partition(|row| row.reason == "running" || !waiting.contains_key(&row.task.id));
    for row in &mut needing {
        row.explanation = Some(format!("daily · {}", waiting[&row.task.id]));
    }
    // A timed daily that also needs a condition says both.
    for (_, row) in &mut later {
        if let Some(needs) = waiting.get(&row.task.id) {
            let when = row.explanation.take().unwrap_or_default();
            row.explanation = Some(format!("{when} · {needs}"));
        }
    }
    later.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.task.title.cmp(&b.1.task.title))
    });
    let later = later
        .into_iter()
        .map(|(_, row)| row)
        .chain(needing)
        .collect();
    Ok((day, dailies, later))
}

/// "from 21:00" today, "from Fri 21:00" on a later day.
fn starts_label(at: i64, now: i64) -> String {
    use chrono::{Local, TimeZone};
    let (Some(start), Some(today)) = (
        Local.timestamp_millis_opt(at).single(),
        Local.timestamp_millis_opt(now).single(),
    ) else {
        return "later".into();
    };
    if start.date_naive() == today.date_naive() {
        format!("from {}", start.format("%H:%M"))
    } else {
        format!("from {}", start.format("%a %H:%M"))
    }
}

impl App {
    /// Asks for the day to be ranked again; the window runs it in the
    /// background and hands it to `apply_today`.
    pub fn reload_today(&mut self) {
        self.today_stale = true;
    }

    pub fn apply_today(&mut self, today: Result<Today, String>) {
        match today {
            Ok(mut today) => {
                // A task just finished is out of the new ranking, but it
                // stays drawn where it was until its seconds are up, so its
                // celebration plays and a slip can be undone.
                today.keep_lingering(&self.today, &self.lingering);
                today.show_ruled_out = self.today.show_ruled_out;
                let keep = self
                    .selected_task
                    .as_deref()
                    .is_some_and(|id| today.rows().any(|row| row.task.id == id));
                let first = today.rows().next().map(|row| row.task.id.clone());
                self.today = today;
                if self.scope == super::Scope::Today {
                    // The board and the matrix draw the same tasks as cards.
                    self.reload_rows();
                    if !keep {
                        self.selected_task = first;
                    }
                }
            }
            Err(error) => self.message = Some(error),
        }
    }

    /// True, and the day marked stale, when a minute has passed since the
    /// day was ranked: a start arriving puts its task on the day, and
    /// midnight turns over what is due, planned and ticked. Ranking runs in
    /// the background in about 20 ms, so once a minute costs nothing.
    pub fn check_clock_moved(&mut self) -> bool {
        let minute = now_ms() / 60_000;
        if self.today.ranked_minute == 0 || self.today.ranked_minute == minute || self.today_stale {
            return false;
        }
        self.today.ranked_minute = minute;
        self.reload_today();
        true
    }

    /// Opens or folds Today's tasks ruled out by conditions. Folding them
    /// away with one selected moves the selection to the day's first row.
    pub fn toggle_ruled_out(&mut self) {
        self.today.show_ruled_out = !self.today.show_ruled_out;
        let hidden = !self.today.show_ruled_out
            && self
                .selected_task
                .as_deref()
                .is_some_and(|id| self.today.ruled_out.iter().any(|row| row.task.id == id));
        if hidden {
            self.selected_task = self.today.rows().next().map(|row| row.task.id.clone());
        }
        if self.scope == super::Scope::Today {
            self.reload_rows();
        }
    }

    /// The rows Today draws, in order: what the keys move through there.
    pub fn today_ids(&self) -> Vec<String> {
        self.today.rows().map(|row| row.task.id.clone()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, status: &str) -> DayRow {
        DayRow {
            task: TaskRow {
                id: id.into(),
                list_id: "l".into(),
                parent_task_id: None,
                title: id.into(),
                notes: String::new(),
                status: status.into(),
                sort_order: 0,
                due_at_ms: None,
                estimate_seconds: None,
                source_system: None,
                source_id: None,
                item_kind: None,
                is_promoted: None,
                archived_at_ms: None,
                completed_at_ms: None,
                created_at_ms: 0,
                updated_at_ms: 0,
            },
            reason: "planned".into(),
            explanation: None,
        }
    }

    fn ids(rows: &[DayRow]) -> Vec<&str> {
        rows.iter().map(|row| row.task.id.as_str()).collect()
    }

    #[test]
    fn a_daily_waiting_on_a_condition_says_what_it_needs() {
        let names: HashMap<String, String> = [("home", "Home"), ("gym", "Gym"), ("uni", "Uni")]
            .into_iter()
            .map(|(id, name)| (id.to_string(), name.to_string()))
            .collect();
        let group = |members: &[&str]| members.iter().map(|m| m.to_string()).collect::<Vec<_>>();
        assert_eq!(needs_label(&[group(&["home"])], &names), "needs Home");
        assert_eq!(
            needs_label(&[group(&["gym", "home"]), group(&["!uni"])], &names),
            "needs Gym or Home · away from Uni"
        );
        assert_eq!(needs_label(&[group(&["gone"])], &names), "needs gone");
    }

    #[test]
    fn a_finished_task_stays_in_its_place_through_a_rerank_until_let_go() {
        let old = Today {
            day: vec![row("a", "open"), row("b", "completed"), row("c", "open")],
            ..Default::default()
        };
        let mut new = Today {
            day: vec![row("a", "open"), row("c", "open")],
            ..Default::default()
        };
        let lingering: HashSet<String> = ["b".to_string()].into();
        new.keep_lingering(&old, &lingering);
        assert_eq!(ids(&new.day), ["a", "b", "c"]);
        // Reranked again while it lingers: still once.
        new.keep_lingering(&new.clone(), &lingering);
        assert_eq!(ids(&new.day), ["a", "b", "c"]);
        assert!(new.let_go(&["b".to_string()]));
        assert_eq!(ids(&new.day), ["a", "c"]);
    }

    #[test]
    fn a_task_opened_again_is_not_let_go() {
        let mut today = Today {
            day: vec![row("b", "open")],
            ..Default::default()
        };
        assert!(!today.let_go(&["b".to_string()]));
    }
}
