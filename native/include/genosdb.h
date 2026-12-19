/*
 * GenosDB Native — C ABI.
 *
 * Opaque handle + JSON-string surface. Every string is NUL-terminated UTF-8.
 * Strings RETURNED by the library are owned by the caller: release them with
 * gdb_free_string(). Functions returning int use 0 = success, -1 = failure;
 * gdb_last_error() (thread-local) carries the failure message. NULL inputs
 * are errors, never crashes.
 *
 * The event callback fires on a dedicated thread owned by the handle —
 * marshal to your main thread yourself.
 */
#ifndef GENOSDB_H
#define GENOSDB_H

#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct GdbHandle GdbHandle;

/* void callback(const char* event_json, void* user_data)
 * Every event carries "room": "app" (the browser's db.room — presence,
 * application channels, mesh) or "sync" (the graph plane; a channelMessage
 * there means a remote write was just applied). Examples:
 *   {"type":"peerAnnounced","room":"app","peerId":"..."}
 *   {"type":"channelOpen","room":"app","peerId":"...","label":"data"}
 *   {"type":"peerLeft","room":"app","peerId":"..."}
 *   {"type":"channelMessage","room":"sync","peerId":"...","channel":"syncGraph","bytes":123}
 *   {"type":"channelMessage","room":"app","channel":"cursor","peerId":"...",
 *    "bytes":17,"data":{...}}        <- channels YOU opened carry the payload
 *   {"type":"meshMessage","room":"app","from":"...","data":...}
 */
typedef void (*GdbEventCallback)(const char* event_json, void* user_data);

/* void callback(const char* peer_id, const char* kind,
 *               const uint8_t* packet, size_t len, void* user_data)
 * The media lane — the native `video.srcObject = stream`: one whole RTP
 * packet (wire format) per call, in arrival order, on ONE dedicated
 * thread. kind is "video" (VP8) or "audio" (Opus). The buffer is valid
 * only for the duration of the call; decode with your own codecs. */
typedef void (*GdbTrackCallback)(const char* peer_id, const char* kind,
                                 const unsigned char* packet, size_t len,
                                 void* user_data);

/* void callback(const char* peer_id, int width, int height,
 *               const uint8_t* rgb, size_t len, void* user_data)
 * The comfortable media lane: one decoded remote picture per call
 * (tightly packed RGB8, len == width*height*3), on ONE dedicated thread.
 * Paint it however you render; no codecs in your application. */
typedef void (*GdbVideoFrameCallback)(const char* peer_id, int width, int height,
                                      const unsigned char* rgb, size_t len,
                                      void* user_data);

/* Open a database and join its room.
 * cfg_json: {"name":"my-app","rtc":true,"relayUrls":["ws://..."],"password":"..."}
 *   name required. "rtc" carries the browser's shapes:
 *     true                                   — the default relay set,
 *                                              resolved at boot from the
 *                                              project's remote list (may
 *                                              block ≤5 s once per process;
 *                                              unreachable → no public
 *                                              signaling, still boots)
 *     {"relayUrls":[...]}                    — explicit relays
 *     {"cells":true}                         — Cellular Mesh, automatic size
 *     {"cells":{"cellSize":N},"relayUrls":…} — pinned size (peers of a room
 *                                              must agree on geometry)
 *   A top-level relayUrls wins over rtc's; with no rtc key the replica is
 *   local-only (the browser's no-rtc mode). password optional.
 *   "sm" carries the browser's Security Manager block, its own key names:
 *     {"privateKey":"<BIP-39 phrase, 0x key, or 0x key and root>",
 *      "superAdmins":["0x..."],"acls":true,"customRoles":{...},
 *      "governanceRules":[...]}
 *   Writes are then signed, incoming ops verified against the constitution,
 *   and governance (when rules are given) runs for the handle's lifetime.
 *   "storage":{"sqlite":"<path>"} persists the replica (GenosSRV's own
 *   schema): restored on open, saved every 5 s and on close — the
 *   browser's transparent persistence, a file underneath.
 * Returns NULL on error (gdb_last_error()). */
