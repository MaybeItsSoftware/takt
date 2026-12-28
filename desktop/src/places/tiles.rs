//! Map tiles, fetched as they come into view and kept on disk.
//!
//! OpenStreetMap's tile servers are run on donations, and their usage policy
//! (https://operations.osmfoundation.org/policies/tiles/) is what shapes
//! this: requests name the app, tiles are kept for as long as the server
//! says and then asked for conditionally, only tiles on screen are ever
//! fetched, and a refusal stops the asking for a while. The address can be
//! changed without an update (`Prefs::map_tiles`).

use super::geo::TileId;
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const OPENSTREETMAP: &str = "https://tile.openstreetmap.org/{z}/{x}/{y}.png";
const USER_AGENT: &str = concat!(
    "Takt/",
    env!("CARGO_PKG_VERSION"),
    " (+https://takt.maybeitssoftware.co.uk)"
);
/// How long a tile is kept when the server doesn't say, the least the
/// policy allows.
const DEFAULT_AGE: Duration = Duration::from_secs(7 * 24 * 3600);
/// Tiles not asked about again in this long leave the disk.
const KEPT: Duration = Duration::from_secs(60 * 24 * 3600);
const WORKERS: usize = 2;
const RETRY: Duration = Duration::from_secs(60);
/// After the server refuses or asks for less.
const REFUSED: Duration = Duration::from_secs(15 * 60);

