//! Progress metric providers: read word and page counts from external writing
//! apps and linked files (Obsidian, local Markdown, Beat `.fountain`, Google
//! Docs, Apple Pages) without blocking the UI thread.
//!
//! Each provider implements [`MetricProvider`], keeping the door open for
//! future integrations (Scrivener, Ulysses, Readwise, custom probes) without
//! changing the core schema or polling pipeline. Readings are recorded via
//! `CoreWorkspace::record_daily_metric` with `auto_complete = false` by default
//! so ticking stays deliberate.

use super::App;
use super::plugins::Plugin;
use super::store::now_ms;
use crate::google;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use takt_core::daily_progress::MetricSource;

const LOCAL_POLL_MS: i64 = 30_000;
const REMOTE_POLL_MS: i64 = 180_000;

/// Built-in provider descriptors offered in the inspector and settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProviderInfo {
    pub id: &'static str,
    pub label: &'static str,
    pub default_unit: &'static str,
    pub remote: bool,
}

pub const PROVIDERS: &[ProviderInfo] = &[
    ProviderInfo {
        id: "obsidian_words",
        label: "Obsidian words",
        default_unit: "words",
        remote: false,
    },
    ProviderInfo {
        id: "markdown_words",
        label: "Markdown words",
        default_unit: "words",
        remote: false,
    },
    ProviderInfo {
        id: "beat_words",
        label: "Beat words (.fountain)",
        default_unit: "words",
        remote: false,
    },
    ProviderInfo {
        id: "beat_pages",
        label: "Beat pages (.fountain)",
        default_unit: "pages",
        remote: false,
    },
    ProviderInfo {
        id: "beat_runtime",
        label: "Beat play time (.fountain)",
        default_unit: "min",
        remote: false,
    },
    ProviderInfo {
        id: "google_doc_words",
        label: "Google Doc words",
        default_unit: "words",
        remote: true,
    },
    ProviderInfo {
        id: "google_doc_pages",
        label: "Google Doc pages",
        default_unit: "pages",
        remote: true,
    },
    ProviderInfo {
        id: "apple_pages_words",
        label: "Apple Pages words",
        default_unit: "words",
        remote: false,
    },
    ProviderInfo {
        id: "apple_pages_pages",
        label: "Apple Pages pages",
        default_unit: "pages",
        remote: false,
    },
    ProviderInfo {
        id: "manual",
        label: "Manual / External",
        default_unit: "pages",
        remote: false,
    },
];

pub fn provider_info(id: &str) -> Option<ProviderInfo> {
    PROVIDERS.iter().copied().find(|p| p.id == id)
}

/// One measurement sampled by a provider.
#[derive(Debug, Clone, PartialEq)]
pub struct MetricReading {
    pub value: f64,
    pub unit: &'static str,
    /// Content/mtime fingerprint so unchanged sources skip SQLite writes.
    pub fingerprint: String,
    pub detail: Option<String>,
}

/// Context passed into a provider on a background thread.
#[derive(Debug, Clone)]
pub struct ProviderContext {
    pub task_links: Vec<String>,
    pub obsidian_vaults: Vec<PathBuf>,
    pub google_client_id: Option<String>,
    pub google_drive_on: bool,
    pub obsidian_on: bool,
}

/// Extension point for reading live quantitative metrics from external apps.
pub trait MetricProvider: Send + Sync {
    fn id(&self) -> &'static str;
    fn sample(
        &self,
        source: &MetricSource,
        ctx: &ProviderContext,
        last_fingerprint: Option<&str>,
    ) -> Result<Option<MetricReading>, String>;
}

/// One completed background sample waiting for the main thread to write.
#[derive(Debug, Clone)]
struct PendingSample {
    daily_id: String,
    reading: MetricReading,
}

/// One job dispatched to the background sampling thread.
struct PollJob {
    daily_id: String,
    source: MetricSource,
    ctx: ProviderContext,
    last_fingerprint: Option<String>,
}

#[derive(Default)]
pub struct Metrics {
    fingerprints: HashMap<String, String>,
    last_local_poll_ms: i64,
    last_remote_poll_ms: i64,
    in_flight: Arc<AtomicBool>,
    pending: Arc<Mutex<Vec<PendingSample>>>,
    last_error: Arc<Mutex<Option<String>>>,
}

fn registry() -> Vec<Box<dyn MetricProvider>> {
    vec![
        Box::new(ObsidianWordsProvider),
        Box::new(MarkdownWordsProvider),
        Box::new(BeatProvider {
            mode: BeatMode::Words,
        }),
        Box::new(BeatProvider {
            mode: BeatMode::Pages,
        }),
        Box::new(BeatProvider {
            mode: BeatMode::Runtime,
        }),
        Box::new(GoogleDocsProvider { pages: false }),
        Box::new(GoogleDocsProvider { pages: true }),
        Box::new(ApplePagesProvider { pages: false }),
        Box::new(ApplePagesProvider { pages: true }),
    ]
}

fn sample_with_registry(
    providers: &[Box<dyn MetricProvider>],
    source: &MetricSource,
    ctx: &ProviderContext,
    last_fingerprint: Option<&str>,
) -> Result<Option<MetricReading>, String> {
    let Some(provider) = providers.iter().find(|p| p.id() == source.provider) else {
        return Ok(None);
    };
    provider.sample(source, ctx, last_fingerprint)
}