GdbHandle* gdb_open(const char* cfg_json);

/* Close: stops the event thread, leaves the room, frees the handle. */
void gdb_close(GdbHandle* h);

/* db.put(value, id?) — id may be NULL to auto-generate.
 * Returns the node id (free with gdb_free_string), or NULL on error. */
char* gdb_put(GdbHandle* h, const char* value_json, const char* id);

/* db.get(id) — returns {"id","value","edges","timestamp"} or NULL when the
 * node is absent (last error EMPTY) or on failure (last error set). */
char* gdb_get(GdbHandle* h, const char* id);

/* db.map(options) — opts_json may be NULL for "everything"; otherwise
 * {"query":{...},"field":"...","order":"asc"|"desc","$limit":N,
 *  "$after":"...","$before":"..."} (the browser's option names — the
 *  pagination operators carry the `$` the reference gives them; the bare
 *  spellings are still accepted).
 * Returns {"results":[...]} or NULL on error. */
char* gdb_map(GdbHandle* h, const char* opts_json);

/* void callback(const char* event_json, void* user_data)
 * One JSON per streaming-map notification:
 *   {"id","value","edges","timestamp","action"}
 * action: "initial" | "added" | "updated" | "removed"; value is null on
 * removed (deleted OR no longer matching the query). Fires on a dedicated
 * task of the handle's runtime — marshal to your own thread yourself. */
typedef void (*GdbMapCallback)(const char* event_json, void* user_data);

/* db.map(options, callback) — the reactive half: initial results arrive
 * through the callback first (action "initial", one call per node), then
 * every change the engine applies — local writes and remote ops alike —
 * query-filtered, bursts coalesced. No polling. opts_json as gdb_map's.
 * Returns a watch id (>0) for gdb_map_unwatch, or -1 on error. */
long long gdb_map_watch(GdbHandle* h, const char* opts_json,
                        GdbMapCallback callback, void* user_data);

/* db.get(id, callback) — the reactive read (genosdb 0.35.0). The callback
 * fires now with the node ({"id","value","edges","timestamp"}) or with
 * `null` when this peer does not hold it yet — the watch stays either way
 * and fires with the node when it arrives; again on every change with a
 * STRICTLY newer HLC timestamp; and finally with `null` when a node once
 * held is removed — the watch then ends by itself. Returns a watch id (>0)
 * for gdb_map_unwatch — the browser's `unsubscribe` — or -1 on error. */
long long gdb_get_watch(GdbHandle* h, const char* id,
                        GdbMapCallback callback, void* user_data);

/* subscription.unsubscribe() — no further calls for that watch (map or
 * get). */
int gdb_map_unwatch(GdbHandle* h, long long watch_id);

/* db.remove(id) */
int gdb_remove(GdbHandle* h, const char* id);

/* db.link(source, target) */
int gdb_link(GdbHandle* h, const char* source_id, const char* target_id);

/* db.unlink(source, target) — link's inverse (genosdb 0.26.0): removes the
 * directed edge, both nodes stay. No-op when the edge does not exist. */
int gdb_unlink(GdbHandle* h, const char* source_id, const char* target_id);

/* db.clear() — local only, does not broadcast. */
int gdb_clear(GdbHandle* h);

/* db.scope(field, values) — be in these parts of the graph and in no other
 * (genosdb 0.37.0): values_json is a JSON array. The replica leaves the
 * whole graph's room and the app room for good and syncs in one room per
 * value. To be in parts from the start, pass "scope": ["field", [values]]
 * in gdb_open's cfg_json. */
int gdb_scope(GdbHandle* h, const char* field, const char* values_json);

