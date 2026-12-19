# Migration Guide: from `new GDB()` to `await gdb(...)`

This guide helps you migrate from the class-based API (`new GDB()`) to the new async factory function (`await gdb(...)`). It covers key changes, before/after examples, Security Manager (SM) integration, and common pitfalls.

---

## Version upgrade notes

Changes between engine versions are documented in the [CHANGELOG](CHANGELOG.md). Run one version per room, and the latest: every release is the only one that carries every fix, and since 0.34.0 peers on different versions refuse each other's live writes until they rejoin — an app loading the engine from the CDN at `@latest` needs nothing, an app bundling it from npm updates every build of the room together. One caution for CDN apps: the engine resolves its plugins (`sm.min.js` and the rest) beside the URL it was loaded from, and a browser caches each file for a week — a cache-buster on `index.min.js` alone refreshes the core and leaves a cached plugin of the previous release beside it. Load `@latest` plain, or pin a version (`genosdb@0.36.0/dist/index.min.js`) and bump it with the engine. Releases that ask for more than updating:

- **0.39.0** — post-quantum envelopes (hybrid v3 for readers, symmetric v4 for the owner) and a post-quantum root derived from the phrase. Peers that only read v2 cannot open a v3 or v4 envelope, nor a v4 field: update a room's peers together, GenosDB Native 0.2.0 with them — a peer left on an earlier release reports such an envelope as `sealed before 0.36.0 — re-save the record`, and what it needs is the update. Redeploy the Fallback Server (GenosSRV 0.12.5): one still on 0.12.4 accepts signatures that 0.39.0 browsers refuse — sent as an object, `{r, s, v}`, or written in any form but the one every engine writes. Nothing to migrate in stored data: v2 envelopes and v3 fields keep opening — a v3 field stays under the private key until the app seals it again with `encryptDataForCurrentUser`. Each person signs in once with their phrase on the new release — a passkey from an earlier release holds the private key alone, never the root — and, in a passkey app, protects the passkey again: from then on it keeps the root, and the session publishes its ML-KEM key. Until then a passkey session works classically — no ML-KEM key, its own envelopes in v2, v3 fields — and a v3 or v4 envelope or a v4 field that reaches it stays closed: `db.sm.get` answers `decrypted: false`, and `put`, `grant`, `revoke` and a v4 field raise an error that names that way out. An app finds such a session by sealing any value: `encryptDataForCurrentUser` returns `"type":"aes-gcm-self-ssm-v3"` where a session with the root returns `…-v4`. A session publishes its key by writing its own role node: under the default roles, an identity that is still a `guest` and whose role node predates this release publishes it once it holds a role that writes, and receives v2 envelopes until then. A record is as closed as its weakest envelope: once every reader of a record has published a key, the owner's next save re-keys it and wraps the new key for all; until then it stays as it is. `revoke` re-wraps every remaining reader, `grant` the one it adds. The protection is forward-only: a record sealed before stays under the key its v2 envelopes carried until its owner saves it again, and a copy recorded before that save stays classical. A grant stored by an earlier release under an address not written in EIP-55 never applied: give it again.
- **0.38.1** — nothing to migrate; redeploy the Fallback Server (GenosSRV 0.12.4). It takes `deltaSync` operations as the array every release has sent since 0.23.0, as the browser does since 0.38.0; the browser bundles are those of 0.38.0.
- **0.38.0** — nothing to migrate: a smaller, faster core on the same formats — graph files, sealed fields and encrypted records of earlier releases open as before, and the other way round. Serialization is now the engine's own MessagePack codec and compression the browser's `CompressionStream`, in place of `@msgpack/msgpack` and pako, in every bundle and in the Fallback Server. Three things to check. The Security Manager must be this release's too: a 0.37 `sm.min.js` beside a 0.38 core cannot seal or open a field — the caution above about a cached plugin, here with a consequence. The browser must have `CompressionStream` (Chrome 80, Firefox 113, Safari 16.4). And `db.pako`, never documented, is gone, as is the reading of `deltaSync` operations compressed as releases before 0.23.0 sent them. Redeploy the Fallback Server (0.12.3).
- **0.37.0** — new API, nothing to migrate: `db.scope(field, values)`, and the `scope` option, put a replica in parts of the graph, each a sync room of its own ([Scope](docs/genosdb-scope.md)). A replica that states no scope is in the whole graph, as before. The release also carries a catch-up fix — a difference that comes back is answered with everything: redeploy the Fallback Server (0.12.2) to have it there too.
- **0.36.0** — the release that ships with its cryptographic specification ([CRYPTOGRAPHY.md](CRYPTOGRAPHY.md)); four formats move with it, and only the catch-up containers change on the wire. The engine reads each format in its 0.36.0 form only, so data sealed by an earlier release is carried across explicitly, before a room moves: (1) **Passkeys.** The private key is wrapped under HKDF of the authenticator's PRF secret and stored under new keys; a passkey registered by an earlier release is not read, and what that release stored stays on the device until the app removes it: `localStorage.removeItem('gdb_ethereum_material_encrypted_webauthn_v2')` and the same for `gdb_webauthn_registration_details_v2`, once, at startup — the engine neither reads nor clears them, and on a device whose passkey had no PRF that pair still unwraps the old key. Each person signs in with their phrase and chooses `Protect with passkey` once — the phrase is the only way back into an identity, so make sure every user holds theirs before the room moves. An authenticator without PRF is refused, and a passkey that is refused or cancelled leaves no session open — the security state callback reports `isActive: false` and the phrase signs in again; `sm: { resume: false }` keeps the secret out of the tab. (2) **Encrypted records** (`db.sm.put`) are format v2 and (3) **fields sealed with `encryptDataForCurrentUser`** are format v3: what an earlier release sealed does not open on 0.36.0, and 0.36.0 cannot re-save what it cannot read. Carry durable records across in two steps — read them on the release that sealed them (a page or script pinned to `genosdb@0.35.2/dist/index.min.js`, `db.sm.get` and `decryptDataForCurrentUser` return the plaintext), then write them again on 0.36.0 with `db.sm.put` and `encryptDataForCurrentUser`. Where each person holds the only key to their fields — a deployed app rather than a room one operator can read — the app carries them across itself, after a phrase sign-in on 0.36.0: a field sealed by an earlier release is the JSON string `{ iv, encrypted, type: "aes-gcm-self-ssm-v2" }`, hex-encoded AES-256-GCM over the value as deflated MessagePack, under a key derived from the identity's private key by PBKDF2-SHA-256 (100 000 iterations, salt `ssm-encrypt-for-current-user-v1`). Open it with WebCrypto and the `privateKey` of the identity `loginOrRecoverUserWithMnemonic` resolves to, seal the value again with `encryptDataForCurrentUser` and write it back. Records that are disposable — demo rooms, session vaults, anything an app rebuilds — need nothing. (4) **Catch-up envelopes and the hello are containers**, never signed and without a clock: update a room's peers together and redeploy the Fallback Server (0.12.0). Apps that load `@latest` take the release as their visitors' caches expire, within a week: do the carrying-across on the app's own schedule, with the version pinned until it is done.
- **0.35.2** — a role node its subject rewrote travels as two operations, the superadmin's decision then the rewrite, and the receipt formerly attached to the rewrite is gone: a 0.35.2 peer learns such a node only from 0.35.2 peers. Update a room's peers together and redeploy the Fallback Server (0.11.12); nothing to migrate in stored data.
- **0.35.1** — new API, nothing to migrate: `db.sm.sign(value)` and `db.sm.verify(envelope, maxAge?)` sign a value for the ephemeral channel and name its author. The graph is for facts; a signed envelope says who is saying something now — it labels, it never decides nor persists. Nothing existing changes.
- **0.35.0** — the sign-in sweep re-signs your own nodes only: state and edge sets written before receipts existed (0.32.0, 0.33.0) no longer regain them through a superadmin's sign-in. Reset that data (`db.clear()` on the device that holds it), or re-save what you keep — any ordinary write re-signs a node, one `db.link` over a node re-signs its edge set. `db.get(id, callback)` on an id not held yet now subscribes: the callback receives `null` now and the node when it arrives (such a subscription never fired before).
- **0.34.0** — every upsert op carries `base`, the stamp of the value it wrote over, outside the signature; a peer older than 0.34 verifies live ops over every field they carry and refuses a 0.34 peer's writes until its next join brings them by delta. Update a room's peers together, the Fallback Server included (its bundle ships in this package). No API change. Two writes over the same value now keep both contributions ([Concurrent Writes](docs/genosdb-concurrent-writes.md)); an application that holds a field while a person types in it should paint incoming values merged, or its next save undoes the merge (design guide §7, rule 5).
- **0.27.0** — owned nodes written by earlier versions carry no provenance and stop travelling through catch-up: re-save an identity's owned nodes once after upgrading, and redeploy GenosSRV alongside your clients.
- **0.28.0** — `db.sm.put` records use the key-envelope format exclusively: records encrypted by earlier releases no longer decrypt, so re-save durable encrypted data once after upgrading.
- **0.33.2** — `db.remove` no longer rewrites other nodes' signed edge sets: a removed node's id stays in them until `db.unlink`. Since 0.33.3 `get`, `map` and `$edge` resolve `edges` against existing nodes, so no read shows it.
- **0.33.1** — ids the engine generates for owned values (`owner` or `_meta.owner`) now begin with the owner's address and a colon (`0x…:<uuid>`); a peer never seen holding such an id refuses any other author. Ids you choose are unchanged — prefix them with the owner to get the same protection. Nothing on the wire changes.
- **0.33.0** — `link`/`unlink` sign the edge set they leave behind, and only signed sets travel through catch-up. Update a room's peers together; edge sets written before do not travel — one `db.link` over a node re-signs its set (from 0.33.0 to 0.34.2 a superadmin's sign-in re-signed every set it held). Redeploy the Fallback Server from this release.
- **0.32.0** — every node, tombstone and edge travels with its author's signature; state written by earlier versions carries none and stops travelling through catch-up — reset it, or re-save what you keep (from 0.32.0 to 0.34.2 a superadmin's sign-in re-signed everything it held; since 0.35.0 the sweep is for your own nodes only). Only an identity or a superadmin may write a `user:` node. Redeploy GenosSRV 0.10.0 with `GDB_SUPERADMINS` set. Passkeys created earlier keep working and gain PRF protection when protected again.

