# Pagination — native peer of `examples/pagination.html`

A blog grid with real page controls over a database that has no page
numbers. The whole demo rests on one options object:

```json
{ "field": "timestamp", "order": "desc", "$after": "<cursor>", "$limit": 12 }
```

**A cursor cannot jump.** The engine only ever answers "give me the N rows
after this one" — there is no "page 7" to ask for. Numbered navigation is
built on top with a single idea: **remember the last id of every page you
have seen**. With the cursor of page 6 in hand, page 7 is just `$after` that
id. Which is why the controls behave the way they do:

- a numbered button only exists for a page already discovered,
- `›` can walk INTO unknown ground — that is how a page becomes known,
- and `»` reaches no further than the walk has gone.

`field`/`order` are what make it deterministic. Without them `$after` walks
the graph's insertion order, which differs between P2P peers, and two peers
would number the same graph differently.

The page's **mixed mode** is here too: scrolling to the bottom appends the
next page instead of replacing the list, and the active number follows
whatever page fills the viewport. The browser needs an `IntersectionObserver`
for that; this peer does not, because the layout already knows where every
row landed. Clicking a number whose rows are on screen scrolls to them
rather than re-querying — a jump to a page NOT loaded does replace the list,
which is honest: a cursor cannot start in the middle without walking there.

The line under the controls narrates the mechanism — the page being shown,
how far the walk has gone, how many cursors are remembered, and what the
last query returned.

## What differs from the page, and why

- **No photos.** The browser seeds itself from an HTTP API and shows a
  picture per post; an example built only on `libgenosdb` has no HTTP
  client, so this one mints its sample posts locally and paints a stable
  colour block per post. Nothing about pagination changes.
- **Cursors live for the session**, where the page persists them in
  `localStorage` between reloads.

Built **only** on the public artifact: `libgenosdb` + `include/genosdb.h`.

## Run

1. Get `libgenosdb` for your platform from a
   [GenosDB Native release](https://github.com/estebanrfp/gdb/releases/latest).
2. Build and run, pointing at it:

   ```sh
   GENOSDB_LIB_DIR=/path/to/lib cargo run --release
   ```

3. Press **Load sample posts**, then page with the buttons or just scroll.

`--relay ws://…` (repeatable) joins explicit relays instead of the
published list — handy against a local test relay.
