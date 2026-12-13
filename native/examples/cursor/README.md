# Cursor — native peer of `examples/cursor.html`

A shared canvas: move the mouse in this window and a colored dot follows on
every browser page; every browser's mouse paints a dot here. Same database
(`cursormove`), same application channel (`cursor`), same `{x, y}` payload.

This is the **application-channel pattern** — the ephemeral lane that never
touches the graph. Where the todolist example teaches `put`/`get`/`map`,
this one teaches `gdb_channel_open` + `gdb_channel_send`, with inbound
payloads arriving parsed through the event callback
([src/ffi.rs](src/ffi.rs) is the whole surface in one file).

## Run

1. Get `libgenosdb` for your platform from a
   [GenosDB Native release](https://github.com/estebanrfp/gdb/releases/latest).
2. Build and run, pointing at it:

   ```sh
   GENOSDB_LIB_DIR=/path/to/genosdb-native-<version>-<target>/lib cargo run --release
   ```

3. Browser side: serve this repository and open `examples/cursor.html` in a
   couple of windows.

`--relay ws://…` (repeatable) joins explicit relays instead of the published
list — handy against a local test relay.

## What to look at

- **Channel traffic is ephemeral**: close a window and its cursor is gone —
  nothing was ever stored, nothing syncs back. Compare with the todolist,
  where closing and reopening replays the graph.
- **Presence is event-driven**: dots appear on `channelOpen` and vanish on
  `peerLeft` — the C callback's `"room":"app"` plane is the browser's
  `db.room` events.
- **Throughput**: a cursor moves dozens of times a second; this is the
  surface under a realistic ephemeral load.