---

## Key changes

- Support for `new GDB()` has been removed.
  - Initialize with the async function: `const db = await gdb(name, options)`.
  - If you use `new GDB()`, an error will be thrown pointing to the correct call.
- Public operations API remains stable:
  - `put`, `get`, `map`, `remove`, `link`, `clear` keep their signatures and behavior.
- Internals exposed for module compatibility:
  - `db.hybridClock`, `db.graph`, `db.syncChannel` are available as read-only getters.
  - `db.ready` may exist for legacy uses, but prefer `await gdb(...)`.

---

## Quick migration (before → after)

### Basic initialization

Before:

```js
import { GDB } from 'genosdb';
const db = new GDB('my-db');
```

After:

```js
import { gdb } from 'genosdb';
const db = await gdb('my-db', { rtc: true }); // rtc: true for realtime comunication
```

### Using `map` (real-time subscription)

Before:

```js
const { unsubscribe } = await db.map(({ id, value, action }) => {
  // render
});
```

After (same API; ensure initialization via `await gdb(...)`):

```js
const { unsubscribe } = await db.map(({ id, value, action }) => {
  // render
});
```

### Using `get` (point-in-time and reactive)

Before:

```js
const { result } = await db.get(nodeId);
// or reactive
const { unsubscribe } = await db.get(nodeId, (node) => { /* ... */ });
```

