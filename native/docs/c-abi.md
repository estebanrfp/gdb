# The C ABI — `libgenosdb`

One opaque handle, a JSON-string surface, and four rules. Language
neutrality is chosen over raw speed on purpose: every language reaches C
strings; hot paths can gain binary variants later without breaking this
contract.

## The four rules

1. **Strings** are NUL-terminated UTF-8. Every string the library RETURNS is
   owned by the caller and must be released with `gdb_free_string`. (Two
   exceptions own themselves: `gdb_version` and `gdb_last_error`.)
2. **Errors**: functions returning `int` use `0` success / `-1` failure;
   pointer-returning functions use `NULL`. The failure message is
   `gdb_last_error()` — thread-local, valid until the next failing call on
   that thread. `gdb_get` returning `NULL` with an EMPTY last error means
   "absent", not "failed".
3. **`NULL` inputs are errors, never crashes.** No panic ever crosses the
   boundary.
4. **The event callback fires on a dedicated thread** owned by the handle.
   Embedders marshal to their own main thread themselves.

## Functions

```c
typedef struct GdbHandle GdbHandle;
typedef void (*GdbEventCallback)(const char* event_json, void* user_data);
typedef void (*GdbMapCallback)(const char* event_json, void* user_data);
typedef void (*GdbTrackCallback)(const char* peer_id, const char* kind,
                                 const unsigned char* packet, size_t len,
                                 void* user_data);
typedef void (*GdbVideoFrameCallback)(const char* peer_id, int width, int height,
                                      const unsigned char* rgb, size_t len,
                                      void* user_data);

const char* gdb_version(void);                       // static, never freed
const char* gdb_last_error(void);                    // thread-local, never freed
void        gdb_free_string(char* s);                // release any returned string

GdbHandle*  gdb_open(const char* cfg_json);          // NULL on error
void        gdb_close(GdbHandle* h);                 // stops events, leaves the room

char*       gdb_put(GdbHandle*, const char* value_json, const char* id /*nullable*/);
char*       gdb_get(GdbHandle*, const char* id);     // node JSON, NULL = absent
char*       gdb_map(GdbHandle*, const char* opts_json /*nullable*/);
long long   gdb_get_watch(GdbHandle*, const char* id,        // db.get(id, callback)
                          GdbMapCallback, void* user_data);
long long   gdb_map_watch(GdbHandle*, const char* opts_json /*nullable*/,
                          GdbMapCallback, void* user_data);
int         gdb_map_unwatch(GdbHandle*, long long watch_id); // map AND get watches
int         gdb_remove(GdbHandle*, const char* id);
int         gdb_link(GdbHandle*, const char* source_id, const char* target_id);
int         gdb_unlink(GdbHandle*, const char* source_id, const char* target_id);
int         gdb_clear(GdbHandle*);                   // local only, does not broadcast; resets the sync watermark — peers send the graph back
char*       gdb_sync_stats(GdbHandle*);              // {"digestGate":N,"deltaSent":N,"fullStateSent":N} — the sync layer's live counters
int         gdb_scope(GdbHandle*, const char* field, const char* values_json); // db.scope — be in parts of the graph

int         gdb_announce(GdbHandle*);                // re-announce (discovery)
int         gdb_resync(GdbHandle*);                  // re-ask peers for state
int         gdb_connected_peers(GdbHandle*);         // count, -1 on error
char*       gdb_peers(GdbHandle*);                   // JSON array of peer ids — the SYNC plane (the browser's getPeers() is the app room; same set, except a GenosSRV run without --room)

int         gdb_channel_open(GdbHandle*, const char* name);
int         gdb_channel_send(GdbHandle*, const char* name, const char* payload_json);
int         gdb_channel_send_to(GdbHandle*, const char* name, const char* targets_json,
                                const char* payload_json);   // channel.send(data, targets)
int         gdb_channel_send_file(GdbHandle*, const char* name, const char* path,
                                  const char* meta_json /*nullable*/,
                                  const char* targets_json /*nullable*/);
int         gdb_mesh_send(GdbHandle*, const char* data_json);
char*       gdb_peer_id(GdbHandle*);         // own 20-char session id

int         gdb_get_user_media(GdbHandle*, int audio, int video);
int         gdb_media_stop(GdbHandle*);
char*       gdb_media_sources(GdbHandle*);   // JSON array: what opened
int         gdb_media_play_audio(GdbHandle*);
int         gdb_set_video_callback(GdbHandle*, GdbVideoFrameCallback, void*); // once per handle
int         gdb_set_track_callback(GdbHandle*, GdbTrackCallback, void*);      // once per handle
int         gdb_stream_add(GdbHandle*);
int         gdb_stream_write(GdbHandle*, const char* kind,
                             const unsigned char* data, size_t len,
                             unsigned long long duration_us);
int         gdb_stream_remove(GdbHandle*);

int         gdb_set_event_callback(GdbHandle*, GdbEventCallback, void* user_data); // once per handle

char*       gdb_sm_put(GdbHandle*, const char* value_json, const char* id /*nullable*/);
char*       gdb_sm_get(GdbHandle*, const char* id);
char*       gdb_sm_map(GdbHandle*, const char* opts_json /*nullable*/);   // db.sm.map
int         gdb_sm_remove(GdbHandle*, const char* id);                   // db.sm.remove
char*       gdb_acls_set(GdbHandle*, const char* value_json, const char* id /*nullable*/);
int         gdb_acls_grant(GdbHandle*, const char* id, const char* address,
                           const char* permission);
int         gdb_acls_revoke(GdbHandle*, const char* id, const char* address);
int         gdb_acls_delete(GdbHandle*, const char* id);
char*       gdb_acls_permissions(GdbHandle*, const char* id);
char*       gdb_assign_role(GdbHandle*, const char* address, const char* role,
                            const char* expires_at /*nullable*/);
char*       gdb_sm_address(const char* private_key);   // no handle needed
char*       gdb_sm_encrypt(GdbHandle*, const char* value_json);
char*       gdb_sm_decrypt(GdbHandle*, const char* secret_json);
char*       gdb_sm_sign(GdbHandle*, const char* value_json);                // db.sm.sign
char*       gdb_sm_verify(const char* envelope_json, long long max_age_ms); // db.sm.verify — no handle needed
char*       gdb_sm_generate(void);                     // no handle needed
int         gdb_vault_protect(const char* service, const char* account,
                              const char* private_key, const char* passphrase);
char*       gdb_vault_unlock(const char* service, const char* account,
                             const char* passphrase);
char*       gdb_vault_unlock_biometric(const char* service, const char* account,
                                       const char* passphrase, const char* reason);
int         gdb_vault_status(const char* service, const char* account);
int         gdb_vault_forget(const char* service, const char* account);
```