/* The sync layer's live counters as JSON:
 * {"digestGate":N,"deltaSent":N,"fullStateSent":N} — encounters answered
 * with nothing (identical digests), with just the missing changes, or with
 * the whole graph. Free with gdb_free_string. NULL on error. */
char* gdb_sync_stats(GdbHandle* h);

/* Discovery/liveness (the native db.room surface a headless peer needs). */
int gdb_announce(GdbHandle* h);
int gdb_resync(GdbHandle* h);
int gdb_connected_peers(GdbHandle* h);
/* room.peers() — JSON array of connected peer ids (free with gdb_free_string). */
char* gdb_peers(GdbHandle* h);
/* This peer's own 20-char session id (free with gdb_free_string). */
char* gdb_peer_id(GdbHandle* h);

/* Open an application channel — db.room.channel(name). Idempotent per
 * handle; channel names are UTF-8, max 12 bytes, and "@_"-prefixed names
 * belong to the transport. Messages peers send on it arrive through the
 * event callback as {"type":"channelMessage","room":"app","channel":name,
 * "peerId":...,"data":...} — data is parsed JSON when the payload is JSON,
 * a string when UTF-8, else {"encoding":"base64","base64":"..."}.
 * Channels stay open for the handle's lifetime. */
int gdb_channel_open(GdbHandle* h, const char* name);

/* Send JSON on an opened channel — channel.send(data). Reaches every
 * connected peer that has the channel open. */
int gdb_channel_send(GdbHandle* h, const char* name, const char* payload_json);

/* Send JSON to one peer or a list of them — channel.send(data, targets).
 * targets_json is a peer id string or a JSON array of ids; nobody else
 * sees the payload (how a page hands a newcomer the current state). */
int gdb_channel_send_to(GdbHandle* h, const char* name, const char* targets_json,
                        const char* payload_json);

/* Send a file on an opened channel — channel.sendFile(bytes, meta, targets).
 * Reads path from disk. meta_json may be NULL ({"filename","type"} derived
 * from the path); targets_json as in gdb_channel_send_to, NULL = everyone.
 * Send-side delivery ticks arrive as "fileSendProgress" events; receivers
 * see "channelProgress" ticks (percent, meta) and finally the
 * "channelMessage" carrying the bytes (base64) and the meta. */
int gdb_channel_send_file(GdbHandle* h, const char* name, const char* path,
                          const char* meta_json, const char* targets_json);

/* Send a mesh user message to the whole room — db.room.mesh.send(data):
 * TTL, dedup and bridge forwarding through the Cellular Mesh overlay.
 * Peers receive it as a "meshMessage" event. No-op outside cells mode. */
int gdb_mesh_send(GdbHandle* h, const char* data_json);

/* ── Security Manager ─────────────────────────────────────────────────
 * Available when the open cfg carried "sm". The browser's verbs:
 *   db.sm.put/get            →  gdb_sm_put / gdb_sm_get
 *   db.sm.map/remove         →  gdb_sm_map / gdb_sm_remove
 *   db.sm.acls.*             →  gdb_acls_set/grant/revoke/delete/permissions
 *   db.sm.assignRole         →  gdb_assign_role  (superadmin-gated) */

/* db.sm.put(value, id?) — store encrypted for the current identity.
 * Returns the node id (caller frees), NULL on error. */
char* gdb_sm_put(GdbHandle* h, const char* value_json, const char* id);

/* db.sm.get(id) — {"value":...,"decryptable":bool,"edges":[...]}; edges
 * come back in USER ids (genosdb 0.26.2: the internal SM prefix stripped,
 * directly reusable in gdb_sm_get and gdb_link/gdb_unlink). NULL + EMPTY
 * last error when absent. */
char* gdb_sm_get(GdbHandle* h, const char* id);

/* db.sm.map(options) — every secure record, ids and edges in USER form,
 * values decrypted where an envelope names this identity; opts_json as in
 * gdb_map (query/field/order/$limit — the reference's sm.map forwards no
 * cursors), NULL for everything. Returns {"results":[…]} like gdb_map,
 * each {"id","value","edges","timestamp","decryptable"} (caller frees);
 * NULL on error. */
