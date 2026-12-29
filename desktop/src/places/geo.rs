//! Web Mercator, the projection the map is drawn in: the world as a square
//! of `256 << zoom` points, `x` east from the date line and `y` south from
//! the top. It is drawn in squares of [`TILE`], each four of the 256-point
//! tiles that zoom counts in, so a square's own zoom is one less.

use takt_core::places::Spot;

/// The world's width at zoom 0.
const WORLD: f64 = 256.;
/// How far across and down each square of the map is drawn. MapLibre's own
/// zoom counts in these.
pub const TILE: f64 = 512.;
pub const MIN_ZOOM: u8 = 2;
/// Close enough to tell one door from the next.
pub const MAX_ZOOM: u8 = 19;
/// How close the map goes by itself, to one place or several near together.
const FIT_ZOOM: u8 = 15;
/// Where the square ends, north and south.
const MAX_LATITUDE: f64 = 85.0511;

fn world(zoom: u8) -> f64 {
    WORLD * f64::from(1u32 << zoom)
}

pub fn project(spot: Spot, zoom: u8) -> (f64, f64) {
    let latitude = spot
        .latitude
        .clamp(-MAX_LATITUDE, MAX_LATITUDE)
        .to_radians();
    let x = (spot.longitude + 180.) / 360.;
    let y = (1. - (latitude.tan() + 1. / latitude.cos()).ln() / std::f64::consts::PI) / 2.;
    (x * world(zoom), y * world(zoom))
}

