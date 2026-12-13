# Traversal depth — native peer of `examples/traversal-depth.html`

One query walks an entire descendant tree and returns only the nodes that
match. The setup links two chains of 50 nodes each; the query starts at one
of them, so depth is followed and the other chain is never visited.

```json
{
  "type": "ChainStart",
  "chain": "SuccessChain",
  "$edge": { "level": { "$gt": 45 } }
}
```

The point is what is NOT here: no traversal code. The starting point is
found by an ordinary match, `$edge` filters its descendants, and both halves
are one plain object. Three verbs build the whole demo —

- `db.put(value)` — a node; its id comes back
- `db.link(from, to)` — a directed edge between two nodes
- `db.map({ query })` — the traversal, as a query

Press the button and 5 nodes come back: levels 46 to 50 of `SuccessChain`.
`FailureChain` has 51 nodes of its own at the same levels and never appears,
because it was never a starting point.

**No `rtc` here, deliberately** — the page says the same. This demo rebuilds
its graph on every launch and `clear()` resets the sync watermark, so a
connected peer would replay the nodes just deleted and every level would
show up two and three times over. The lesson is a query operator, not the
transport.

Built **only** on the public artifact: `libgenosdb` + `include/genosdb.h`.

## Run

1. Get `libgenosdb` for your platform from a
   [GenosDB Native release](https://github.com/estebanrfp/gdb/releases/latest).
2. Build and run, pointing at it:

   ```sh
   GENOSDB_LIB_DIR=/path/to/lib cargo run --release
   ```