char* gdb_sm_map(GdbHandle* h, const char* opts_json);

/* db.sm.remove(id) — delete a secure record by its USER id (the internal
 * prefix is added here, as the browser does). */
int gdb_sm_remove(GdbHandle* h, const char* id);

/* db.sm.acls.set(value, id?) — write a node owned by this identity. */
char* gdb_acls_set(GdbHandle* h, const char* value_json, const char* id);
int   gdb_acls_grant(GdbHandle* h, const char* id, const char* address,
                     const char* permission);
int   gdb_acls_revoke(GdbHandle* h, const char* id, const char* address);
int   gdb_acls_delete(GdbHandle* h, const char* id);
/* Permission map, or NULL + EMPTY last error when the node has no ACL. */
char* gdb_acls_permissions(GdbHandle* h, const char* id);

/* db.sm.assignRole(address, role, expiresAt?) — expires_at nullable.
 * Returns the assignment node id. */
char* gdb_assign_role(GdbHandle* h, const char* address, const char* role,
                      const char* expires_at);

/* new Wallet(phrase).address — the identity's checksummed address, without
 * opening anything. Accepts a BIP-39 phrase, a 0x key, or a 0x key and root. Caller
 * frees. */
char* gdb_sm_address(const char* private_key);

/* db.sm.encryptDataForCurrentUser(value) — returns the envelope as the
 * JSON STRING the reference passes around ({"iv","encrypted","type"});
 * store it inside any node. Caller frees. */
char* gdb_sm_encrypt(GdbHandle* h, const char* value_json);

/* db.sm.sign(value) — the envelope this identity signs for the ephemeral
 * channel, {"kind":"app","from","at","value","signature"}, as JSON. The
 * graph is for facts; a signed envelope says who is saying something now —
 * it labels, never decides nor persists. Caller frees; NULL on error or
 * without an sm identity. */
char* gdb_sm_sign(GdbHandle* h, const char* value_json);

/* db.sm.verify(envelope, maxAge) — the signer's address when the signature
 * holds and `at` lies within max_age_ms of now (0 = the reference's default,
 * 60000); NULL with an EMPTY last error when it verifies to nobody (not an
 * error — the reference's null). Authorship in time, never authorization.
 * Caller frees. */
char* gdb_sm_verify(const char* envelope_json, long long max_age_ms);

/* db.sm.decryptDataForCurrentUser(secret) — the plain value, or NULL with
 * an EMPTY last error when the envelope is someone else's (sealed, not an
 * error). One of this identity's own sealed under the root the session
 * lacks is NULL with the way out in the last error. Caller frees. */
char* gdb_sm_decrypt(GdbHandle* h, const char* secret_json);

/* ── The identity lifecycle (webauthn.html's flow, native names) ─────────
 * What protects the key natively is NOT WebAuthn: it is the OS credential
 * store (Keychain / Secret Service), an optional
 * passphrase (PBKDF2, the browser's own 200k iterations), and optionally
 * the machine's biometric gate. Same guarantee, reached natively. */

/* startNewUserRegistration + getMnemonicForDisplay in one call:
 * {"mnemonic":"twelve words…","address":"0x…"}. Show the words ONCE.
 * Caller frees. */
char* gdb_sm_generate(void);

/* protectCurrentIdentityWithWebAuthn, natively: store the identity (BIP-39
 * phrase, 0x key, or 0x key and root; a phrase is kept as its key and root) under
 * service/account. passphrase nullable — with one, the secret is encrypted
 * BEFORE it reaches the store. */
int gdb_vault_protect(const char* service, const char* account,
                      const char* private_key, const char* passphrase);

