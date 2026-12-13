# Capabilities — native artifacts vs the browser API

**Normative for the release this folder describes** (its version is in the
[README](../README.md)). ✓ = supported today, ✗ = not
yet exposed in that artifact (the engine may already implement it — the gap
is the public surface, and this table is the expansion roadmap). Pick the
artifact whose column covers your spec.

| Capability | Browser (`genosdb` npm) | CLI (`genosdb`) | C ABI (`libgenosdb`) | UniFFI (Swift/Kotlin/Python) |
|---|---|---|---|---|
| Open a database / join its room (name, relays, password) | ✓ | ✓ | ✓ | ✓ |
| Local-only replica (no networking) | ✓ (`rtc: false`) | ✓ (`--local`) | ✓ (no `rtc` key and no `relayUrls`) | ✓ (empty `relayUrls`) |
| `put` / `get` / `remove` / `link` / `unlink` / `clear` | ✓ | ✓ (no `clear`) | ✓ | ✓ |
| Scope — a replica in parts of the graph (`db.scope`) | ✓ | ✓ (`--scope`, RPC `scope`) | ✓ (`"scope"` in the open cfg, `gdb_scope`; the per-part room — presence and channels of one part — is not exposed yet) | ✓ (`scopeJson` at open, `scope()`) |
| `map` one-shot queries (filter, field, order, limit, cursors) | ✓ | ✓ (filter; sort/page client-side) | ✓ | ✓ |
| Reactive `get(id, callback)` | ✓ | ✗ | ✓ (`gdb_get_watch` — waits for a node not held yet, fires on strictly newer changes, ends on removal) | ✗ |
| `map` streaming (live change callback) | ✓ | ✓ (`watch`) | ✓ (`gdb_map_watch`/`gdb_map_unwatch` — initial-first, `added`/`updated`/`removed`, query-filtered, no polling) | ✗ (planned) |
| Room events (peer join/leave/seen/lost) | ✓ | ✓ (`serve --rpc` pushes `peer-join` / `peer-leave` / `peer-lost`, sync plane only) | ✓ (event callback, both planes tagged `"room":"app"\|"sync"`) | ✗ |
| Cellular Mesh (sealed topology, `mesh:state`) | ✓ | ✓ (`--cells`, `--cell-size`) | ✓ (`"rtc":{"cells":true\|{"cellSize":N}}`; `meshState`/`meshPeerState` events) | ✗ |
| Mesh user messages (`mesh.send` / receive) | ✓ | ✗ | ✓ (`gdb_mesh_send` + `meshMessage` events) | ✗ |
| Application channels (`room.channel(type)`) | ✓ | ✗ | ✓ (`gdb_channel_open`/`gdb_channel_send`/`gdb_channel_send_to` — broadcast or addressed to one peer or a list; payloads arrive parsed through the event callback) | ✗ |
| File transfer (send / progress) | ✓ | ✗ | ✓ (`gdb_channel_send_file`, to everyone or to `targets`; `fileSendProgress`/`channelProgress` events, meta on delivery) | ✗ |
| Media streams (audio/video) | ✓ | ✗ | ✓ (`gdb_get_user_media`/`gdb_media_stop`; decoded receive via `gdb_set_video_callback` + `gdb_media_play_audio`; raw RTP + `gdb_stream_*` for bring-your-own codecs) | ✗ |
| Security Manager (identity, roles, ACLs, governance) | ✓ | ✓ (`--sm-key`, `--super-admin`, `--acls`, `--roles`, `--governance`; `smPut`/`smGet`/`smEncrypt`/`smDecrypt` over RPC) | ✓ (`"sm":{…}` in the open cfg — browser key names; `gdb_sm_put`/`gdb_sm_get`/`gdb_sm_map`/`gdb_sm_remove` (envelope encryption since genosdb 0.28: cryptographic read revocation), `gdb_acls_*`, `gdb_assign_role`, `gdb_sm_generate` + the `gdb_vault_*` identity lifecycle (OS credential store, optional biometric gate); governance rules run for the handle's lifetime) | ✗ |
| Signed values for ephemeral channels (`sm.sign` / `sm.verify`) | ✓ | ✗ | ✓ (`gdb_sm_sign`/`gdb_sm_verify` — authorship in time, never authorization) | ✗ |
| Persistent storage | ✓ (OPFS/IndexedDB) | ✓ (`--sqlite <path>`) | ✓ (`"storage":{"sqlite":path}` — restored on open, saved on a 5 s tick and on close; GenosSRV-compatible schema) | ✗ (in-memory) |
| Wire compatibility (sync, signaling, encryption, mesh) | reference | ✓ | ✓ | ✓ |

## Reading the table

- **Wire compatibility is uniform**: every artifact embeds the same engine;
  what varies is which controls each surface exposes.
- **The CLI covers the data and security surface** — SM, cells, SQLite
  persistence and live `watch` are all reachable. For any language,
  `serve --rpc` (JSON-RPC over stdio) is the shortest path to a native peer
  with zero linking. Channels, files, media, mesh messages and signed
  values need the C ABI.
- **The C ABI is the deepest event surface** — the full room event stream
  (including `meshState` / `meshPeerState` and `peerType`) crosses the
  boundary as JSON.
- Gaps marked ✗ are staged expansions of the public surface, not protocol
  limitations.
