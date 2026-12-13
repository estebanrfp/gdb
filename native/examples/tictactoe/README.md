# Tic Tac Toe — native peer of `examples/tictactoc.html`

The odd one out: **this example never writes to the graph.**

A match is not state worth persisting — it is a conversation between two
peers that ends when they stop playing. So the whole game rides one
ephemeral room channel, `gamesync`, with three kinds of message:

- `role` — "I took X", so the other side becomes O
- `state` — board, turn and winner after a move
- `reset` — start again, on both boards

Which makes it the smallest possible showing of the other half of GenosDB:
`db.room.channel(name)` is a peer-to-peer data channel with no server in the
middle, usable **on its own**, with the database sitting this one out
entirely. Every other example here is about the graph; this one is about the
wire.

A late joiner is caught up by the `peer:join` handler re-broadcasting the
board, exactly as the page does (the block editor, whose page addresses the
newcomer alone, uses `gdb_channel_send_to` for that instead).
And because nothing is persisted, closing both windows ends the match: there
is no game to come back to, which is the honest behaviour for what this is.

Pick a side and the other window automatically takes the opposite one. The
mark you are about to place shows as a ghost under the pointer, and the
winning line is drawn through the three that made it.

Built **only** on the public artifact: `libgenosdb` + `include/genosdb.h` —
eight functions, not even the string deallocator: this app never receives a
library-allocated string.

## Run

1. Get `libgenosdb` for your platform from a
   [GenosDB Native release](https://github.com/estebanrfp/gdb/releases/latest).
2. Build and run, pointing at it:

   ```sh
   GENOSDB_LIB_DIR=/path/to/lib cargo run --release
   ```

3. Open `examples/tictactoc.html` beside it, take the other side, and play
   browser against native.

`--relay ws://…` (repeatable) joins explicit relays instead of the
published list — handy against a local test relay.
