//! The map drawn in squares, by MapLibre from OpenFreeMap's vector map.
//!
//! One thread of its own draws them, since MapLibre belongs to the thread it
//! was made on and a square can take as long as its data takes to arrive.
//! Only squares on screen are ever drawn, so nothing is fetched that isn't
//! looked at. MapLibre keeps what it fetches on disk for as long as the
//! server says, and what has been seen can be drawn again with no network.
//! See docs/places.md.

use super::geo::{TILE, TileId};
use gpui::RenderImage;
use maplibre_native::{ImageRenderer, ImageRendererBuilder, ResourceOptions, Tile};
use std::collections::{HashMap, VecDeque};
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Squares kept past those on screen, for going back to. Each is 4 MB on a
/// Retina display.
const SPARE: usize = 12;
/// How long before what couldn't be drawn is tried again.
const RETRY: Duration = Duration::from_secs(60);
/// MapLibre and what it holds are let go after this long with nothing to draw.
const IDLE: Duration = Duration::from_secs(60);
/// How long quitting waits for the square being drawn.
const LEAVING: Duration = Duration::from_secs(1);

/// How the map is to look: the address of its style, and how many pixels
/// there are to a point.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    pub style: String,
    pub scale: f32,
}

#[derive(Default)]
struct State {
    look: Option<Look>,
    drawn: HashMap<TileId, Arc<RenderImage>>,
    /// The squares drawn, the one shown longest ago first.
    shown: VecDeque<TileId>,
    /// On screen and not yet drawn, the first wanted last.
    wanted: Vec<TileId>,
    drawing: Option<TileId>,
    failed: HashMap<TileId, Instant>,
    /// Images for the window to let go of.
    done_with: Vec<Arc<RenderImage>>,
    drawer: Option<JoinHandle<()>>,
    closed: bool,
}

struct Shared {
    cache: PathBuf,
    state: Mutex<State>,
    woken: Condvar,
    /// Called from the drawing thread when a square is done, or can't be.
    arrived: Box<dyn Fn() + Send + Sync>,
}

pub struct Tiles(Arc<Shared>);

/// What to put on screen.
pub struct Shown {
    /// The squares asked for, those that have been drawn.
    pub images: Vec<Option<Arc<RenderImage>>>,
    /// Images no longer kept, for the window to let go of too.
    pub done_with: Vec<Arc<RenderImage>>,
}

impl Tiles {
    pub fn new(cache: &Path, arrived: impl Fn() + Send + Sync + 'static) -> Tiles {
        Tiles(Arc::new(Shared {
            cache: cache.to_path_buf(),
            state: Mutex::default(),
            woken: Condvar::new(),
            arrived: Box::new(arrived),
        }))
    }

    /// The squares on screen, where they have been drawn. Those that haven't
    /// are, and any still waiting from where the map was before are
    /// forgotten.
    pub fn show(&self, look: &Look, visible: &[TileId]) -> Shown {
        let mut state = self.0.state();
        if state.look.as_ref() != Some(look) {
            state.look = Some(look.clone());
            let old: Vec<_> = state.drawn.drain().map(|(_, image)| image).collect();
            state.done_with.extend(old);
            state.shown.clear();
            state.failed.clear();
            state.drawing = None;
        }
        state.wanted.clear();
        let mut images = Vec::with_capacity(visible.len());
        for id in visible {
            let image = state.drawn.get(id).cloned();
            if image.is_some() {
                state.shown.retain(|other| other != id);
                state.shown.push_back(*id);
            } else if state.drawing != Some(*id)
                && !state.wanted.contains(id)
                && state.failed.get(id).is_none_or(|at| at.elapsed() >= RETRY)
            {
                state.wanted.push(*id);
            }
            images.push(image);
        }
        state.wanted.reverse();
        while state.shown.len() > visible.len() + SPARE {
            if let Some(id) = state.shown.pop_front()
                && let Some(image) = state.drawn.remove(&id)
            {
                state.done_with.push(image);
            }
        }
        if !state.wanted.is_empty() {
            if state.drawer.is_none() {
                let shared = self.0.clone();
                state.drawer = Some(std::thread::spawn(move || shared.work()));
            }
            self.0.woken.notify_one();
        }
        Shown {
            images,
            done_with: std::mem::take(&mut state.done_with),
        }
    }

    /// What to call as the app quits. MapLibre is C++, which takes down what
    /// it shares as the process ends; a thread still drawing with it then
    /// would crash.
    pub fn leaver(&self) -> impl Fn() + 'static {
        let shared = self.0.clone();
        move || {
            if !shared.leave() {
                // SAFETY: `_exit` takes a status and doesn't return. A
                // square waiting on the network can't be called off, so the
                // process ends without the taking down.
                unsafe { _exit(0) }
            }
        }
    }

    /// Whether the last squares wanted couldn't be drawn.
    pub fn in_trouble(&self) -> bool {
        let state = self.0.state();
        state.failed.values().any(|at| at.elapsed() < RETRY)
    }
}

