# Graph — native peer of `examples/graph.html`

A real desktop app (egui, no web view) sharing one live graph with the
stock browser example. Same room (`genosdb-graph`), same seed, same
gestures: click to select — the node writes its own `$edge` sub-query
into the editor — <kbd>Shift</kbd>+click a second node to link them, or
**unlink, if already linked** (`db.unlink`, genosdb 0.26.0), double-click
to delete, <kbd>Enter</kbd> in the query field to light the matches up.
Draw an edge on either side and watch it appear — or vanish — on the
other.

Built **only** on the public artifact: `libgenosdb` + `include/genosdb.h`.
[src/ffi.rs](src/ffi.rs) is the whole consumption pattern for the graph
verbs (`gdb_put` / `gdb_link` / `gdb_unlink` / `gdb_remove` / `gdb_map`)
and the reactive `gdb_map_watch`; [src/main.rs](src/main.rs) is the app
shape (UI thread ⇄ worker thread over channels, the graph mirrored from
the map-watch stream, a small force layout for the drawing).

## Run

1. Get `libgenosdb` for your platform from a
   [GenosDB Native release](https://github.com/estebanrfp/gdb/releases/latest).
2. Build and run, pointing at it:

   ```sh
   GENOSDB_LIB_DIR=/path/to/genosdb-native-<version>-<target>/lib cargo run --release
   ```

3. Browser side: serve this repository (any static server) and open
   `examples/graph.html` — for instance:

   ```sh
   npx serve   # from the repository root, then open /examples/graph.html
   ```

`--relay ws://…` (repeatable) joins explicit relays instead of the
published list — handy against a local test relay.

## What to try

- Select **Ana**, press <kbd>Enter</kbd>: the query walks her links two
  hops deep and the Posts and Tags she reaches light up — in both windows.
- <kbd>Shift</kbd>+click a linked pair: the edge is **undone** with
  `db.unlink` — both nodes stay, and the removal replicates like any
  write. Shift+click again to relink.
- Delete a node in the browser and watch the native drawing drop it, its
  inbound edges included.
