# Voice — native peer of `examples/audio-streaming.html`

Voice both ways between browser tabs and this desktop window. Same room
(`audio-room`), same control channel (`audiocontrol`): *Start Streaming*
on the page and its voice plays on these speakers; *Start* here and this
machine's microphone reaches every tab. **No codecs in this code** — the
library captures, encodes (Opus), decodes and mixes.

This is the **media pattern, voice only** — the smallest possible media
app ([src/ffi.rs](src/ffi.rs) is the whole surface):

| browser | here |
|---|---|
| `getUserMedia({audio: true})` + `addStream` | `gdb_get_user_media(h, 1, 0)` |
| `track.stop()` + `removeStream` | `gdb_media_stop(h)` |
| remote audio just playing | `gdb_media_play_audio(h)` |

## Run

1. Get `libgenosdb` for your platform from a
   [GenosDB Native release](https://github.com/estebanrfp/gdb/releases/latest). Voice needs no extra install — no ffmpeg required.
2. Build and run, pointing at it:

   ```sh
   GENOSDB_LIB_DIR=/path/to/genosdb-native-<version>-<target>/lib cargo run --release
   ```

3. Browser side: serve this repository and open
   `examples/audio-streaming.html`, press *Start Streaming*.

`--relay ws://…` joins explicit relays instead of the published list. On
macOS, launch from a terminal with Microphone permission — the first
*Start* triggers the dialog. `GENOSDB_TRACE=1` prints device diagnostics.

## What to look at

- **A voice appears as a card when its `trackAdd audio` arrives** — the
  page's per-peer `<audio>` element, made visible.
- **The mixing bus**: several peers streaming at once mix onto the
  speakers exactly like multiple `<audio>` elements would — per-peer ring
  buffers, silence on underrun, oldest-dropped on overrun.
- **Stop is the page's own protocol**: the `{action:"stop_stream"}`
  farewell on `audiocontrol` clears this peer's card everywhere at once.
