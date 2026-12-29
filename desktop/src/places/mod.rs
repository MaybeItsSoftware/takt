//! The Places plugin's map: where tasks can be done, drawn on tiles from
//! OpenStreetMap. See docs/places.md.
//!
//! Everything of it but the switch is here and in `state/places.rs`, and
//! nothing here knows of `App`: the window hands the view its rows and hears
//! back through [`view::MapEvent`]. Nothing is fetched until a map is drawn.

pub mod geo;
pub mod tiles;
pub mod view;
