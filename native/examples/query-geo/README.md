# Geo queries — native peer of `examples/query-geo.html`

`$near` ships in the core query engine (genosdb 0.31.0): haversine
proximity as a plain query operator, `$between` pairs as bounding boxes,
composable with everything else (`$regex`, ordering, paging). Same eight
seeded places as the browser page, same seven catalogue queries, same
editable JSON field — <kbd>Enter</kbd> runs it (<kbd>Shift</kbd>+<kbd>Enter</kbd>
is a newline).

The browser draws on Leaflet tiles; this peer draws the same things on
its own canvas: the answer (markers, names on hover) and the question
(the `$near` circle or the `$between` rectangle, dashed), framed
together — an empty result still shows you where you were looking.

No transport (`rtc: false`, like the page's bare `gdb(name)`): nothing
here is about the wire.

Built **only** on the public artifact: `libgenosdb` + `include/genosdb.h`.
[src/ffi.rs](src/ffi.rs) is the minimal consumption slice (open / put /
one-shot `gdb_map`).

## Run

1. Get `libgenosdb` for your platform from a
   [GenosDB Native release](https://github.com/estebanrfp/gdb/releases/latest).
2. Build and run, pointing at it:

   ```sh
   GENOSDB_LIB_DIR=/path/to/lib cargo run --release
   ```