/// Whether an address can stand in for OpenStreetMap's.
pub fn is_template(address: &str) -> bool {
    address.starts_with("https://")
        && ["{z}", "{x}", "{y}"]
            .iter()
            .all(|part| address.contains(part))
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Kept {
    etag: Option<String>,
    modified: Option<String>,
    fresh_until: u64,
}

#[derive(Default)]
struct State {
    /// What is on disk, and when it goes stale (seconds since 1970).
    held: HashMap<TileId, u64>,
    looked: HashSet<TileId>,
    /// On screen and not yet fetched, the first wanted last.
    wanted: Vec<TileId>,
    fetching: HashSet<TileId>,
    failed: HashMap<TileId, Instant>,
    refused_at: Option<Instant>,
    workers: usize,
    swept: bool,
}

struct Shared {
    folder: PathBuf,
    template: String,
    agent: ureq::Agent,
    state: Mutex<State>,
    /// Called from a worker when a tile has come.
    arrived: Box<dyn Fn() + Send + Sync>,
}

#[derive(Clone)]
pub struct Tiles(Arc<Shared>);

enum Fetched {
    New { fresh_until: u64 },
    Refused,
    Failed,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

impl Tiles {
    pub fn new(cache: &Path, template: &str, arrived: impl Fn() + Send + Sync + 'static) -> Tiles {
        use std::hash::{Hash, Hasher};
        // Another server's tiles are another map.
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        template.hash(&mut hasher);
        Tiles(Arc::new(Shared {
            folder: cache.join(format!("tiles/{:016x}", hasher.finish())),
            template: template.to_string(),
            agent: ureq::AgentBuilder::new()
                .timeout(Duration::from_secs(20))
                .user_agent(USER_AGENT)
                .build(),
            state: Mutex::default(),
            arrived: Box::new(arrived),
        }))
    }

    /// The files of the tiles on screen, where they have come. Those that
    /// haven't, or have gone stale, are fetched; any still waiting from
    /// where the map was before are forgotten.
    pub fn show(&self, visible: &[TileId]) -> Vec<Option<PathBuf>> {
        let mut state = self.0.state();
        let now = now();
        let paused = state.refused_at.is_some_and(|at| at.elapsed() < REFUSED);
        state.wanted.clear();
        let mut files = Vec::with_capacity(visible.len());
        for id in visible {
            if state.looked.insert(*id)
                && let Some(kept) = self.0.kept(*id)
            {
                state.held.insert(*id, kept.fresh_until);
            }
            let fresh_until = state.held.get(id).copied();
            files.push(fresh_until.map(|_| self.0.file(*id)));
            let waiting = state.fetching.contains(id)
                || state.wanted.contains(id)
                || state.failed.get(id).is_some_and(|at| at.elapsed() < RETRY);
            if !paused && !waiting && fresh_until.is_none_or(|until| until <= now) {
                state.wanted.push(*id);
            }
        }
        state.wanted.reverse();
        while state.workers < WORKERS && state.workers < state.wanted.len() {
            state.workers += 1;
            let shared = self.0.clone();
            std::thread::spawn(move || shared.work());
        }
        files
    }

    /// Whether the last tiles asked for didn't come.
    pub fn in_trouble(&self) -> bool {
        let state = self.0.state();
        state.refused_at.is_some_and(|at| at.elapsed() < REFUSED)
            || state.failed.values().any(|at| at.elapsed() < RETRY)
    }
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn file(&self, id: TileId) -> PathBuf {
        self.folder
            .join(format!("{}/{}/{}.png", id.zoom, id.x, id.y))
    }

    fn kept(&self, id: TileId) -> Option<Kept> {
        let file = self.file(id);
        let note = std::fs::read(file.with_extension("json")).ok()?;
        file.exists()
            .then(|| serde_json::from_slice(&note).ok())
            .flatten()
    }

    fn work(&self) {
        if !std::mem::replace(&mut self.state().swept, true) {
            sweep(&self.folder);
        }
        loop {
            let id = {
                let mut state = self.state();
                let Some(id) = state.wanted.pop() else {
                    state.workers -= 1;
                    return;
                };
                state.fetching.insert(id);
                id
            };
            let fetched = self.fetch(id);
            let mut state = self.state();
            state.fetching.remove(&id);
            match fetched {
                Fetched::New { fresh_until } => {
                    state.failed.remove(&id);
                    state.held.insert(id, fresh_until);
                }
                Fetched::Refused => {
                    state.refused_at = Some(Instant::now());
                    state.wanted.clear();
                }
                Fetched::Failed => {
                    state.failed.insert(id, Instant::now());
                }
            }
            drop(state);
            (self.arrived)();
        }
    }

    fn fetch(&self, id: TileId) -> Fetched {
        let url = self
            .template
            .replace("{z}", &id.zoom.to_string())
            .replace("{x}", &id.x.to_string())
            .replace("{y}", &id.y.to_string());
        let file = self.file(id);
        let before = self.kept(id);
        let mut request = self.agent.get(&url);
        if let Some(kept) = &before {
            if let Some(etag) = &kept.etag {
                request = request.set("If-None-Match", etag);
            }
            if let Some(modified) = &kept.modified {
                request = request.set("If-Modified-Since", modified);
            }
        }
        let response = match request.call() {
            Ok(response) => response,
            Err(ureq::Error::Status(403 | 418 | 429, _)) => return Fetched::Refused,
            Err(_) => return Fetched::Failed,
        };
        let header = |name: &str| response.header(name).map(str::to_string);
        let unchanged = response.status() == 304;
        let mut kept = Kept {
            etag: header("ETag"),
            modified: header("Last-Modified"),
            fresh_until: now() + age(response.header("Cache-Control")).as_secs(),
        };
        let fresh_until = kept.fresh_until;
        if unchanged {
            if let Some(before) = before {
                kept.etag = kept.etag.or(before.etag);
                kept.modified = kept.modified.or(before.modified);
            }
        } else {
            let mut bytes = Vec::new();
            let read = response.into_reader().take(2 << 20).read_to_end(&mut bytes);
            if read.is_err() || !bytes.starts_with(b"\x89PNG") || !write(&file, &bytes) {
                return Fetched::Failed;
            }
        }
        let note = serde_json::to_vec(&kept).unwrap_or_default();
        if write(&file.with_extension("json"), &note) {
            Fetched::New { fresh_until }
        } else {
            Fetched::Failed
        }
    }
}

/// How long the server says a tile keeps.
fn age(cache_control: Option<&str>) -> Duration {
    cache_control
        .and_then(|header| {
            header
                .split(',')
                .find_map(|part| part.trim().strip_prefix("max-age="))
        })
        .and_then(|seconds| seconds.parse().ok())
        .map_or(DEFAULT_AGE, Duration::from_secs)
}

/// Whole or not at all, so a tile half written is never drawn.
fn write(file: &Path, bytes: &[u8]) -> bool {
    let partial = file.with_extension("part");
    file.parent()
        .is_some_and(|folder| std::fs::create_dir_all(folder).is_ok())
        && std::fs::write(&partial, bytes).is_ok()
        && std::fs::rename(&partial, file).is_ok()
}

/// Deletes the tiles whose notes haven't been written in [`KEPT`].
fn sweep(folder: &Path) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            sweep(&path);
        } else if path.extension().is_some_and(|kind| kind == "json")
            && entry
                .metadata()
                .and_then(|data| data.modified())
                .ok()
                .and_then(|at| at.elapsed().ok())
                .is_some_and(|age| age > KEPT)
        {
            let _ = std::fs::remove_file(path.with_extension("png"));
            let _ = std::fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    const TILE: TileId = TileId {
        zoom: 3,
        x: 4,
        y: 2,
    };

    /// A tile server that answers each request with the next of `answers`
    /// (head and body) and keeps what it was asked.
    fn server(answers: &[(&'static str, &'static [u8])]) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!(
            "http://{}/{{z}}/{{x}}/{{y}}.png",
            listener.local_addr().unwrap()
        );
        let asked = Arc::new(Mutex::new(Vec::new()));
        let heard = asked.clone();
        let answers = answers.to_vec();
        std::thread::spawn(move || {
            for (head, body) in answers {
                let (mut stream, _) = listener.accept().unwrap();
                let request: Vec<String> = BufReader::new(stream.try_clone().unwrap())
                    .lines()
                    .map_while(Result::ok)
                    .take_while(|line| !line.is_empty())
                    .collect();
                heard.lock().unwrap().push(request.join("\n"));
                let _ = write!(
                    stream,
                    "HTTP/1.1 {head}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(body);
            }
        });
        (address, asked)
    }

    fn scratch(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("takt-tiles-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        folder
    }

    /// Shows the tile, waits for what that fetches, and shows it again.
    fn show(folder: &Path, address: &str) -> (Tiles, Option<PathBuf>) {
        let (send, receive) = std::sync::mpsc::channel();
        let send = Mutex::new(send);
        let tiles = Tiles::new(folder, address, move || {
            let _ = send.lock().unwrap().send(());
        });
        tiles.show(&[TILE]);
        let _ = receive.recv_timeout(Duration::from_secs(5));
        let file = tiles.show(&[TILE]).remove(0);
        (tiles, file)
    }

    #[test]
    fn a_tile_is_asked_for_by_name_once_then_conditionally() {
        let folder = scratch("kept");
        let (address, asked) = server(&[
            (
                "200 OK\r\nETag: \"one\"\r\nCache-Control: max-age=0",
                b"\x89PNG tile",
            ),
            ("304 Not Modified\r\nCache-Control: max-age=600", b""),
        ]);
        let (_, file) = show(&folder, &address);
        assert_eq!(std::fs::read(file.unwrap()).unwrap(), b"\x89PNG tile");
        // The second showing found it stale already; wait for its answer.
        let deadline = Instant::now() + Duration::from_secs(5);
        while asked.lock().unwrap().len() < 2 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(Duration::from_millis(100));
        {
            let asked = asked.lock().unwrap();
            assert!(asked[0].starts_with("GET /3/4/2.png"));
            assert!(asked[0].contains("User-Agent: Takt/"), "{}", asked[0]);
            assert!(!asked[0].to_lowercase().contains("no-cache"));
            assert!(asked[1].contains("If-None-Match: \"one\""), "{}", asked[1]);
        }
        // Fresh for ten minutes: the next launch asks for nothing. The
        // server has stopped answering, so asking would be a failure.
        let tiles = Tiles::new(&folder, &address, || {});
        assert!(tiles.show(&[TILE])[0].is_some());
        assert!(tiles.0.state().wanted.is_empty());
        assert_eq!(tiles.0.state().workers, 0);
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn a_refusal_stops_the_asking() {
        let folder = scratch("refused");
        let (address, asked) = server(&[("403 Forbidden", b"")]);
        let (tiles, file) = show(&folder, &address);
        assert_eq!(file, None);
        assert!(tiles.in_trouble());
        tiles.show(&[TileId { x: 5, ..TILE }]);
        assert!(tiles.0.state().wanted.is_empty());
        assert_eq!(asked.lock().unwrap().len(), 1);
    }

    #[test]
    fn a_page_that_is_not_a_tile_is_not_kept() {
        let folder = scratch("page");
        let (address, _) = server(&[("200 OK", b"<html>")]);
        let (tiles, file) = show(&folder, &address);
        assert_eq!(file, None);
        assert!(tiles.in_trouble());
    }

    #[test]
    fn how_long_a_tile_keeps_and_which_addresses_will_do() {
        assert_eq!(age(Some("public, max-age=60")), Duration::from_secs(60));
        assert_eq!(age(None), DEFAULT_AGE);
        assert!(is_template(OPENSTREETMAP));
        assert!(!is_template("http://example.com/{z}/{x}/{y}.png"));
        assert!(!is_template("https://example.com/tiles.png"));
    }
}