impl App {
    /// Settings rows under the Progress metrics plugin page.
    pub fn metrics_rows(&self) -> Vec<(&'static str, &'static str, &'static str, String)> {
        let count = self
            .store
            .core
            .all_dailies()
            .unwrap_or_default()
            .into_iter()
            .filter(|d| d.metric_source_json.is_some())
            .count();
        let summary = match count {
            0 => "No dailies linked to a metric yet".into(),
            1 => "1 daily linked".into(),
            n => format!("{n} dailies linked"),
        };
        let err = self.metrics.last_error.lock().ok().and_then(|e| e.clone());
        let status = match err {
            Some(why) => format!("{summary} · {why}"),
            None => summary,
        };
        vec![(
            "metrics-refresh",
            "Progress metrics",
            "Refresh metrics now",
            status,
        )]
    }

    pub fn change_metrics_setting(&mut self, id: &str) -> bool {
        if id != "metrics-refresh" {
            return false;
        }
        self.refresh_metrics_now();
        self.message = Some("Refreshing daily progress metrics…".into());
        true
    }

    /// Forces an immediate poll of both local and remote providers.
    pub fn refresh_metrics_now(&mut self) {
        self.metrics.fingerprints.clear();
        self.metrics.last_local_poll_ms = 0;
        self.metrics.last_remote_poll_ms = 0;
        self.poll_metrics(true);
    }

    /// Drains finished background samples into SQLite and kicks off a new
    /// throttled poll pass when due. Returns true when any metric changed.
    pub fn poll_metrics(&mut self, force: bool) -> bool {
        let mut changed = false;
        let samples: Vec<PendingSample> = self
            .metrics
            .pending
            .lock()
            .map(|mut q| std::mem::take(&mut *q))
            .unwrap_or_default();
        if !samples.is_empty() {
            let now = now_ms();
            let zone = self.store.zone.clone();
            for sample in samples {
                let daily_id = sample.daily_id.clone();
                let value = sample.reading.value;
                let fp = sample.reading.fingerprint.clone();
                let recorded = self.write(|store| {
                    store.core.record_daily_metric(
                        daily_id.clone(),
                        Some(value),
                        None,
                        None,
                        now,
                        zone.clone(),
                    )
                });
                if let Some(outcome) = recorded {
                    self.metrics.fingerprints.insert(daily_id, fp);
                    changed = true;
                    if outcome.auto_completed
                        && let Some((task_id, _)) = self
                            .today
                            .daily_by_task
                            .iter()
                            .find(|(_, d)| d.daily_id == sample.daily_id)
                            .map(|(tid, d)| (tid.clone(), d.daily_id.clone()))
                    {
                        self.start_celebration(&task_id);
                    }
                }
            }
            if changed {
                self.reload_today();
                self.reload_progress();
            }
        }

        if !self.plugin_on(Plugin::MetricSources) {
            return changed;
        }
        let now = now_ms();
        let due_local = force || now - self.metrics.last_local_poll_ms >= LOCAL_POLL_MS;
        let due_remote = force || now - self.metrics.last_remote_poll_ms >= REMOTE_POLL_MS;
        if !due_local && !due_remote {
            return changed;
        }
        if self.metrics.in_flight.swap(true, Ordering::AcqRel) {
            return changed;
        }

        let dailies = match self.store.core.all_dailies() {
            Ok(d) => d,
            Err(_) => {
                self.metrics.in_flight.store(false, Ordering::Release);
                return changed;
            }
        };
        let obsidian_vaults = self.obsidian_vaults();
        let obsidian_on = self.plugin_on(Plugin::Obsidian);
        let google_drive_on = self.plugin_on(Plugin::GoogleDrive);
        let google_client_id = {
            let id = self.google_client_id();
            (!id.trim().is_empty()).then_some(id)
        };

        let mut jobs = Vec::new();
        for daily in dailies {
            let Some(raw) = daily.metric_source_json.as_deref() else {
                continue;
            };
            let Some(source) = MetricSource::parse(raw) else {
                continue;
            };
            let Some(info) = provider_info(&source.provider) else {
                continue;
            };
            if info.id == "manual" {
                continue;
            }
            if info.remote && !due_remote {
                continue;
            }
            if !info.remote && !due_local {
                continue;
            }
            let task_links = self
                .store
                .core
                .metadata(daily.task_id.clone())
                .ok()
                .flatten()
                .map(|m| {
                    serde_json::from_str::<Vec<String>>(&m.external_links_json).unwrap_or_default()
                })
                .unwrap_or_default();
            let last_fingerprint = self.metrics.fingerprints.get(&daily.id).cloned();
            jobs.push(PollJob {
                daily_id: daily.id,
                source,
                ctx: ProviderContext {
                    task_links,
                    obsidian_vaults: obsidian_vaults.clone(),
                    google_client_id: google_client_id.clone(),
                    google_drive_on,
                    obsidian_on,
                },
                last_fingerprint,
            });
        }

        if due_local {
            self.metrics.last_local_poll_ms = now;
        }
        if due_remote {
            self.metrics.last_remote_poll_ms = now;
        }
        if jobs.is_empty() {
            self.metrics.in_flight.store(false, Ordering::Release);
            return changed;
        }

        let pending = Arc::clone(&self.metrics.pending);
        let in_flight = Arc::clone(&self.metrics.in_flight);
        let last_error = Arc::clone(&self.metrics.last_error);
        std::thread::spawn(move || {
            let providers = registry();
            let mut results = Vec::new();
            let mut first_error = None;
            for job in jobs {
                match sample_with_registry(
                    &providers,
                    &job.source,
                    &job.ctx,
                    job.last_fingerprint.as_deref(),
                ) {
                    Ok(Some(reading)) => results.push(PendingSample {
                        daily_id: job.daily_id,
                        reading,
                    }),
                    Ok(None) => {}
                    Err(err) => {
                        if first_error.is_none() {
                            first_error = Some(err);
                        }
                    }
                }
            }
            if let Ok(mut err) = last_error.lock() {
                *err = first_error;
            }
            if !results.is_empty()
                && let Ok(mut q) = pending.lock()
            {
                q.extend(results);
            }
            in_flight.store(false, Ordering::Release);
        });

        changed
    }
}