unsafe extern "C" {
    fn _exit(status: std::ffi::c_int) -> !;
}

impl Drop for Tiles {
    fn drop(&mut self) {
        self.0.state().closed = true;
        self.0.woken.notify_one();
    }
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Has the drawing thread finish. False when it hasn't in [`LEAVING`].
    fn leave(&self) -> bool {
        let drawer = {
            let mut state = self.state();
            state.closed = true;
            state.drawer.take()
        };
        self.woken.notify_one();
        let Some(drawer) = drawer else {
            return true;
        };
        let since = Instant::now();
        while !drawer.is_finished() {
            if since.elapsed() > LEAVING {
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        // What the thread itself held goes after its last line.
        drawer.join().is_ok()
    }

    /// The next square to draw, waiting up to [`IDLE`] for one.
    fn next(&self) -> Next {
        let state = self.state();
        let (mut state, waited) = self
            .woken
            .wait_timeout_while(state, IDLE, |state| {
                !state.closed && state.wanted.is_empty()
            })
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if state.closed {
            return Next::Close;
        }
        if waited.timed_out() {
            return Next::Rest;
        }
        match (state.wanted.pop(), state.look.clone()) {
            (Some(id), Some(look)) => {
                state.drawing = Some(id);
                Next::Draw(id, look)
            }
            _ => Next::Rest,
        }
    }

    fn work(&self) {
        // Where the map was kept when it came as pictures.
        let _ = std::fs::remove_dir_all(self.cache.join("tiles"));
        let mut map: Option<(Look, ImageRenderer<Tile>)> = None;
        loop {
            // AppKit gives only the main thread a pool of its own.
            let going = objc::rc::autoreleasepool(|| {
                let (id, look) = match self.next() {
                    Next::Close => return false,
                    Next::Rest => {
                        map = None;
                        return true;
                    }
                    Next::Draw(id, look) => (id, look),
                };
                if map.as_ref().is_none_or(|(had, _)| *had != look) {
                    // Let go of before the next is made.
                    drop(map.take());
                    map = self.open(&look).map(|opened| (look.clone(), opened));
                }
                let image = map
                    .as_mut()
                    .and_then(|(_, map)| map.render_tile(id.zoom, id.x, id.y).ok())
                    .map(picture);
                if image.is_none() {
                    map = None;
                }
                self.finished(id, &look, image);
                true
            });
            if !going {
                return;
            }
        }
    }

    fn open(&self, look: &Look) -> Option<ImageRenderer<Tile>> {
        std::fs::create_dir_all(&self.cache).ok()?;
        let side = NonZeroU32::new(TILE as u32)?;
        let kept = ResourceOptions::default().with_cache_path(self.cache.join("map.db"));
        let mut map = ImageRendererBuilder::new()
            .with_size(side, side)
            .with_pixel_ratio(look.scale)
            .with_resource_options(kept)
            .build_tile_renderer();
        let style = look.style.parse().ok()?;
        map.load_style_from_url(&style).wait().ok()?;
        Some(map)
    }

    fn finished(&self, id: TileId, look: &Look, image: Option<Arc<RenderImage>>) {
        let mut state = self.state();
        // Asked for in one style and done after another was chosen.
        if state.look.as_ref() != Some(look) {
            return;
        }
        state.drawing = None;
        match image {
            Some(image) => {
                state.failed.remove(&id);
                state.drawn.insert(id, image);
                state.shown.push_back(id);
            }
            None => {
                // One failing means the rest would, each after its own wait.
                let now = Instant::now();
                let waiting = std::mem::take(&mut state.wanted);
                state
                    .failed
                    .extend(waiting.into_iter().chain([id]).map(|id| (id, now)));
            }
        }
        drop(state);
        (self.arrived)();
    }
}

enum Next {
    Draw(TileId, Look),
    Rest,
    Close,
}

/// As GPUI wants it: blue first.
fn picture(drawn: maplibre_native::Image) -> Arc<RenderImage> {
    let mut pixels = drawn.as_image().clone();
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]))
}

#[cfg(test)]
mod tests {
    use super::super::geo::{Camera, MIN_ZOOM};
    use super::*;
    use std::sync::mpsc::{Receiver, channel};
    use takt_core::places::Spot;

    const LONDON: Spot = Spot {
        latitude: 51.5074,
        longitude: -0.1278,
    };
    const SIZE: (f64, f64) = (800., 600.);
    const LONG: Duration = Duration::from_secs(60);

    /// A map with nothing on it but a red dot at [`LONDON`], so that drawing
    /// it asks the network for nothing.
    fn dotted(name: &str) -> (PathBuf, String) {
        let folder = std::env::temp_dir().join(format!("takt-map-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let style = serde_json::json!({
            "version": 8,
            "sources": { "dot": { "type": "geojson", "data": {
                "type": "Point",
                "coordinates": [LONDON.longitude, LONDON.latitude],
            }}},
            "layers": [
                { "id": "ground", "type": "background",
                  "paint": { "background-color": "#ffffff" } },
                { "id": "dot", "type": "circle", "source": "dot",
                  "paint": { "circle-radius": 8, "circle-color": "#ff0000" } },
            ],
        });
        let file = folder.join("style.json");
        std::fs::write(&file, style.to_string()).unwrap();
        (folder, format!("file://{}", file.display()))
    }

