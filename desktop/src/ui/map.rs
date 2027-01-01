//! The Places plugin's map in the window: made when it is first shown, given
//! its rows each time the window draws, and what it says acted on.

use super::*;
use crate::places::styles;
use crate::places::tiles::Tiles;
use crate::places::view::{MapEvent, MapView};

impl Takt {
    /// Before the window draws: the map, if that is the view, as things are.
    pub(super) fn prepare_map(&mut self, t: Tokens, cx: &mut Context<Self>) {
        if self.app.view_mode != ViewMode::Map {
            return;
        }
        let map = match &self.map {
            Some(map) => map.clone(),
            None => {
                let tiles = Tiles::new(&crate::sync::dirs_cache(), || {
                    crate::platform::push(crate::platform::Event::Sync { workspace: false });
                });
                let leave = tiles.leaver();
                gpui::App::on_app_quit(cx, move |_| {
                    leave();
                    std::future::ready(())
                })
                .detach();
                let map = cx.new(|_| MapView::new(t, tiles));
                cx.subscribe(&map, |this, _, event, cx| this.map_event(event, cx))
                    .detach();
                self.map = Some(map.clone());
                map
            }
        };
        let style = styles::address(&self.app.prefs.map_style);
        let rows = self.app.place_rows();
        let task = self.app.selected_task.clone();
        let putting = self.app.map_places.putting.as_ref();
        let putting = putting.map(|putting| putting.name.clone());
        let reveal = self.app.map_places.reveal.take();
        map.update(cx, |map, _| {
            map.show(t, style, rows, task, putting);
            if let Some(id) = reveal {
                map.reveal(&id);
            }
        });
    }

    pub(super) fn map_body(&self) -> AnyElement {
        div()
            .size_full()
            .children(self.map.clone())
            .into_any_element()
    }

    /// The map's own keys, while it is the view and has the keyboard.
    pub(super) fn map_key(&mut self, keystroke: &gpui::Keystroke, cx: &mut Context<Self>) -> bool {
        if self.app.view_mode != ViewMode::Map
            || self.app.region != Region::Tasks
            || self.app.pending_delete.is_some()
            || self.app.focus_prompt.is_some()
        {
            return false;
        }
        self.map
            .clone()
            .is_some_and(|map| map.update(cx, |map, cx| map.key(keystroke, cx)))
    }

    fn map_event(&mut self, event: &MapEvent, cx: &mut Context<Self>) {
        match event {
            MapEvent::Add => {
                self.app
                    .open_picker(crate::state::pickers::Picker::Places { task_id: None });
                self.open_overlay_field();
            }
            MapEvent::Put(spot) => self.app.put_place(*spot),
            MapEvent::StopPutting => self.app.map_places.putting = None,
            MapEvent::Delete(id) => self.app.delete_place(id),
            MapEvent::SelectTask(id) => {
                self.app.selected_task = Some(id.clone());
                self.app.region = Region::Tasks;
            }
            MapEvent::OpenTask(id) => {
                let task = self.app.store.core.task(id.clone()).ok().flatten();
                if let Some(task) = task {
                    self.app.reveal_task(id, &task.list_id);
                    self.app.select_view_mode(ViewMode::Outline);
                    self.app.selected_task = Some(id.clone());
                }
            }
            MapEvent::OpenAddress(address) => crate::state::pickers::open_address(address),
        }
        self.after_change(cx);
        cx.notify();
    }
}