// ---------------------------------------------------------------------------
// Providers
// ---------------------------------------------------------------------------

struct ObsidianWordsProvider;

impl MetricProvider for ObsidianWordsProvider {
    fn id(&self) -> &'static str {
        "obsidian_words"
    }

    fn sample(
        &self,
        source: &MetricSource,
        ctx: &ProviderContext,
        last_fingerprint: Option<&str>,
    ) -> Result<Option<MetricReading>, String> {
        if !ctx.obsidian_on {
            return Ok(None);
        }
        let url = source.target.as_deref().or_else(|| {
            ctx.task_links
                .iter()
                .find(|u| u.to_ascii_lowercase().starts_with("obsidian://"))
                .map(String::as_str)
        });
        let Some(url) = url else {
            return Ok(None);
        };
        let Some(path) = resolve_obsidian_path(url, &ctx.obsidian_vaults) else {
            return Ok(None);
        };
        sample_markdown_path(&path, last_fingerprint)
    }
}

struct MarkdownWordsProvider;

impl MetricProvider for MarkdownWordsProvider {
    fn id(&self) -> &'static str {
        "markdown_words"
    }

    fn sample(
        &self,
        source: &MetricSource,
        ctx: &ProviderContext,
        last_fingerprint: Option<&str>,
    ) -> Result<Option<MetricReading>, String> {
        let path = resolve_local_path(source.target.as_deref(), &ctx.task_links, &["md", "txt"]);
        let Some(path) = path else {
            return Ok(None);
        };
        sample_markdown_path(&path, last_fingerprint)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BeatMode {
    Words,
    Pages,
    Runtime,
}

struct BeatProvider {
    mode: BeatMode,
}

impl MetricProvider for BeatProvider {
    fn id(&self) -> &'static str {
        match self.mode {
            BeatMode::Words => "beat_words",
            BeatMode::Pages => "beat_pages",
            BeatMode::Runtime => "beat_runtime",
        }
    }

    fn sample(
        &self,
        source: &MetricSource,
        ctx: &ProviderContext,
        last_fingerprint: Option<&str>,
    ) -> Result<Option<MetricReading>, String> {
        let path = resolve_local_path(source.target.as_deref(), &ctx.task_links, &["fountain"]);
        let Some(path) = path else {
            return Ok(None);
        };
        let files = collect_files(&path, &["fountain"]);
        if files.is_empty() {
            return Ok(None);
        }
        let fp = files_fingerprint(&files);
        if last_fingerprint == Some(fp.as_str()) {
            return Ok(None);
        }
        let mut total_words: usize = 0;
        let mut total_pages: f64 = 0.0;
        let mut total_runtime: f64 = 0.0;
        for file in &files {
            if let Ok(text) = std::fs::read_to_string(file) {
                let stats = parse_fountain_metrics(&text);
                total_words += stats.words;
                total_pages += stats.pages;
                total_runtime += stats.runtime_minutes;
            }
        }
        let (value, unit) = match self.mode {
            BeatMode::Words => (total_words as f64, "words"),
            BeatMode::Pages => ((total_pages * 10.0).round() / 10.0, "pages"),
            BeatMode::Runtime => ((total_runtime * 10.0).round() / 10.0, "min"),
        };
        Ok(Some(MetricReading {
            value,
            unit,
            fingerprint: fp,
            detail: Some(format!("{} fountain file(s)", files.len())),
        }))
    }
}

struct GoogleDocsProvider {
    pages: bool,
}