    fn tiles(folder: &Path) -> (Tiles, Receiver<()>) {
        let (send, receive) = channel();
        let send = Mutex::new(send);
        let tiles = Tiles::new(folder, move || {
            let _ = send.lock().unwrap().send(());
        });
        (tiles, receive)
    }

    #[test]
    fn a_pin_is_drawn_where_the_map_has_the_place() {
        let (folder, style) = dotted("pin");
        let (tiles, arrived) = tiles(&folder);
        for (scale, zoom) in [(1., 13), (2., 13), (2., MIN_ZOOM)] {
            let look = Look {
                style: style.clone(),
                scale,
            };
            // Off centre, so that the dot isn't in the middle by luck.
            let camera = Camera {
                centre: LONDON,
                zoom,
            }
            .panned(130., -70.);
            let cover = camera.tiles(SIZE);
            let ids: Vec<TileId> = cover.iter().map(|(id, ..)| *id).collect();
            let images = loop {
                let shown = tiles.show(&look, &ids);
                assert!(!tiles.in_trouble(), "the map couldn't be drawn");
                if shown.images.iter().all(Option::is_some) {
                    break shown.images;
                }
                arrived.recv_timeout(LONG).expect("a square");
            };
            let (mut x, mut y, mut count) = (0., 0., 0.);
            for ((_, left, top), image) in cover.iter().zip(images.into_iter().flatten()) {
                let side = image.size(0).width.0 as usize;
                assert_eq!(side, (TILE as f32 * scale) as usize);
                for (at, pixel) in image.as_bytes(0).unwrap().chunks(4).enumerate() {
                    // Blue, green, red.
                    let here = (
                        left + ((at % side) as f64 + 0.5) / f64::from(scale),
                        top + ((at / side) as f64 + 0.5) / f64::from(scale),
                    );
                    // Zoomed out, a square reaches past the edge of the map
                    // to where the world comes round again.
                    let seen = (0. ..SIZE.0).contains(&here.0) && (0. ..SIZE.1).contains(&here.1);
                    if seen && pixel[2] > 200 && pixel[1] < 100 {
                        x += here.0;
                        y += here.1;
                        count += 1.;
                    }
                }
            }
            assert!(count > 0., "no dot at zoom {zoom}");
            let (pin_x, pin_y) = camera.place(LONDON, SIZE);
            let (x, y) = (x / count, y / count);
            assert!(
                (x - pin_x).abs() < 0.5 && (y - pin_y).abs() < 0.5,
                "dot at {x},{y}, pin at {pin_x},{pin_y}, zoom {zoom}, scale {scale}"
            );
        }
        assert!(tiles.0.leave());
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn a_map_that_cannot_be_had_says_so_and_is_left_a_while() {
        let (folder, _) = dotted("none");
        let (tiles, arrived) = tiles(&folder);
        let look = Look {
            style: format!("file://{}/nothing.json", folder.display()),
            scale: 1.,
        };
        let ids = [0, 1].map(|x| TileId { zoom: 1, x, y: 0 });
        tiles.show(&look, &ids);
        arrived.recv_timeout(LONG).expect("word of the failure");
        assert!(tiles.in_trouble());
        assert!(tiles.show(&look, &ids).images.iter().all(Option::is_none));
        assert!(tiles.0.state().wanted.is_empty());
        // Another style is another chance.
        let other = Look { scale: 2., ..look };
        tiles.show(&other, &[]);
        assert!(!tiles.in_trouble());
        assert!(tiles.0.leave());
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn squares_out_of_sight_are_let_go() {
        let tiles = Tiles::new(Path::new("/nowhere"), || {});
        let look = Look {
            style: "file:///nowhere".into(),
            scale: 1.,
        };
        tiles.show(&look, &[]);
        let id = |x| TileId { zoom: 9, x, y: 0 };
        for x in 0..20 {
            let image = RenderImage::new(vec![image::Frame::new(image::RgbaImage::new(1, 1))]);
            let mut state = tiles.0.state();
            state.drawn.insert(id(x), Arc::new(image));
            state.shown.push_back(id(x));
        }
        let shown = tiles.show(&look, &[id(0), id(1)]);
        assert!(shown.images.iter().all(Option::is_some));
        assert_eq!(shown.done_with.len(), 20 - 2 - SPARE);
        assert!(!tiles.0.state().drawn.contains_key(&id(2)));
        // A new look lets go of the lot.
        let other = Look { scale: 2., ..look };
        assert_eq!(tiles.show(&other, &[]).done_with.len(), 2 + SPARE);
    }
}