/* loginCurrentUserWithWebAuthn, natively: {"address","privateKey"} — hand
 * privateKey to gdb_open's sm block: the 0x key, followed by the
 * post-quantum root of an identity that came from a phrase. An entry
 * stored before 0.39.0 holds the key alone: ask for the phrase once and
 * call gdb_vault_protect again. NULL + error on wrong/missing passphrase.
 * Caller frees. */
char* gdb_vault_unlock(const char* service, const char* account,
                       const char* passphrase);

/* gdb_vault_unlock behind the machine's biometric gate (Touch ID);
 * `reason` is shown in the OS prompt. */
char* gdb_vault_unlock_biometric(const char* service, const char* account,
                                 const char* passphrase, const char* reason);

/* hasWebAuthnHardwareRegistration: 1 stored, 0 not, -1 bad input. */
int gdb_vault_status(const char* service, const char* account);

/* Forget the stored identity — idempotent. ⚠️ Without the phrase written
 * down at registration, unrecoverable. */
int gdb_vault_forget(const char* service, const char* account);

/* Register the room-event callback (once per handle). */
int gdb_set_event_callback(GdbHandle* h, GdbEventCallback callback, void* user_data);

/* ── Media ─────────────────────────────────────────────────────────────
 * The comfortable lane reads like the browser:
 *
 *   getUserMedia({audio,video}) + addStream   →  gdb_get_user_media(h, 1, 1)
 *   track.stop() + removeStream               →  gdb_media_stop(h)
 *   remote <video> painting                   →  gdb_set_video_callback(...)
 *   remote audio just playing                 →  gdb_media_play_audio(h)
 *
 * Register callbacks / enable playback BEFORE media arrives: a track picks
 * its lane when it opens. The power lane (bring your own codecs) is
 * gdb_set_track_callback (raw RTP in) + gdb_stream_add/write/remove
 * (encoded frames out). Camera capture uses ffmpeg (avfoundation/v4l2/
 * dshow) — install ffmpeg to send video; audio needs no extra install. */

/* getUserMedia + addStream in one call: opens camera (video=1) and/or
 * microphone (audio=1), encodes VP8/Opus, streams to every current and
 * future peer. Partial open is not an error; fails only if EVERY
 * requested device fails. Idempotent while capturing. */
int gdb_get_user_media(GdbHandle* h, int audio, int video);

/* Stop capturing and emitting: releases the devices, detaches senders,
 * renegotiates clean. Idempotent. */
int gdb_media_stop(GdbHandle* h);

/* What gdb_get_user_media actually opened — a JSON array the caller
 * frees: ["camera","microphone"], ["microphone"] when the camera failed
 * (a partial open is not an error), [] when nothing is capturing. */
char* gdb_media_sources(GdbHandle* h);

/* Decoded remote video (once per handle): ready-to-paint RGB frames. */
int gdb_set_video_callback(GdbHandle* h, GdbVideoFrameCallback callback,
                           void* user_data);

/* Speaker playback for remote audio: decoded and mixed onto the default
 * output at 48 kHz. -1 when no output device fits. */
int gdb_media_play_audio(GdbHandle* h);

/* The power lane — raw RTP in (once per handle; whole packets, wire
 * format, one dedicated thread), encoded frames out. kind: "video"|"audio". */
int gdb_set_track_callback(GdbHandle* h, GdbTrackCallback callback,
                           void* user_data);
int gdb_stream_add(GdbHandle* h);
int gdb_stream_write(GdbHandle* h, const char* kind, const unsigned char* data,
                     size_t len, unsigned long long duration_us);
int gdb_stream_remove(GdbHandle* h);

/* Thread-local message for the last failing call; empty after successes.
 * Do NOT free. */
const char* gdb_last_error(void);

/* Library version; do NOT free. */
const char* gdb_version(void);

/* Release a string returned by this library (NULL is a no-op). */
void gdb_free_string(char* s);

#ifdef __cplusplus
}
#endif

#endif /* GENOSDB_H */