impl MetricProvider for GoogleDocsProvider {
    fn id(&self) -> &'static str {
        if self.pages {
            "google_doc_pages"
        } else {
            "google_doc_words"
        }
    }

    fn sample(
        &self,
        source: &MetricSource,
        ctx: &ProviderContext,
        last_fingerprint: Option<&str>,
    ) -> Result<Option<MetricReading>, String> {
        if !ctx.google_drive_on {
            return Ok(None);
        }
        let Some(client_id) = ctx.google_client_id.as_deref() else {
            return Ok(None);
        };
        let doc_id = source
            .target
            .as_deref()
            .and_then(extract_google_doc_id)
            .or_else(|| {
                ctx.task_links
                    .iter()
                    .find_map(|link| extract_google_doc_id(link))
            });
        let Some(doc_id) = doc_id else {
            return Ok(None);
        };
        let token = google::drive_access_token(client_id).map_err(|e| e.message())?;
        let meta_url = format!(
            "https://www.googleapis.com/drive/v3/files/{doc_id}?fields={}&supportsAllDrives=true",
            crate::sync::http::escape("modifiedTime,mimeType,name"),
        );
        let reply = google::send("GET", &meta_url, &token, None).map_err(|e| e.message())?;
        if !reply.ok() {
            return Err(google::failure("Google Drive", &reply).message());
        }
        let meta: serde_json::Value = serde_json::from_str(&reply.body).unwrap_or_default();
        let modified = meta["modifiedTime"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if !modified.is_empty() && last_fingerprint == Some(modified.as_str()) {
            return Ok(None);
        }

        let mime = if self.pages {
            "application/pdf"
        } else {
            "text/plain"
        };
        let export_url = format!(
            "https://www.googleapis.com/drive/v3/files/{doc_id}/export?mimeType={}",
            crate::sync::http::escape(mime),
        );
        let bearer = format!("Bearer {token}");
        let (status, bytes, _) = crate::sync::http::get_bytes(
            &export_url,
            &[("Authorization", &bearer)],
            std::time::Duration::from_secs(30),
        )?;
        if !(200..300).contains(&status) {
            return Err(format!("Google Docs export failed ({status})."));
        }
        let value = if self.pages {
            count_pdf_pages(&bytes)
                .ok_or_else(|| "Could not count Google Doc pages.".to_string())? as f64
        } else {
            let text = String::from_utf8_lossy(&bytes);
            count_plain_words(&text) as f64
        };
        Ok(Some(MetricReading {
            value,
            unit: if self.pages { "pages" } else { "words" },
            fingerprint: modified,
            detail: meta["name"].as_str().map(str::to_string),
        }))
    }
}

struct ApplePagesProvider {
    pages: bool,
}

impl MetricProvider for ApplePagesProvider {
    fn id(&self) -> &'static str {
        if self.pages {
            "apple_pages_pages"
        } else {
            "apple_pages_words"
        }
    }

    fn sample(
        &self,
        source: &MetricSource,
        ctx: &ProviderContext,
        last_fingerprint: Option<&str>,
    ) -> Result<Option<MetricReading>, String> {
        let path = resolve_local_path(source.target.as_deref(), &ctx.task_links, &["pages"]);
        let Some(path) = path else {
            return Ok(None);
        };
        if !path.exists() {
            return Ok(None);
        }

        // If Pages is already running, try a live read without launching it.
        if is_pages_running()
            && let Some((live_words, live_pages)) = read_open_pages_document(&path)
        {
            let value = if self.pages {
                live_pages as f64
            } else {
                live_words as f64
            };
            let fp = format!("live:{live_words}:{live_pages}");
            if last_fingerprint == Some(fp.as_str()) {
                return Ok(None);
            }
            return Ok(Some(MetricReading {
                value,
                unit: if self.pages { "pages" } else { "words" },
                fingerprint: fp,
                detail: Some("Live from Pages".into()),
            }));
        }

        let fp = single_path_fingerprint(&path);
        if last_fingerprint == Some(fp.as_str()) {
            return Ok(None);
        }
        let value = if self.pages {
            read_pages_bundle_page_count(&path)
                .ok_or_else(|| "Could not read page count from .pages file.".to_string())?
                as f64
        } else {
            read_pages_bundle_word_count(&path)
                .ok_or_else(|| "Could not read word count from closed .pages file.".to_string())?
                as f64
        };
        Ok(Some(MetricReading {
            value,
            unit: if self.pages { "pages" } else { "words" },
            fingerprint: fp,
            detail: Some("Saved .pages preview".into()),
        }))
    }
}

// ---------------------------------------------------------------------------
// Parsing & filesystem helpers
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FountainStats {
    pub words: usize,
    pub pages: f64,
    /// Stage/musical play-time estimate in minutes: distinguishes spoken
    /// dialogue (~145 wpm + speaker-turn pauses), sung `~` lyrics (~75 wpm /
    /// 2.6s per line + stanza breaks + song intro/outro vamps), action beats,
    /// and deduplicated scene transitions, skipping pre-Act front matter (`===`).
    pub runtime_minutes: f64,
}

/// Parses a Beat / Fountain screenplay or stage musical, stripping Beat's
/// embedded JSON footer, boneyard comments (`/* ... */`), inline notes
/// (`[[...]]`), title-page headers, section headers (`#`), and synopses (`=`),
/// returning script word count, standard screenplay page count (~55 lines/page),
/// and a stage/musical runtime estimate in minutes.
pub fn parse_fountain_metrics(raw: &str) -> FountainStats {
    let cleaned = strip_fountain_comments_and_notes(raw);
    let body = strip_fountain_title_page(&cleaned);
    // Stage musicals often put Cast / Musical Numbers lists before the first
    // `===` page break; skip that front matter for runtime estimation.
    let play_body = skip_front_matter_before_act(body);

    let mut words: usize = 0;
    let mut lines: usize = 0;
    let mut in_dialogue = false;

    for raw_line in body.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            if in_dialogue {
                lines += 1;
                in_dialogue = false;
            }
            continue;
        }
        // Section headers, synopses, and explicit page breaks do not print.
        if trimmed.starts_with('#') || trimmed.starts_with('=') {
            continue;
        }

        // Strip Fountain formatting markers before counting words.
        let clean_line = strip_fountain_emphasis(trimmed);
        let line_words = count_plain_words(&clean_line);
        words += line_words;

        if is_scene_heading(trimmed) || is_transition(trimmed) {
            in_dialogue = false;
            lines += 1 + wrapped_lines(clean_line.len(), 60);
        } else if in_dialogue {
            let width = if trimmed.starts_with('(') && trimmed.ends_with(')') {
                25
            } else {
                35
            };
            lines += wrapped_lines(clean_line.len(), width);
        } else if is_character_cue(trimmed) {
            in_dialogue = true;
            lines += 2; // blank line before cue + character line
        } else {
            lines += 1 + wrapped_lines(clean_line.len(), 60);
        }
    }

    let pages = ((lines as f64 / 55.0) * 10.0).round() / 10.0;
    let runtime_minutes = estimate_stage_musical_runtime(play_body);
    FountainStats {
        words,
        pages,
        runtime_minutes,
    }
}

