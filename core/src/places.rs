//! Places a task can be done at: a spot on the map ("Home"), or any branch
//! of a name ("any Boots"), which has no spot of its own.
//!
//! These belong to the Places plugin (docs/places.md), and nothing in the
//! core reads them. They are kept as `preferences` rows rather than in tables
//! of their own, because every released client already stores and syncs a
//! preference it has no use for. A table it doesn't know, it skips on pull
//! and never asks for again, even once updated.
//!
//! - `places.place.<place id>`: the place, as JSON.
//! - `places.link.<series id>.<place id>`: `1` while tasks of that series are
//!   tied to the place. A row each, so two devices that tie one task to two
//!   places keep both. The series id is the first occurrence's task id, so a
//!   repeating task keeps its places from turn to turn.
//!
//! A row is cleared to NULL, never deleted, as every preference is. Like the
//! others these are outside the undo journal. They stay in the account's own
//! space: a shared list's other members never see them.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use regex_lite::Regex;
use rusqlite::{Connection, OptionalExtension, Transaction};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::CoreError;
use crate::records::TaskRow;
use crate::setup::set_preference;
use crate::workspace::CoreWorkspace;

const PLACE_PREFIX: &str = "places.place.";
const LINK_PREFIX: &str = "places.link.";

/// A point on the map, in degrees.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    pub latitude: f64,
    pub longitude: f64,
}

