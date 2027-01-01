//! What a Takt task looks like in Google Tasks, and back again.
//!
//! Google Tasks keeps a due **day** and drops any time, so a timed task
//! carries its time at the front of its Google title (`18:00 · Physio`).
//! The prefix exists only on Google's side: Takt's own title is never
//! written from it, and a task typed there with one comes in without it,
//! as a start time.

use std::collections::{HashMap, HashSet};

use chrono::{NaiveDate, NaiveTime, TimeZone, Timelike};
use chrono_tz::Tz;

use super::{GoogleTasksLocalList, GoogleTasksLocalTask, GoogleTasksPayload};
use crate::CoreError;
use crate::editor::calendar_date;
use crate::planning::Planning;
use crate::records::TaskRow;
use crate::workspace::CoreWorkspace;

/// Between the time and the title in a Google Task.
const TIME_SEPARATOR: &str = " \u{b7} ";

/// An hour and minute, local.
pub type Clock = (u32, u32);

fn clock_24(word: &str) -> Option<Clock> {
    let (h, m) = word.split_once(':')?;
    let digits = |s: &str| s.len() == 2 && s.bytes().all(|b| b.is_ascii_digit());
    if !digits(h) || !digits(m) {
        return None;
    }
    let clock: Clock = (h.parse().ok()?, m.parse().ok()?);
    (clock.0 < 24 && clock.1 < 60).then_some(clock)
}

fn one_prefix(title: &str) -> Option<(&str, Clock, Option<Clock>)> {
    let (head, rest) = title.split_once(TIME_SEPARATOR)?;
    if rest.trim().is_empty() {
        return None;
    }
    if let Some(start) = clock_24(head) {
        return Some((rest, start, None));
    }
    let (from, to) = head
        .split_once('\u{2013}')
        .or_else(|| head.split_once('-'))?;
    let (start, end) = (clock_24(from)?, clock_24(to)?);
    (end > start).then_some((rest, start, Some(end)))
}

/// Takes the `18:00 · ` or `14:00–15:30 · ` off a Google title: the title,
/// and the outermost time. Stacked prefixes all come off.
pub fn strip_timed_title(title: &str) -> Option<(&str, Clock, Option<Clock>)> {
    let (mut rest, start, end) = one_prefix(title)?;
    while let Some((deeper, ..)) = one_prefix(rest) {
        rest = deeper;
    }
    Some((rest, start, end))
}

/// The title Google gets for a timed task. An existing prefix is replaced,
/// and a title that already says exactly this time is left alone.
fn timed_title(title: &str, start: Clock, end: Option<Clock>) -> String {
    let base = strip_timed_title(title).map_or(title, |(rest, ..)| rest);
    if title_times(base) == Some((start, end)) {
        return base.to_string();
    }
    let (h, m) = start;
    match end {
        Some((eh, em)) => {
            format!("{h:02}:{m:02}\u{2013}{eh:02}:{em:02}{TIME_SEPARATOR}{base}")
        }
        None => format!("{h:02}:{m:02}{TIME_SEPARATOR}{base}"),
    }
}

/// A written time or range in a title: "14:00", "2pm", "14:00–15:00",
/// "2-3pm", "9.30am to 11". Only written times count, not "tonight".
pub fn title_times(title: &str) -> Option<(Clock, Option<Clock>)> {
    if let Some((_, start, end)) = strip_timed_title(title) {
        return Some((start, end));
    }
    static RANGE: std::sync::LazyLock<regex_lite::Regex> = std::sync::LazyLock::new(|| {
        regex_lite::Regex::new(
            r"(?i)(?:^|[\s(@])(\d{1,2}(?:[:.]\d{2})?)\s*(am|pm|a|p)?\s*(?:-|–|—|to)\s*(\d{1,2}(?:[:.]\d{2})?)\s*(am|pm|a|p)?(?:$|[\s),.])",
        )
        .expect("range pattern")
    });
    static SINGLE: std::sync::LazyLock<regex_lite::Regex> = std::sync::LazyLock::new(|| {
        regex_lite::Regex::new(
            r"(?i)(?:^|[\s(@])(\d{1,2}[:.]\d{2}|\d{1,2}(?:[:.]\d{2})?\s*(?:am|pm|a|p))(?:$|[\s),.])",
        )
        .expect("time pattern")
    });
    let read = |digits: &str, suffix: Option<&str>| {
        let word = format!("{digits}{}", suffix.unwrap_or_default()).to_lowercase();
        crate::capture::time_of_day(&word).or_else(|| {
            // A bare hour only as the half of a range with no suffix.
            let hour: u32 = digits.parse().ok()?;
            (hour < 24).then_some((hour, 0))
        })
    };
    if let Some(c) = RANGE.captures(title) {
        let first = c.get(2).map(|m| m.as_str());
        let second = c.get(4).map(|m| m.as_str());
        let has_clock =
            |m: Option<regex_lite::Match>| m.is_some_and(|m| m.as_str().contains([':', '.']));
        // "2-3" alone is likely not a time; one side needs a suffix or minutes.
        if first.is_some() || second.is_some() || has_clock(c.get(1)) || has_clock(c.get(3)) {
            let start = read(&c[1], first.or(second))?;
            let end = read(&c[3], second.or(first))?;
            return Some((start, Some(end)));
        }
    }
    let c = SINGLE.captures(title)?;
    let word = c[1].replace(' ', "").to_lowercase();
    Some((crate::capture::time_of_day(&word)?, None))
}