fn skip_front_matter_before_act(body: &str) -> &str {
    // Only treat the first `===` as front-matter separator when it sits near
    // the top (e.g. cast list / song list before Act One).
    for (idx, line) in body.lines().enumerate().take(120) {
        if line.trim() == "===" {
            let mut offset = 0usize;
            for (i, seg) in body.split_inclusive('\n').enumerate() {
                offset += seg.len();
                if i == idx {
                    return &body[offset..];
                }
            }
        }
    }
    body
}

fn estimate_stage_musical_runtime(body: &str) -> f64 {
    let mut spoken_words = 0usize;
    let mut speaker_turns = 0usize;
    let mut lyric_words = 0usize;
    let mut lyric_lines = 0usize;
    let mut stanza_breaks = 0usize;
    let mut distinct_songs = 0usize;
    let mut action_words = 0usize;
    let mut action_beats = 0usize;
    let mut parenthetical_beats = 0usize;
    let mut scene_changes = 0usize;

    let mut in_dialogue = false;
    let mut in_song = false;
    let mut non_lyric_since_song = 0usize;
    let mut just_counted_scene = false;

    for raw_line in body.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            in_dialogue = false;
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        let is_centered = trimmed.starts_with('>') && trimmed.ends_with('<');
        let is_section = trimmed.starts_with('#');
        if is_section || trimmed.starts_with('=') || is_centered {
            in_dialogue = false;
            let looks_like_scene = lower.starts_with("## scene")
                || (is_centered && lower.contains("scene"))
                || is_scene_heading(trimmed);
            if looks_like_scene {
                if !just_counted_scene {
                    scene_changes += 1;
                    just_counted_scene = true;
                }
                in_song = false;
            } else if trimmed.starts_with("###") {
                // Song subheading resets song state so the next lyric block
                // counts as a new musical number.
                in_song = false;
                non_lyric_since_song = 10;
            }
            continue;
        }
        just_counted_scene = false;

        if let Some(rest) = trimmed.strip_prefix('~') {
            if !in_song {
                distinct_songs += 1;
                in_song = true;
            }
            non_lyric_since_song = 0;
            let clean = strip_fountain_emphasis(rest.trim());
            if clean.is_empty() {
                stanza_breaks += 1;
            } else {
                lyric_lines += 1;
                lyric_words += count_plain_words(&clean);
            }
            continue;
        }

        if is_scene_heading(trimmed) {
            in_dialogue = false;
            in_song = false;
            scene_changes += 1;
            just_counted_scene = true;
            continue;
        }

        if is_transition(trimmed) {
            in_dialogue = false;
            continue;
        }

        if in_dialogue {
            if trimmed.starts_with('(') && trimmed.ends_with(')') {
                parenthetical_beats += 1;
            } else {
                let clean = strip_fountain_emphasis(trimmed);
                spoken_words += count_plain_words(&clean);
                non_lyric_since_song += 1;
                if non_lyric_since_song >= 4 {
                    in_song = false;
                }
            }
        } else if is_character_cue(trimmed) {
            in_dialogue = true;
            speaker_turns += 1;
        } else {
            let clean = strip_fountain_emphasis(trimmed);
            action_beats += 1;
            action_words += count_plain_words(&clean);
            non_lyric_since_song += 1;
            if non_lyric_since_song >= 4 {
                in_song = false;
            }
        }
    }

    let spoken_sec = (spoken_words as f64 / 145.0) * 60.0 + (speaker_turns as f64) * 0.4;
    let sung_sec = ((lyric_words as f64 / 75.0) * 60.0).max((lyric_lines as f64) * 2.6)
        + (stanza_breaks as f64) * 1.5
        + (distinct_songs as f64) * 18.0;
    let action_sec = (action_beats as f64) * 1.8
        + (action_words as f64) * 0.15
        + (parenthetical_beats as f64) * 0.6;
    let scene_sec = (scene_changes as f64) * 5.0;

    let minutes = (spoken_sec + sung_sec + action_sec + scene_sec) / 60.0;
    (minutes * 10.0).round() / 10.0
}

fn strip_fountain_comments_and_notes(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        // Strip /* ... */ (boneyard & Beat JSON footer).
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            continue;
        }
        // Strip [[ ... ]] inline notes.
        if i + 1 < bytes.len() && bytes[i] == b'[' && bytes[i + 1] == b'[' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b']' && bytes[i + 1] == b']') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            continue;
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn strip_fountain_title_page(input: &str) -> &str {
    let mut saw_key = false;
    let mut offset = 0usize;
    for segment in input.split_inclusive('\n') {
        let trimmed = segment.trim();
        if trimmed.is_empty() {
            if saw_key {
                return &input[offset + segment.len()..];
            }
            return input;
        }
        let is_key = trimmed.split_once(':').is_some_and(|(k, _)| {
            !k.is_empty() && k.chars().all(|c| c.is_ascii_alphabetic() || c == ' ')
        });
        let is_continuation = segment.starts_with("   ") || segment.starts_with('\t');
        if is_key || (saw_key && is_continuation) {
            saw_key = true;
            offset += segment.len();
        } else {
            return input;
        }
    }
    if saw_key { "" } else { input }
}

