# Thermostat — native peer of `examples/thermostat.html`

One shared node, and the reactive read that watches it.

The whole state of the thermostat is a single node, `shared-thermostat`, in
the room `thermostat-sync`:

```json
{ "type": "thermostat", "target_temperature": 21, "has_leaf": false, "away": false, "updatedAt": … }
```

Turning the dial in any window — browser or native — is one `db.put` on
that node, and every other window follows through `db.get(id, callback)`:
the reactive half of `get`, which this example brought into the C ABI as
`gdb_get_watch`. Its contract is the browser's:

- a node this peer does not hold yet fires the callback with `null`, and
  the watch stays: it fires with the node when it arrives;
- later changes arrive only when their clock is STRICTLY newer;
- a removal delivers one final `null` and the watch ends by itself.

What is NOT shared is the room's temperature: the page simulates it
locally every 500 ms, drifting half a degree toward the target, and derives
the leaf (comfort range 19–23 °C) and the HVAC state from that — so two
windows agree on the target and disagree, harmlessly, on the ambient.
Only user actions write.

The dial is the page's own SVG geometry repainted: 300° of ticks at the
page's offset, the ambient reading large in the centre, the target readout
with ± below it, heating in orange, cooling in blue, the leaf, and AWAY
across the dial when nobody is home. Drag around the dial to set the
target (rounded to 0.5 °C, clamped to 10–30).

On a fresh room this peer does what the page does: the first call says
the node is not here yet, the defaults are written, and the same watch
delivers them and every change after.

Built **only** on the public artifact: `libgenosdb` + `include/genosdb.h`.

## Run

1. Get `libgenosdb` for your platform from a
   [GenosDB Native release](https://github.com/estebanrfp/gdb/releases/latest).
2. Build and run, pointing at it:

   ```sh
   GENOSDB_LIB_DIR=/path/to/lib cargo run --release
   ```

3. Open `examples/thermostat.html` beside it and turn either dial.

`--relay ws://…` (repeatable) joins explicit relays instead of the
published list — handy against a local test relay.
