# Kanban — native peer of `examples/kanban.html`

A board with no board. There is no "column" entity anywhere in the graph: a
task is a node `{ column, text, createdAt }`, and the column is just a field
on it.

- `db.map({ field: 'createdAt', order: 'asc' }, cb)` — the board, live
- `db.put(task)` / `db.put(task, id)` — create, or move
- `db.remove(id)` — delete

**Moving a card between columns is one `db.put` rewriting one field.** That
is why two peers can drag different cards at the same time and nothing
collides — they are writing different nodes, so there is no shared value to
fight over. The same reason the block editor gives paragraphs their own
nodes.

`createdAt` survives a move — the page rebuilds it from the DOM, this peer
from its own mirror — so a card keeps its place in the order instead of
jumping to the end of the column it lands in.

Type in a column's field and press Enter to add a task, drag a card onto
another column to move it, and use the × to delete.

Built **only** on the public artifact: `libgenosdb` + `include/genosdb.h`.

## Run

1. Get `libgenosdb` for your platform from a
   [GenosDB Native release](https://github.com/estebanrfp/gdb/releases/latest).
2. Build and run, pointing at it:

   ```sh
   GENOSDB_LIB_DIR=/path/to/lib cargo run --release
   ```

3. Open `examples/kanban.html` beside it: cards moved on either side land in
   the same column everywhere.

`--relay ws://…` (repeatable) joins explicit relays instead of the
published list — handy against a local test relay.