impl Spot {
    /// The point, or nothing when it is not one on the globe.
    pub fn new(latitude: f64, longitude: f64) -> Option<Spot> {
        ((-90.0..=90.0).contains(&latitude) && (-180.0..=180.0).contains(&longitude)).then_some(
            Spot {
                latitude,
                longitude,
            },
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub id: String,
    pub name: String,
    /// Where it is; none for any place of the name.
    pub spot: Option<Spot>,
}

/// Every place, by name, and which task series each is tied to.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Places {
    pub all: Vec<Place>,
    /// Series id to place ids. Only places that still exist.
    pub links: HashMap<String, HashSet<String>>,
}

/// The id of "any `name`": the same on every device, so two that add any
/// Boots before hearing from each other add one place.
fn generic_id(name: &str) -> String {
    let digest = Sha256::digest(name.to_lowercase().as_bytes());
    let hex: String = digest[..8].iter().map(|b| format!("{b:02x}")).collect();
    format!("any-{hex}")
}

fn rows(connection: &Connection, prefix: &str) -> Result<Vec<(String, String)>, CoreError> {
    let mut statement = connection.prepare_cached(
        "SELECT substr(key, length(?1) + 1), value FROM preferences
         WHERE key >= ?1 AND key < ?2 AND value IS NOT NULL ORDER BY key",
    )?;
    // The prefixes end in `.`, and `/` is the character after it.
    let end = format!("{}/", prefix.trim_end_matches('.'));
    let rows = statement
        .query_map([prefix, &end], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<_, _>>()?;
    Ok(rows)
}

/// A place's row, or nothing for one this client can't read.
fn parse(id: &str, value: &str) -> Option<Place> {
    let value: Value = serde_json::from_str(value).ok()?;
    let name = value.get("name")?.as_str()?.trim().to_string();
    let degrees = |key: &str| value.get(key).and_then(Value::as_f64);
    let spot = match (degrees("latitude"), degrees("longitude")) {
        (Some(latitude), Some(longitude)) => Some(Spot::new(latitude, longitude)?),
        _ => None,
    };
    (!name.is_empty()).then(|| Place {
        id: id.to_string(),
        name,
        spot,
    })
}

pub fn places(connection: &Connection) -> Result<Places, CoreError> {
    let mut all: Vec<Place> = rows(connection, PLACE_PREFIX)?
        .iter()
        .filter_map(|(id, value)| parse(id, value))
        .collect();
    all.sort_by_cached_key(|place| (place.name.to_lowercase(), place.id.clone()));
    let known: HashSet<&str> = all.iter().map(|place| place.id.as_str()).collect();
    let mut links: HashMap<String, HashSet<String>> = HashMap::new();
    for (key, _) in rows(connection, LINK_PREFIX)? {
        if let Some((series, place)) = key.rsplit_once('.')
            && known.contains(place)
        {
            links
                .entry(series.to_string())
                .or_default()
                .insert(place.to_string());
        }
    }
    Ok(Places { all, links })
}

/// Adds a place and returns its id. Any place of a name that is already
/// there is the one already there.
pub fn add_place(
    transaction: &Transaction,
    name: &str,
    spot: Option<Spot>,
    now_ms: i64,
) -> Result<Option<String>, CoreError> {
    let name = name.trim();
    if name.is_empty() {
        return Ok(None);
    }
    let mut value = Map::from_iter([("name".to_string(), json!(name))]);
    let id = match spot {
        Some(spot) => {
            value.insert("latitude".into(), json!(spot.latitude));
            value.insert("longitude".into(), json!(spot.longitude));
            uuid::Uuid::new_v4().to_string()
        }
        None => generic_id(name),
    };
    let there = places(transaction)?.all.iter().any(|place| place.id == id);
    if !there {
        set_preference(
            transaction,
            &format!("{PLACE_PREFIX}{id}"),
            Some(&Value::Object(value).to_string()),
            now_ms,
        )?;
    }
    Ok(Some(id))
}

/// Removes a place and its ties. The tasks stay.
pub fn delete_place(transaction: &Transaction, id: &str, now_ms: i64) -> Result<(), CoreError> {
    set_preference(transaction, &format!("{PLACE_PREFIX}{id}"), None, now_ms)?;
    for (key, _) in rows(transaction, LINK_PREFIX)? {
        if key.rsplit_once('.').is_some_and(|(_, place)| place == id) {
            set_preference(transaction, &format!("{LINK_PREFIX}{key}"), None, now_ms)?;
        }
    }
    Ok(())
}

/// The id a task's places are kept under: its series' first occurrence.
pub fn series_of(connection: &Connection, task_id: &str) -> Result<String, CoreError> {
    let series: Option<Option<String>> = connection
        .query_row(
            "SELECT seriesTaskId FROM task_metadata WHERE taskId = ?1",
            [task_id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(series.flatten().unwrap_or_else(|| task_id.to_string()))
}

/// Ties a task, and its later turns if it repeats, to a place, or unties it.
pub fn set_task_place(
    transaction: &Transaction,
    task_id: &str,
    place_id: &str,
    on: bool,
    now_ms: i64,
) -> Result<(), CoreError> {
    let key = format!(
        "{LINK_PREFIX}{}.{place_id}",
        series_of(transaction, task_id)?
    );
    let there: bool = transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM preferences WHERE key = ?1)",
        [&key],
        |row| row.get(0),
    )?;
    if on || there {
        set_preference(transaction, &key, on.then_some("1"), now_ms)?;
    }
    Ok(())
}

/// The open tasks tied to places, each with its place ids, in list order.
pub fn open_tasks(
    connection: &Connection,
    places: &Places,
) -> Result<Vec<(TaskRow, HashSet<String>)>, CoreError> {
    if places.links.is_empty() {
        return Ok(Vec::new());
    }
    let series = json!(places.links.keys().collect::<Vec<_>>()).to_string();
    let mut statement = connection.prepare_cached(
        "SELECT tasks.*, COALESCE(m.seriesTaskId, tasks.id) AS placesSeries
         FROM tasks LEFT JOIN task_metadata m ON m.taskId = tasks.id
         WHERE tasks.status = 'open' AND tasks.archivedAt IS NULL
           AND COALESCE(m.seriesTaskId, tasks.id) IN (SELECT value FROM json_each(?1))
         ORDER BY tasks.listId, tasks.sortOrder, tasks.id",
    )?;
    let found = statement
        .query_map([series], |row| {
            Ok((
                TaskRow::from_row(row)?,
                row.get::<_, String>("placesSeries")?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(found
        .into_iter()
        .map(|(task, series)| (task, places.links.get(&series).cloned().unwrap_or_default()))
        .collect())
}

/// A coordinate pair in what was typed or pasted, and the words round it:
/// `Home 53.80, -1.55`, or a map link in place of the numbers (Google Maps,
/// Apple Maps, OpenStreetMap, `geo:`). A shortened link holds no
/// coordinates, so it reads as nothing.
pub fn read_spot(text: &str) -> Option<(String, Spot)> {
    const NUMBER: &str = r"(-?\d{1,3}(?:\.\d+)?)";
    static IN_LINK: LazyLock<Vec<Regex>> = LazyLock::new(|| {
        [
            // Google's own pin, before where its camera happened to be.
            format!("!3d{NUMBER}!4d{NUMBER}"),
            format!("[?&]mlat={NUMBER}&mlon={NUMBER}"),
            format!(
                "[?&](?:q|ll|sll|query|center|coordinate|destination)=(?:loc:)?{NUMBER},{NUMBER}"
            ),
            format!("^geo:{NUMBER},{NUMBER}"),
            format!("/@{NUMBER},{NUMBER}"),
            format!("#map=[0-9.]+/{NUMBER}/{NUMBER}"),
        ]
        .iter()
        .map(|pattern| Regex::new(pattern).expect("a pattern"))
        .collect()
    });
    // Typed by hand, both need decimals, so `12, 14 High St` is not one.
    static PAIR: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?:^|\s)(-?\d{1,2}\.\d+)\s*,\s*(-?\d{1,3}\.\d+)(?:\s|$)").expect("a pattern")
    });
    let spot = |latitude: &str, longitude: &str| {
        Spot::new(latitude.parse().ok()?, longitude.parse().ok()?)
    };
    let tidy = |before: &str, after: &str| {
        format!("{} {}", before.trim(), after.trim())
            .trim_matches(|c: char| c.is_whitespace() || matches!(c, '@' | ',' | ':'))
            .to_string()
    };
    let link = text
        .split_whitespace()
        .find(|word| word.contains("://") || word.starts_with("geo:"));
    if let Some(link) = link {
        let plain = link.replace("%2C", ",").replace("%2c", ",");
        let captures = IN_LINK
            .iter()
            .find_map(|pattern| pattern.captures(&plain))?;
        let (before, after) = text.split_once(link)?;
        return Some((tidy(before, after), spot(&captures[1], &captures[2])?));
    }
    let captures = PAIR.captures(text)?;
    let whole = captures.get(0)?;
    Some((
        tidy(&text[..whole.start()], &text[whole.end()..]),
        spot(&captures[1], &captures[2])?,
    ))
}

/// Called by the Mac as a Rust crate. Not exported through UniFFI: neither
/// phone shows places yet.
impl CoreWorkspace {
    pub fn places(&self) -> Result<Places, CoreError> {
        places(&self.lock())
    }

    pub fn open_tasks_at_places(
        &self,
        places: &Places,
    ) -> Result<Vec<(TaskRow, HashSet<String>)>, CoreError> {
        open_tasks(&self.lock(), places)
    }

    pub fn task_place_ids(
        &self,
        places: &Places,
        task_id: &str,
    ) -> Result<HashSet<String>, CoreError> {
        let series = series_of(&self.lock(), task_id)?;
        Ok(places.links.get(&series).cloned().unwrap_or_default())
    }

    /// Adds a place, tied to `task_id` when one is given.
    pub fn add_place(
        &self,
        name: &str,
        spot: Option<Spot>,
        task_id: Option<&str>,
        now_ms: i64,
    ) -> Result<Option<String>, CoreError> {
        self.unjournalled(|tx| {
            let id = add_place(tx, name, spot, now_ms)?;
            if let (Some(place), Some(task)) = (&id, task_id) {
                set_task_place(tx, task, place, true, now_ms)?;
            }
            Ok(id)
        })
    }

    pub fn delete_place(&self, id: &str, now_ms: i64) -> Result<(), CoreError> {
        self.unjournalled(|tx| delete_place(tx, id, now_ms))
    }

    pub fn set_task_place(
        &self,
        task_id: &str,
        place_id: &str,
        on: bool,
        now_ms: i64,
    ) -> Result<(), CoreError> {
        self.unjournalled(|tx| set_task_place(tx, task_id, place_id, on, now_ms))
    }
}

#[cfg(test)]
mod tests;
