# Native examples

Each example here is a complete native application that is a **peer of a
stock GenosDB browser example** — run the browser page and the native app
side by side and they share one room. Every example here builds against
the library of the release this folder describes (its version is in the
[README](../README.md)).

## Building and running

The Rust examples build with stock `cargo`, linking `libgenosdb` from a
[GenosDB Native release](https://github.com/estebanrfp/gdb/releases/latest):
extract your platform's archive, point `GENOSDB_LIB_DIR` at its `lib/`
folder and run from the example's folder:

```sh
cd examples/mesh-cells-monitor
GENOSDB_LIB_DIR=/path/to/genosdb-native-<version>-<target>/lib cargo run
```

The build embeds that path as an rpath, so the produced binary keeps
finding the library afterwards without the variable:

```sh
./target/debug/genosdb-mesh-cells-monitor
```

Run with no arguments, every example joins the same room as its browser
pair, on the published public relays (the browser's `rtc: true`) — open
the paired page and they meet. `query-geo` and `traversal-depth` are the
exceptions: local replicas, as their pages are. Where it makes sense,
flags narrow the network:

- `--relay ws://…` (e.g. a local GenosSRV relay): `acls`,
  `audio-streaming`, `block-editor`, `cursor`, `file-streaming`,
  `governance`, `graph`, `kanban`, `mesh-cells-monitor`, `pagination`,
  `sm-encrypted-notes`, `sm-testbed`, `sync-observatory`, `thermostat`,
  `tictactoe`, `todolist`, `video-streaming`, `webauthn`, `whiteboard`.
- `--room <name>`: `mesh-cells-monitor`; `sync-observatory` takes the room
  name as a plain argument.
- `--login <name>` skips the login screen: `acls`, `governance`,
  `sm-encrypted-notes`, `sm-testbed`.
- `rpc-peer` is not a Rust build — it is a shell/Node script driving the
  `genosdb` CLI; see its own folder.

## The examples

| Example | Peer of (browser) | Shows | Consumes |
|---|---|---|---|
| `todolist` | `examples/todolist.html` | CRUD + live sync into a native UI (the graph pattern) | C ABI |
| `cursor` | `examples/cursor.html` | High-frequency ephemeral state (the channel pattern) | C ABI |
| `rpc-peer` | any | A full peer from a shell script / any language | CLI `serve --rpc` |
| `mesh-cells-monitor` | `examples/mesh-cells-monitor.html` | Cellular Mesh topology, live | C ABI (cells) |
| `graph` | `examples/graph.html` | Edges drawn, queried and undone (`link`/`unlink` + `$edge`) | C ABI |
| `file-streaming` | `examples/file-streaming.html` | File transfer with progress | C ABI (files) |
| `video-streaming` | `examples/video-streaming.html` | Camera + voice both ways (the media pattern, comfortable lane) | C ABI (media) |
| `audio-streaming` | `examples/audio-streaming.html` | Voice both ways, no codecs in the app | C ABI (media) |
| `governance` | `examples/governance.html` | Roles decided by rule — the governance ladder, live | C ABI (SM) |
| `acls` | `examples/acls.html` | Permission as data — node ACLs, grants and promotion | C ABI (SM) |
| `sm-encrypted-notes` | `examples/sm-encrypted-notes.html` | Encrypted notes: what peers actually hold | C ABI (SM) |
| `sm-testbed` | `examples/sm-testbed.html` | How permissions travel — signed grants outlive the signer | C ABI (SM) |
| `webauthn` | `examples/webauthn.html` | The identity lifecycle: mint, protect in the OS vault, unlock | C ABI (SM) |
| `sync-observatory` | `examples/sync-observatory.html` | The sync protocol, counted live: digest gate / delta / full state | C ABI |
| `query-geo` | `examples/query-geo.html` | `$near` and `$between` as plain query operators, drawn on a map | C ABI |
| `block-editor` | `examples/block-editor.html` | A collaborative document without a CRDT: one node per paragraph, carets over an ephemeral channel | C ABI |
| `thermostat` | `examples/thermostat.html` | One shared node, reactive `get` — a dial two worlds turn | C ABI |
| `traversal-depth` | `examples/traversal-depth.html` | How deep `$edge` goes: a 50-link chain walked by one query | C ABI |
| `whiteboard` | `examples/whiteboard.html` | Shapes in the graph, pointers and drags on an ephemeral channel | C ABI |
| `pagination` | `examples/pagination.html` | Cursor pagination with real page controls (`$after` + `$limit`) | C ABI |
| `kanban` | `examples/kanban.html` | A board with no board: the column is a field, moving a card is one `put` | C ABI |
| `tictactoe` | `examples/tictactoc.html` | The graph sits this one out: a whole game on one ephemeral channel | C ABI (channels) |

The native UI examples use [egui](https://github.com/emilk/egui) — pure
Rust, no web view — as the flagship pattern for "a real native app". The
`rpc-peer` example is deliberately UI-less: it demonstrates that any
language that can spawn a process has full GenosDB access.

## The pattern the graph examples follow

The channel and media examples (`cursor`, `tictactoe`, `file-streaming`,
`video-streaming`, `audio-streaming`) keep their state on an ephemeral
channel instead, and `thermostat` watches its one node with
`gdb_get_watch`.

1. Open the same database name (and relays, and password) as the browser
   page it pairs with.
2. **Subscribe with `gdb_map_watch`** — the browser's
   `db.map(options, callback)`, its reactive half — using the SAME query
   the page uses. The initial results arrive first (`action: "initial"`,
   one call per node), then every change the engine applies, local and
   remote alike, as `added` / `updated` / `removed`. Your app keeps a
   plain map as a **mirror of that stream**: apply each event, render the
   mirror. No polling, no re-reading the graph.
3. Mutate with `put` / `link` / `unlink` / `remove` (or the `db.sm.*`
   mirrors when the room runs the Security Manager) — your own writes come
   back through the same stream, so there is one render path, not two.
4. The room-event callback (`gdb_set_event_callback`) is for the room
   itself: presence, application channels, mesh state. Data belongs to the
   map stream.

That is the whole recipe — the examples differ only in what they render.
`todolist` is the smallest complete showing; `graph` adds edges and
one-shot queries; the SM examples add identity and permissions on top of
the same skeleton. Each example's `src/ffi.rs` is a self-contained,
commented consumption of exactly the C-ABI surface it needs — copy the
one nearest your app and start there.
