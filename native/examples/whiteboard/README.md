# Whiteboard — native peer of `examples/whiteboard.html`

Shapes live in the graph; pointers and drags do not.

- `db.map({ query }, cb)` — the shapes, live (`{ type: { $regex: "^shape" } }`)
- `db.room.channel(name)` — pointers and drags, ephemeral
- `db.put` / `db.remove` — a shape created, moved (on release) or deleted

A drag paints locally first so it never waits on the network, travels to the
peers over an ephemeral channel while the button is down, and becomes **one
write when it is released** — not one per frame. Same doctrine as the block
editor: view over the wire, truth in the graph. Two channels carry it,
exactly as the page names them: `cursor-pos` and `shape-drag`.

Add circles, squares and triangles from the sidebar, drag them around,
double-click one to delete it. Remote pointers show up with the peer's own
colour and the first four characters of its id — the hue comes from the id,
so the same peer is the same colour in every window.

Built **only** on the public artifact: `libgenosdb` + `include/genosdb.h`.

## Run

1. Get `libgenosdb` for your platform from a
   [GenosDB Native release](https://github.com/estebanrfp/gdb/releases/latest).
2. Build and run, pointing at it:

   ```sh
   GENOSDB_LIB_DIR=/path/to/lib cargo run --release
   ```

3. Open `examples/whiteboard.html` beside it and drag the same shape from
   both sides.

`--relay ws://…` (repeatable) joins explicit relays instead of the
published list — handy against a local test relay.