fn strip_fountain_emphasis(line: &str) -> String {
    let trimmed = line
        .trim_start_matches(['.', '@', '!', '>'])
        .trim_end_matches('^');
    trimmed
        .chars()
        .filter(|c| !matches!(c, '*' | '_' | '~'))
        .collect()
}

fn is_scene_heading(line: &str) -> bool {
    if line.starts_with('.') && !line.starts_with("..") {
        return true;
    }
    let upper = line.to_ascii_uppercase();
    ["INT.", "EXT.", "EST.", "INT./EXT.", "INT/EXT.", "I/E."]
        .iter()
        .any(|prefix| upper.starts_with(prefix))
}

fn is_transition(line: &str) -> bool {
    (line.starts_with('>') && !line.ends_with('<'))
        || (line.ends_with("TO:") && line == line.to_uppercase())
}

fn is_character_cue(line: &str) -> bool {
    if line.starts_with('@') {
        return true;
    }
    let trimmed = line.trim_end_matches('^').trim();
    if trimmed.is_empty() || trimmed.len() > 45 {
        return false;
    }
    let has_alpha = trimmed.chars().any(|c| c.is_alphabetic());
    has_alpha
        && trimmed
            .chars()
            .all(|c| !c.is_alphabetic() || c.is_uppercase())
}

fn wrapped_lines(chars: usize, width: usize) -> usize {
    chars.max(1).div_ceil(width.max(1))
}

/// Strips optional YAML frontmatter (`--- ... ---`) and counts words.
pub fn count_markdown_words(text: &str) -> usize {
    let body = strip_yaml_frontmatter(text);
    count_plain_words(body)
}

fn strip_yaml_frontmatter(text: &str) -> &str {
    let Some(rest) = text
        .strip_prefix("---\n")
        .or_else(|| text.strip_prefix("---\r\n"))
    else {
        return text;
    };
    let mut offset = 0usize;
    for line in rest.split_inclusive('\n') {
        let trimmed = line.trim();
        offset += line.len();
        if trimmed == "---" || trimmed == "..." {
            return &rest[offset..];
        }
    }
    text
}

pub fn count_plain_words(text: &str) -> usize {
    text.split_whitespace()
        .filter(|token| token.chars().any(|c| c.is_alphanumeric()))
        .count()
}

/// Pure-Rust PDF page counter: inspects `/Type /Page` (not `/Pages`) objects
/// and falls back to `/Count N` in the root `/Pages` dictionary.
pub fn count_pdf_pages(bytes: &[u8]) -> Option<usize> {
    let text = String::from_utf8_lossy(bytes);
    let mut direct_pages = 0usize;
    let mut pos = 0usize;
    while let Some(found) = text[pos..].find("/Type") {
        let start = pos + found + "/Type".len();
        let after = text[start..].trim_start();
        if let Some(rest) = after.strip_prefix("/Page") {
            let next = rest.chars().next();
            if !matches!(next, Some(c) if c.is_ascii_alphanumeric()) {
                direct_pages += 1;
            }
        }
        pos = start;
    }
    if direct_pages > 0 {
        return Some(direct_pages);
    }
    // Fallback for compressed object streams: look for largest `/Count N`.
    let mut best: Option<usize> = None;
    let mut idx = 0usize;
    while let Some(found) = text[idx..].find("/Count") {
        let start = idx + found + "/Count".len();
        let digits: String = text[start..]
            .trim_start()
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect();
        if let Ok(n) = digits.parse::<usize>()
            && n > 0
        {
            best = Some(best.map_or(n, |prev| prev.max(n)));
        }
        idx = start;
    }
    best
}

pub fn extract_google_doc_id(url: &str) -> Option<String> {
    let trimmed = url.trim();
    if let Some(idx) = trimmed.find("/document/d/") {
        let rest = &trimmed[idx + "/document/d/".len()..];
        let id: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        if !id.is_empty() {
            return Some(id);
        }
    }
    if let Some(idx) = trimmed.find("/file/d/") {
        let rest = &trimmed[idx + "/file/d/".len()..];
        let id: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        if !id.is_empty() {
            return Some(id);
        }
    }
    if let Some(idx) = trimmed.find("id=") {
        let rest = &trimmed[idx + 3..];
        let id: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        if !id.is_empty() {
            return Some(id);
        }
    }
    None
}

fn resolve_obsidian_path(url: &str, vaults: &[PathBuf]) -> Option<PathBuf> {
    if let Some((vault_name, file, explicit)) = super::notes_editor::parse_obsidian(url) {
        if let Some(path) = explicit {
            return Some(path);
        }
        let vault_root = vaults.iter().find(|v| {
            v.file_name()
                .map(|n| n.to_string_lossy().eq_ignore_ascii_case(&vault_name))
                .unwrap_or(false)
        })?;
        let candidate = vault_root.join(&file);
        if candidate.exists() {
            return Some(candidate);
        }
        let with_md = vault_root.join(format!("{file}.md"));
        if with_md.exists() {
            return Some(with_md);
        }
    }
    // Folder search URI: obsidian://search?vault=Name&query=path%3A%22Folder%22
    let lower = url.to_ascii_lowercase();
    if lower.starts_with("obsidian://search?") {
        let query_str = &url["obsidian://search?".len()..];
        let mut vault = None;
        let mut folder = None;
        for pair in query_str.split('&') {
            let Some((k, v)) = pair.split_once('=') else {
                continue;
            };
            let decoded = percent_decode(v);
            if k.eq_ignore_ascii_case("vault") {
                vault = Some(decoded);
            } else if k.eq_ignore_ascii_case("query")
                && let Some(p) = decoded.strip_prefix("path:")
            {
                folder = Some(p.trim_matches('"').to_string());
            }
        }
        if let (Some(vault_name), Some(folder_rel)) = (vault, folder) {
            let vault_root = vaults.iter().find(|v| {
                v.file_name()
                    .map(|n| n.to_string_lossy().eq_ignore_ascii_case(&vault_name))
                    .unwrap_or(false)
            })?;
            let path = vault_root.join(folder_rel.trim_matches('/'));
            if path.exists() {
                return Some(path);
            }
        }
    }
    None
}