After (no signature changes):

```js
const { result } = await db.get(nodeId);
// or reactive
const { unsubscribe } = await db.get(nodeId, (node) => { /* ... */ });
```

### Write and delete

Before:

```js
await db.put({ text: 'hello' });
await db.remove(nodeId);
```

After (no signature changes):

```js
await db.put({ text: 'hello' });
await db.remove(nodeId);
```

---

## Security Manager (SM) and RBAC integration

### Recommended initialization

```js
const db = await gdb("my-db", {
  rtc: true, 
  sm: {
    superAdmins: ["0x1...", "0x2..."] // superadmin addresses
  }
});

const sm = db.sm; // provided by SM module

```

Key points:
- `sm` is injected when passing `{ sm: { superAdmins: ['0x1...', '0x2...'] } }` at initialization. Access it via `db.sm`.
- Internals expected by SM (now exposed): `db.hybridClock`, `db.graph`, `db.syncChannel`.
- Standardized actions (recommended): `read`, `write`, `link`, `sync`, `delete`.

### Permission check (example)

```js
const active = sm.getActiveEthAddress();
if (!active) throw new Error('Login required');

// if not superadmin, validate permission
await sm.executeWithPermission('delete');
await db.remove(id);
```

---

## Browser usage (ESM)

- Using the local bundle:

```html
<script type="module">
  import { gdb } from "../dist/index.js";

  </script>
```

- Using the NPM package (if applicable):

```js
import { gdb } from 'genosdb';

```

---

## Common pitfalls and fixes

- Error: `db.map is not a function` or `db.put is not a function`
  - Cause: using `db` before initialization completes.
  - Fix: use `const db = await gdb('name')` before calling any method.

- SM error: `Cannot read properties of undefined (reading 'now')`
  - Cause: module expected `db.hybridClock` which was not exposed.
  - Status: Fixed; `hybridClock`, `graph`, and `syncChannel` are exposed as getters.

- `map` doesn’t emit after loading the graph
  - Ensure you call `await gdb(...)` before `db.map(...)`.
  - Confirm your `query`/$limit doesn’t filter out all nodes.

---

## Migration checklist

1) Replace all occurrences of `new GDB(name, options)` with `await gdb(name, options)`.
2) Ensure the first use of `db` always happens after `await gdb(...)`.
3) If you use SM:
   - Initialize with `{ sm: { superAdmins: ['0x1...', '0x2...'] } }` (mandatory `superAdmins` array).
   - The security context is set up automatically; no additional calls needed.
4) Review RBAC and use standardized actions (`read`, `write`, `link`, `sync`, `delete`).
5) Test end-to-end: initial load, `put`, update, `remove`, `link`, and P2P sync when applicable.

---

## FAQ

- Can I still use `db.ready`?
  - It may exist in some contexts, but it’s not recommended. Prefer `await gdb(...)`.

- Did `map` or `get` signatures change?
  - No. They still return `{ results, unsubscribe }` or `{ result, unsubscribe }` accordingly.

- How do I filter and order in `map`?
  - Use options: `{ query: {...}, field: 'timestamp', order: 'asc'|'desc', $limit, $after, $before }`.

---

## Full example (To‑Do List)

Before:

```html
<script type="module">
  import { GDB } from "../dist/index.js";
  const db = new GDB('todoList');
  const { unsubscribe } = await db.map(({ id, value, action }) => { /* ... */ });
</script>
```

After:

```html
<script type="module">
  import { gdb } from "../dist/index.js";
  const db = await gdb('todoList', { rtc: true });
  const { unsubscribe } = await db.map(({ id, value, action }) => { /* ... */ });
</script>
```

---

Need help? Open an issue with before/after code and the observed error; we’ll help you migrate quickly.
