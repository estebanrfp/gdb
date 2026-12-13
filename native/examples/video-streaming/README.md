# Video — native peer of `examples/video-streaming.html`

A video call where one participant is a browser tab and another is this
desktop window. Same room (`video-room`), same control channel
(`videocontrol`), same behaviour: *Start Streaming* on the page and its
camera paints here, its voice on these speakers; *Start* here and this
machine's camera appears on every page. **No codecs in this code** — the
library captures (ffmpeg + the OS audio API), encodes, decodes and
mixes; this app is tiles and two buttons.

This is the **media pattern, comfortable lane** — the browser flow, verb
for verb ([src/ffi.rs](src/ffi.rs) is the whole surface):

| browser | here |
|---|---|
| `getUserMedia({audio,video})` + `addStream` | `gdb_get_user_media(h, 1, 1)` |
| `track.stop()` + `removeStream` | `gdb_media_stop(h)` |
| painting a remote `<video>` | `gdb_set_video_callback` — decoded RGB frames |
| remote audio just playing | `gdb_media_play_audio(h)` |

## Run

1. Get `libgenosdb` for your platform from a
   [GenosDB Native release](https://github.com/estebanrfp/gdb/releases/latest), and install **ffmpeg** (camera capture; audio-only works
   without it).
2. Build and run, pointing at it:

   ```sh
   GENOSDB_LIB_DIR=/path/to/genosdb-native-<version>-<target>/lib cargo run --release
   ```

3. Browser side: serve this repository and open
   `examples/video-streaming.html`, press *Start Streaming*.

`--relay ws://…` joins explicit relays instead of the published list. On
macOS, launch from a terminal that has Camera/Microphone permission
(System Settings → Privacy & Security) — the first *Start* triggers the
permission dialog. `GENOSDB_TRACE=1` prints the library's device
diagnostics to stderr.

## What to look at

- **A tile appears when media arrives, not when a peer joins** — the
  page creates its `<video>` on `stream:add`; here the cue is the
  `trackAdd` event. Same rule, both worlds.
- **Honest capture**: `gdb_media_sources` reports what actually opened —
  block the camera in the OS and the status says so while the microphone
  keeps streaming (a partial open is not an error).
- **Stop is a protocol, not a disappearance**: *Stop* sends the page's
  own `{action:"stop_stream"}` farewell on `videocontrol`, and every
  side drops the tile at once.
