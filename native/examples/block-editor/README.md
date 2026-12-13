# Block editor — native peer of `examples/block-editor.html`

A continuous document over the plain GenosDB API — no CRDT library, no
editor framework, no server. The technique is the page's, unchanged:

- **A paragraph is a node** `{ text, order }`. Editing one rewrites only
  ITS node, so two people working on different paragraphs never overwrite
  each other — there is no shared node to fight over. Only two carets
  inside the SAME paragraph still race, and last write wins.
- **Fractional order keys.** A paragraph inserted between 1 and 2 gets
  ~1.5, at a random point in the gap, so two peers inserting into the same
  gap mint different keys: both survive and every peer sorts them
  identically (order, then id). No counters, no rebalancing.
- **Structure is graph ops.** Enter splits a paragraph into two nodes,
  Backspace at its start merges it back, pasting multi-line text creates
  one node per line. Concurrent structural edits land on different nodes,
  so they compose instead of conflicting.
- **Awareness is ephemeral.** Caret, selection and live keystrokes ride an
  ordinary room channel (`presence`) and are never persisted — what Yjs
  calls awareness is not CRDT data there either. The debounced `put`
  remains the truth that persists, repairs and survives offline: view over
  the wire, truth in the graph.

Press Ctrl/Cmd+A twice to select the whole document.

## What differs from the page, and why

- **Remote carets need no text mirror.** The page overlays a transparent
  copy of the paragraph to find where each character sits; here the
  `TextEdit`'s own galley already knows, so the caret, its name tag and the
  selection paint straight onto the real position — wrapped selections
  included.
- **Coalescing is free.** The page throttles announces with
  `requestAnimationFrame`; egui's frame loop is that same beat.
- **The joiner is addressed alone.** On `peer:join` the page sends its last
  announce to the new peer only (`channel.send(msg, peerId)`); natively that
  is `gdb_channel_send_to` on the app-room `channelOpen` event — the same
  message, the same single recipient.

Built **only** on the public artifact: `libgenosdb` + `include/genosdb.h`.

## Run

1. Get `libgenosdb` for your platform from a
   [GenosDB Native release](https://github.com/estebanrfp/gdb/releases/latest).
2. Build and run, pointing at it:

   ```sh
   GENOSDB_LIB_DIR=/path/to/lib cargo run --release
   ```

3. Open `examples/block-editor.html` in a browser beside it and type in
   both: the named caret is the other peer, and their keystrokes arrive
   character by character while the graph keeps the truth.

`--relay ws://…` (repeatable) joins explicit relays instead of the
published list — handy against a local test relay.