fn local(ms: i64, zone: Tz) -> Option<(NaiveDate, NaiveTime)> {
    let at = zone.timestamp_millis_opt(ms).single()?;
    Some((at.date_naive(), at.time()))
}

fn clock(time: NaiveTime) -> Clock {
    (time.hour(), time.minute())
}

/// A day as Google Tasks writes one: that date at midnight UTC.
fn google_day(day: NaiveDate) -> String {
    format!("{}T00:00:00.000Z", day.format("%Y-%m-%d"))
}

/// Whether a due "time" only stands for a day: local midnight, or the
/// midnight UTC an imported Checkvist date is stored as, which lands in the
/// small hours east of Greenwich.
fn is_day_only(ms: i64, time: NaiveTime) -> bool {
    time == NaiveTime::MIN || (ms % 86_400_000 == 0 && time.hour() < 4)
}

/// A task's Google title and due day.
///
/// A start at a time of day wins: its day, and its time (to its estimate's
/// end, on the same day) in the title. Otherwise the deadline: a due day as
/// it is, a due time as its day with the time in the title. A start on a day
/// only is used when there is no deadline.
pub(super) fn project(
    title: &str,
    start_at_ms: Option<i64>,
    estimate_seconds: Option<i64>,
    due_at_ms: Option<i64>,
    due_date: Option<&str>,
    zone: Tz,
) -> (String, Option<String>) {
    let start = start_at_ms.and_then(|ms| local(ms, zone).map(|at| (ms, at)));
    if let Some((ms, (day, time))) = start
        && time != NaiveTime::MIN
    {
        let end = estimate_seconds
            .filter(|s| *s > 0)
            .and_then(|s| local(ms.saturating_add(s.saturating_mul(1000)), zone))
            .filter(|(end_day, end)| *end_day == day && clock(*end) > clock(time))
            .map(|(_, end)| clock(end));
        return (timed_title(title, clock(time), end), Some(google_day(day)));
    }
    if let Some(day) = due_date.filter(|d| calendar_date(d).is_some()) {
        return (title.into(), Some(format!("{day}T00:00:00.000Z")));
    }
    if let Some((ms, (day, time))) = due_at_ms.and_then(|ms| Some((ms, local(ms, zone)?))) {
        let title = if is_day_only(ms, time) {
            title.into()
        } else {
            timed_title(title, clock(time), None)
        };
        return (title, Some(google_day(day)));
    }
    (title.into(), start.map(|(_, (day, _))| google_day(day)))
}

/// The start, and the end when a range ends after it starts, on `day`.
fn times_on(times: (Clock, Option<Clock>), day: NaiveDate, zone: Tz) -> Option<(i64, Option<i64>)> {
    let at = |(hour, minute): Clock| {
        let naive = day.and_hms_opt(hour, minute, 0)?;
        Some(crate::periodic::resolve(zone, naive).timestamp_millis())
    };
    let start = at(times.0)?;
    // A start the clocks skipped has moved later: the range keeps its
    // written length, so its end moves with it.
    let skipped = local(start, zone).is_none_or(|(_, time)| clock(time) != times.0);
    let minutes = |(hour, minute): Clock| i64::from(hour) * 60 + i64::from(minute);
    let end = times.1.and_then(|written| {
        if skipped {
            let length = minutes(written) - minutes(times.0);
            (length > 0).then(|| start + length * 60_000)
        } else {
            at(written).filter(|end| *end > start)
        }
    });
    Some((start, end))
}

impl CoreWorkspace {
    /// Everything that belongs in Google Tasks, in the planner's words,
    /// parents first. Archived lists, list items and cancelled or archived
    /// tasks are left out, and so is a task with an event on the two-way
    /// calendar, which would otherwise show in Google Calendar twice.
    pub fn google_tasks_snapshot(
        &self,
        workspace_id: &str,
        zone: &str,
    ) -> Result<(Vec<GoogleTasksLocalList>, Vec<GoogleTasksLocalTask>), CoreError> {
        let (lists, tasks, _) = self.google_tasks_snapshot_split(workspace_id, zone)?;
        Ok((lists, tasks))
    }