fn resolve_local_path(
    explicit: Option<&str>,
    links: &[String],
    extensions: &[&str],
) -> Option<PathBuf> {
    if let Some(target) = explicit.map(str::trim).filter(|s| !s.is_empty()) {
        return Some(file_url_to_path(target));
    }
    for link in links {
        let path = file_url_to_path(link);
        if path.is_dir() && path.extension().is_none() {
            return Some(path);
        }
        if let Some(ext) = path.extension().and_then(|e| e.to_str())
            && extensions.iter().any(|want| ext.eq_ignore_ascii_case(want))
        {
            return Some(path);
        }
    }
    // Fall back to first `file://` link if present.
    links
        .iter()
        .find(|l| l.to_ascii_lowercase().starts_with("file://"))
        .map(|l| file_url_to_path(l))
}

fn file_url_to_path(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed
        .strip_prefix("file://localhost")
        .or_else(|| trimmed.strip_prefix("file://"))
    {
        PathBuf::from(percent_decode(rest))
    } else if let Some(home_rel) = trimmed.strip_prefix("~/") {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default();
        home.join(home_rel)
    } else {
        PathBuf::from(trimmed)
    }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
            if let Ok(byte) = u8::from_str_radix(hex, 16) {
                out.push(byte);
                i += 3;
                continue;
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn sample_markdown_path(
    path: &Path,
    last_fingerprint: Option<&str>,
) -> Result<Option<MetricReading>, String> {
    let files = collect_files(path, &["md", "txt"]);
    if files.is_empty() {
        return Ok(None);
    }
    let fp = files_fingerprint(&files);
    if last_fingerprint == Some(fp.as_str()) {
        return Ok(None);
    }
    let mut words = 0usize;
    for file in &files {
        if let Ok(text) = std::fs::read_to_string(file) {
            words += count_markdown_words(&text);
        }
    }
    Ok(Some(MetricReading {
        value: words as f64,
        unit: "words",
        fingerprint: fp,
        detail: Some(format!("{} file(s)", files.len())),
    }))
}

fn collect_files(root: &Path, extensions: &[&str]) -> Vec<PathBuf> {
    if root.is_file() {
        return vec![root.to_path_buf()];
    }
    if !root.is_dir() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(read) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in read.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let path = entry.path();
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                stack.push(path);
            } else if let Some(ext) = path.extension().and_then(|e| e.to_str())
                && extensions.iter().any(|want| ext.eq_ignore_ascii_case(want))
            {
                out.push(path);
            }
        }
    }
    out.sort();
    out
}

fn single_path_fingerprint(path: &Path) -> String {
    let Ok(meta) = std::fs::metadata(path) else {
        return String::new();
    };
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{}:{}:{}", path.display(), mtime, meta.len())
}

fn files_fingerprint(files: &[PathBuf]) -> String {
    let mut acc = String::new();
    for file in files {
        if let Ok(meta) = std::fs::metadata(file) {
            let mtime = meta
                .modified()
                .unwrap_or(SystemTime::UNIX_EPOCH)
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            acc.push_str(&format!("{}:{}:{};", file.display(), mtime, meta.len()));
        }
    }
    acc
}

fn is_pages_running() -> bool {
    Command::new("/usr/bin/pgrep")
        .args(["-x", "Pages"])
        .output()
        .is_ok_and(|out| out.status.success())
}

fn read_open_pages_document(path: &Path) -> Option<(usize, usize)> {
    let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let target = canonical.to_string_lossy().replace('"', "\\\"");
    let script = format!(
        r#"tell application "Pages"
            repeat with d in documents
                try
                    set p to POSIX path of (file of d as alias)
                    if p is "{target}" then
                        set wc to count of words of body text of d
                        set pc to count of pages of d
                        return (wc as text) & "," & (pc as text)
                    end if
                end try
            end repeat
        end tell"#
    );
    let out = Command::new("/usr/bin/osascript")
        .args(["-e", &script])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let (w, p) = text.trim().split_once(',')?;
    Some((w.trim().parse().ok()?, p.trim().parse().ok()?))
}

fn read_pages_preview_pdf(path: &Path) -> Option<Vec<u8>> {
    if path.is_dir() {
        let preview = path.join("QuickLook/Preview.pdf");
        return std::fs::read(preview).ok();
    }
    let out = Command::new("/usr/bin/unzip")
        .args(["-p", &path.to_string_lossy(), "QuickLook/Preview.pdf"])
        .output()
        .ok()?;
    (out.status.success() && !out.stdout.is_empty()).then_some(out.stdout)
}

