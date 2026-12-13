# File Drop — native peer of `examples/file-streaming.html`

A desktop file drop: pick a file here and it lands in every browser page
of the room; drop one on the page and it arrives here, ready to save.
Same room (`file-room`), same `file` channel, same payload — a binary
body plus a `{filename, type}` meta — with live progress bars in both
directions.

This is the **file pattern** — where cursor teaches plain channel
payloads, this one teaches `gdb_channel_send_file`: the library streams a
file from disk, the sender watches `fileSendProgress` ticks, and the
receiver watches `channelProgress` ticks — the meta arrives with the
first frame, so the filename shows before the bytes — followed by the
`channelMessage` delivery ([src/ffi.rs](src/ffi.rs) is the whole
surface).

## Run

1. Get `libgenosdb` for your platform from a
   [GenosDB Native release](https://github.com/estebanrfp/gdb/releases/latest).
2. Build and run, pointing at it:

   ```sh
   GENOSDB_LIB_DIR=/path/to/genosdb-native-<version>-<target>/lib cargo run --release
   ```

3. Browser side: serve this repository and open
   `examples/file-streaming.html` in a couple of windows.

`--relay ws://…` (repeatable) joins explicit relays instead of the
published list — handy against a local test relay.

## What to look at

- **The meta travels first**: the receiving side names the incoming bar
  before a single content byte lands — that is the metadata frame of the
  wire protocol at work.
- **Progress is per peer**: send with three windows open and three
  outgoing bars advance independently — delivery is per connection, not
  per broadcast.
- **`percent` speaks the browser's scale**: a 0..1 fraction, the same
  number the page's `onProgress` callback sees.
- **Nothing touches the graph**: files ride the ephemeral lane. Close
  everything and nothing replays — compare with the todolist, where the
  graph remembers.
