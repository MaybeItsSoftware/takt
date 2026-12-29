# Places and the map

A task can be tied to places: a spot on the map ("Home"), or any place of a
name ("any Boots"). The map shows the open tasks of whatever list you are in,
at the places they can be done. This is the first slice, on the Mac only.
Nearby alerts are not built.

## It is a plugin

The Mac app already has optional features: the built-in plugins of
`desktop/src/state/plugins.rs`, each switched in Settings, with the switch kept
in `desktop.json`. Places is one more, so no new mechanism was made. It is off
unless the workspace already has places.

Switched off, there is no Map tab, no palette command, no menu entry and no
request to a map server. What was stored stays, and still syncs.

| Where | What |
| --- | --- |
| `core/src/places.rs` | What is stored, and reading coordinates out of map links |
| `desktop/src/places/` | The map: projection, tiles, view. Knows nothing of `App` |
| `desktop/src/state/places.rs` | Commands, picker rows, what the map shows |
| `desktop/src/ui/map.rs` | Joins the two |

"Plugin" here means built in and optional. It is still compiled into the app.
[third-party-plugins-plan.md](third-party-plugins-plan.md) could not host it as
drafted, because a sandboxed plugin has no way to draw a view.

Its commands are not in the shared catalogue, which the phones read too. The
cost is that they have no keys and `keymap.json` can't give them any.

## What is stored

Rows of `preferences`, which sync one by one:

- `places.place.<id>`: `{"name", "latitude", "longitude"}`, or the name alone
  for any place of it. "Any" ids come from the name, so two devices that add
  any Boots add one place.
- `places.link.<series id>.<place id>`: `1`. A row for each tie, so two devices
  tying one task to different places keep both. The series is the repeating
  task's first occurrence, so its later turns keep their places.

**Why not tables.** A client that pulls a row of a table it doesn't know skips
it and moves its cursor on. Once updated, it does not ask again, so places
added before a device updated would be missing there for good. Every client that
syncs through the core already stores preferences it has no use for. So there is no
migration, no server change, and no order in which devices must update.

What that costs:

- Tying and untying is not an undo step. Deleting a place asks first.
- Deleting a task leaves its tie behind, a few bytes nothing reads.
- Places are the account's own. Other members of a shared list don't see them,
  which is right for "Home" and may be wrong for "any Boots".

If places later need undo or sharing, they need tables, and that migration must
also make a paired device pull from the start (`sync_state.cursor = 0`).

## Where the map comes from

[OpenFreeMap](https://openfreemap.org): vector data and styles, with no key, no
charge and no limit on requests. MapLibre Native draws it inside the app through
its Rust bindings,
[maplibre-native-rs](https://github.com/maplibre/maplibre-native-rs). There is
no web view.

`desktop/src/places/tiles.rs` has a thread draw the map in 512-point squares, at
the display's own resolution, and `view.rs` lays the squares out and puts the pins
over them. Panning moves squares already drawn. A test draws a dot with
MapLibre and checks the pin falls on it. Because each square is drawn by itself,
a label that would fall across a corner is sometimes left out.

Only what is on screen is drawn, so only that is fetched. MapLibre keeps it in
`map.db` in Takt's cache folder for as long as the server says. If the map can't
be drawn, it is tried again after a minute.

**Styles.** Settings → Places → Map style: Liberty (the default), Bright,
Positron, Dark or Fiord, kept as `map_style` in `desktop.json`. OpenFreeMap
promises no uptime, so `map_style` may also be the https address of any MapLibre
style, which moves one Mac to another server. The credit on the map
does not change with it.

**Credit.** OpenFreeMap, OpenMapTiles and OpenStreetMap are always named on the
map, as their terms ask, beside "Report a map issue". Those are links: Takt
itself asks OpenStreetMap for nothing.

**Building it.** The bindings link MapLibre's C++ core, which
`scripts/build_maplibre_core.sh` builds from source for Apple silicon and Intel.
Upstream publishes a library for Apple silicon only, and that one is a debug
build on libuv's run loop, where the bindings expect macOS's own. The build needs CMake and Ninja and took ten
minutes for one architecture on a GitHub runner; what it made is then kept. To
move to a newer `maplibre_native`, change its version in `desktop/Cargo.toml` and
`COMMIT` in that script together.

`scripts/maplibre_core.patch` fixes a fault in MapLibre that leaves the map blank
on Intel Macs: what the graphics card drew is read before it has been copied
back. Rosetta doesn't show it, so CI also draws the map on an Intel machine
(`map-intel`). Drop the patch once upstream has a fix.

OpenFreeMap's servers see the area being looked at, and the IP address. They
are not sent task or place names. The privacy policy has to say so before this
ships.

**No address search.** OpenStreetMap's search, Nominatim, is free too, but its
[policy](https://operations.osmfoundation.org/policies/nominatim/) caps an app
at one request a second across all its users, forbids search as you type, asks
not to be sent personal data (a home address is), and requires the developer to
have chosen it deliberately. So a spot is given by clicking the map, or by
pasting coordinates or a full Google Maps, Apple Maps or OpenStreetMap link.
Shortened links hold no coordinates and are refused with a reason.

## Places and conditions

Conditions already have a Location category: "Home" there means *you say* you
are at home, and tasks that need it wait until you do. A place is where
something *is*. They are separate for now. The natural join is that arriving at
a place turns its condition on, which belongs with alerts.

## Left to do

1. **Search.** On Apple devices MapKit's `MKLocalSearch` finds addresses and
   "Boots near here" with no key. Android needs its own answer.
2. **Any Boots on the map.** Until there is search, any-places are listed beside
   the map but have no pins.
3. **Phones.** Export `core/src/places.rs` through UniFFI, then a place row in
   the task editor. A map there should be each platform's own if we can: MapKit
   needs no key, Google's Android SDK does.
4. **Nearby alerts.** Phones only, with background location permission, store
   declarations and a cap of 20 watched regions on iOS. Any-places need search
   first.
5. **Editing a place.** Rename and move. Today: delete it and add it again.
6. **Lists.** Tie a whole shopping list to any Boots, as a list can already
   require conditions.
7. **CLI and MCP.** Tools to read places and tie tasks.
