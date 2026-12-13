# Mesh cells monitor — native peer of `examples/mesh-cells-monitor.html`

A live force-directed view of a Cellular Mesh room: cells as green rings,
peers coloured by role, elected bridges wearing their amber ring, messages
travelling the topology visibly. Open the browser page next to this window
and both draw **the same topology** — same room (`mesh-cells-monitor`),
same colours, same shapes, because both compute placement with the same
rendezvous hash and read the same sealed state.

This is the **cells pattern** — where the todolist teaches the graph and
cursor teaches channels, this one teaches the Cellular Mesh surface:
`gdb_open` with `{"rtc":{"cells":true}}`, the sealed topology arriving as
`meshState`, per-peer placement as `meshPeerState` gossip, user broadcasts
with `gdb_mesh_send`, and presence built the precise way — every
`peerAnnounced` is a heartbeat, placement is computed locally with the
engine's own hash until gossip confirms it, and a closed link is **not**
treated as a departure ([src/ffi.rs](src/ffi.rs) is the whole surface).

## Run

1. Get `libgenosdb` for your platform from a
   [GenosDB Native release](https://github.com/estebanrfp/gdb/releases/latest).
2. Build and run, pointing at it:

   ```sh
   GENOSDB_LIB_DIR=/path/to/genosdb-native-<version>-<target>/lib cargo run --release
   ```

3. Browser side: serve this repository and open
   `examples/mesh-cells-monitor.html` in a few windows.

No arguments joins `mesh-cells-monitor` on the published public relays —
the same network as the browser pages. Optional flags:

- `--room <name>` — watch a different room (all its peers must run cells
  with the same geometry).
- `--relay ws://…` — signal through one explicit relay (e.g. a local
  GenosSRV demo) instead of the published list.

## What to look at

- **One topology, two worlds**: cell membership, bridge election and the
  epoch counter match the browser pages exactly — topology is a pure
  function of the sealed roster, so every peer derives the same shape.
- **Presence at radio speed**: a new browser tab appears here within a
  second — announce-plane presence, drawn in its cell by the local hash
  before any channel or gossip exists.
- **The mesh carries chat**: send a message and watch it hop cell →
  bridge → cell; reach is delivery, not luck.
- **Stability through reseals**: the mesh closes and reopens links as it
  reorganizes — counts and formation hold still, because presence clears
  only on a peer's farewell or true silence.