## Shapes

- `gdb_open` config: `name` required, plus the browser's `rtc` shapes —
  `true` (the default relay set, resolved at boot from the project's
  published list — explicit `relayUrls` never contact it; the first open
  of a process may wait up to 5 s for it, and if it cannot be read the
  handle opens anyway, with no public signaling),
  `{"relayUrls":[…]}` (explicit relays),
  `{"cells":true}` (Cellular Mesh, automatic size),
  `{"cells":{"cellSize":N}}` (pinned — the peers of a room must agree on
  geometry), `{"turnConfig":[{"urls":…,"username":…,"credential":…}]}` (the
  browser's `RTCIceServer` list, appended to the STUN defaults exactly as
  GenosRTC concatenates them). A top-level `relayUrls` wins over rtc's — an
  alias the browser ignores, read here for convenience — and connects to
  those relays even with no `rtc` key; with neither, or `"rtc":false` and
  no `relayUrls`, the replica is local-only. `password` gates the room exactly as in the
  browser. `"scope":["field",[values]]` puts the replica in parts of the
  graph from the start (see [Scope](#scope)). `"storage":{"sqlite":"<path>"}` persists the replica in
  GenosSRV's own schema — restored on open (a restarted peer serves what
  it knew), saved every 5 s and on close: the browser's transparent
  persistence, a file underneath.
- `gdb_get` returns `{"id","value","edges","timestamp"}`, plus `meta` —
  the authorship receipt — on a node written with the Security Manager;
  `gdb_map` rows are the same shape.
- `gdb_get_watch` is the browser's reactive `db.get(id, callback)`, term
  for term: the callback fires now with the node, or with `null` when this
  peer does not hold it yet — the watch stays either way and fires with
  the node when it arrives; again on every change with a strictly newer
  HLC timestamp (echoes stay silent); and finally with `null` when a node
  once held is removed, after which the watch ends by itself. The returned
  id (>0) is the browser's `unsubscribe`: pass it to `gdb_map_unwatch`;
  `-1` is an error.
- `gdb_map` options mirror the browser's: `{"query":{…},"field":…,
  "order":"asc"|"desc","$limit":N,"$after":…,"$before":…}` — the
  pagination operators carry the `$` the reference gives them (the bare
  spellings are still read); an absent `order` sorts ascending, as the
  browser's `map()` defaults it. `NULL` means "everything". Returns
  `{"results":[…]}`.
- `gdb_put` returns the node id (auto-generated when `id` is `NULL`).

## Scope

`gdb_scope(field, values_json)` is the browser's `db.scope(field, values)`:
the replica is in those parts of the graph and in no other. Each value is
a sync room of its own, where the nodes whose value carries `field` with
that value — one value, or a list of them — are synced among the replicas
that are in it; replicas that share no value are never connected.
`"scope":["field",[values]]` in the open cfg states it from the start, and
the replica then never joins the room of the whole graph. Call `gdb_scope`
again whenever the parts change: leaving a part deletes nothing, and the
scope is not persisted.

A scoped replica gives up what the browser's gives up
([Scope](../../docs/genosdb-scope.md), "Known limits"): it never meets a
replica without a scope nor the Fallback Server, granted roles do not
travel, and there is no app room — on a scoped handle `gdb_channel_*`,
`gdb_mesh_send`, media and the `"room":"app"` events have no network (the
browser's per-part room, `db.rooms.get(value).room`, is not exposed through
C yet). `gdb_peers` and `gdb_connected_peers` count the peers of the parts
this replica is in.

## Application channels

`gdb_channel_open(name)` is the native `db.room.channel(name)` — idempotent
per handle; names are UTF-8, max 12 bytes, `@_`-prefixed names belong to
the transport. Once open, peers' messages on it arrive through the event
callback as `channelMessage` events carrying the payload: `data` is parsed
JSON when the payload is JSON, a string when UTF-8, otherwise
`{"encoding":"base64","base64":"…"}`. `gdb_channel_send(name, json)`
reaches every connected peer with the channel open;
`gdb_channel_send_to(name, targets_json, json)` is the browser's
`channel.send(data, targets)` — one peer id or a JSON array of them, and
nobody else sees the payload (how a page hands a newcomer the current
state on `peer:join`). Channels live for the handle's lifetime. Channel traffic never touches the graph — it is the
ephemeral lane (cursors, typing indicators, game state).

`gdb_channel_send_file(name, path, meta_json, targets_json)` is the browser's
`channel.sendFile(bytes, meta, targets)`: it reads `path` from disk and streams it.
`meta_json` may be `NULL` — the meta then derives from the path
(`{"filename": …, "type": "application/octet-stream"}`); `targets_json` as
in `gdb_channel_send_to`, `NULL` for everyone. The sender
observes delivery through `fileSendProgress` events (one per frame per
target peer); the receiver gets `channelProgress` ticks — meta included
from the first frame, so the filename is known before the bytes — and
finally the `channelMessage` carrying the whole payload (base64) and the
meta. `percent` in both events is the browser's own `onProgress` scale, a
0..1 fraction. The payload crosses the callback as one JSON string, so
very large files pay a base64 copy — comfortable for documents and media,
not for gigabytes.

## Media

The comfortable lane reads like the browser. `gdb_get_user_media(h,
audio, video)` is `getUserMedia({audio, video})` + `db.room.addStream` in
one call: camera (via ffmpeg — install it to send video; `avfoundation`
/ `v4l2` underneath) and microphone captured, encoded (VP8 /
Opus) inside the library, streaming to every current and future peer. A
partial open is not an error — a camera without a microphone still
streams, and `gdb_media_sources` returns what actually opened (honest
UI: an OS-level camera permission block shows up there). `gdb_media_stop` is `track.stop()` + `removeStream`. On the
receiving side, `gdb_set_video_callback` hands remote video over as
decoded, ready-to-paint RGB frames (one dedicated thread; no JSON on the
hot path), and `gdb_media_play_audio` mixes every remote voice onto the
default output at 48 kHz — what a browser `<video>` element does by
itself. Register callbacks and enable playback BEFORE media arrives: a
track picks its lane when it opens (`trackAdd` announces it).

The power lane brings your own codecs: `gdb_set_track_callback` delivers
whole wire-format RTP packets per remote track, and `gdb_stream_add` /
`gdb_stream_write` (one encoded VP8 frame or Opus packet per call, with
its duration) / `gdb_stream_remove` emit — the room owns negotiation,
packetization and fan-out.

## Security Manager

The browser's `sm: { … }` block rides the open cfg with its own key
names — `privateKey` (a BIP-39 phrase or a `0x` key; same words, same
address as the page), `superAdmins` (the room's constitution),
`acls: true`, `customRoles` (replaces the RBAC table wholesale — every
peer of a room must verify with the same table), and `governanceRules`
(the engine runs them on the reference's 4-second cycle for the handle's
lifetime). Once configured, every write is signed and every incoming op
verified — exactly the browser's zero-trust flow. The verbs mirror
`db.sm`: `gdb_sm_put`/`gdb_sm_get` (the encrypted store, in the envelope format of
genosdb 0.28:
each record seals under a per-node content key wrapped once per authorized
reader; `gdb_acls_grant` on an encrypted record wraps one more envelope —
every level includes read — and `gdb_acls_revoke` ROTATES the key,
re-encrypting for the remaining readers only, so revocation is
cryptographic, not advisory —
`sm_get` returns `{"value":…,"decryptable":bool,"edges":[…]}`, edges in
USER ids; and the ids `gdb_sm_put` hands out resolve in
`gdb_link`/`gdb_unlink` — an exact graph match wins, the SM node is the
fallback, resolved on the writing peer), `gdb_sm_map` (`db.sm.map`: every
secure record with ids and edges in USER form, values decrypted where an
envelope names this identity, then the same engine as `gdb_map` over the
DECRYPTED values — `query`, `field`, `order`, `$limit`; returns
`{"results":[…]}`, each row carrying `decryptable`) and `gdb_sm_remove`
(`db.sm.remove`: the internal prefix is added for you), the `gdb_acls_*`
family, and `gdb_assign_role` (superadmin-gated by every verifier).
`gdb_acls_grant`, `gdb_acls_revoke` and `gdb_assign_role` normalise the
address to EIP-55 — 40 hex digits in any case, `0x` optional — and refuse
anything else, except `gdb_acls_revoke`, which removes text that is not an
address as written.
The identity is fixed per handle — the `sm` block of the open cfg names
it, and a session change is a new handle: the browser's `login` /
`clearSecurity` are session UI, which a native process does not have.
`gdb_sm_address` is the address the browser derives from the same phrase — validate an identity
before opening. The identity LIFECYCLE — webauthn.html's flow — is the
`gdb_sm_generate` + `gdb_vault_*` family: generate mints a new identity
(mnemonic shown once), the vault stores it in the OS credential store
(Keychain on macOS, Secret Service on Linux) with an optional
PBKDF2 passphrase and an optional biometric gate. What protects the key
natively is NOT WebAuthn, and the docs say so — same guarantee (never at
rest in the clear), reached the way a native app can reach it. `gdb_sm_encrypt`/`gdb_sm_decrypt` are the page's
`encryptDataForCurrentUser`/`decryptDataForCurrentUser`: the envelope is
a JSON **string** (`{"iv","encrypted","type"}`) stored inside ordinary
nodes — public fields travel in the clear beside it, and a foreign
envelope decrypts to NULL-with-empty-error (sealed, not failed).
`gdb_sm_sign`/`gdb_sm_verify` are `db.sm.sign`/`db.sm.verify`, for what
travels on an ephemeral channel: sign returns the envelope this identity
signs, `{"kind":"app","from","at","value","signature"}` — it says who is
saying something now; it labels, and never decides nor persists. Verify
returns the signer's address when the signature holds and `at` lies within
`max_age_ms` of now (`0` is the browser's default, 60000), or
NULL-with-empty-error when it verifies to nobody. Authorship in time,
never authorization.

## The event stream

`gdb_set_event_callback` may be registered once per handle (`-1` if already
registered). Every event carries `"room": "app"` (the browser's `db.room` —
presence, application channels, mesh) or `"room": "sync"` (the graph plane;
a `channelMessage` there means a remote write was just applied — the cheap
"re-read now" signal). Each callback delivers one JSON object:

```jsonc
{"type":"peerAnnounced","peerId":"…"}
{"type":"channelOpen","peerId":"…","label":"…","peerType":"superpeer"|null}
{"type":"peerLeft","peerId":"…"}
{"type":"peerLost","peerId":"…"}          // the bye beacon — the browser's peer:lost
{"type":"channelMessage","peerId":"…","channel":"…","bytes":123,
 "data":…,"meta":{…}?}
{"type":"channelProgress","peerId":"…","channel":"…","percent":0.5,
 "meta":{…}?}
{"type":"fileSendProgress","peerId":"…","channel":"…","percent":0.5}
{"type":"meshMessage","from":"…","data":…}
{"type":"meshState","epoch":N,"cellId":"…","isBridge":bool,
 "bridges":[…],"totalCells":N,"cellSize":N,"dynamicTTL":N,"roster":[…]}
{"type":"meshPeerState","id":"…","cell":"…","bridges":[…],"timestamp":ms}
{"type":"trackAdd","peerId":"…","kind":"video"|"audio"}
{"type":"trackPackets","peerId":"…","kind":"…","count":N}
{"type":"unhandledChannel","peerId":"…","channel":"…","cells":bool}
```

`peerType` is the kind the remote declared in its offer (`"superpeer"` for
GenosSRV, `"native"` for native peers) — informational, never a trust
signal, and only the answering side of a dial learns it (that asymmetry is
the protocol's own). Node-level change events are `gdb_map_watch` — the browser's
`db.map(options, callback)`, its reactive half: the initial results arrive
through the callback first (`action: "initial"`, one call per node), then
every change the engine applies, local and remote alike, as
`{"id","value","edges","timestamp","action"}` with `added` / `updated` /
`removed` (`value` null on removed — deleted or no longer matching).
Query-filtered by the engine, bursts coalesced, no polling anywhere.
`gdb_map_unwatch` is `unsubscribe()`.

## Lifecycle

`gdb_close` stops the event thread, leaves the room (a clean goodbye peers
act on immediately), and frees the handle. The handle must not be used
afterwards; `gdb_close(NULL)` is a no-op.