pub fn unproject((x, y): (f64, f64), zoom: u8) -> Spot {
    let turns = (x / world(zoom)).rem_euclid(1.);
    let y = (y / world(zoom)).clamp(0., 1.);
    Spot {
        latitude: (std::f64::consts::PI * (1. - 2. * y))
            .sinh()
            .atan()
            .to_degrees(),
        longitude: turns * 360. - 180.,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TileId {
    pub zoom: u8,
    pub x: u32,
    pub y: u32,
}

/// What the map looks at: the point in its middle, and how close.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub centre: Spot,
    pub zoom: u8,
}

impl Camera {
    /// Every spot in view, no closer than a neighbourhood; the whole world
    /// when there are none.
    pub fn fit(spots: &[Spot], (width, height): (f64, f64)) -> Camera {
        if spots.is_empty() {
            return Camera {
                centre: Spot {
                    latitude: 30.,
                    longitude: 0.,
                },
                zoom: MIN_ZOOM,
            };
        }
        let bounds = |zoom: u8| {
            spots.iter().map(|spot| project(*spot, zoom)).fold(
                (f64::MAX, f64::MAX, f64::MIN, f64::MIN),
                |(left, top, right, bottom), (x, y)| {
                    (left.min(x), top.min(y), right.max(x), bottom.max(y))
                },
            )
        };
        let zoom = (MIN_ZOOM..=FIT_ZOOM)
            .rev()
            .find(|zoom| {
                let (left, top, right, bottom) = bounds(*zoom);
                right - left <= width * 0.7 && bottom - top <= height * 0.7
            })
            .unwrap_or(MIN_ZOOM);
        let (left, top, right, bottom) = bounds(zoom);
        Camera {
            centre: unproject(((left + right) / 2., (top + bottom) / 2.), zoom),
            zoom,
        }
    }

    /// Where `spot` is drawn in a map `size` across and down. Of the copies
    /// of the world side by side, the one nearest the middle.
    pub fn place(&self, spot: Spot, (width, height): (f64, f64)) -> (f64, f64) {
        let (x, y) = project(spot, self.zoom);
        let (cx, cy) = project(self.centre, self.zoom);
        let world = world(self.zoom);
        let dx = (x - cx + world / 2.).rem_euclid(world) - world / 2.;
        (width / 2. + dx, height / 2. + y - cy)
    }

    /// The spot drawn at a point of the map.
    pub fn spot_at(&self, (x, y): (f64, f64), (width, height): (f64, f64)) -> Spot {
        let (cx, cy) = project(self.centre, self.zoom);
        unproject((cx + x - width / 2., cy + y - height / 2.), self.zoom)
    }

    /// The map dragged by this much.
    pub fn panned(&self, dx: f64, dy: f64) -> Camera {
        let (cx, cy) = project(self.centre, self.zoom);
        Camera {
            centre: unproject((cx - dx, cy - dy), self.zoom),
            zoom: self.zoom,
        }
    }

    /// Closer or further, with what is at `point` staying there.
    pub fn zoomed(&self, by: i32, point: (f64, f64), size: (f64, f64)) -> Camera {
        let zoom = (i32::from(self.zoom) + by).clamp(MIN_ZOOM.into(), MAX_ZOOM.into()) as u8;
        let held = self.spot_at(point, size);
        let there = Camera { centre: held, zoom };
        there.panned(point.0 - size.0 / 2., point.1 - size.1 / 2.)
    }

    /// The tiles that cover the map and nothing beyond it, each with where
    /// its top left corner goes.
    pub fn tiles(&self, (width, height): (f64, f64)) -> Vec<(TileId, f64, f64)> {
        let (cx, cy) = project(self.centre, self.zoom);
        let (left, top) = (cx - width / 2., cy - height / 2.);
        let zoom = self.zoom - 1;
        let count = i64::from(1u32 << zoom);
        let cover = |from: f64, length: f64| {
            (from / TILE).floor() as i64..((from + length) / TILE).ceil() as i64
        };
        let mut tiles = Vec::new();
        for y in cover(top, height).filter(|y| (0..count).contains(y)) {
            for x in cover(left, width) {
                let id = TileId {
                    zoom,
                    x: x.rem_euclid(count) as u32,
                    y: y as u32,
                };
                tiles.push((id, x as f64 * TILE - left, y as f64 * TILE - top));
            }
        }
        tiles
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LONDON: Spot = Spot {
        latitude: 51.5074,
        longitude: -0.1278,
    };
    const LEEDS: Spot = Spot {
        latitude: 53.8008,
        longitude: -1.5491,
    };
    const SIZE: (f64, f64) = (800., 600.);

    fn near(a: Spot, b: Spot) -> bool {
        (a.latitude - b.latitude).abs() < 1e-6 && (a.longitude - b.longitude).abs() < 1e-6
    }

    #[test]
    fn a_spot_projects_onto_its_tile_and_back() {
        let (x, y) = project(LONDON, 10);
        assert_eq!(((x / WORLD) as u32, (y / WORLD) as u32), (511, 340));
        assert!(near(unproject((x, y), 10), LONDON));
    }

    #[test]
    fn the_camera_fits_its_spots_and_places_them() {
        let camera = Camera::fit(&[LONDON, LEEDS], SIZE);
        for spot in [LONDON, LEEDS] {
            let (x, y) = camera.place(spot, SIZE);
            assert!((0. ..SIZE.0).contains(&x) && (0. ..SIZE.1).contains(&y));
            assert!(near(camera.spot_at((x, y), SIZE), spot));
        }
        assert_eq!(Camera::fit(&[LONDON], SIZE).zoom, FIT_ZOOM);
        assert_eq!(Camera::fit(&[], SIZE).zoom, MIN_ZOOM);
    }

    #[test]
    fn zooming_holds_the_point_under_the_pointer() {
        let camera = Camera::fit(&[LONDON], SIZE);
        let point = (120., 480.);
        let held = camera.spot_at(point, SIZE);
        for by in [1, -3] {
            assert!(near(
                camera.zoomed(by, point, SIZE).spot_at(point, SIZE),
                held
            ));
        }
        assert_eq!(camera.zoomed(99, point, SIZE).zoom, MAX_ZOOM);
    }

    #[test]
    fn tiles_cover_the_map_and_no_more() {
        let camera = Camera::fit(&[LONDON], SIZE);
        let tiles = camera.tiles(SIZE);
        // 800 by 600 is at most three tiles by three.
        assert!((4..=9).contains(&tiles.len()), "{}", tiles.len());
        for (_, left, top) in &tiles {
            assert!(*left < SIZE.0 && left + TILE > 0. && *top < SIZE.1 && top + TILE > 0.);
        }
        // Across the date line the tiles go round, and none is off the end.
        let edge = Camera {
            centre: Spot {
                latitude: 84.,
                longitude: 179.9,
            },
            zoom: 3,
        };
        assert!(edge.tiles(SIZE).iter().all(|(id, ..)| id.x < 4 && id.y < 4));
        assert!(edge.tiles(SIZE).iter().any(|(id, ..)| id.x == 0));
    }
}
