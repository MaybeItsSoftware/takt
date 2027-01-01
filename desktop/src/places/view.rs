//! The map view: the places down the left with the tasks to do at each,
//! and the map beside them.

use super::geo::{Camera, TILE};
use super::tiles::{Look, Tiles};
use crate::theme::Tokens;
use crate::ui::fading_text::FadingText;
use crate::ui::icons::icon;
use crate::ui::zoom::{self, px, unzoom};
use gpui::{
    AnyElement, Bounds, ClickEvent, Context, Div, EventEmitter, ImageSource, Keystroke,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollDelta,
    ScrollWheelEvent, SharedString, Stateful, Window, canvas, div, img, prelude::*,
};
use std::cell::Cell;
use std::rc::Rc;
use takt_core::places::Spot;

const SIDE: f32 = 260.;
const ROW: f32 = 28.;
const DOT: f32 = 10.;
const LABEL_H: f32 = 22.;
const LABEL_MAX: f32 = 200.;
const CONTROL: f32 = 28.;
/// A press that moves less than this is a click.
const CLICK_SLOP: f32 = 4.;
/// How far a wheel turns for one step closer.
const WHEEL_STEP: f32 = 3.;

pub const OPENFREEMAP: &str = "https://openfreemap.org";
pub const OPENMAPTILES: &str = "https://www.openmaptiles.org/";
pub const COPYRIGHT: &str = "https://www.openstreetmap.org/copyright";
pub const FIX_THE_MAP: &str = "https://www.openstreetmap.org/fixthemap";

/// A place, and the tasks in view that can be done there.
#[derive(Debug, Clone, PartialEq)]
pub struct PlaceRow {
    pub id: String,
    pub name: String,
    /// None for any place of the name.
    pub spot: Option<Spot>,
    /// Id and title.
    pub tasks: Vec<(String, String)>,
}

/// What the person did that the map can't do by itself.
#[derive(Debug, Clone, PartialEq)]
pub enum MapEvent {
    Add,
    /// The spot clicked for the place being put on the map.
    Put(Spot),
    StopPutting,
    Delete(String),
    SelectTask(String),
    OpenTask(String),
    OpenAddress(&'static str),
}

struct Drag {
    from: Point<Pixels>,
    camera: Camera,
    moved: bool,
}

pub struct MapView {
    tokens: Tokens,
    tiles: Tiles,
    /// The address of the style the map is drawn in.
    style: String,
    places: Vec<PlaceRow>,
    selected_task: Option<String>,
    /// The name of the place whose spot is being chosen.
    putting: Option<String>,
    /// None until there is a size to fit the places to.
    camera: Option<Camera>,
    selected: Option<String>,
    /// The place whose delete is being asked about.
    deleting: Option<String>,
    drag: Option<Drag>,
    wheel: f32,
    /// The map as last laid out, in window coordinates.
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl EventEmitter<MapEvent> for MapView {}

impl MapView {
    pub fn new(tokens: Tokens, tiles: Tiles) -> Self {
        MapView {
            tokens,
            tiles,
            style: String::new(),
            places: Vec::new(),
            selected_task: None,
            putting: None,
            camera: None,
            selected: None,
            deleting: None,
            drag: None,
            wheel: 0.,
            bounds: Rc::default(),
        }
    }

    /// What to draw, given each time the window draws.
    pub fn show(
        &mut self,
        tokens: Tokens,
        style: String,
        places: Vec<PlaceRow>,
        selected_task: Option<String>,
        putting: Option<String>,
    ) {
        self.tokens = tokens;
        self.style = style;
        self.selected_task = selected_task;
        self.putting = putting;
        self.places = places;
    }

    /// Selects a place just added, moving the map only when it is out of
    /// view.
    pub fn reveal(&mut self, id: &str) {
        let spot = self
            .places
            .iter()
            .find(|place| place.id == id)
            .and_then(|place| place.spot);
        let in_view = match (spot, self.camera, self.size()) {
            (Some(spot), Some(camera), Some(size)) => {
                let (x, y) = camera.place(spot, size);
                (0. ..size.0).contains(&x) && (0. ..size.1).contains(&y)
            }
            _ => true,
        };
        if in_view {
            self.deleting = None;
            self.selected = Some(id.to_string());
        } else {
            self.select(id);
        }
    }

    fn size(&self) -> Option<(f64, f64)> {
        self.bounds.get().map(|bounds| {
            (
                f64::from(unzoom(bounds.size.width)),
                f64::from(unzoom(bounds.size.height)),
            )
        })
    }