fn read_pages_bundle_page_count(path: &Path) -> Option<usize> {
    if let Some(pdf) = read_pages_preview_pdf(path)
        && let Some(pages) = count_pdf_pages(&pdf)
    {
        return Some(pages);
    }
    let out = Command::new("/usr/bin/mdls")
        .args([
            "-raw",
            "-name",
            "kMDItemNumberOfPages",
            &path.to_string_lossy(),
        ])
        .output()
        .ok()?;
    let raw = String::from_utf8_lossy(&out.stdout);
    raw.trim().parse::<usize>().ok().filter(|n| *n > 0)
}

fn read_pages_bundle_word_count(path: &Path) -> Option<usize> {
    // Use Spotlight text content index when available (never launches Pages).
    let out = Command::new("/usr/bin/mdls")
        .args([
            "-raw",
            "-name",
            "kMDItemTextContent",
            &path.to_string_lossy(),
        ])
        .output()
        .ok()?;
    if out.status.success() {
        let raw = String::from_utf8_lossy(&out.stdout);
        let trimmed = raw.trim();
        if !trimmed.is_empty() && trimmed != "(null)" {
            return Some(count_plain_words(trimmed));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_word_count_strips_yaml_frontmatter() {
        let doc = "---\ntitle: USTM Draft\ntags: [writing, novel]\n---\n\nThe rain fell softly over London.\n";
        assert_eq!(count_markdown_words(doc), 6);
        assert_eq!(count_markdown_words("No frontmatter here."), 3);
    }

    #[test]
    fn fountain_parser_strips_beat_footer_boneyard_notes_and_counts_pages() {
        let script = r#"Title: USTM
Credit: Written by
Author: Adam

# Act I
= Opening sequence

INT. STUDIO - NIGHT

Rain taps against the glass. [[check tempo later]]

/*
OLD DRAFT SCENE
Should not count as words at all.
*/

ADAM
(quietly)
This five minutes actually counts.

CUT TO:

/* If you're seeing this, you can remove the following stuff - BEAT
{"Caret Position": 142, "Window Width": 900, "Page Size": 0}
*/
"#;
        let stats = parse_fountain_metrics(script);
        // Words: INT. STUDIO NIGHT (3) + Rain taps against the glass. (5) + ADAM (1)
        // + (quietly) (1) + This five minutes actually counts. (5) + CUT TO: (2) = 17
        assert_eq!(stats.words, 17);
        assert!(
            stats.pages > 0.1 && stats.pages < 1.0,
            "pages={}",
            stats.pages
        );
        assert!(stats.runtime_minutes > 0.0);
    }

    #[test]
    fn musical_runtime_skips_front_matter_and_weights_sung_lyrics_slower() {
        let musical = r#"Title: TEST MUSICAL

CAST
Hero - Lead
Sidekick - Friend

===

# ACT ONE

## Scene 1 – Stage Door

>SCENE 1<

HARLEY
Hello, you here for Stage Crew?

### 1. Opening Number

HARLEY
~are you ready
~for the time of your life
~
~to do the arts a favour
~for a week of unpaid labour
"#;
        let stats = parse_fountain_metrics(musical);
        assert!(
            stats.runtime_minutes >= 0.5 && stats.runtime_minutes <= 1.2,
            "runtime={}",
            stats.runtime_minutes
        );
    }

    #[test]
    fn pdf_page_counter_handles_page_objects_and_count_fallback() {
        let pdf = b"%PDF-1.4\n1 0 obj << /Type /Pages /Count 3 >> endobj\n2 0 obj << /Type /Page >> endobj\n3 0 obj << /Type /Page >> endobj\n4 0 obj << /Type /Page >> endobj";
        assert_eq!(count_pdf_pages(pdf), Some(3));

        let compressed = b"%PDF-1.7\n<< /Type /Pages /Count 12 /Kids [] >>";
        assert_eq!(count_pdf_pages(compressed), Some(12));
    }

    #[test]
    fn google_doc_id_extracts_from_standard_urls() {
        assert_eq!(
            extract_google_doc_id(
                "https://docs.google.com/document/d/1AbC_dEf-99/edit?usp=sharing"
            ),
            Some("1AbC_dEf-99".into())
        );
        assert_eq!(
            extract_google_doc_id("https://drive.google.com/open?id=xyz123"),
            Some("xyz123".into())
        );
    }

    #[test]
    fn markdown_provider_samples_folder_and_skips_unchanged_fingerprint() {
        let dir = std::env::temp_dir().join(format!("takt-metrics-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("ch1.md"),
            "---\nstatus: draft\n---\nOne two three.",
        )
        .unwrap();
        std::fs::write(dir.join("ch2.md"), "Four five.").unwrap();
        let source = MetricSource {
            provider: "markdown_words".into(),
            target: Some(dir.to_string_lossy().into_owned()),
            auto_complete: false,
            options: None,
        };
        let ctx = ProviderContext {
            task_links: Vec::new(),
            obsidian_vaults: Vec::new(),
            google_client_id: None,
            google_drive_on: false,
            obsidian_on: true,
        };
        let provider = MarkdownWordsProvider;
        let first = provider.sample(&source, &ctx, None).unwrap().unwrap();
        assert_eq!(first.value, 5.0);
        // Same fingerprint -> None (no redundant write).
        assert!(
            provider
                .sample(&source, &ctx, Some(&first.fingerprint))
                .unwrap()
                .is_none()
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
