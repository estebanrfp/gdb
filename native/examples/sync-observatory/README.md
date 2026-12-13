# Sync observatory — native peer of `examples/sync-observatory.html`

The sync protocol, made visible: a working todolist (same ordered query,
same writes as `todolist`) plus three live figures counting what the
engine's sync layer does on every peer encounter —

- **digest gate** — both sides held identical state, so nothing was sent.
  On a converged room this is the only number that should grow.
- **delta sent** — this peer answered an encounter with just the missing
  changes.
- **full state sent** — this peer answered with its whole graph.

The browser page reads these from the engine's `debug: true` log stream;
this peer asks the engine itself (`gdb_sync_stats`).

**Reset replica** runs the experiment the page exists for: `gdb_clear`
empties THIS replica and resets its sync watermark — broadcasting
nothing — and reconnected peers send the graph straight back. Watch the
counters narrate exactly how. A row's 🗑 is the opposite: a remove is a
replicated write, so it wins everywhere.

Pass a room name as an argument (the page's `?db=`); the default
is `sync-observatory`.

Built **only** on the public artifact: `libgenosdb` + `include/genosdb.h`.

## Run

1. Get `libgenosdb` for your platform from a
   [GenosDB Native release](https://github.com/estebanrfp/gdb/releases/latest).
2. Build and run, pointing at it:

   ```sh
   GENOSDB_LIB_DIR=/path/to/lib cargo run --release
   ```

3. Open `examples/sync-observatory.html` in a browser beside it, converge,
   then reload the page — every encounter gates green on both sides.

`--relay ws://…` (repeatable) joins explicit relays instead of the
published list — handy against a local test relay.