    /// Like [`Self::google_tasks_snapshot`], also returning the eligible tasks
    /// left out only because they currently have a linked Google Calendar event.
    #[allow(clippy::type_complexity)]
    pub fn google_tasks_snapshot_split(
        &self,
        workspace_id: &str,
        zone: &str,
    ) -> Result<
        (
            Vec<GoogleTasksLocalList>,
            Vec<GoogleTasksLocalTask>,
            Vec<GoogleTasksLocalTask>,
        ),
        CoreError,
    > {
        let zone = crate::periodic::zone(zone);
        let lists = self.lists(workspace_id.to_string(), false)?;
        let rows = self.tasks_in_lists(lists.iter().map(|l| l.id.clone()).collect())?;
        let on_calendar: HashSet<String> = self
            .google_calendar_linked_task_ids()?
            .into_iter()
            .collect();
        let eligible: Vec<&TaskRow> = rows
            .iter()
            .filter(|r| {
                r.item_kind.as_deref() != Some("list")
                    && r.status != "cancelled"
                    && r.archived_at_ms.is_none()
            })
            .collect();
        let ids: Vec<String> = eligible.iter().map(|r| r.id.clone()).collect();
        let metadata: HashMap<String, crate::rows::MetadataRow> =
            crate::rows::metadata_for_tasks(&self.read(), &ids)?
                .into_iter()
                .map(|m| (m.task_id.clone(), m))
                .collect();
        let parents: HashMap<&str, Option<&str>> = rows
            .iter()
            .map(|r| (r.id.as_str(), r.parent_task_id.as_deref()))
            .collect();
        let depth = |id: &str| {
            let mut depth = 0;
            let mut at = parents.get(id).copied().flatten();
            while let Some(parent) = at
                && depth <= 64
            {
                depth += 1;
                at = parents.get(parent).copied().flatten();
            }
            depth
        };
        let mut tasks: Vec<(usize, i64, GoogleTasksLocalTask)> = Vec::new();
        let mut excluded: Vec<GoogleTasksLocalTask> = Vec::new();
        for r in eligible {
            let meta = metadata.get(&r.id);
            let due_date = meta
                .and_then(|m| m.planning_json.as_deref())
                .and_then(|json| Planning::from_json(json).ok())
                .and_then(|p| p.due_date);
            let (title, due) = project(
                &r.title,
                meta.and_then(|m| m.start_at_ms),
                r.estimate_seconds,
                r.due_at_ms,
                due_date.as_deref(),
                zone,
            );
            let task = GoogleTasksLocalTask {
                id: r.id.clone(),
                list_id: r.list_id.clone(),
                parent_id: r.parent_task_id.clone(),
                title,
                notes: r.notes.clone(),
                due,
                is_completed: r.status == "completed",
            };
            if on_calendar.contains(&r.id) {
                excluded.push(task);
            } else {
                tasks.push((depth(&r.id), r.sort_order, task));
            }
        }
        tasks.sort_by_key(|(depth, order, _)| (*depth, *order));
        let lists = lists
            .into_iter()
            .map(|l| GoogleTasksLocalList {
                id: l.id,
                name: l.name,
            })
            .collect();
        Ok((
            lists,
            tasks.into_iter().map(|(.., t)| t).collect(),
            excluded,
        ))
    }

    /// Gives a task just adopted from Google its notes and due day, and the
    /// start and length its title names: always for a `18:00 · ` prefix,
    /// which comes off the title, and for a time written elsewhere in it
    /// only with `read_titles`. One undo step. True when it landed, which
    /// is what the mirror's ledger then records.
    pub fn google_tasks_land_adopted(
        &self,
        task_id: &str,
        payload: &GoogleTasksPayload,
        read_titles: bool,
        now_ms: i64,
        zone: &str,
    ) -> bool {
        let day = payload
            .due
            .as_deref()
            .and_then(|d| NaiveDate::parse_from_str(d.get(..10)?, "%Y-%m-%d").ok());
        // Without a day there is nowhere to put a time, and midnight reads
        // as a day with no time, so those prefixes stay in the title.
        let prefix = day
            .and_then(|_| strip_timed_title(&payload.title))
            .filter(|(_, start, _)| *start != (0, 0));
        if payload.notes.is_empty() && day.is_none() {
            return false;
        }
        let times = match prefix {
            Some((_, start, end)) => Some((start, end)),
            None => title_times(&payload.title).filter(|_| read_titles),
        };
        let times = day
            .zip(times)
            .and_then(|(day, times)| times_on(times, day, crate::periodic::zone(zone)));
        let Ok(baseline) = self.editor_snapshot(task_id.to_string()) else {
            return false;
        };
        let mut edit = baseline.clone();
        edit.title = prefix
            .map_or(payload.title.as_str(), |(rest, ..)| rest)
            .into();
        edit.notes = payload.notes.clone();
        // A day, not a time: a `dueAt` would read as one everywhere.
        edit.due_at_ms = None;
        let mut planning = edit.planning.clone().unwrap_or_default();
        planning.due_date = day.map(|d| d.format("%Y-%m-%d").to_string());
        if let Some((start, end)) = times {
            planning.start_at_ms = Some(start);
            edit.estimate_seconds = end.map(|end| (end - start) / 1000);
        }
        edit.planning = planning.normalized();
        self.save_editor(edit, baseline, now_ms, zone.to_string())
            .is_ok()
    }
}

#[cfg(test)]
mod tests;
