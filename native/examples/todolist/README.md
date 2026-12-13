# Todolist — native peer of `examples/todolist.html`

A real desktop app (egui, no web view) sharing one live todo list with the
stock browser example. Same room (`todoList`), same node shape
(`{ text, completed }`), same published relays — add a task on either side
and watch it appear on the other.

Built **only** on the public artifact: `libgenosdb` + `include/genosdb.h`.
[src/ffi.rs](src/ffi.rs) is the whole consumption pattern (declare, own on
one thread, copy-and-free strings, check `gdb_last_error`, forward events
into a channel); [src/main.rs](src/main.rs) is the app shape (UI thread ⇄
worker thread over channels; the list mirrors a `gdb_map_watch` stream).

## Run

1. Get `libgenosdb` for your platform from a
   [GenosDB Native release](https://github.com/estebanrfp/gdb/releases/latest).
2. Build and run, pointing at it:

   ```sh
   GENOSDB_LIB_DIR=/path/to/genosdb-native-<version>-<target>/lib cargo run --release
   ```

3. Browser side: serve this repository (any static server) and open
   `examples/todolist.html` — for instance:

   ```sh
   npx serve   # from the repository root, then open /examples/todolist.html
   ```

Both peers discover each other through the published relay list (`rtc: true`
on the page, `"rtc": true` in this app's `gdb_open` config). First contact
usually lands within a few seconds; the peer counter sits in the footer.

`--relay ws://…` (repeatable) joins explicit relays instead of the
published list — handy against a local test relay.

## What to look at

- **Sync is event-driven, not polled**: the worker subscribes once with
  `gdb_map_watch` — the page's own query — and applies each change the
  engine hands over, local and remote alike; room events only move the peer
  count.
- **The engine orders, no UI does**: both this app and the page run the
  same query — `{ field: 'createdAt', order: 'asc' }` — so every peer shows
  the same list without coordination. (Arrival order differs per peer;
  asking the query engine is what makes the views converge.)
- **Conflict behavior** is GenosDB's CRDT semantics — try editing the same
  task on both sides while disconnected, then reconnect.