    /// A point of the window as one of the map.
    fn within(&self, at: Point<Pixels>) -> (f64, f64) {
        let origin = self.bounds.get().unwrap_or_default().origin;
        (
            f64::from(unzoom(at.x - origin.x)),
            f64::from(unzoom(at.y - origin.y)),
        )
    }

    fn zoom_by(&mut self, by: i32, at: Option<(f64, f64)>) {
        if let (Some(camera), Some(size)) = (self.camera, self.size()) {
            let at = at.unwrap_or((size.0 / 2., size.1 / 2.));
            self.camera = Some(camera.zoomed(by, at, size));
        }
    }

    fn select(&mut self, id: &str) {
        self.deleting = None;
        self.selected = Some(id.to_string());
        let spot = self
            .places
            .iter()
            .find(|place| place.id == id)
            .and_then(|place| place.spot);
        if let (Some(spot), Some(camera)) = (spot, self.camera.as_mut()) {
            camera.centre = spot;
        }
    }

    /// The map's own keys, while it has the keyboard: ↑↓ or j and k through
    /// the places, + and − closer and further, Esc out of putting a place
    /// down. False for any other.
    pub fn key(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) -> bool {
        let held = keystroke.modifiers;
        if held.platform || held.control || held.alt {
            return false;
        }
        match keystroke.key.as_str() {
            "=" | "+" => self.zoom_by(1, None),
            "-" => self.zoom_by(-1, None),
            "escape" if self.deleting.is_some() => self.deleting = None,
            "escape" if self.putting.is_some() => cx.emit(MapEvent::StopPutting),
            key @ ("down" | "j" | "up" | "k") if !self.places.is_empty() => {
                let last = self.places.len() - 1;
                let down = matches!(key, "down" | "j");
                let at = self
                    .places
                    .iter()
                    .position(|place| Some(&place.id) == self.selected.as_ref());
                let next = match at {
                    None if down => 0,
                    None => last,
                    Some(at) if down => (at + 1).min(last),
                    Some(at) => at.saturating_sub(1),
                };
                let id = self.places[next].id.clone();
                self.select(&id);
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    fn pressed(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        if event.click_count == 2 && self.putting.is_none() {
            self.zoom_by(1, Some(self.within(event.position)));
            cx.notify();
        } else if let Some(camera) = self.camera {
            self.drag = Some(Drag {
                from: event.position,
                camera,
                moved: false,
            });
        }
    }

    fn moved(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.as_mut() else {
            return;
        };
        // Let go outside the window, where nothing said so.
        if event.pressed_button != Some(MouseButton::Left) {
            self.drag = None;
            return;
        }
        let dx = unzoom(event.position.x - drag.from.x);
        let dy = unzoom(event.position.y - drag.from.y);
        drag.moved |= dx.abs() > CLICK_SLOP || dy.abs() > CLICK_SLOP;
        if drag.moved {
            self.camera = Some(drag.camera.panned(dx.into(), dy.into()));
            cx.notify();
        }
    }

    fn released(&mut self, event: &MouseUpEvent, cx: &mut Context<Self>) {
        let clicked = self.drag.take().is_some_and(|drag| !drag.moved);
        if !clicked {
            return;
        }
        if self.putting.is_some() {
            if let (Some(camera), Some(size)) = (self.camera, self.size()) {
                cx.emit(MapEvent::Put(
                    camera.spot_at(self.within(event.position), size),
                ));
            }
        } else {
            self.selected = None;
            self.deleting = None;
        }
        cx.notify();
    }

    /// Two fingers move the map, as they do Apple's; a wheel, or either with
    /// ⌘ held, goes closer and further.
    fn scrolled(&mut self, event: &ScrollWheelEvent, cx: &mut Context<Self>) {
        let turned = match event.delta {
            ScrollDelta::Pixels(by) if !event.modifiers.platform => {
                self.camera = self
                    .camera
                    .map(|camera| camera.panned(unzoom(by.x).into(), unzoom(by.y).into()));
                cx.notify();
                return;
            }
            ScrollDelta::Pixels(by) => unzoom(by.y) / 16.,
            ScrollDelta::Lines(by) => by.y,
        };
        if turned * self.wheel < 0. {
            self.wheel = 0.;
        }
        self.wheel += turned;
        if self.wheel.abs() >= WHEEL_STEP {
            let by = if self.wheel > 0. { 1 } else { -1 };
            self.wheel = 0.;
            self.zoom_by(by, Some(self.within(event.position)));
            cx.notify();
        }
    }

    fn side(&self, cx: &mut Context<Self>) -> Div {
        let t = self.tokens;
        let rows: Vec<AnyElement> = self
            .places
            .iter()
            .enumerate()
            .flat_map(|(ix, place)| self.place_rows(ix, place, cx))
            .collect();
        div()
            .w(px(SIDE))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .border_r_1()
            .border_color(t.border)
            .child(
                div()
                    .id("map-places")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .py_1()
                    .when(rows.is_empty(), |d| {
                        d.child(
                            div()
                                .px_3()
                                .py_2()
                                .text_color(t.placeholder)
                                .child("No places yet"),
                        )
                    })
                    .children(rows),
            )
            .child(
                div()
                    .flex_none()
                    .p_2()
                    .border_t_1()
                    .border_color(t.border_variant)
                    .child(button("map-add", t).w_full().child("Add a place").on_click(
                        cx.listener(|_, _: &ClickEvent, _, cx| {
                            cx.emit(MapEvent::Add);
                        }),
                    )),
            )
    }

    fn place_rows(&self, ix: usize, place: &PlaceRow, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = self.tokens;
        let selected = self.selected.as_ref() == Some(&place.id);
        let mut rows = Vec::with_capacity(place.tasks.len() + 2);
        let id = place.id.clone();
        rows.push(
            div()
                .id(("map-place", ix))
                .h(px(ROW))
                .mx_1()
                .pl_2()
                .pr_1()
                .flex()
                .items_center()
                .gap_2()
                .rounded(px(4.))
                .text_color(t.text)
                .when(selected, |d| d.bg(t.selected))
                .hover(|d| d.bg(t.hover))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.select(&id);
                    cx.notify();
                }))
                .child(row_title(title(&place.name, place.spot.is_none())))
                .when(selected && self.deleting.is_none(), |d| {
                    let id = place.id.clone();
                    d.child(
                        div()
                            .id("map-place-delete")
                            .px_1()
                            .rounded(px(4.))
                            .text_size(px(12.))
                            .text_color(t.muted)
                            .hover(|d| d.bg(t.hover).text_color(t.text))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                this.deleting = Some(id.clone());
                                cx.notify();
                            }))
                            .child("Delete"),
                    )
                })
                .into_any_element(),
        );
        if self.deleting.as_ref() == Some(&place.id) {
            let id = place.id.clone();
            rows.push(
                div()
                    .mx_1()
                    .px_2()
                    .py_1()
                    .flex()
                    .items_center()
                    .gap_1()
                    .text_size(px(12.))
                    .child(
                        div()
                            .flex_1()
                            .text_color(t.muted)
                            .child("Its tasks are kept"),
                    )
                    .child(
                        button("map-delete-yes", t)
                            .text_color(t.error)
                            .child("Delete")
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.deleting = None;
                                this.selected = None;
                                cx.emit(MapEvent::Delete(id.clone()));
                                cx.notify();
                            })),
                    )
                    .child(
                        button("map-delete-no", t)
                            .child("Keep")
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.deleting = None;
                                cx.notify();
                            })),
                    )
                    .into_any_element(),
            );
        }
        for (task_id, name) in &place.tasks {
            let id = task_id.clone();
            rows.push(
                div()
                    .id(SharedString::from(format!("map-task-{ix}-{task_id}")))
                    .h(px(ROW))
                    .mx_1()
                    .pl(px(22.))
                    .pr_2()
                    .flex()
                    .items_center()
                    .rounded(px(4.))
                    .text_color(t.muted)
                    .when(self.selected_task.as_ref() == Some(task_id), |d| {
                        d.text_color(t.text).bg(t.selected)
                    })
                    .hover(|d| d.bg(t.hover))
                    .on_click(cx.listener(move |_, event: &ClickEvent, _, cx| {
                        cx.emit(if event.click_count() >= 2 {
                            MapEvent::OpenTask(id.clone())
                        } else {
                            MapEvent::SelectTask(id.clone())
                        });
                    }))
                    .child(row_title(name.clone()))
                    .into_any_element(),
            );
        }
        rows
    }

    /// The pins: a dot each, and its name where that covers no other's.
    fn pins(&self, camera: Camera, size: (f64, f64), cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = self.tokens;
        let mut pins: Vec<(usize, &PlaceRow, f32, f32)> = self
            .places
            .iter()
            .enumerate()
            .filter_map(|(ix, place)| {
                let (x, y) = camera.place(place.spot?, size);
                let seen = (-LABEL_MAX as f64..size.0 + 20.).contains(&x)
                    && (-20. ..size.1 + 20.).contains(&y);
                seen.then_some((ix, place, x as f32, y as f32))
            })
            .collect();
        // The selected one named first, then those with something to do.
        pins.sort_by_key(|(ix, place, ..)| {
            (
                self.selected.as_ref() != Some(&place.id),
                place.tasks.is_empty(),
                *ix,
            )
        });
        let mut named: Vec<(f32, f32, f32)> = Vec::new();
        let mut drawn: Vec<AnyElement> = Vec::with_capacity(pins.len());
        for (ix, place, x, y) in pins {
            let selected = self.selected.as_ref() == Some(&place.id);
            let count = place.tasks.len();
            let width = (place.name.chars().count() as f32 * 7. + 40.).min(LABEL_MAX);
            let clear = named.iter().all(|(ox, oy, other)| {
                x + width < *ox || ox + other < x || (y - oy).abs() > LABEL_H
            });
            if clear {
                named.push((x, y, width));
            }
            let id = place.id.clone();
            drawn.push(
                div()
                    .id(("map-pin", ix))
                    .absolute()
                    .left(px(x - DOT / 2. - 6.))
                    .top(px(y - LABEL_H / 2.))
                    .h(px(LABEL_H))
                    .px(px(5.))
                    .flex()
                    .items_center()
                    .gap_1()
                    .when(clear, |d| {
                        d.rounded(px(4.))
                            .bg(t.background)
                            .border_1()
                            .border_color(if selected { t.focus } else { t.border })
                    })
                    // A press on a pin is not the start of a drag, but a
                    // place may still be put down on top of one.
                    .when(self.putting.is_none(), |d| {
                        d.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.deleting = None;
                                this.selected = Some(id.clone());
                                cx.notify();
                            }))
                    })
                    .child(
                        div()
                            .flex_none()
                            .size(px(DOT))
                            .rounded_full()
                            .border_1()
                            .border_color(t.background)
                            .bg(if count > 0 { t.accent } else { t.muted }),
                    )
                    .when(clear, |d| {
                        d.child(
                            div()
                                .max_w(px(LABEL_MAX - 50.))
                                .truncate()
                                .text_size(px(12.))
                                .text_color(t.text)
                                .child(place.name.clone()),
                        )
                        .when(count > 0, |d| {
                            d.child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(t.muted)
                                    .child(count.to_string()),
                            )
                        })
                    })
                    .into_any_element(),
            );
        }
        // First placed, last drawn: on top.
        drawn.reverse();
        drawn
    }

    fn map(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let t = self.tokens;
        let bounds = self.bounds.clone();
        let entity = cx.entity_id();
        let measure = canvas(
            move |laid_out, window, _| {
                if bounds.replace(Some(laid_out)) != Some(laid_out) {
                    window.on_next_frame(move |_, cx| cx.notify(entity));
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        let size = self.size().filter(|(w, h)| *w > 0. && *h > 0.);
        if let (None, Some(size)) = (self.camera, size) {
            let spots: Vec<Spot> = self.places.iter().filter_map(|place| place.spot).collect();
            self.camera = Some(Camera::fit(&spots, size));
        }
        let mut tiles = Vec::new();
        let mut pins = Vec::new();
        if let (Some(camera), Some(size)) = (self.camera, size) {
            let cover = camera.tiles(size);
            let ids: Vec<_> = cover.iter().map(|(id, ..)| *id).collect();
            // Drawn for the pixels it will cover, ⌘+ and all.
            let scale = window.scale_factor() * zoom::get();
            let look = Look {
                style: self.style.clone(),
                scale,
            };
            let shown = self.tiles.show(&look, &ids);
            for image in shown.done_with {
                let _ = window.drop_image(image);
            }
            // To whole pixels, or panning by part of one blurs the names.
            let whole = |at: f64| (at as f32 * scale).round() / scale;
            tiles.extend(
                cover
                    .iter()
                    .zip(shown.images)
                    .filter_map(|((_, left, top), image)| {
                        let (x, y) = (whole(*left), whole(*top));
                        Some(
                            img(ImageSource::Render(image?))
                                .absolute()
                                .left(px(x))
                                .top(px(y))
                                .w(px(whole(left + TILE) - x))
                                .h(px(whole(top + TILE) - y)),
                        )
                    }),
            );
            pins = self.pins(camera, size, cx);
        }
        let step = |id: &'static str, name: &'static str, by: i32, cx: &mut Context<Self>| {
            div()
                .id(id)
                .size(px(CONTROL))
                .flex()
                .items_center()
                .justify_center()
                .text_color(t.text)
                .hover(|d| d.bg(t.hover))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.zoom_by(by, None);
                    cx.notify();
                }))
                .child(icon(name, 14.).text_color(t.text))
        };
        let closer = step("map-closer", "plus", 1, cx);
        let further = step("map-further", "minus", -1, cx);
        let address = |id: &'static str, said: &'static str, to: &'static str| {
            div()
                .id(id)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .hover(|d| d.text_color(t.text).underline())
                .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                    cx.emit(MapEvent::OpenAddress(to));
                }))
                .child(said)
        };
        div()
            .id("map")
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_hidden()
            .bg(t.surface)
            .when(self.putting.is_some(), |d| d.cursor_crosshair())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event, _, cx| this.pressed(event, cx)),
            )
            .on_mouse_move(cx.listener(|this, event, _, cx| this.moved(event, cx)))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, event, _, cx| this.released(event, cx)),
            )
            .on_scroll_wheel(cx.listener(|this, event, _, cx| this.scrolled(event, cx)))
            .child(measure)
            .child(div().absolute().size_full().children(tiles))
            .children(pins)
            .child(
                div()
                    .absolute()
                    .top_2()
                    .right_2()
                    .flex()
                    .flex_col()
                    .rounded(px(4.))
                    .overflow_hidden()
                    .bg(t.background)
                    .border_1()
                    .border_color(t.border)
                    .child(closer)
                    .child(div().h(px(1.)).bg(t.border_variant))
                    .child(further),
            )
            // The credit, whole at any width: on a narrow map it takes
            // another line.
            .child(
                div()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_end()
                    .child(
                        div()
                            .min_w_0()
                            .px_2()
                            .py(px(2.))
                            .flex()
                            .flex_wrap()
                            .justify_end()
                            .gap_x_3()
                            .bg(t.background)
                            .text_size(px(11.))
                            .text_color(t.muted)
                            .child(address("map-openfreemap", "OpenFreeMap", OPENFREEMAP))
                            .child(address("map-openmaptiles", "© OpenMapTiles", OPENMAPTILES))
                            .child(address(
                                "map-copyright",
                                "Data from OpenStreetMap",
                                COPYRIGHT,
                            ))
                            .child(address("map-fix", "Report a map issue", FIX_THE_MAP)),
                    ),
            )
            .when(self.tiles.in_trouble(), |d| {
                // Clear of the credit, on two lines.
                d.child(
                    notice(t)
                        .bottom(px(48.))
                        .left_2()
                        .child("The map isn’t loading"),
                )
            })
            .when_some(self.putting.clone(), |d, name| {
                d.child(
                    notice(t)
                        .top_2()
                        .left_2()
                        .child(format!("Click where {name} is"))
                        .child(
                            div()
                                .id("map-stop-putting")
                                .px_1()
                                .rounded(px(4.))
                                .text_color(t.muted)
                                .hover(|d| d.bg(t.hover).text_color(t.text))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                                    cx.emit(MapEvent::StopPutting);
                                }))
                                .child("Cancel"),
                        ),
                )
            })
    }
}

/// "Any Boots" for any place of the name.
pub fn title(name: &str, anywhere: bool) -> String {
    if anywhere {
        format!("Any {name}")
    } else {
        name.to_string()
    }
}

/// A name that fades out where it runs past its row, as task titles do.
fn row_title(text: String) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .overflow_hidden()
        .child(FadingText::primary(text))
}

fn notice(t: Tokens) -> Div {
    div()
        .absolute()
        .px_3()
        .py_1()
        .flex()
        .items_center()
        .gap_2()
        .rounded(px(4.))
        .bg(t.background)
        .border_1()
        .border_color(t.border)
        .text_size(px(13.))
        .text_color(t.text)
}

fn button(id: &'static str, t: Tokens) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(ROW))
        .px_2()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .border_1()
        .border_color(t.border)
        .text_color(t.text)
        .hover(|d| d.bg(t.hover))
}

impl Render for MapView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let map = self.map(window, cx);
        div()
            .size_full()
            .flex()
            .text_size(px(13.))
            .child(self.side(cx))
            .child(map)
    }
}
