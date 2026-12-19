# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.39.0] - 2026-12-19

### Added

- **Shared encrypted records saved from this release on are post-quantum: hybrid key envelopes (v3).** Each reader's content key is wrapped with ECDH secp256k1 and ML-KEM-768 (FIPS 203) together, both secrets through one HKDF-SHA-256. The ML-KEM key comes from the phrase along a path the private key cannot walk back, so an envelope recorded today stays closed even to an adversary who later recovers the private key from a public key with a quantum computer (harvest-now-decrypt-later). Nothing to enable: `db.sm.put`, `grant` and `revoke` use it for every reader that has published a usable key ([CRYPTOGRAPHY.md](CRYPTOGRAPHY.md) §3.3, §7.6).
- **An identity signed in by its phrase has a post-quantum root and publishes an ML-KEM-768 key, signed by itself.** The root is an HKDF of the phrase's BIP-39 seed — nothing new to back up, and as strong as the phrase (128 bits for twelve words). The ML-KEM key derives from it and is published on `user:<address>` as `kem` with `kemSig`; a writer uses it only if it passes FIPS 203's key check and `kemSig` recovers to that address. A session keeps `pub`, `kem` and `kemSig` published until it signs out, by writing its own role node as its role allows: under the default roles, a `guest` whose role node predates this release publishes its key once it holds a role that writes.
- **The owner's own envelope is symmetric (v4).** The content key is wrapped with AES-256-GCM under a key of the root — no public key, 93 bytes — so opening one's own record involves no key agreement and no decapsulation, and nothing derived from the private key opens it.
- **A passkey keeps the private key and the root** (format v4) — never the seed they come from — so a passkey session holds the root as a phrase session does.

### Changed

- **Fields sealed with `encryptDataForCurrentUser` are format v4**, under the post-quantum root (`aes-gcm-self-ssm-v4`). v3 fields, keyed by the private key, keep opening, and stay under that key until the application seals them again.
- **A reader without a usable ML-KEM key gets a classical v2 envelope** — no key, one they did not sign, or one FIPS 203 refuses — with a warning in the debug log, instead of the write failing or a revoke being blocked. v2 envelopes keep opening. A record is as closed as its weakest envelope: once every reader of a record has published a key, the owner's next save re-keys the record and wraps the new key for all; until then the record stays as it is. A collaborator's save leaves the envelopes as the owner left them.
- **A passkey registered by an earlier release holds the private key alone, so it has no root.** It still signs in, classically: it publishes no ML-KEM key, receives v2 envelopes, seals its own in v2 — a reader who published an ML-KEM key still gets v3 — and writes v3 fields. A v3 or v4 envelope or a v4 field reaching it stays closed, and where the engine raises (`put`, `grant`, `revoke`, a v4 field) the error names the way out — sign in with the phrase once and protect the passkey again. The same goes for an identity known only by a raw private key; the Fallback Server publishes no key to encrypt to.
- **`db.sm.acls.revoke` refuses the owner's own address.** An owner's permissions are not revocable: its envelope is the one every later `grant`, `revoke` and save opens.
- **`db.sm.acls.grant` and `revoke` take a collaborator's address in lower or upper case**, as `assignRole` does, and store it in EIP-55, the form the gate compares. `grant` refuses text that is not an address.
- **ML-KEM comes from `@noble/post-quantum` 0.8.0**, inside `sm.min.js`: 5.6 KB gzipped, and there is no further file to serve, precache or fetch.
- **A lighter, faster Security Manager, without ethers**: `sm.min.js` drops from 203 KB in 0.38.1 to 127 KB with ML-KEM inside (76 → 48 KB gzipped), and verifying a signature takes about 20 % less time.
- **Every peer reads the same signatures**: the browser, the Fallback Server and the native peer take a signature only in the form all of them write — `0x` and 130 lowercase hex digits, low `s`, `v` 27 or 28.
- **Signatures stay classical** (ECDSA secp256k1), `kemSig` with them: identity and authorization are not post-quantum. v3 and v4 keep recorded data closed to a passive adversary; one able to forge signatures could publish an ML-KEM key of their own for a reader.

### Fixed

- **An entry a sender can forge drops alone, and the rest of its batch still applies**: `null`, an op whose kind or node is not text, a superadmin grant whose address is not text.
- **A user promoted before their first sign-in could be left without published keys**: the superadmin's decision arriving after the sign-in replaced the user node without `pub`, and such a user could not be granted read access. The session now republishes its keys whenever its node arrives without them, and stops when it signs out.

## [0.38.1] - 2026-12-13

### Fixed

- **The Fallback Server takes `deltaSync` operations as the array every release has sent since 0.23.0, and nothing else** — as the browser does since 0.38.0. The compressed form of earlier releases was still inflated on arrival, without a size limit. GenosSRV 0.12.4; only `genossrv.min.js` changes, the browser bundles are those of 0.38.0.

## [0.38.0] - 2026-12-12

### Changed

- **The core is a third of its size, and faster.** `gdb.min.js` goes from 94 KB to 32 KB (30 to 12 gzipped); a 20,000-node graph saves in half the time and opens in 40% less (Chrome). Serialization is now the engine's own MessagePack codec and compression the browser's `CompressionStream`, in place of `@msgpack/msgpack` and pako. The formats are the same: nothing to migrate, and earlier releases read what this one writes. Pinned by `lib/tests/msgpack` and `lib/tests/local-only`.
- **Needs `CompressionStream`** (Chrome 80, Firefox 113, Safari 16.4), as the transport already did. Fallback Server: GenosSRV 0.12.3, on the same codec.
- **Dependencies at their latest: `ethers` 6.17.0, `@noble/curves` 2.5.0, `werift` 0.29.4.** Same identities, keys and signatures. The bundled GenosRTC moves to 0.31.4, 3 KB smaller, and the Fallback Server lets go of a browser that left after 6 s instead of 30.

### Removed

- **`db.pako`**, never documented, and the reading of `deltaSync` operations compressed the way releases before 0.23.0 sent them.

### Fixed

- **A text of more than 200 bytes that begins with U+FEFF is read back whole.** Its first character was dropped when the graph was reopened.

## [0.37.0] - 2026-11-11

### Added

- **`db.scope(field, values)`: a replica is in parts of the graph.** Each value is a sync room of its own, where the nodes that carry it are synced among the replicas that are in it: replicas that share no value are never connected, and leaving a part deletes nothing. Never stated, nothing changes. [Scope](docs/genosdb-scope.md) · `examples/channels.html`.

### Fixed

- **A replica whose mark runs ahead of what it holds is whole again the next time it says hello.** Away for longer than an oplog window and having written before it reconnected, it was answered with the window and left without the rest, hello after hello. A difference that comes back is now answered with everything — once, to that peer alone. Fallback Server: GenosSRV 0.12.2 answers the same way. Pinned by `lib/tests/catch-up/catchup.spec.js`, red before.
- **A page that leaves a room and comes back to it is linked again, and stays linked.** The connection it left behind, once given up for dead, took the returned peer out of the room on those who had stayed; and a room joined while the one before it was still closing was that one. The bundled GenosRTC moves to 0.31.3. Pinned by `lib/tests/partial/scope.spec.js`, red before.

## [0.36.5] - 2026-10-04

### Fixed

- **A passkey session resumed on reload signs what it writes.** The silent resume ran before the sync channel existed, so the signing wrap never reached it: the page looked signed in while every write left unsigned and every peer refused it, live and on catch-up. Signing a session back in by hand was the only way out. Pinned by `lib/tests/identity/resume-sync.spec.js`, red before.

## [0.36.4] - 2026-09-22

Documentation only; the bundle is byte-identical to 0.36.1. The README on npm catches up with the repository.

### Changed

- **The skill lives in its own repository.** The official skill for AI coding agents, [estebanrfp/genosdb-skill](https://github.com/estebanrfp/genosdb-skill), is written and maintained there and is no longer carried here: the `skills/` directory is gone from the public repository, and the README and the [documentation index](docs/index.md) only link it. The install command is unchanged: `npx skills add https://github.com/estebanrfp/genosdb-skill --skill genosdb --global`. The 0.36.2 entry below is reworded accordingly.

## [0.36.3] - 2026-09-20

Documentation only; the bundle is byte-identical to 0.36.1. The README on npm catches up with the repository.

### Changed

- **The open-source audit toolkit, in the README.** [genosdb-audit](https://github.com/estebanrfp/genosdb-audit) (MIT) — passive provenance checks against the official CDN release and review of Zero Trust evidence, pull requests welcome from anyone — is listed under *Verification and Audits* and under *Contributing*, and in the tooling section of [docs/audits](docs/audits/index.md).

## [0.36.2] - 2026-09-20

Documentation only; the bundle is byte-identical to 0.36.1. The README on npm catches up with the repository.

### Changed

- **`CONTINUITY.md`.** What an application built on GenosDB can rely on across releases: builds that last, a definitive API from 1.0 under Semantic Versioning, `latest` stable by default with experiments under the `next` tag, an engine that is specified. The README points to it once, names the source code as proprietary by design, and leaves the contribution policy to `CONTRIBUTING.md`.
- **Official skill for AI coding agents.** The skill lives in its own repository, [estebanrfp/genosdb-skill](https://github.com/estebanrfp/genosdb-skill), where it is written and maintained; it is not part of this repository or of the bundle. Install it with `npx skills add https://github.com/estebanrfp/genosdb-skill --skill genosdb --global`. The README and the documentation index link it.

## [0.36.1] - 2026-09-20

The release that closes the findings of the run-1 security audit: three defects in the engine's authorization layer — what a value is allowed to carry — none in signing, verification, key derivation or ordering. Nothing changes on the wire and no format changes; every receiver that updates protects itself, whatever its peers run. Fallback Server: GenosSRV 0.12.1 carries the same two gate changes.

### Security

- **A collaborator writes content, never policy.** The authorship gate authorized a non-owner's write by who the author was and never by what the value carried, while a record's owner, collaborator list and envelope table travel inside the value: a principal granted only `write` could take the node, grant itself `delete` and remove it, or drop the owner's read envelope — and, with no attacker at all, a write collaborator returning from a copy that predates a `revoke` re-shipped the revoked reader's envelope under the rotated-away key, so the revoked identity opened everything written after the revocation, the owner's later writes included. On an owned node a non-owner's write now applies only if `owner`, `collaborators` and `_meta.keys` equal the receiver's in canonical form; an existing node without an owner takes one only from a role that could delete it. Three lines of code in `sm.js`, the same in the Fallback Server's gate. Pinned by gate battery §19 (nine verdicts red before) and `lib/tests/envelopes/envelopes.spec.js` — a write collaborator's write from a copy that predates a revoke, in Chromium over WebRTC, red before. Found by the run-1 security audit and reproduced independently by a black-box matrix against the published bundles.
- **The priority path is the constitution's.** The resolver skips last-write-wins for any `user:` write carrying `priority: true`, whatever its author, and the gate's subject branch never refused the flag: a subject could regress its own role node's clock on every peer and let an older self-write, re-delivered by any window or full state, erase a superadmin's newer non-role write of that node. The subject branch now refuses the flag; only a superadmin's signature carries it. Zero lines net, in both gates. Pinned by gate battery §20, red before.
- **A time objective is the engine's own observation.** Both governance engines measured `offsetTimestamp` on `node.timestamp.physical` — the stamp the node's last writer chooses and signs, bounded only in the future — so a fresh identity on a modified client backdated its bootstrap and a rule declaring a seven-day wait promoted it in the first cycle. Each engine now keeps its own observation of every node's stamp and lets a rule fire only when it has watched the current stamp for the objective; a rewrite of the node restarts the wait, as before. In the Fallback Server the observation lives with the process: a restart restarts every wait. Five lines in each engine. Pinned by `lib/tests/governance/governance.spec.js` — a peer whose clock runs 40 s behind is not promoted on the age of its stamp — red before.
- **Six demos render a peer's value as text.** `kanban`, `infinite-scroll`, `pagination`, `spreadsheet`, `keystrokes` and `gaze-heatmap` interpolated a field another peer wrote — a task, a title, a tag, a node type, a snapshot author, a zone name — into `innerHTML`, against the rule the examples themselves state: a peer's value renders as text, because no server sits between the writer and the reader. Each site now builds its node with `textContent` or passes the field through the file's own `esc()`; an image source is taken only with an `http(s)` scheme. The demos hold no session and the passkey secret is per browsing context, so no key was reachable; what was reachable was another visitor's page. Twelve lines across six files. Pinned by `lib/tests/examples/peer-values-as-text.spec.js` — a second context writes `<img src=x onerror>` into each room and the first shows it verbatim, nothing runs — red before.

## [0.36.0] - 2026-09-15

The release that ships with its cryptographic specification: [CRYPTOGRAPHY.md](CRYPTOGRAPHY.md) describes every primitive, derivation and format below, with the `grep` that finds each constant in the published bundle. Four formats change with it and every peer of a room updates together; only the catch-up containers change on the wire. See [MIGRATION.md](MIGRATION.md).

### Security

- **A passkey either protects the key or is refused.** On an authenticator without the WebAuthn PRF extension the library wrapped the private key under the registration challenge and kept that challenge in `localStorage` beside the ciphertext — origin isolation and nothing else, while `isWebAuthnProtected` reported `true`. The fallback is gone: without a PRF secret `protectCurrentIdentityWithWebAuthn` returns `null` as a cancelled registration does, nothing reaches the disk, and no session is left open: the phrase signs in again. The wrapping key is now HKDF-SHA-256 over the PRF secret, salted with the credential id and bound to its purpose, and no longer extractable; PBKDF2 stretched 32 uniformly random bytes through 200 000 iterations — 15.4 ms measured in Chromium, paid on every passkey login and on every reload's silent resume inside `await gdb()` — and HKDF costs nothing measurable. Registrations move to a new storage layout, so a passkey protected by an earlier release is not seen: protect the identity again once. New option `sm: { resume: false }`: the tab keeps no secret at all and every page load asks the authenticator; by default a reload still resumes silently. Once the key is unwrapped the library keeps no copy of the secret, only the credential id. 25 lines fewer. Pinned by `lib/tests/identity/webauthn.spec.js` — a refused non-PRF registration leaves nothing on disk; with resume off the secret is never kept — red before.
- **Catch-up envelopes and the hello are containers.** `deltaSync` and `fullStateSync` were verified when signed and admitted unsigned "for compatibility", and a receiver adopted the envelope's clock up to the two-hour cap: the last stamp on the wire that nothing verified and that still moved a clock. A signed-in peer also signed every hello and every full state it served — a canonicalisation of the whole graph per full state, and another on the receiver to verify it — for a signature that proved only who relayed. The three now pass verbatim, are never signed, and carry no clock; what they carry meets the authorship gate op by op, as since 0.32.0. A relay needs neither authority nor a session to serve state, and only a signed, applied operation moves a receiver's clock. 33 lines fewer in the browser, 7 in the Fallback Server. Pinned by `lib/tests/catch-up/catchup.spec.js` ("a catch-up envelope is a container"): between two signed-in peers no hello and no reply arrives signed, and an unsigned envelope stamped an hour ahead moves no clock — red before, when it moved every clock an hour. Wire change: update a room's peers together and redeploy the Fallback Server (GenosSRV 0.12.0).
- **Key envelopes derive their key with HKDF and carry a version.** The key that wraps a record's content key for a reader was `SHA-256` of the raw ECDH point; it is now HKDF-SHA-256 over the shared secret with the purpose and both public keys in `info`, so a shared secret never yields a key outside the envelope it was derived for. Envelopes are format `v: 2`; a record sealed by an earlier release is refused with its reason and re-saved once, as in 0.28.0 — never opened, never migrated. Five lines. Pinned by `lib/tests/envelopes/envelopes.spec.js`, red before.
- **`encryptDataForCurrentUser` derives with HKDF, format v3.** PBKDF2 at 100 000 iterations over a 256-bit private key stretched nothing and cost about 22 ms per call; the key is now HKDF-SHA-256 with the purpose `genosdb/self-encrypt/v3`, non-extractable, and the envelope is tagged `aes-gcm-self-ssm-v3`. A field sealed by the earlier format is refused by its tag. 16 lines fewer, the API unchanged. Pinned by `lib/tests/self-encrypt/self-encrypt.spec.js`, new, red before.

With these four, every key the Security Manager derives from a secret comes from HKDF-SHA-256 with a purpose string; PBKDF2 remains only where a human secret is stretched — the BIP-39 seed, by the standard, and the room password. The assertion a passkey login performs is not signature-verified, by design and now by document: the only product the login consumes is the PRF secret, which AES-GCM authenticates when it unwraps the key.

### Fixed

- **The public typings suite compiles again.** `tests/types/valid.ts` still exercised three Cellular Mesh options the typings dropped on 2026-09-13; the example now matches `CellsOptions`.

## [0.35.2] - 2026-09-12

### Fixed

- **The constitution's newest decision is the role, on every path.** A superadmin's op on a role node was accepted whatever decision the node already held, so the promotion a demotion or an expiry had superseded came back with any peer that still carried it — a returning peer's window, a full state, a replay — and matching digests then sealed the older decision on every peer, the superadmin's own replica included; between two peers the outcome depended on whose hello landed first. The gate now compares a superadmin's op with the decision the node holds and refuses what is not newer: the subject's own writes move the node's clock, never the decision's, and two superadmins converge on the newest decision, not on the last to arrive. Pinned by `lib/tests/role-attestation/roles.spec.js` ("the constitution's newest decision wins"): the older promotion replayed by delta, inside a full state and served by a returning peer's own window, red on 0.35.1; and by the gate battery's table of a role node — absent, bootstrap, superadmin-written, subject-rewritten, against an older, the same and a newer decision, plus a revocation by expiry an older assignment cannot undo. One line in the gate, the same in the Fallback Server and the native port.
- **A re-delivered role assignment is a no-op.** Every full window re-delivers the ops a peer already holds and the resolver drops them — except on the priority path, which re-applied and re-recorded every superadmin's role op on every catch-up, so a room's windows filled with duplicates of its role nodes (five entries where three were right after a single exchange, measured) until they evicted useful history. The tie rule the resolver applies to every other node now covers that path. One line.
- **A role node its subject rewrote still carries its decision to a new device.** The sign-in's `pub` backfill and any profile write leave the subject as the node's last author, and catch-up shipped that write with the superadmin's receipt attached as a field the resolver cannot see: a fresh device's guest bootstrap, newer by clock, refused it and stayed a guest until a superadmin re-assigned. A node now travels as the ops its authors signed — a subject-written role node ships the superadmin's decision it proves, then the rewrite — and the carried receipt is gone: one mechanism fewer in the gate. Pinned by `roles.spec.js` ("a promoted identity that rewrote its own node learns its role from a new device"), red on 0.35.1. A 0.35.2 peer learns such a node from 0.35.2 peers: update a room's peers together ([MIGRATION.md](MIGRATION.md)).

- **A remote change reaches subscribers before it is persisted.** `receiveChanges` waited for the debounced graph save — a `requestIdleCallback` of up to `saveDelay`, 200 ms by default — before notifying `map` and reactive `get` subscribers, while a local write notifies at once. For up to that long an app read a graph its callbacks had not told it about, and a save of its own in that window wrote over the remote edit as a plain overwrite: no collision for the rescue, the other writer's letters gone. Measured on the block editor with two people typing in one paragraph at the same instant, about one time in two. Persistence now runs behind the notification, as for a local write, on the browser and the Fallback Server; the native peer already did. The block editor's debounced save also takes what the graph holds at that moment before writing, so the frame the notification still costs never buries a remote edit either. Pinned by `lib/tests/examples/block-editor.spec.js` ("two people type in the same paragraph at the same instant"), stable over ten repetitions; before, one run in two.

## [0.35.1] - 2026-09-12

### Added

- **`db.sm.sign(value)` / `db.sm.verify(envelope, maxAge?)` — a value an identity signs for the ephemeral channel.** The graph is for facts: every write is signed by its author and verified by every peer under its node's rules. A message on a room channel proved nothing until now — it is transport — so a caret or a presence dot could carry a colour but never a name GenosDB would stand behind. `sign` wraps a value in an envelope this identity signs, `{ kind: "app", from, at, value, signature }` — who, when, what — and `verify`, on any peer, answers who signed it: the `from` address when the signature holds over the envelope as received and `at` lies within `maxAge` ms of the verifier's clock (60 000 by default), `null` otherwise. It labels; it never decides nor persists: a verdict is authorship in time, never authorization, and the value travels in clear. An envelope's keys (`kind`, `from`, `at`) are never an operation's (`type`, `timestamp`, `originUser`), so a signed operation never verifies as an envelope and an envelope never applies as an operation. Sign the announcement, not the traffic — one signed "here I am" binds a connection to an identity. Seven lines. Pinned by `lib/tests/signature/signed-value.spec.js`: verifies on another peer; a changed value, a forged author, a stale envelope or a signed operation in disguise verify to `null`. Documented with its rule of choice, an example and an anti-example in `sm-api-reference.md`; mirrored in the native port (`sm_sign` / `sm_verify`, C ABI). The one exception to the frozen API, decided for this and nothing more.

## [0.35.0] - 2026-09-11

### Fixed

- **The sign-in sweep re-signs this identity's own nodes only.** Since 0.32.0 a superadmin's sign-in re-signed every node without a receipt it held — other identities' owned nodes included, which every peer refuses because ownership is answered before role, and ownerless data written before receipts existed. Each such re-sign left a receipt on the local copy naming the superadmin as the author of a node it never wrote, and that false receipt hid the node from its owner's own repair on the same device: the owner signed in later and the node still did not travel. The superadmin branch is gone — the sweep asks exactly what the gate accepts, its own nodes — and state written before receipts existed does not travel and is reset, not repaired ([MIGRATION.md](MIGRATION.md)). Pinned by the fourth test of `lib/tests/acl-sync/provenance.spec.js`: a superadmin signs in on a page holding another identity's node and ownerless data without receipts, then the owner does — no peer is offered a superadmin's write, the ownerless data stays where it is, the owner's node travels; red before. One line fewer. Mirrored in the native port (`Room::resign_own_nodes`); the Fallback Server never swept.
- **`db.get(id, callback)` waits for a node it does not hold yet.** Subscribing to an id before the node arrived registered no listener at all: the callback got `null` once and the subscription was dead, and `db.sm.get` inherited it — the reason a reader who subscribed to an encrypted record before it arrived never saw the grant that opened it. The listener is now registered whether or not the node is held: the callback receives `null` now, the node when it arrives, its later states, and `null` once when it is removed, after which the subscription ends as before. Five lines fewer. Pinned by `lib/tests/reads/get.spec.js` (a plain node subscribed to before it exists; an encrypted record subscribed to before it exists, opened by a later grant), red before. The native port's `get_watch` still answers `None` for an absent id — parity pending (spec 011).
- **A local-only database keeps no send queue.** Without `rtc` every write still queued for the live send, which failed against a transport that does not exist and retried every second for the life of the page, the queue growing with every write. The send now does nothing when there is nowhere to send to; the write applies and persists as before. Pinned by `lib/tests/local-only/local.spec.js`, red before.

## [0.34.2] - 2026-09-11

### Fixed

- **The loser's rescue is decided by what this peer wrote, not by what its node says.** 0.34.1 asked the node's receipt whether the value this peer holds carries its own signature — and a local write's receipt lands only when its signature does: the value enters the graph at the `put`, the receipt after the debounced send and the signing, about 4 ms later on an idle machine and later on a busy one. A winning op that arrived inside that interval met the previous writer's receipt on this peer's own value, so the peer refused itself the rescue and its edit was lost — on a node someone else had written last, the collaborative case. The node now carries a hidden mark for a value written here rather than received, set by `put` beside `prev` and gone with the next applied op, and the rescue asks that: no receipt read, no clock window, no security layer consulted. A peer that only watched a collision signs nothing, with or without a security layer; two devices of one identity each rescue their own write, not each other's; the `me()` accessor 0.34.1 added to the gate is gone. Nothing for the Fallback Server, which performs no rescue. Pinned by the fourth test of `lib/tests/concurrency/rescue.spec.js` — the loser's tab busy for 300 ms after its write, on a node someone else wrote last — red on 0.34.1. Two lines fewer than 0.34.1.

## [0.34.1] - 2026-09-08

### Fixed

- **The loser's rescue is for your own edit, never for one you only watched.** `graph.upsert` records what a value replaced for every write it applies, an op arriving from another peer included, so a peer that merely received both halves of somebody else's collision satisfied the rescue's condition too: it merged two writes it had not made and published the result signed by itself. On a node with an owner, that write is one every peer refuses — the receiving gate answers ownership before role, so not even a superadmin's is accepted — and it stays in the sender's oplog, re-offered on every delta and served on catch-up, so a newcomer asking that peer for the node was handed the copy nobody accepts and never saw the node at all. The rescue now runs only over a value this peer signed: with a security layer, the node's receipt has to name this identity; without one, nothing changes. What 0.34.0 added is untouched — both writers of a genuine collision still keep their contributions, two devices of one identity still merge on the node they own, and a collaborator with `write` still rescues its own edit. Two lines: the gate answers who this peer signs as, and the rescue asks. Pinned by `lib/tests/concurrency/rescue.spec.js` ("a third peer only watching a collision over someone else's node signs nothing, and the three converge"), red without the fix.
- **GenosRTC's diagnostics answer `debug` too (GenosRTC 0.31.2).** The transport wrote its warnings straight to the console, alone among the bundles, so a page that never asked for logging still saw lines such as `GenosRTC: no peer with id …` — a send aimed at a peer that announced itself through the relay and was gone before its connection existed, routine during discovery and read by anyone watching as a fault. They now go through the same bundle-scoped `log` as the rest of the engine: silent by default, grouped with the sync trace under `debug: true`. An exception thrown by the application's own `message` or `progress` callback still prints unconditionally — that one is the developer's, not the transport's.

## [0.34.0] - 2026-09-07

### Added

- **Concurrent writes to one node keep both contributions — the loser's rescue.** Two peers writing the same node at the same instant, each over the same value, no longer lose one of the two edits. Every op now carries `base`, the stamp of the value it wrote over, and a node remembers what it replaced, one step, in memory. When an op arrives whose base is what the local value replaced, both wrote over the same value: the store keeps the winner as always, and the peer whose value lost merges the base, its value and the winner — fields from whoever changed them, the one region each side changed in a string, the winner's for the same span or any value that changes as a whole — and writes the merge with `put`, signed by it, based on the winner. No CRDT and no metadata persisted: `base` rides outside the signature, the previous value is never written to disk, an extra signed write happens only on a collision. Divergence deeper than one step, a third writer at the same instant and a peer that reloaded still resolve by the clock. Documented in `docs/genosdb-concurrent-writes.md`; pinned by `lib/tests/concurrency/rescue.spec.js`. 28 lines: `conflictMerge.js`, six in `gdb.js`, two in the signer. Update every peer of a room together, the Fallback Server included (its bundle ships in this package): a 0.33.9 peer verifies live ops over every field they carry, so it refuses a 0.34 peer's writes until its next join brings them by delta.

## [0.33.9] - 2026-09-06

### Fixed

- **A sorted `map` orders exact ties identically on every peer.** `field`/`order` sorted by the field alone and left equal values in insertion order — the order each peer's nodes happened to arrive in. Two converged replicas holding the same nodes read them in a different order whenever two values tied: two writes in the same millisecond of `createdAt`, an equal `rank`, a field missing on both. Measured with the query engine alone: the same four nodes inserted in two orders sorted as `d c a b` on one peer and `d b a c` on the other, so `results`, the `initial` events and a `$limit`/`$after` page could disagree between replicas the digest called identical. A tie now breaks on the node id, in the direction of the sort, so `desc` is the exact reverse of `asc` and every replica reads the same order. `db.sm.map` shares the engine and the fix. Pinned by `acl-sync/` ("a sorted read orders exact ties identically"); mirrored in the Fallback Server (GenosSRV 0.11.9).

### Changed

- **A sorted read with ties costs less.** The sort key is read once per node instead of twice per comparison, and string fields collate through one `Intl.Collator` instead of a `localeCompare` per comparison — the same default collation, the same order. Measured through `map`, sorting by a numeric field whose values tie in groups of ten: ten thousand nodes, 7.0 ms to 4.0 ms; a hundred thousand, 123 ms to 76 ms; a hundred thousand strings, 103 ms to 80 ms. Distinct values sort in the time they always did. A field whose values all tie is now genuinely ordered rather than left as it came, and pays for it: a hundred thousand identical values take about twice as long.

## [0.33.8] - 2026-09-06

### Fixed

- **The edge set inside a full-state node is judged with the clock too.** 0.33.7 refused a `link` or `unlink` stamped more than two hours ahead, but the same set, signed and carried inside a node of a `fullStateSync`, was still applied: a receipt ten years ahead froze the node's edges against every later link and split the replicas. Measured on the suite's harness with an authorized linker and a crafted full state. Now that set is refused like the operation, on the browser, the Fallback Server and the native peer. Pinned by `catch-up/` and `superpeer/` ("a clock ten years ahead"), red on 0.33.7.

## [0.33.7] - 2026-09-06

### Fixed

- **A clock too far ahead is refused, never clamped.** The two-hour cap on a future timestamp lived only in the `upsert` resolver, and it clamped: each receiver stored its own version of the stamp, while the stamps of `remove`, `link`, `unlink` and of a catch-up envelope reached the clock untouched. Measured on the suite's harness: an unsigned `fullStateSync` envelope stamped ten years ahead, sent by a peer with no keys, moved every receiver's clock ten years, and two honest writers on one node then kept their own value for good. Now a stamp more than two hours ahead of the receiver's wall clock applies nothing and moves no clock, on every path; it returns through catch-up once that clock reaches it, and a forged one never applies. Every replica keeps the same stamp for the same operation, so last-write-wins is deterministic again. Pinned by `catch-up/` ("a clock ten years ahead"); mirrored in the Fallback Server.

## [0.33.6] - 2026-09-05

### Fixed

- **A reciprocal full state is terminal.** A peer left holding nodes the sender lacked after merging a full state answered with its own, assuming the sender would take them. Since every node is judged by its author's signature a node can be refused for good, so two peers each holding a node the other refuses — two constitutions naming their own superadmins, or a modified client — answered each other's full states without end: measured at some three hundred whole-graph messages per second in each direction, for as long as the mismatched peer stayed. The reciprocal now carries a flag and is never answered with another full state: one reply and at most one reciprocation per handshake, then silence. Convergence to the union is unchanged, since the reply already carried the first peer's whole graph. The field is additive and older peers interoperate; update a room's peers together to be rid of the exchange entirely. The bundled Fallback Server carries the same rule.

## [0.33.5] - 2026-09-03

### Fixed

- **Cellular rooms no longer throw on every peer join.** The bundled transport's overlay returned nothing from `channel.send`, so the engine's join handshake, which chains on it, raised an uncaught `TypeError` for every peer joining a room opened with `cells` while no session was signed in, and the second handshake two seconds later was never scheduled. The bundled transport (0.31.1) now returns a resolved promise on that path; nothing about delivery, retries or traffic changes. The bundled Fallback Server carries the same transport.

## [0.33.4] - 2026-09-02

### Changed

- **A refusal names its facts.** `[SYNC-AUTH] … denied` now says who signed the operation, the role this peer holds for them and the node's owner — enough to tell a role short of `write` from a node owned by another identity. And a room whose `superAdmins` is empty says so once at start: only a superadmin's signed write sets a role, so no identity can ever be promoted there; open the base role in `customRoles` if guests should write. The bundled Fallback Server says both too.

### Fixed

- **The last writes before a tab closes now reach the oplog.** The oplog joined the 200 ms debounced save in 0.30.0, but unlike the graph — saved as soon as the thread is idle — it always waited the full timer, so a write made under 200 ms before the tab closed kept its node and lost its oplog entry: on the device's return its catch-up window no longer named the write, peers already up to date asked for no full state, and the write never travelled by delta. The window now flushes the moment the page goes hidden (backgrounded, navigated away or closed), the last moment a browser reliably lets a page write.

## [0.33.3] - 2026-09-02

### Fixed

- **Edges to a removed node disappear from every read, on every peer.** Since 0.33.2 a removal leaves the removed id in the signed edge sets that pointed to it, and `get` and `map` returned it — an app listing `edges` had to filter it out itself, as it always had to on every peer but the remover's. Reads now resolve `edges` against the nodes the peer holds, exactly as `$edge` already traversed them: a removed target vanishes from `get`, `map` and its realtime events (the source reports `updated` with its remaining relations), and a target that arrives later appears. Nothing changes in the signed set, on the wire or in storage — an edge set is still rewritten only by a signed `link`/`unlink`, and creating a removed id again restores its relations. Bundled Fallback Server carries the same view.

## [0.33.2] - 2026-09-02

### Changed

- **The ACL middleware is gone.** Since 0.32.0 the authorship gate judges every operation at apply time — live, delta and full state — against the node's owner and collaborators, so the middleware that re-checked the live path against a snapshot of the previous state was a second verdict with nothing to add. Removing it changes no guarantee: the ACL and envelope suites pass unchanged, and the browser now matches the bundled Fallback Server, which never had one. `db.use` middleware keeps receiving `(operations, previousStates)`.

### Fixed

- **A removed node no longer breaks its sources' signed edge sets.** `db.remove` rewrote the edge list of every node pointing to the removed one without re-signing it, so those sets failed verification and stopped travelling through full state: once the original links left the oplog window, a newcomer received the node with no relations at all. A removed node's id now stays in the lists that pointed to it as an inert reference — `$edge` skips it, `link` refuses it, `unlink` drops it and signs the new set. On the delta path a replayed older link no longer overrides a newer signed set. Bundled Fallback Server carries both fixes.

## [0.33.1] - 2026-09-02

### Security

- **An id can name its owner.** An id that begins with an address and a colon (`0x…:`) belongs to that address on every peer: only the owner and its collaborators create, write, link or delete it, even on a peer that never saw the node. Until now a room member with write access could recreate an owned node under its id as their own, and a peer that had not seen the original kept the copy and refused the owner's for good. `db.put` and `sm.put` now name owned nodes that way when they generate the id; ids you choose keep their old semantics unless you prefix them with the owner. Bundled Fallback Server carries the same rule.

## [0.33.0] - 2026-09-02

### Security

- **Edges are signed like values.** A `link` or `unlink` now signs the resulting edge set of its source node, and that receipt stays on the node — so a peer catching up takes an edge set only from an author allowed to link on that node, and only if it is newer than the one it holds. Until now a full state copied a node's edges unsigned: a peer in the room could hand a newcomer a legitimate node with invented or removed relations. Wire-breaking for `link`/`unlink` — update a room's peers together; a superadmin's sign-in re-signs every edge set written before. Bundled Fallback Server carries the same rule.

### Fixed

- **A linked node travels through catch-up again.** Linking a node advanced its clock past the one its author signed, so the node's receipt no longer verified on delta or full state and newcomers never received it; a `put` followed at once by a `link` lost its receipt outright. Every receipt now keeps the signed clock, and a write is only considered superseded by a newer value, not by a clock a link moved.

## [0.32.2] - 2026-09-02

### Fixed

- **The Fallback Server serves rooms without a Security Manager again.** Bundled GenosSRV 0.10.2: since 0.10.0 the server judged every operation by its author's signature even where the room ran no Security Manager, so the plain, unsigned operations those rooms send were all refused and the server held nothing for them — a room relying on it for memory got none. The authorship gate now exists only where the room runs a Security Manager, exactly as the browser core does. Rooms with one are unchanged and still refuse unsigned operations. No API or wire change: every 0.32.x peer interoperates.

## [0.32.1] - 2026-09-02

### Security

- **A verified signature vouches only for what it signed.** The authorship gate memoized recovered authors by signature alone, so a signature it had already verified would lend its author to any other payload presented with it. The cache is now keyed by signature and payload; a reused signature over a different payload is recovered afresh and refused. No API or wire change: 0.32.0 and 0.32.1 peers interoperate. Bundled GenosSRV 0.10.1 carries the same fix.

## [0.32.0] - 2026-09-02

### Security

- **Every operation is judged by its author's signature, on every path.** State arriving through catch-up (`deltaSync`, `fullStateSync`) used to be applied by clock alone, so a peer in the room could inject or delete plain data, or forge a role node, by relaying it. Every node, tombstone and edge now travels as the operation its author signed and is applied only if that author may make it — RBAC for plain data, owner or collaborator for ACL nodes, a superadmin's receipt for roles. Full state goes through the same path as live operations. A relay needs no authority: the receipt travels with the node.
- **A role is set only by a superadmin's signed write.** A `user:` node belongs to its identity, which may rewrite it; only a superadmin in `superAdmins` sets `role` or `expiresAt`. The superadmin's write stays on the node as its receipt and travels with it, so any peer relays a promotion and every peer verifies it.
- **A passkey protects the private key with a secret only the authenticator yields.** WebAuthn PRF replaces the stored challenge; nothing on disk decrypts the key. Reloads resume silently; a new browser session asks the authenticator. Authenticators without PRF fall back to the previous scheme and say so. The API is unchanged.
- **Update a room's peers together, and redeploy the Fallback Server with its constitution.** State written by earlier versions carries no receipt and stops travelling through catch-up until a superadmin signs in once, which re-signs everything it holds. GenosSRV 0.10.0 verifies incoming operations and role receipts against `GDB_SUPERADMINS`. Bundled GenosRTC 0.31.0 stretches room passwords (wire-breaking for rooms with a password) and caps inflated payloads. See [MIGRATION.md](MIGRATION.md).

## [0.31.3] - 2026-08-31

### Changed

- **Peers resolve their default relay list from a CDN.** The bundled transports ship GenosRTC 0.30.2: the list no longer comes from `relays.genosdb.com`, which Spanish ISPs black-hole during football season — measured twice in one evening, 150 seconds without so much as a TCP connection, while the CDN answered normally from the same line. A peer with a cached list survived that; a fresh one found no relays and quietly never met anybody. Same curated list, same public repo, now served from `cdn.jsdelivr.net/gh/estebanrfp/gdb@main/relays.json` — no rate limits, more than one provider behind the address, so a single blocklist cannot cut off discovery. Nothing changes in the API: `rtc.relayUrls` still bypasses the endpoint completely, and the cached-list fallback still covers a failed fetch.

## [0.31.2] - 2026-08-31

### Fixed

- **The bundled Fallback Server heals like the browser does.** `genossrv.min.js` ships GenosSRV 0.9.1: a failed live send returns its operations to the queue and retries instead of logging and losing them, exact clock ties resolve to the same deterministic winner as the browser engine — in the conflict resolver and in the full-state merge alike — and its vendored transport reports an undeliverable channel instead of staying silent. Browser and server now share the whole 0.31.1 convergence contract; no wire change.

## [0.31.1] - 2026-08-31

### Fixed

- **A live send that cannot deliver now heals itself.** The live broadcast path used to release its operations before the transport confirmed anything, and a channel racing toward close swallowed them silently — the last write of a session could vanish with no trace and nothing to repair it until the next join. Operations now stay queued until the send resolves; a failed send keeps them and retries every second until the channel heals or the peer rejoins (the bundled GenosRTC now reports an undeliverable channel instead of dropping data); and the join handshake is sent twice, covering channels that report open before being writable — the digest gate makes the repeat free. Event-driven end to end: a room at rest pays nothing — no timers, no extra messages, no background scans.

- **An exact clock tie between two concurrent writers can no longer freeze a node in permanent divergence.** Two peers writing the same node in the same millisecond with equal logical counters used to reject each other's operation forever — and the state digest, blind to values, declared them converged, so no encounter could ever repair it. On a tie, every peer now picks the same winner through a deterministic value comparison, on the live path and on full-state catch-up alike; a tie against a deletion still refuses to resurrect. No wire change and no API surface — older peers interoperate unchanged.

## [0.31.0] - 2026-08-31

### Changed

- **`$near` runs in the core query engine.** Proximity queries — `{ location: { $near: { latitude, longitude, radius } } }`, top-level or under a field — work out of the box with no option to enable, run inside the engine's single filter pass, and sort and paginate with the engine's own semantics. Validation accepts finite numbers only, and a node sitting exactly on the equator or the prime meridian now matches correctly. A bounding box needs no dedicated operator: `{ "location.latitude": { $between: [minLat, maxLat] }, "location.longitude": { $between: [minLng, maxLng] } }`.
- **Leaner distribution.** The npm package and the public repository drop stale build artifacts, and the module loader table matches what actually ships. No changes to the sync protocol or the data path.

## [0.30.0] - 2026-08-30

### Added

- **The sync handshake now carries a state digest — converged peers exchange nothing.** Every `sync` request ships a compact, order-independent digest of the sender's whole graph; when it matches the receiver's own, the reply is silence instead of the recent operation window. A room at rest pays a few bytes per encounter instead of re-shipping its history, and any mismatch falls through to the delta and full-state paths exactly as before. Older peers ignore the field and are answered as always — no migration needed, and a Fallback Server on 0.8.x interoperates unchanged: redeploying GenosSRV 0.9.0 is optional and simply extends the same saving to the server's encounters.

### Changed

- **The oplog joined the graph's debounced persistence cycle.** It used to write its full window to localStorage synchronously on every operation, so a burst of N ops paid N whole-window serializations on the main thread — the reason busy rooms could feel frozen once the window filled. `saveDelay` (default 200 ms) now governs both stores, and a burst costs one write.

- **The bundled GenosRTC hardens its relay-list resolution.** The list is refreshed on every boot (cache-busted, so a browser never serves a stale copy) and kept in localStorage as the peer's own fallback — a peer that ever fetched a list can no longer be muted by an unreachable endpoint, and when no list is available at all the console now says so instead of staying silent.

## [0.29.0] - 2026-08-30

### Changed

- **Improved the signaling mechanism of the bundled GenosRTC.** Custom `rtc.relayUrls` keep working exactly as before.

## [0.28.1] - 2026-08-29

### Fixed

- **Rewriting an id that holds a pre-0.28 encrypted record no longer throws.** `db.sm.put` assumed every stored record carried key envelopes and crashed with a `TypeError` on records written by earlier releases, leaving those ids stuck. The owner now simply rewrites the id and it is reborn in the envelope format — the old ciphertext stays unreadable, exactly as 0.28.0 established. The same check closes a consistency hole in the new format too: a writer listed as collaborator but holding no envelope is refused with a clear error instead of re-keying a record it cannot read, which would have locked out every other reader.

## [0.28.0] - 2026-08-29

### Added

- **Cryptographic read revocation on encrypted nodes.** `db.sm.put` now seals each record with a random per-node content key, wrapped for each authorized reader as a *key envelope* (ephemeral ECDH over secp256k1 → AES-256-GCM) stored on the node itself. `db.sm.acls.grant(id, address, level)` on an encrypted node adds an envelope for that reader — every level includes read — and `db.sm.acls.revoke(id, address)` **rotates the content key**, re-encrypts, and re-wraps for the remaining readers only: from that write on, the revoked identity holds bytes it cannot open, no matter which peer relays them. `db.sm.get`/`db.sm.map` decrypt for any session holding an envelope, and a `write`/`delete` collaborator updates the record through `db.sm.put` with the envelopes staying valid. The boundary is cryptography plus the 0.27 authorship gate — never network topology. Revocation is forward-only by nature: what a reader could decrypt while authorized, they may have copied; rotation protects everything written after.
- **Identities publish a verifiable public key.** Signing in stamps the account's compressed secp256k1 key (`pub`) on its `user:` node — that is what lets an owner wrap an envelope for an address. The key needs no trust in the node carrying it: `grant` verifies it hashes to the target address before use, so a forged directory entry can only fail loudly, never redirect an envelope. Accounts whose `user:` node predates this release publish theirs on their next sign-in.

### Changed

- **`db.sm.put` records use the envelope format exclusively — records encrypted by earlier releases no longer decrypt.** The previous self-only format (a key derived from the owner's private key) could not be shared and is gone, with no migration path by design: re-save durable encrypted data once after upgrading. Field-level `encryptDataForCurrentUser`/`decryptDataForCurrentUser` are untouched.
- **Update a room's peers together if they use `db.sm.*`.** A 0.27 peer cannot decrypt envelope records — its own included — and a 0.28 peer cannot decrypt the old format. Everything else interoperates unchanged: plain nodes, ACL nodes, the sync paths and the authorship gate are wire-identical, and **GenosSRV needs no redeploy** — a superpeer stores and serves sealed records without reading them, which is exactly the point.

## [0.27.1] - 2026-08-29

### Fixed

- An owned node written just before a reload lost the signature that lets it travel. Signing in re-signs your own unsigned nodes.
- An oplog entry whose node was gone travelled as an empty value, creating null nodes on peers. Redeploy GenosSRV 0.7.1.
- A second database opened in the same page left the first without security. Each now carries its own Security Manager.

### Changed

- Bundled `genosrtc.min.js` drops the `offchain.pub` relay, which was failing to connect.

## [0.27.0] - 2026-08-28

### Security

- **Node-level ACLs are now enforced on the sync paths, not only on live ops.** Ownership was checked op-by-op but never during state reconciliation: `deltaSync` and `fullStateSync` merged by timestamp alone, so a peer running modified code could overwrite — or delete — any node it did not own by broadcasting a newer clock, the owner's own node included. Every owned node now travels with its author's signed payload, and an authorship gate re-checks it on every apply path (live, delta and full state); a write to a node you neither own nor collaborate on is refused by every honest peer. Encrypted `db.sm.put` records are covered too (their owner lives in `value._meta.owner`). `user:` nodes, governance and any ownerless data never touch the gate and are unchanged.

- **Wire format changes — update a room's peers together, and redeploy the Fallback Server (GenosSRV 0.7.0).** A peer on this build refuses owned nodes that arrive without provenance, so a room mixing 0.26.x and 0.27.0 stops converging on owned nodes (ownerless data still flows). GenosSRV carries the same gate: an un-updated Fallback Server would relay owned nodes stripped of provenance and updated browsers would reject them — convergence stopping silently at the server. Redeploy it alongside your clients.

- **One-time migration.** Owned nodes written before this release carry no provenance, so they do not travel through catch-up until re-signed. Any ordinary write to a node re-signs it; for durable data, re-save an identity's owned nodes once after upgrading. Nothing is lost locally — it just does not propagate until re-signed.

## [0.26.3] - 2026-08-26

### Fixed

- **A regular expression written as a literal in a query now filters.** `db.map({ query: { name: /^ana/ } })` matched *every* node instead of the ones it describes: a `RegExp` is an object, so the filter walked it looking for operators, found none, and an empty set of conditions is vacuously satisfied — the query passed everything through in silence. Literals are now evaluated as what they are, honouring their own flags (`/^ana/i` is case-insensitive, `/^ana/` is not); the `{ $regex: '…' }` form is untouched. The same rule governs `db.sm.map()`, which selects the encrypted nodes with a literal internally: it returned the whole graph — public nodes and other users' records included — and now returns only Security-Manager nodes, so it decrypts what it should and no longer spends the graph's whole length on every call. Queries you write with `$eq`, `$in`, `$startsWith`, `$regex` or a bare value are unaffected.

## [0.26.2] - 2026-08-26

### Fixed

- **The ids `db.sm.put` hands out now work in `db.link` and `db.unlink`.** Encrypted nodes live under an internal Security Manager prefix, and the graph API resolved ids literally — so linking the id `sm.put` returned looked up a node that does not exist and skipped the edge with a generic warning. With the SM loaded, `link`/`unlink` now resolve their arguments the way the rest of the SM surface always has: an exact graph match wins, the SM-prefixed node is the fallback. Resolution happens once, on the writing peer — the operation travels already resolved, so nothing on the wire changes and mixed versions interoperate. On the way out, `sm.get` and `sm.map` return `edges` in the same user ids, directly reusable in `sm.get`; the core view (`db.get`/`db.map`) keeps showing raw graph ids, exactly as it shows ciphertext for encrypted values. Verified in-browser against the rebuilt bundle: public→encrypted and encrypted→encrypted links, translated edges, exact-match precedence when a public and an encrypted node share an id, and unlink through the same resolution.

## [0.26.1] - 2026-08-23

### Fixed

- **The bundled Fallback Server now applies `unlink`.** GenosSRV moves to 0.6.0: the server-side engine gains the same three mirrors of `link` (store, apply table, public method), so an always-on replica applies an edge removal instead of silently skipping it — an edge the room removed can no longer resurrect from the server's copy once the peer that removed it is gone. Verified end-to-end: browser → server (applied and persisted in SQLite) → a fresh browser joining later. **If you run a Fallback Server, redeploy it** alongside 0.26.x clients.

## [0.26.0] - 2026-08-23

### Added

- **`db.unlink(sourceId, targetId)`: the inverse of `link`.** Removes the directed edge from `sourceId` to `targetId` and leaves both nodes in place — stamped by the Hybrid Logical Clock, persisted, and synchronized like any other write, with `$edge` traversals dropping the removed edge immediately. Under the Security Manager the operation is governed by the existing `link` capability: whoever may create an edge may remove it. Typed beside `link` in the shipped declarations. On the wire it travels as a new `unlink` operation in delta sync; peers on 0.25.0 or older log a warning, skip it, and converge on their next full sync — update the peers of a room together so edge removals propagate promptly. No data migration, and no change to the bundled GenosRTC.

## [0.25.0] - 2026-08-16

### Added

- **Radio presence: `peer:seen` and `peer:lost` on `db.room`, delivered as a heartbeat.** The bundled GenosRTC moves to 0.29.0. A peer is *seen* the moment its announce reaches you through a relay — typically within a second, well before any WebRTC channel negotiates, and in cellular mesh regardless of whether a direct channel will ever exist. `db.room.on('peer:seen', (peerId, type) => …)` fires on every announce (first sight and each ~30 s refresh alike — consumers refresh a timestamp and deduplicate for display), `db.room.on('peer:lost', peerId => …)` only on an explicit farewell. Together they make one distinction precise that `peer:leave` alone never could: **a closed link is not a departure** — cellular mesh reseals links between living peers routinely, and presence models built on connection events undercounted rooms permanently. Purely additive and free on the wire: announces were already part of signalling; the transport stops discarding what they prove. The `type` argument names the declared kind when present (`'superpeer'`, `'native'`).

### Changed

- **The cells examples model presence by radio, and the two monitors now share one face.** `mesh-cells-monitor`, `mesh-cells-reach-probe`, `graph-p2p` and `todolist-cell` clear presence on `peer:lost` (the bye) and silence-timeout instead of on `peer:leave`, so their counts hold exact through mesh reconfigurations — the probe and monitor no longer dip when a link reseals. The web monitor additionally adopts the full radio model (instant appearance on first announce, placement by the engine's own rendezvous hash until gossip confirms) and the native monitor's exact visual language: one shared palette (peers orange, self blue, bridges amber, servers violet, native peers a light-cyan ring with a hollow core, cells green), the native's ring marks for bridges and cells, colour-coded stat figures, complete legends in both worlds — and a graph that only spends energy when something visible changes.

## [0.24.2] - 2026-08-15

### Fixed

- **Two peers meeting through a single relay connect in seconds, every time — previously a simultaneous join could go mutually deaf for a minute.** The bundled genosrtc moves to 0.28.1. In cells mode, admission's total isolation refused every signal until one's own topology sealed, and that guard was eating the one thing it could not afford to: the first contact. A joiner's offer landing before the receiver's first real seal was dropped silently — and where the default multi-relay list retries organically through per-relay dial slots, a single relay (the sovereign GenosSRV deployment) has exactly one slot, so both sides sat in silence until the pending-dial sweep and cooldown allowed a redial (~60 s, self-healing but long enough to read as broken). Admission's door now stays open while no sealed view contains another peer — never-sealed and solo-sealed alike — because a topology of one protects nothing; it closes exactly when a real roster exists to enforce, so the O(cellSize) isolation invariant is untouched for every working room. Dials also start on the first announce instead of waiting for the first seal, so first contact got faster across the board. Verified against the wire-parity Rust peer: simultaneous single-relay joins went from intermittently costing a 68-second recovery cycle to five consecutive runs converging in ~6.6 s, the sealed-topology admission verdicts are byte-identical in the conformance vectors, and the native-interop browser suites (cells mesh included) pass against this rebuilt bundle.

## [0.24.1] - 2026-08-15

### Fixed

- **A removed node's history can no longer poison the oplog.** Since 0.22.12 every sync encounter answers with the full oplog window — the correct reply, because a scalar watermark proves what a peer has seen, never what it holds. But the window carries a removed node's full history (`upsert` + `remove`), and the delta apply path never consulted the receiver's own tombstones: the upsert of a locally-absent node resurrected it and was re-recorded, the remove re-killed it and was recorded too. The graph always ended correct — which is exactly what kept this invisible — while the receiver's window gained another pair and served it back on the next encounter. Pairs doubled per encounter per side: measured live from six pairs to a full 500-op window of nothing but one dead node's history, evicting all useful operations and forcing every future encounter into full-state fallbacks. The delta upsert path now checks the receiver's own logged removals first — the same guard the full-state path always had — so a historic pair applies nothing and records nothing. This also closes a quiet LWW violation: an older concurrent upsert can no longer resurrect a node deleted with a newer timestamp over the delta path (delete-wins already held on the full-state path; the two paths now agree). The Fallback Server carries the same fix. Receive-side only, nothing on the wire changes: mixed versions interoperate, each updated peer stops amplifying and re-serving junk. Verified by executing real three-peer sync sessions (joins, offline writes, rejoins, oplog rotation) — the poisoning signature is gone and all convergence invariants hold — plus the full native-interop browser suite against the rebuilt bundle.

## [0.24.0] - 2026-08-15

### Changed

- **Cellular Mesh is re-architected around an epoch-sealed topology — cells are now fully isolated meshes.** The bundled GenosRTC jumps to 0.28.0. Previously the overlay negotiated its shape through continuous state gossip: every peer broadcast its cell and bridge claims every few seconds, the topology emerged from whatever arrived, and under real conditions — background tabs, census noise, divergent views — rooms re-organized endlessly while data could cross cells over surviving direct links, defeating the overlay's purpose. The topology is now a pure function of a sealed roster snapshot: every peer derives identical cells (rendezvous hashing), one elected bridge per cell (per-cell hash rank whose full order doubles as a succession line — a dead bridge is replaced at the next seal, no negotiation, no messages), and per-channel audiences, so no topology data travels the wire at all. Isolation is enforced at three independent layers: connections exist only along sealed roles, every frame is audience-targeted at the sender, and receivers drop anything outside their role — verified live with bridges disabled: nothing crosses. Join bursts collapse into a single atomic reorganization (quiet-seal); departures emit a bye beacon that clears the census in one relay hop, so a closed tab leaves the topology in ~5 seconds instead of minutes; and an incoming offer no longer kills a healthy connection (the mutual-churn failure under many tabs). Roles are computed, never declared, which also removes a spoofing surface — a peer can no longer gossip itself into being a bridge. Measured on a 16-peer, 4-cell room across two browsers: identical topology on every peer, broadcast reach 16/16 in ~30 ms. The overlay's wire behavior changed: update every peer in a room together, and redeploy the Fallback Server alongside your clients.
- **The cells configuration is one knob.** `rtc: { cells: true }` for defaults, or `rtc: { cells: { cellSize: N } }` — peers per cell, default 10; a room of N peers forms `ceil(N/cellSize)` cells. `cellSize: 'auto'`, `bridgesPerEdge`, `maxCellSize`, `targetCells` and `debug` are retired; unknown options are ignored, so existing configs keep working untouched. Cells logging now follows the shared `gdb('db', { debug: true })` flag like every other module.

### Removed

- **The overlay's health telemetry.** `getMetrics()`, `getCellHealth()` and the `mesh:health` event are gone, and `mesh:peer-state` / `getState()` no longer carry `health` fields — none of it fed a single decision (election is by hash, cleanup by sealed roster, succession by census). `mesh.ping(peerId)` stays, and only the target answers now, so the returned RTT finally measures the peer you asked for instead of the fastest listener.

## [0.23.4] - 2026-08-14

### Fixed

- **Rapid delete or write bursts no longer degrade into an endless resync loop.** The bundled GenosRTC is rebuilt at 0.25.3. The 0.23.3 watchdog could kill a peer that was merely busy: its proof-of-life pong was produced inside the room's sequential receive chain, so a peer digesting a heavy op burst answered too late, was destroyed mid-sync, and every kill forced a bigger resync — rapidly deleting many items left two browsers endlessly swapping their lists. Pongs now bypass the chain entirely, answered the moment the frame is identified. Verified live: mass-delete bursts converge cleanly, and the wifi-cut self-healing and 12-tab cellular mesh roster remain intact. Update every peer in a room together, and redeploy the Fallback Server alongside your clients.

## [0.23.3] - 2026-08-14

### Fixed

- **Two ways a pair of peers could stay permanently diverged are gone.** The bundled GenosRTC is rebuilt at 0.25.2, closing two failure modes that the default multi-relay list had been masking and a single-relay room exposed. Rapidly reloading one of two connected browsers and writing immediately could desynchronise them forever — the reloaded tab returns with the same peer identity and the other side silently discarded its redial; an offer from an already-"connected" peer is now taken as the reboot it proves, and the pair reconnects in seconds. And a network drop (wifi off, NAT rebinding, a suspended laptop) could leave both sides holding connections stuck in apparent 'connected' with neither ever re-dialing; a watchdog now pings peers whose channel goes quiet and replaces any that leave a ping unanswered — which also keeps NAT mappings alive in idle rooms and renegotiates channels degraded into multi-second round trips. Verified live: reload-and-write resynchronises every time, a long wifi cut with offline writes reconverges on its own ~30 seconds after the network returns, a quiet room holds indefinitely, and 12 cellular-mesh tabs keep a stable roster at full broadcast reach. The wire format is unchanged, but only updated peers self-heal — update every peer in a room together, and redeploy the Fallback Server alongside your clients.

## [0.23.2] - 2026-08-13

### Fixed

- **The published TypeScript declarations now match the engine.** Declarations only — no runtime code changes; consumers pick this up with the package update. `acls.set` was declared as `set(nodeId, acl)`, the reverse of what the engine implements and the docs describe (`set(value, id?)`) — the exact wrong call an AI assistant reproduced in [#40](https://github.com/estebanrfp/gdb/issues/40), since assistants read `index.d.ts`; it now also documents that `owner` and `collaborators` are engine-managed. `acls.grant` required its permission argument to be one of `'read' | 'write' | 'delete'` at runtime while the types declared it optional `any`; the types now fail where the engine would. The security-state callback declared two of the six properties the Security Manager publishes, leaving `abbrAddr`, `isWebAuthnProtected`, `hasVolatileIdentity` and `hasWebAuthnHardwareRegistration` unusable from typed code — the payload is now a named `SecurityState`, and `db.sm.abbrAddr()` is declared. `$near` was declared with a shape the engine never reads (a `center` tuple); it now states the real one: `{ latitude, longitude, radius }`. And `db.use()` middleware declares its real signature — `(operations, previousStates: Map)`, where returning nothing discards the message — which the ACL middleware itself relies on. The type-test fixtures had codified the reversed `acls.set` call; they now exercise the documented API, and `@ts-expect-error` guards lock each regression.

## [0.23.1] - 2026-08-11

### Fixed

- **Rooms pointed at a single signalling relay connect in seconds again.** Setting `rtc: { relayUrls: ["wss://your-relay"] }` — one entry, the shape the guides recommend when you run your own signalling server and want nothing to leave your infrastructure — left two browsers opened at the same moment waiting 60 to 95 seconds before they could see each other and begin syncing; with two or more entries it was always about six. The cause was in the bundled transport, not in any relay, which is why every relay showed it: a peer claimed its dial slot only after gathering ICE candidates, a window of up to five seconds, so a repeat announcement arriving inside it started a second dial that overwrote the first, and since an answer is matched to a dial by peer and relay position alone — it carries no offer identifier — the reply to the first offer was then handed to the wrong connection. That connection stalls silently rather than failing, so nothing recovered until a 57-second reap and the 30-second cooldown behind it had passed. The bundled GenosRTC is rebuilt at 0.25.1, which claims the slot when the dial is decided and releases it if the offer fails, keeping one dial in flight per relay. Measured with two browsers booting simultaneously, three runs each: a single self-hosted Cloudflare relay 6.7 / 6.0 / 6.0 s where it was 94.2-96.6 s, and a single public relay 6.3 / 6.2 / 6.2 s where it alternated between 6 and 94. Reloading one browser and writing from it resynchronises in under a second. Nothing changes for rooms already listing several relays, the wire format is untouched and 0.23.0 peers interoperate — though each peer only stops waiting once it carries this build. If you worked around this by listing the same relay twice, one entry is enough again.

## [0.23.0] - 2026-08-09

### Changed

- **Synchronization now travels an order of magnitude lighter: compression moved into the transport, where every channel inherits it.** Compression used to live inside the sync payloads themselves — each delta or full state compressed its own operations, and the compressed bytes then crossed the channel's JSON serialization, so the format paid for its own envelope, and only the sync path was covered at all. The transport now compresses each message once, whole, right before the wire and inflates it on arrival: after the Security Manager signs and before the receiver verifies, so signatures are untouched — and every channel benefits, synchronization, presence and application data alike. Nothing new ships to pay for it: the codec is the browser's own, zero dependencies added, the bundle unchanged. Measured on a 210-item room: a newcomer receives its full state for 7.9 KB where it cost 83.3 KB, and two peers reconciling after working apart exchange 13.9 KB where they exchanged 145.8 KB — ten times lighter, with convergence times unchanged — while the per-message capacity ceiling rises in the same stroke, since the chunk limit now bounds compressed size. Local storage is untouched; there is nothing to migrate. The wire format changes: peers on 0.22.x cannot read the new frames, so update every peer in a room together, and redeploy the Fallback Server alongside your clients.

## [0.22.12] - 2026-08-09

### Changed

- **Delta synchronization is now bidirectional: peers reconcile with each other instead of one catching up to the other.** The delta exchange was built as one-way catch-up — a peer returning to a room asks what it missed, and the peer that stayed answers. That is exactly what a returning peer needs, and it remains the common case. It does not describe what happens when *several* peers have moved: devices that each wrote while unable to see one another are not one behind and the rest ahead, they have diverged, and each holds something the others are missing. Every encounter now reconciles in both directions. Each peer answers with its full operation-log window rather than a selection computed from the other's clock — a scalar clock proves what a peer has **seen**, never what it **holds**, so it cannot decide what to send — and the receiving side's per-operation clock merge keeps what is new and discards what it already has. The practical gain: a room converges carrying everything its peers wrote while apart, no matter how many of them worked offline or in which order they wrote. Verified across three browsers, each writing its own item while disconnected: afterwards every one of them holds all three. The wire format is unchanged and mixed versions interoperate, though a peer still on an older build keeps answering the old way — update every peer in a room to get reconciliation in both directions. The exchange costs at most `oplogSize` compressed operations per encounter: bounded, and paid once when peers meet. The Fallback Server gains the same reconciliation; redeploy it alongside your clients.

## [0.22.11] - 2026-08-09

### Fixed

- **Coming back after a long outage is now prompt, not merely eventual.** 0.22.10 made a reconnected peer restore its subscriptions; this release makes sure the socket reopens soon enough for that to matter. Three things worked against it. The retry delay doubled with no ceiling, so a few minutes offline could push the next attempt minutes away. When the network came back, a socket left half-open by an attempt started while still offline was spared instead of replaced — so the `online` event, the fast path that normally recovers instantly, was ignored in exactly the case it exists for, and recovery fell through to that stretched timer. And a redial left the previous socket's close handler attached, letting a second retry loop start on the same relay and inflate the same delay. The retry delay is now capped at 30 seconds, an explicit reconnection replaces a stalled attempt rather than sparing it, and a redial releases the socket it supersedes. Recovery is immediate when the browser reports the network returning, and 30 seconds is the worst case if it never does. The cap is paid for with steady low-rate retries: a relay that stays down is now redialed every 30 seconds instead of drifting to hours. Verified across two browsers after a five-minute disconnection — the write made offline arrives as soon as the network is back — and short interruptions behave exactly as before, since the paths that changed are the ones only a long outage reaches.

## [0.22.10] - 2026-08-09

### Fixed

- **A peer that loses its connection now comes back able to listen, not just to speak.** Turning wifi off, writing something, and turning it back on left that write stranded: it never reached the other device, and every write after it stayed stranded too ([#36](https://github.com/estebanrfp/gdb/issues/36)). The offline window itself was never the problem — peers find each other through relays, so with no network there is nothing to discover. What failed was the return. On reconnecting, the peer's subscriptions were not restored: they had been sent once at start-up, and a relay keeps no memory of a socket that dropped. The peer's outgoing announcements resumed and everything looked healthy, but nothing was listening on its behalf, so no one dialled it back — it could announce itself and could not hear the answer. Subscriptions are now re-sent every time a socket opens, reconnects included. Verified across two browsers on a real wifi drop: the item written offline arrives when the network returns, and the room keeps syncing afterwards.

## [0.22.9] - 2026-08-07

### Fixed

- **A peer that received a full state can now relay it forward — offline role propagation works through any peer.** State absorbed through a full-state sync was applied to the graph but left no trace in the operation log, so the receiving peer could not serve those nodes as a delta later: anyone returning and asking "what happened since I left?" got silence about them. The canonical three-browser governance walkthrough failed exactly there — the relay window held the newcomer's node but never forwarded it, so a returning superadmin could not see him, let alone promote him; and because a node could arrive either as a live operation (logged) or inside a full state (not logged), the failure was timing-dependent and looked intermittent. Merged nodes and applied deletions are now recorded in the oplog with their original timestamps, in the browser core and in the Fallback Server alike. Verified end to end twice: three isolated origins with a browser as the relay, and the same sequence with the Fallback Server as the always-on relay — in both, a guest who never coincided online with the superadmin comes back already promoted. If you run a Fallback Server, redeploy it alongside your clients.

## [0.22.8] - 2026-08-07

### Fixed

- **The Fallback Server now reconciles full state like the browser core.** The superpeer shipped as `dist/genossrv.min.js` still replaced its whole graph when it received a full state, so the one peer meant to be the room's durable memory could drop the nodes only it held — the same behavior corrected in the browser in 0.22.7, left in place on the server. It now merges node by node through the Hybrid Logical Clock, answers with its own state when it holds nodes the sender lacks, and propagates deletions instead of forgetting them. Verified against a live server: with a node of its own already stored, a browser joining an empty room ends with both nodes on each side, where before the server was left with only the newcomer's. If you run a Fallback Server, redeploy it alongside your clients.

## [0.22.7] - 2026-08-06

### Fixed

- **Full-state sync no longer costs a peer its data.** When a device joined a room, the peer that already held the data could end up with the newcomer's state replacing its own — the nodes were gone from memory and from disk, which is why reloading did not bring them back. Full state is now reconciled through the Hybrid Logical Clock: the newer version of each node wins, nodes held by only one side survive, both peers converge, and deletions propagate instead of reappearing when a peer reconnects with an outdated copy ([#34](https://github.com/estebanrfp/gdb/discussions/34)). Verified across two browsers on the ACLs + Governance testbed and on a two-device setup: divergent writes converge, and a delete survives the other peer coming back with a stale graph. **Update every peer in a room:** the wire format is unchanged and mixed versions interoperate, but a peer still on an older build keeps the previous behavior on its side.

- **`SecurityManager` typings cover the methods the module actually exports.** `db.sm.map()` and `db.sm.remove()` were missing from the interface, along with `isCurrentSessionProtectedByWebAuthn()`, `getMnemonicForDisplayAfterRegistrationOrRecovery()` and `setGovernanceStateChangeCallback()`. They resolved through the interface's index signature, so calling them compiled — as `any`, with no autocompletion and no checking, which is the failure mode that hides typos instead of catching them. `map()` is declared without a callback parameter, matching the documented behavior that it does not support realtime mode: each call performs a fresh decrypt-and-query cycle.

### Changed

- **`oplogSize` now defaults to `200` (was `20`).** Twenty recent operations were too small a window: a normal editing session overruns it in minutes, and past that point peers fall back to the heavier full-state path. The new default keeps ordinary sessions on the fast path. It is paid for per write — on a mass-insert benchmark the cost moves from ~37 µs to ~65 µs per operation, invisible at human interaction rates and only noticeable in bulk imports, which can still set a smaller value explicitly.

## [0.22.6] - 2026-08-06

### Fixed

- **Removed the `engines` pin — installs are clean on every toolchain.** The package declared `node: "23.x"` and `npm: "11.x"`: exact pins, not floors, so every install from a current Node LTS raised `EBADENGINE` (and failed outright wherever `engine-strict` is on), while pointing at a Node release that reached end of life in 2025 ([#33](https://github.com/estebanrfp/gdb/issues/33)). It was stale development metadata, never a requirement: GenosDB publishes prebuilt browser bundles with zero runtime dependencies, and the optional Fallback Server runs on Bun. With no runtime to constrain, the field is gone rather than replaced by a number that would go stale again.

## [0.22.4] - 2026-08-01

### Fixed

- **`room.replaceTrack()` typings and docs now match the shipped behavior.** The documented signature `(oldTrack, newTrack, stream, targets?)` never existed in any released build — the real one is `(oldTrack, newTrack, targets?, meta?)`: the third argument selects the target peers and the sender is located from `oldTrack`, so no stream is involved at any layer. Following the old signature made the `MediaStream` be read as a target list. The rest of the per-track API is surfaced for the first time: `room.addTrack(track, stream, targets?, meta?)`, `room.removeTrack(track, targets?)`, and the `track:add` event — which emits four arguments (`track, stream, peerId, metadata`); the typings previously dropped the metadata. Runtime untouched: this release corrects `index.d.ts` and the API reference, verified against the source and both shipped bundles.

### Added

- **`llms.txt` ships with the package.** A curated, verified map of GenosDB for AI agents inspecting the package: what it is, what it is — and isn't — good for, the frozen public contract with the details models most often get wrong, and where each guide lives. Also available at the repo root.

## [0.22.3] - 2026-08-01

### Changed

- **Minimal, actionable error for the legacy `new GDB()` constructor.** The guard still narrated a migration that ended long ago and linked twice to the retired GitHub Wiki. It now throws a single line — ``GenosDB is not constructed with `new`. Use: const db = await gdb(name, options)`` — matching MIGRATION.md and the published typings. The `GDB` export stays so the mistake fails with guidance instead of `GDB is not defined`. No public API changes.

### Fixed

- **Documentation dead links, repo-wide.** The Medium publication was deleted and the GitHub Wiki disabled, so every link pointing at them was dead: 19 Medium links (README, ROADMAP, WHITEPAPER, PHILOSOPHY) now resolve to their live twins on [genosdb.com](https://genosdb.com), whitepaper citations credit the actual venue, and wiki references moved to their in-repo equivalents under `/docs`, which is the single source of the documentation.

## [0.22.2] - 2026-07-21

### Fixed

- **Real TypeScript typings — the npm "TS" badge now tells the truth.** The published `index.d.ts` was a one-line stub (`declare module 'genosdb'`): it silenced the compiler and typed the entire API as `any`, while npm's automatic badge suggested full type support ([#32](https://github.com/estebanrfp/gdb/issues/32)). The package now ships complete typings for the public API — `gdb()` and every option (`rtc`/cells, `sm`, modules, tuning), CRUD signatures, `map` with typed events and both argument orders, the query operators (all 19, kept permissive so dynamic queries never fight the compiler), `db.room` events (including `peer:join`'s `type`), channels and media, and the Security Manager with ACLs. GenosDB itself remains pure JavaScript — the runtime and every bundle are byte-identical; the typings are authored in `types/index.d.ts` and copied into the dist by the build. Verified by compiling the documented usage examples with `tsc --strict`.

## [0.22.1] - 2026-07-12

### Fixed

- **`db.room.leave()` works again on Cellular Mesh rooms.** The transport unification shipped in 0.21.0 left the cells wrapper without the documented `leave()` method — calls became silent no-ops (optional chaining hid the missing function), so with `rtc: { cells }` a peer could not cleanly exit the room while the page stayed open: remote peers kept seeing it as connected (ghost presence). Restored with full-mesh parity: `leave()` tears down the cellular overlay and closes the underlying connections, and remote peers receive `peer:leave` immediately. Verified live A/B. Classic full-mesh rooms were never affected; neither was the universal cleanup path (closing the tab). Ships in the rebuilt `dist/genosrtc.min.js`.

## [0.22.0] - 2026-07-11

### Added

- **Peer types on `peer:join`.** The event's callback gains an optional second argument: `db.room.on('peer:join', (peerId, type) => …)`. The Fallback Server declares itself as `'superpeer'` (regular peers carry no type), so applications can badge infrastructure in monitors or keep it out of user rosters with a one-line check. The type travels once inside the connection handshake — no extra traffic, no new API, old handlers unaffected. Informational, not authenticated. All five mesh monitor examples render it: dedicated node color, `SRV` badge and legend entry.

## [0.21.0] - 2026-07-11

### Added

- **GenosSRV — the Fallback Server ships with the dist.** `dist/genossrv.min.js`: a persistent superpeer for any GenosDB room in **one file with zero dependencies** — pure-JS WebRTC (no native addons), SQLite WAL persistence, the full query engine, and both transports (`--cells` / `GDB_CELLS=1` to match rooms using `rtc: { cells }`). Run it anywhere Bun runs: `bun genossrv.min.js <room>` (or `npm run server -- <room>` from this repo). It behaves as just another peer — same protocol, same verification — and adds the one guarantee no browser can offer: being always on. Peers that were offline catch up from it the moment they return; data survives every browser closing. Optional presence via `--room` (mesh monitors and presence UIs then show the server); a courtesy detector prints one actionable warning if the transport doesn't match the room's. See the rewritten [Fallback Server](docs/genosdb-fallback-server.md) guide.
- **The superpeer can govern: superadmin identity + 24/7 governance engine.** Give the server a signing identity (`GDB_SM_KEY`: a BIP39 mnemonic or a `0x` private key) and its operations are signed with exact browser-SM parity — every peer verifies them with machinery it already has; authority comes from your clients listing the server's address in `sm.superAdmins`, revocable by removing it. Add rules (`GDB_SM_RULES`: **inline JSON** or a path to the same rules module your application declares) and the governance engine runs **24/7**: in a browser it only runs while a superadmin keeps a tab open — on the superpeer, onboarding, merit promotions and demotions no longer depend on anyone being connected. Verified live end-to-end: the stock governance-ladder demo climbed `guest → user → manager → admin` (and back down on lost merit) governed entirely by a cloud worker, with the browser's SM verifying every signed role change.
- **Embedded signaling relay — own the discovery layer too.** `GDB_RELAY=1` (or `--relay`) makes the Fallback Server serve an ephemeral Nostr relay on `$PORT`: the exact protocol subset GenosDB signaling uses, nothing ever stored, every event schnorr-verified before retransmission, JSON health status on `GET /`. Point your application's `rtc.relayUrls` at the server and the entire stack — signaling, persistence, governance — runs on your infrastructure; with your relay as the only entry on both sides, not even discovery metadata leaves it (`GDB_RELAY_URLS` mirrors `rtc.relayUrls` for the CLI). Verified: browser↔server discovery exclusively through the embedded relay, and forged events rejected. This replaces the external nostr relay deployment guide (`docs/nostr-guide.md`, removed) — one path, one artifact.
- **One-click deploy.** The repo now carries its own deployment manifests — `Dockerfile` (copies `dist/genossrv.min.js` from the repo itself, so a deploy runs exactly the version you clicked from), `app.json` (the form: room, transport, identity, superadmins, rules — the entire server is configurable through environment variables) and `heroku.yml` (worker process for the pure-P2P mode; a web process serves relay mode, which binds `$PORT`). The Fallback Server guide's **Deploy to Heroku** button is back and verified on a real dyno; the same Dockerfile deploys on any container platform. Hardened for container runtimes along the way: the server creates its SQLite directory itself (platforms like Heroku drop Docker `VOLUME` mount points), survives the async UDP errors ICE probing produces on some networks (previously a crash-loop), and rate-limits those warnings so production logs stay readable. Note: on ephemeral-filesystem platforms the SQLite file lives as long as the dyno — on restart the superpeer re-syncs from whatever peers are online.

### Changed

- **One transport bundle: `dist/genosrtc-cells.min.js` is gone.** GenosRTC unified its entry points — `dist/genosrtc.min.js` (62 KB) now carries both transports and routes by the room config, so the core always lazy-loads the single module and passes the `cells` flag through. **The public API is unchanged**: `rtc: true` and `rtc: { cells: … }` behave exactly as before; full-mesh apps download ~10 KB more than the old mesh-only bundle. Apps served from immutable dists (npm) are unaffected; only a stale-cached `gdb.min.js` from a mutable CDN path could briefly request the removed file until its cache refreshes.

### Fixed

- **Simultaneous dials could leave two peers connected-but-deaf.** When two peers dialed each other at once over different signaling relays, the gateway kept the replacement connection but the room ignored it and stayed attached to the destroyed pipe — both sides looked connected while no data flowed, until the next reconnection. The room now adopts the replacement connection (muting the old handlers so their late close can't evict it) and re-fires `peer:join`, which restarts the idempotent sync handshake on the live channel. The window was rare and self-healing with browser timing but reliably reproducible with server peers. Ships in the rebuilt `dist/genosrtc.min.js`.

## [0.20.0] - 2026-07-03

### Changed

- Internal cleanup. Prefix and text queries are served by the core operators: `$startsWith`, `$endsWith`, `$contains` and `$text`.

## [0.19.0] - 2026-07-03

### Added

- **Opt-in debug logging: `gdb(name, { debug: true })`.** GenosDB's internal logs (~170 call sites: OPFS persistence, delta sync, security manager, plugins, GenosRTC network events) are now **silent by default and switchable at runtime** — previously they were stripped from the build entirely, so integrators could never surface them. Passing `debug: true` enables the full internal log stream across the core, **every lazy-loaded plugin bundle and the GenosRTC transport**. The logger is a build-injected, bundle-scoped shim (`log.info/warn/error` → gated `console`), so it adds **zero imports to the source, nothing to the page's globals, and ~1 KB gzip** to the main bundle; native `console` methods are bound directly, preserving the caller's `file:line` in DevTools. The production console is now **completely clean** — even the attribution banner only prints in debug mode. Host applications' own `console` is never touched.

### Fixed

- **`rtc: { cells: { debug: true } }` was a silent no-op in production.** The cellular overlay's verbose logger (`console.debug('[cells]', …)`, gated by the public `debug` option documented in the API) was stripped from `dist/genosrtc-cells.min.js` by the build's console dropping, so enabling the option never printed anything. Console stripping is removed from the build pipeline (logging is now runtime-gated), which brings the option back to life; the `[cells]` channel uses `console.debug`, so it lands in DevTools' "Verbose" level.

### Changed

- **Worker persistence errors report through one channel.** The OPFS worker's direct `console.error` calls are removed; failures already reach the main thread via the existing `postMessage({ type: 'error' })` → rejected-promise path, where they are logged (gated) with full context.

## [0.18.0] - 2026-07-03

### Added

- **Cellular Mesh — partitioned WebRTC transport.** Rooms can now organize themselves into cells with deterministically elected bridge peers, so each peer keeps connections only to its own cell plus its bridge relations instead of the whole room: **connections per peer scale with cell size, not room size** (measured live: 13–18 connections at 16 peers where a full mesh holds 30 — and the gap widens with every peer that joins). Cell assignment uses rendezvous (HRW) hashing over the signaling census, bridge election is a pure function of the shared roster — both endpoints derive the same verdict independently, no coordination messages — with guaranteed egress on both sides of every edge, and cross-cell delivery rides bridge forwarding with per-message dedup: **100% delivery verified across cells and across browsers**. The overlay is self-tuning and production-calibrated: cells of 10 with the first split at 11 peers (small rooms keep the optimal direct mesh), ring+fingers neighborhood for O(log C) diameter, orderly wave-based bootstrap (bounded dialing with a global half-open cap), automatic recycling of connections that never establish (keeps the browser's per-process connection budget clean across long sessions), and a periodic state keep-alive so late joiners converge on the full roster within seconds. Opt-in per app with one line — `gdb(name, { rtc: { cells: { cellSize: 'auto', bridgesPerEdge: 2 } } })` — while `db.map`/`put`/`remove` and sync stay identical, and `rtc: true` keeps the classic full mesh untouched. See the one-line migration in [examples/todolist-cell.html](https://github.com/estebanrfp/gdb/blob/main/examples/todolist-cell.html) and the live topology in the mesh monitors. Rebuilds `dist/genosrtc-cells.min.js` and `dist/genosrtc.min.js`.

### Changed

- **Mesh monitors report engine truth with calm rendering.** All five cell monitors (d3, lite, modern, particles, retro) now read bridge roles straight from the engine's gossiped state (single source of truth), expire peers that leave silently, and repaint only when the visible model actually changes — steady graphs, exact bridge badges, lower CPU. [examples/graph-p2p.html](https://github.com/estebanrfp/gdb/blob/main/examples/graph-p2p.html) joins the cellular mesh with bridge and cross-cell link styling plus cell tags.

## [0.17.0] - 2026-06-27

### Fixed

- **P2P discovery could stall completely when a single signaling relay was unreachable.** GenosRTC's gateway gated the entire announce/discovery phase behind a `Promise.all` over every relay's readiness — and a relay socket that never opens (down, slow, or hanging the WebSocket handshake) leaves its `ready` promise *pending forever* rather than rejecting, so the `Promise.all` never resolved and **no announce was ever sent on any relay**, including the healthy ones. Because GenosDB joins with a fixed `appId` and every peer derived the **same** deterministic relay set, one dead relay stalled discovery for **all** peers at once: the room existed and `db.room` responded, but peers never found each other and P2P sync silently never started. Each relay now subscribes and announces **independently** the moment it connects; a relay that never opens leaves only its own task pending and can no longer block the others, so discovery proceeds on the first available relay. `gdb()` / `join()` stay synchronous — the top-level-`await` contract is unchanged, only the internal barrier is removed. Rebuilds `dist/genosrtc.min.js` and `dist/genosrtc-cells.min.js`.

### Changed

- **Default Nostr relay set curated and discovery retuned for faster, more reliable peer connection.** The built-in relay list is replaced with **10 relays verified empirically** — each one publish→echo round-trip tested with the ephemeral event kind GenosRTC actually uses — dropping relays that don't relay ephemeral kinds, require payment / NIP-05 / PoW, or were unreachable. `defaultRedundancy` is raised **5 → 10** so every peer connects to the whole verified list instead of a 5-relay slice: previously a deterministic `appId`-seeded shuffle silently discarded the most reliable relays (well-known relays were in the list but never used). The shuffle is disabled, so all peers use the same list in the same fastest-RTT-first order, maximizing the relay overlap that ephemeral signaling depends on. `ANNOUNCE_INTERVAL_MS` is lowered **5333 → 2500 ms** to shorten the discovery window for late-arriving peers (announce payloads are tiny, so the extra traffic is negligible). Together these cut the time-to-first-peer and remove the intermittent-connection behavior caused by landing on a fixed set of slow or dead relays. Rebuilds `dist/genosrtc.min.js` and `dist/genosrtc-cells.min.js`.

## [0.16.0] - 2026-06-21

### Added

- **SM-ACLs — delegated deletion.** `db.sm.acls.grant(nodeId, address, 'delete')` now works: an owner can grant another user permission to **delete** a specific node, closing the gap where the API reference advertised `'delete'` as a grantable permission while `grant` accepted only `'read'`/`'write'` (and so threw at runtime). A `'delete'` collaborator may now remove the node — via `db.sm.acls.delete(id)` or a `remove` op — and, since delete implies write, edit it too; the ACL middleware enforces this on **every** peer, so a non-owner *without* the grant is still rejected (the delegation is scoped, never global). Owner-only deletion and `'read'`/`'write'` grants are unchanged — fully backward-compatible. The ACLs testbed ([examples/acls.html](https://github.com/estebanrfp/gdb/blob/main/examples/acls.html)) demonstrates it: the owner grants `delete` per note and the recipient gets a **Delete** button on a note shared with them. Rebuilds `dist/sm-acls.min.js`.

## [0.15.2] - 2026-06-11

### Fixed

- **`db.clear()` left the peer silently divergent from the network.** Clearing wiped the local graph but kept the peer's sync watermark (`globalTimestamp` + its persisted `<dbName>_time` key) and its oplog. On reconnect the peer announced a recent watermark, so other peers computed an **empty delta** and the cleared peer never re-pulled pre-existing data — two peers in the same room could hold permanently different states with no error. The stale oplog could also serve "ghost" deltas referencing nodes that no longer existed locally. `clear()` now resets the watermark and empties the oplog (the Hybrid Logical Clock is deliberately untouched so new writes still win LWW), making its semantics coherent: *renounce the local copy and history, and take the documented full-state path on the next sync*. **Behavior change:** clearing while peers hold data means the data is restored from the network on reconnect — the correct P2P semantic (a distributed dataset cannot be deleted by wiping one local cache). Verified live: after `clear()`, the next handshake produces a `fullStateSync` on both sides and the room reconverges.
- **`db.clear()` now persists the cleared state through the worker instead of deleting the OPFS file directly.** The old main-thread `removeEntry` only knew about OPFS, so on browsers where the persistence worker had fallen back to IndexedDB the stored graph survived a clear and resurrected on reload. Clearing now saves the empty graph through the worker — which writes to whichever storage tier is actually in use, under the per-file lock — and its BroadcastChannel `update` makes other same-origin tabs reload the cleared state too. Less code, every tier covered.

### Changed

- **Perf & Realtime Stress Test (`examples/perf-stress-test.html`) reworked.** Honest metrics: fulfilled and rejected puts are counted separately, and **ops/s** is computed over pure write time (UI yields excluded), with write vs wall time shown side by side. New **Sync Protocol Observatory** card counts `sync` / `deltaSync` / `fullStateSync` messages live — connect a second browser, close it, insert, and reopen it to watch the Hybrid Delta Protocol switch between delta and full-state catch-up. `saveDelay` and `oplogSize` are now configurable knobs at init.

## [0.15.1] - 2026-06-11

### Fixed

- Geospatial `$near` queries fixed end-to-end, and their examples completed: `examples/query-geo.html` (query playground over a live map) and `examples/geo-nearby.html` (device geolocation).

## [0.15.0] - 2026-06-10

### Removed

- **Governance — rule-level role expiry (`then.expiresIn` / `then.expiresAt` / `then.expiresTo`) and the `revertExpiredRoles` auto-revert engine.** A self-reverting temporary role granted by a *standing* condition created a renewal loop (it expired, reverted, and the still-true condition re-granted it). The governance engine is now a pure **last-match-wins** resolver: a role is a function of the node's current state each cycle, and demotion/reversion is expressed as an ordinary rule. **SM-level expiry is unchanged** — `assignRole(addr, role, expiresAt)` still grants a time-limited role and the Security Manager still enforces it network-wide (`verifyUserRoleLocal` / `verifyIncomingOperations`); only the governance-rule sugar was removed. Rebuilds `dist/sm-gov.min.js`; docs updated in [docs/governance.md](https://github.com/estebanrfp/gdb/blob/main/docs/governance.md).

## [0.14.2] - 2026-06-10

### Changed

- **Governance — last-match-wins conflict resolution.** The engine now evaluates **all** rules each cycle and resolves every `user:<address>` node to a **single** role: the one proposed by the **last matching rule** in the list. Rules ordered easy→hard form a stable merit ladder where climbing a tier overrides the lower ones and losing the condition **auto-demotes** — no explicit demotion rules needed. Each node is written **at most once per cycle**, only when its role actually changes, eliminating the per-rule flicker and redundant ops of the previous sequential apply. Existing rule sets keep working (the last applicable rule already won de facto); the change makes it explicit, clean, and demotion-free. Docs: [docs/governance.md](https://github.com/estebanrfp/gdb/blob/main/docs/governance.md).
- **Governance viewer (`examples/governance.html`) reworked** to a 3-tier merit ladder — `user` → `manager` (≥2 pts) → `admin` (≥4 pts) — that demonstrates last-match-wins and automatic demotion (vote down). Removes the previous temporary-pass demo.

## [0.14.1] - 2026-06-10

### Added

- **Governance — `then.expiresTo` (auto-revert on expiry):** A temporary-role rule can now declare the role to fall back to when it expires. While a superadmin is online, the engine reverts any user whose `expiresAt` has passed to the rule's `expiresTo` role (opt-in — without it the stale label is left in place). Pairs with `expiresIn` / `expiresAt` (0.13.1) to model self-reverting temporary roles. Docs: [docs/governance.md](https://github.com/estebanrfp/gdb/blob/main/docs/governance.md).
- **Governance viewer (`examples/governance.html`) — temporary-role demo:** the viewer grants a 30-second "manager pass" funded by a point, with a live countdown and auto-revert to `user` via `expiresTo`. The point is **spent** on promotion, so the standing condition no longer holds and the pass does not auto-renew — earn another point to buy a new one.

## [0.14.0] - 2026-06-10

### Security

- **Node-level ACLs and role expiry are now enforced against malicious peers (Security-Manager hardening).** Previously these were honored only by the honest client: the cryptographically-verified author of an incoming operation was never propagated to the per-node middlewares, so a modified peer could write nodes it did not own and keep acting under an expired role. `verifyIncomingOperations` now (1) attaches the verified `signer` to every validated incoming operation, so the ACL middleware enforces per-node owner/collaborator permissions against **any** peer; (2) recognizes the real `upsert` write type and lets un-owned nodes through, so ordinary writes are unaffected; and (3) downgrades an expired role to `guest` when authorizing incoming operations, making role expiry (`expiresIn` / `expiresAt`) effective **network-wide**, not just locally. Completes the hardening flagged in 0.13.1. Verified with a compiled-bundle unit suite and a live three-browser adversarial test (a promoted peer's raw write to a note it does not own is rejected by the owner's peer, while its legitimate shares still deliver). **Behavior change:** cross-peer writes that were silently accepted before are now correctly rejected; legitimate owner/collaborator writes are unchanged.

## [0.13.1] - 2026-06-10

### Added

- **Governance — expiring roles (`then.expiresIn` / `then.expiresAt`):** A promotion rule can now grant a **temporary** role. Add `expiresIn` (duration in milliseconds, measured from the moment of promotion) or `expiresAt` (an absolute ISO string, `Date`, or epoch ms) to a rule's `then`, and the signed `assignRole` carries that expiry — enabling time-boxed moderators, trial accesses, temporary sanctions and event roles. Once the role expires the Security Manager stops honoring it locally (`verifyUserRoleLocal` rejects expired roles). Like the rest of the governance beta, expiry is enforced on the honest client; full P2P enforcement against a malicious peer is tracked for a later hardening pass. The engine does not revert the node's `role` field on expiry. Docs: [docs/governance.md](https://github.com/estebanrfp/gdb/blob/main/docs/governance.md).

## [0.13.0] - 2026-06-10

### Added

- **Governance engine (`sm-gov`) — rule-based role promotion:** The Security Manager can now promote (and demote) users automatically from declarative rules passed via `sm.governanceRules`. Each rule is `{ if, then: { assignRole }, offsetTimestamp? }`, where `if` is a **native GenosDB query** (the same language as `db.map`: `$gte`, `$lt`, `$and`, `$or`, `$regex`, …) evaluated against `user:<address>` nodes. The engine runs only while a superadmin is logged in — their key signs every `assignRole`, and every peer verifies it (zero-trust). Includes superadmin immunity and an optional `offsetTimestamp` (minimum time since the user node's last write). Full guide: [docs/governance.md](https://github.com/estebanrfp/gdb/blob/main/docs/governance.md).
- **Governance viewer example (`examples/governance.html`):** Interactive two-browser demo of the full cycle — time-based promotion (`guest → user`), merit-based promotion (`user → manager` on points) and demotion (`manager → user` when dropping below the threshold) — with a live role-transition log and a demo superadmin mnemonic for self-testing. Replaces the previous unfinished drafts.
- **Full security model showcase (`examples/acls.html`):** The ACLs testbed now demonstrates zero-trust + governance + node-level ACLs together: a one-button demo superadmin runs a governance console (live user/role list and signed promotions) while Alice & Bob join as write-blocked guests, get promoted by rule, and then create, share and revoke notes per user with `db.sm.acls.set` / `grant` / `revoke` / `delete`.
- **New examples:** `devconnect.html` (P2P developer network: SM identity behind a centered login modal, real-time directory via `db.map`, public/private chat over GenosRTC channels, GitHub profile import and Leaflet maps) and `collab-editor-basic.html` (minimal, no-login collaborative editor with live presence and debounced auto-save on top of GenosDB's automatic sync).

### Fixed

- **Governance rules were not evaluated:** the engine previously queried all nodes and ignored each rule's `if` condition, so role changes were not driven by the declared objectives. Conditions are now applied via the query engine and scoped to `user:<address>` nodes.
- **`examples/tictactoc.html` rework:** the previous version crashed on role selection (undefined `sendData`) and never synced state to late joiners; replaced with a typed `role`/`state`/`reset` message protocol, state broadcast on `peer:join`, a winner guard and a minimalist flat UI.
- **Docs — `db.room.getPeers()` return type:** corrected to a plain object keyed by `peerId` (it was documented as a `Map`).

## [0.12.10] - 2026-06-03

### Changed

- **Build-only dependencies moved to `devDependencies`:** `ethers`, `pako`, and `@msgpack/msgpack` are now `devDependencies`. The published package ships only the self-contained, pre-bundled `dist/` (these libraries are inlined at build time), so they are not required at runtime. As a result, `npm install genosdb` now pulls **zero** transitive dependencies.

### Security

- **Cleared false-positive `ws` advisory (GHSA-58qx-3vcg-4xpx, `ws <8.20.1`):** The alert originated from `ws` being pulled transitively through `ethers`, which GenosDB uses for cryptography only — its Node WebSocket provider is tree-shaken out, so no `ws` code ships in the bundle. Removing the runtime dependency surface means consumers are no longer flagged; a `ws >=8.20.1 <9` override keeps the dev/build tree clean. Resolves [#30](https://github.com/estebanrfp/gdb/issues/30).

## [0.12.8] - 2026-03-13

### Added

- **`db.sm.map(options)`:** New secure query method that decrypts SM-encrypted nodes in parallel and applies the same query engine as `db.map()` (`query`, `field`, `order`, `$limit`). Does not support realtime mode.
- **`db.sm.remove(id)`:** New secure remove method that deletes SM-encrypted nodes, automatically handling the internal `SM_ID_PREFIX_` prefix.

### Changed

- **SM `processNodeWrapperForResult`:** Extracted from `get()` to module scope so it can be shared by `get()` and `map()`, avoiding code duplication.

### Fixed

- **`createDebouncedTask` race condition (`gdb.js`):** Fixed a bug where rapid sequential operations (e.g., multiple `put`/`remove` calls) caused `TypeError: Cannot read properties of null (reading 'reject')`. The `deferred` reference is now captured locally before being nullified.

## [0.12.7] - 2026-02-18

### Changed

- **Testing Infrastructure:** Replaced Vitest/jsdom mock-based test suite with real browser testing via `agent-browser`. Tests now verify actual P2P sync between two browser sessions with screenshot evidence. Removed `vitest`, `@vitest/ui`, `jsdom` devDependencies, `setupTests.js`, `vitest.config.js`, and CI workflow.

## [0.12.0] - 2025-12-01

### 🚀 Major Feature: Cellular Mesh Overlay for Massive P2P Scalability

This release introduces a revolutionary **Cellular Mesh Network Architecture** to GenosRTC, enabling GenosDB to scale to tens of thousands of simultaneous peers while maintaining low latency and efficient message propagation.

### Added

- **Cellular Overlay System (`cells.js`):** A new P2P topology that organizes peers into logical "cells" with designated bridge nodes for inter-cell communication. This architecture reduces connection complexity from O(N²) to O(N) while maintaining network-wide message delivery.

- **Dynamic Cell Sizing:** The system automatically adjusts cell sizes based on network load using the formula `cellSize = ceil(sqrt(totalPeers / targetCells))`. This ensures optimal performance as the network grows or shrinks.

- **Automatic Bridge Election:** Peers are deterministically elected as bridges between adjacent cells using consistent hashing. Bridges maintain connections to neighboring cells, enabling efficient multi-hop message routing.

- **Configurable Overlay Options:** New `cells` configuration option in the `rtc` object:
  ```js
  const db = await gdb('mydb', {
    rtc: {
      cells: {
        cellSize: "auto",      // or fixed number
        bridgesPerEdge: 2,     // redundancy between cells
        maxCellSize: 50,       // upper limit per cell
        targetCells: 100,      // target number of cells
        debug: false           // enable debug logging
      }
    }
  })
  ```

- **Dynamic TTL Calculation:** Message Time-To-Live is automatically calculated based on network topology to ensure messages reach all cells without excessive propagation.

- **Mesh State Events:** New events for monitoring cellular topology:
  - `mesh:state` — Reports local peer's cell assignment, bridge status, and network metrics
  - `mesh:peer-state` — Reports remote peer states for visualization

- **Universal Network Monitor (`mesh-cells-monitor-d3.html`):** A powerful D3.js-based visualization tool that displays the cellular mesh topology in real-time and monitors **all** network traffic from any GenosDB application sharing the same database name.

### Changed

- **RTC Configuration Structure:** The `rtc` option now supports an extended object format for cellular networks:
  ```js
  // Basic RTC (no cells)
  rtc: true
  
  // RTC with cells (default options)
  rtc: { cells: true }
  
  // RTC with cells and custom options
  rtc: { cells: { cellSize: 10, debug: true } }
  
  // RTC with relay URLs and cells
  rtc: { relayUrls: [...], cells: { ... } }
  ```

- **Module Loading:** GenosDB now dynamically loads either `genosrtc.min.js` (standard) or `genosrtc-cells.min.js` (cellular) based on the `rtc.cells` configuration.

- **Public API Extended:** The `db` object now exposes:
  - `db.room` — The underlying room for advanced P2P operations
  - `db.selfId` — The local peer's unique identifier
  - `db.room.mesh` — The cellular mesh instance (when cells enabled)

### Improved

- **Network Efficiency:** Message propagation now follows optimized paths through bridge nodes, reducing redundant transmissions by up to 80% in large networks.

- **Scalability:** Tested architecture supports large-scale networks with O(√N) connection overhead per peer instead of O(N).

- **Bandwidth Optimization:** Deduplication via seen-message caching prevents message storms during high-traffic periods.

### Technical Details

| Metric | Without Cells | With Cells |
|--------|---------------|------------|
| Connections per peer | O(N) | O(√N) |
| Message hops (worst) | 1 | O(√N) |
| Network overhead | High | Low |
| Memory per peer | High | Constant |

### Migration Guide

Existing applications continue to work without changes. To enable the cellular mesh:

```js
// Before (still works)
const db = await gdb('mydb', { rtc: true })

// After (with cellular mesh)
const db = await gdb('mydb', { 
  rtc: { 
    cells: true  // or { cellSize: "auto", ... }
  } 
})
```

### Notes

- The cellular overlay is backward-compatible. Peers with and without cells enabled can coexist in the same network, though optimal performance requires all peers to use the cellular configuration.
- For networks under 100 peers, the standard RTC mode (`rtc: true`) may be simpler and equally performant.
- The `mesh-cells-monitor-d3.html ` monitor tool is invaluable for debugging and understanding network topology during development.

## [0.11.8] - 2025-10-12

### Improved
- **High-Performance OPFS Worker:** The persistence layer has been re-architected for maximum performance. It now uses **Transferable Objects** when communicating with the main thread, virtually eliminating data-copying overhead. This results in significantly faster load times for large databases and prevents UI blocking.
- **Intelligent Lock Management:** The OPFS worker now employs a more sophisticated locking strategy. It correctly identifies that asynchronous reads are safe to perform in parallel without a lock, while strictly enforcing locks for all writes and synchronous reads. This enhances concurrency and read performance, especially when an application is open in multiple tabs.

### Fixed
- **Cross-Tab Data Integrity:** Fixed a critical race condition where simultaneous writes from different browser tabs could lead to data corruption in OPFS. The new worker now uses the **Web Locks API** to ensure all write operations to a given file are serialized, guaranteeing data consistency across all sessions.

### Changed
- **Internal Worker Refactor:** The underlying code for the OPFS/IndexedDB worker has been completely rewritten to be more robust, maintainable, and readable, incorporating modern JavaScript features and best practices.

## [0.11.0] - 2025-09-11
### Added
- Security: container signing for `deltaSync` and `fullStateSync` when SM is active; verification on reception if signatures are present. Backward compatible with unsigned containers.
- Clear sync logs:
  - 💥 [FALLBACK TRIGGERED] Peer is too far behind. Sending FULL state as deltas.
  - 🚀 [DELTA SYNC SENDING] Found N new operations to send.

### Changed
- Sync protocol frozen (SM-agnostic):
  - Removed the “peer ahead” heuristic.
  - Send deltas only when there are operations since the peer’s timestamp.
  - Fallback to `fullStateSync` only if the requester has no reference (null/undefined) or is too far behind (older than oplog’s oldest).
  - `fullStateSync` is accepted when timestamps are equal; it is ignored only if local state is strictly newer.
- Compression: both `deltaSync` and `fullStateSync` travel compressed (MessagePack + pako).
- Core stays SM-agnostic: removed any governance-related mutation from delta handling.

### Fixed
- A–B–C propagation: preserved-signature relaying ensures role updates propagate even if the original signer goes offline.
- Avoided unnecessary full fallback when peers are already up-to-date.

### Notes
- Existing apps remain compatible. Zero-trust is enforced at container level when signatures are present, without changing GDB’s wire protocol.

## [0.10.2] - 2025-09-03

### Fixed
- **Role Propagation Issue:** Resolved a critical bug where roles assigned by superadmins could be lost during P2P synchronization due to timestamp conflicts. The issue has been fixed to ensure roles propagate correctly across peers without being overwritten.

### Improved
- **Conflict Resolution for Roles:** Enhanced the LWW strategy to handle role assignments more effectively, maintaining Zero Trust while fixing propagation in distributed scenarios.

### Notes
- This fix ensures that once a superadmin assigns a role, it persists and propagates reliably, even in complex P2P networks with multiple

## [0.10.0] - 2025-09-02  <!-- Usa la fecha actual -->

### Added
- **Access Control Lists (ACLs) Module:** Introduced a new optional ACL submodule for the Security Manager (`sm`). This feature enables node-level permissions (read/write) for collaborative applications. Users can grant/revoke access to specific nodes, with automatic enforcement via middleware. Configured via `acls: true` in SM options. Compatible with existing roles and P2P sync.

### Improved
- **Security Manager Extensibility:** Enhanced `sm.js` initialization to support dynamic module attachment (e.g., ACLs), ensuring `gdb.sm` is extensible before loading submodules. This resolves potential "object not extensible" errors and improves module loading reliability.

### Fixed
- **Module Loading Synchronization:** Fixed async timing issues in `gdb.js` and `sm.js` where submodules (like ACLs) could fail to attach due to premature object freezing. Now uses `await` for proper sequencing.

### Notes
- ACLs is backward-compatible and opt-in. Existing apps continue working without changes.

## [0.9.8] - 2025-08-30

### Improved
- **Instantaneous P2P Network Startup:** The GenosRTC signaling layer has been completely re-architected to a non-blocking, hybrid model. The system now connects immediately to a base set of relays (either user-provided or a built-in default list) without any initial network delay, resulting in a significantly faster application startup and peer discovery process.
- **Proactive Network Resilience:** A smart, dynamic fallback mechanism has been introduced. In parallel to the initial connection, the system schedules a connection to a secondary set of community-vetted relays from a local cache. The delay for this fallback is intelligently adjusted based on the health of the initial connections, ensuring the peer network proactively strengthens itself and remains robust even if primary relays fail.
- **Efficient Relay Management:** The system now actively manages its relay connections. It automatically detects and disconnects from relays that require Proof-of-Work (PoW) or are unresponsive, ensuring that signaling resources are always focused on the healthiest and most performant communication paths.

### Changed
- **Removed Blocking Relay Fetch:** The previous architecture, which relied on a blocking `fetch` call to retrieve a list of relays at startup, has been eliminated. The new non-blocking approach ensures that the application's initialization is never delayed by slow or unavailable network resources.

### Fixed
- **Security Manager Decryption Bug:** Fixed an issue in `sm.js` where the `get` function incorrectly referenced `ssm.signer` (a non-existent property), preventing decryption of user-owned data even when the session was active. This caused failures when loading encrypted notes. The fix updates the verification to use `ssm.localUserEthAddress`, ensuring proper session checks and maintaining zero-trust security without exposing sensitive internals.

## [0.9.7] - 2025-08-26

### Added

- **Autonomous Governance Engine (`governanceRules`):** Introduced a new, optional Governance Module that allows for the automatic enforcement of high-level business logic and data policies across the database. The engine is configured by passing a `governanceRules` array in the `sm` options. Operated exclusively by a logged-in `superadmin`, the engine periodically evaluates these rules, leveraging the full power of the `gdb.map` query engine to identify and act upon nodes that meet specific criteria.

### Changed

- **`sm` Configuration Extended for Governance:** The Security Manager configuration object now accepts a `governanceRules` property. This array of rule objects allows developers to define conditional logic using the same query syntax as `gdb.map`, enabling powerful, declarative data policies (e.g., role promotions, state changes, etc.).

### Improved

- **Hybrid Query Architecture for Governance Rules:** The governance engine employs a highly efficient hybrid strategy for rule evaluation. It first uses `gdb.map` to perform an optimized pre-filtering of candidate nodes based on indexable `value` properties (like `role`). It then applies more complex, non-indexable checks (such as time-based conditions on `node.timestamp.physical`) in-memory on the much smaller, pre-filtered set. This approach minimizes computational load while enabling sophisticated, multi-faceted rule definitions.

### Security

- **Strict Super Admin Control Over Governance:** The governance engine is designed as a trusted system component. It can only be activated and operated by a `superadmin` user who has successfully authenticated. This ensures that all automated data transformations are initiated and controlled exclusively by the highest authority within the network, maintaining a clear and secure chain of command.

## [0.9.6] - 2025-08-25

### Security

- **Enhanced "Secure-by-Default" User Onboarding:** The security model has been upgraded to enforce a principle of least privilege. New users now join with a `guest` role, ensuring read-only access until a `superadmin` explicitly promotes them. This architectural choice provides administrators with granular control over write permissions from the very start.
- **Instantaneous Super Admin Recognition:** The authority of `superadmin` users is now derived directly and exclusively from the static client configuration. This change guarantees that their administrative privileges are recognized immediately upon login, locally and without any dependency on network synchronization, solidifying a robust and predictable root of trust for the entire network.

### Changed

- **Streamlined Security State Management:** The internal API for managing user sessions and cryptographic signers has been refactored for superior encapsulation. All state transitions now flow through a single, well-defined public method, which enhances system stability and eliminates potential race conditions during login and logout sequences.

### Improved

- **Architectural Clarity in Role Verification:** The logic for role verification is now clearly delineated. `Superadmin` authority is confirmed via a static, immutable configuration, while all other user roles are dynamically verified against the distributed database. This clear separation of concerns makes the security model more auditable and easier to reason about.

## [0.9.5] - 2025-08-24

### Changed

- **Security Manager (SM) Initialization Hardened:** The configuration for the SM module has been made stricter to ensure secure and correct setups.
  - The `rtc: true` option is now **mandatory** when enabling the SM module, reinforcing that its core security features operate in a P2P context.
  - The module must be initialized with a full configuration object, including the mandatory `superAdmins` array (e.g., `sm: { superAdmins: [...] }`).

### Improved

- **API Encapsulation and Clarity:** The public API of the Security Manager (`db.sm`) has been significantly streamlined. Internal helper and utility functions are now properly encapsulated, resulting in a cleaner, more focused, and easier-to-use API for developers.
- **Bundle Size Reduction:** The improved encapsulation enhances tree-shaking, which can lead to a smaller final bundle size for applications that include the Security Manager module.

## [0.9.3] - 2025-08-21

### ⚠️ Breaking Change

- **P2P/RTC networking now requires explicit activation:**  
  The `rtc` flag must be set to `true` in the `gdb()` factory options to enable real-time P2P synchronization.  
  If omitted, the database will operate in local-only mode and will not connect to the network or relays.
  **Migration Guide:**  
  Update your initialization:
  ```js
  const db = await gdb("myDB", { rtc: true })
  ```
  Apps relying on automatic network sync must update their configuration to restore previous behavior.

### Changed

- **`relayUrls` and `turnConfig` options are now passed inside the `rtc` object:**  
  To customize relay URLs or TURN configuration, use:
  ```js
  const db = await gdb("myDB", {
    rtc: {
      relayUrls: ["wss://relay1.example.com", "wss://relay2.example.com"],
      turnConfig: [
        /* TURN server config objects */
      ],
    },
  })
  ```
  If you only want to enable RTC with default settings, simply use `rtc: true`.

### Improved

- Significantly reduced bundle size: GenosRTC is now dynamically imported only if RTC is required.
- Prevents unwanted network connections, improving privacy and audit scores.

## [0.9.0] - 2025-08-21

### ⚠️ Breaking Change

- **P2P/RTC networking now requires explicit activation:**  
  The `rtc` flag must be set to `true` in the `gdb()` factory options to enable real-time P2P synchronization.  
  If omitted, the database will operate in local-only mode and will not connect to the network or relays.
  **Migration Guide:**  
  Update your initialization:
  ```js
  const db = await gdb("myDB", { rtc: true })
  ```
  Apps relying on automatic network sync must update their configuration to restore previous behavior.

### Improved

- Significantly reduced bundle size: GenosRTC is now dynamically imported only if RTC is required.
- Prevents unwanted network connections, improving privacy and audit scores.

## [0.8.5] - 2025-08-20

### Added

- Internal maintenance.

## [0.8.3] - 2025-08-19

### Added

- **Modular Extension Support:** The GDB core now allows the creation and integration of new custom modules in a simple and secure way. The architecture enables extension without modifying the core.

### Changed

- **Secure Public API:** The public API exposes only the minimal resources required for extension and operation, without revealing internal method names or sensitive details, strengthening security and encapsulation.

### Notes

- Indexing modules are fully compatible with version 0.8.0 and above.

## [0.8.0] - 2025-08-19

### Added

- **Configurable Persistence Delay:** Added a `saveDelay` option to the `gdb()` factory function, allowing fine-grained control over the OPFS save debounce timing. This improves the balance between performance and data persistence.
- **Configurable Oplog Size:** Introduced the `oplogSize` option to configure the operation log's capacity, enabling optimization of delta-sync performance based on application needs.

### Changed

- **Unprecedented Write Performance:** The core engine's debouncing and asynchronous architecture have been optimized to handle extreme write loads. GDB can now process tens of thousands of operations per second across all modern browsers without blocking the main UI thread, ensuring a fluid user experience.
- **Performance:** Refactored the `createDebouncedTask` utility to be more concise and efficient. It continues to leverage `requestIdleCallback` to minimize main-thread impact during background tasks.

### Fixed

- **High-Throughput Stability:** Addressed potential UI hangs during massive batch operations. It is now recommended to set `saveDelay: 0` for such scenarios to ensure maximum stability and immediate persistence.

## [0.7.3] - 2025-08-18

### Fixed

- Fixed a bug affecting WebAuthn registration and login flows, which was introduced after refactoring core security modules to a factory pattern. This ensures that WebAuthn-protected identities can be created and accessed reliably.

### Notes

- If you encounter a similar error after updating, force a cache-less reload of your browser or append a version suffix to your import during development.

## [0.7.2] - 2025-08-18

### Changed

- Security modules moved to lightweight factory functions: `SoftwareSecurityManager` and `SoftwareWalletManager`. Public APIs preserved and behavior unchanged.
- `sm.js` updated to use the new factories, with idempotent middleware registration and a safer activation flow for signing/verification.
- Configuration is now passed explicitly as function parameters from GDB into composed modules (e.g., `sm`), avoiding hidden globals and enabling cleaner composition and testing.

Example (passing Security config into SM from GDB):

```js
const db = await gdb("rbacChatAppDB", {
  sm: {
    superAdmins: SUPERADMIN_ADDRESSES,
    customRoles: CHAT_APP_ROLES,
  },
})
const { sm } = db // Access the Security Manager
```

### Improved

- `sm.js` hardening around the middleware and storage path: middleware always returns an array; stable base IDs in `put()`; avoidance of double ID prefixes; `put()` returns the base ID consistently.
- Logging consistency across GDB core and Security Manager with unified icons/severity (❌/⚠️/✅/ℹ️). Messages during WebAuthn and security activation are clearer and less ambiguous.

### Fixed

- Avoided edge cases where `sm.put()` could generate malformed IDs.

### Notes

- Public `gdb.js` API unchanged. Builds passed; bundle sizes remain approximately the same.

## [0.7.0] - 2025-08-18

### ⚠️ Breaking Change

- Migrated GenosDB to an async factory function. You must now initialize the database using `const db = await gdb(...)` instead of `new GDB(...)`. This change enables asynchronous setup, better error handling, and future extensibility for remote and dynamic backends.

### Improved

- All database initialization is now promise-based, allowing for more robust startup flows and integration with async application logic.
- Updated documentation and examples to reflect the new async initialization pattern.

### Migration Guide

- Replace all instances of `new GDB(...)` with `await gdb(...)`.
- Ensure your application entry points and database-dependent logic are inside an `async` function or properly handle promises.

### Why?

- This change prepares GenosDB for advanced features such as remote initialization, dynamic configuration, and improved error reporting. It also aligns with modern JavaScript best practices for resource-heavy or network-dependent modules.

## [0.6.3] - 2025-08-13

### Improved

Optimized the peer synchronization protocol. The connection flow has been redesigned, making the newly connecting client responsible for initiating the sync process. This prevents the initial "sync storm," reducing network overhead and making the network join process more robust and efficient.

### Fixed

Fixed a critical synchronization loop that caused redundant data requests. A client reconnecting after being offline was not correctly updating its sync state (globalTimestamp), causing it to repeatedly request the same deltas or the full graph.
As a result of the above fix, the visual "flickering" effect in client applications has been resolved. Data is now processed in a single, coherent batch, ensuring smooth and atomic UI updates.

## [0.6.1] - 2025-08-11

### Fixed

- **RBAC Compatibility:** Restored full RBAC functionality by adapting the security module to the new GenosRTC P2P layer. The `rbac.js` component now correctly intercepts and signs outgoing messages via `syncChannel.send`, ensuring that role-based security and data signing operate as intended with the new architecture.

## [0.6.0] - 2025-08-11

### ⚠️ Breaking Change & Major Architectural Evolution

- **New Channel-Based Communication Architecture:** GenosRTC introduces a brand-new, event-driven real-time communication layer built from the ground up. All P2P interactions are now managed through a robust `channel` primitive, offering a unified, clear, and powerful interface for real-time data exchange.
  - **Example:** `const channel = room.channel('type'); channel.on('message', ...);`

### 🚀 Key Features & Capabilities

- **Standardized Event-Driven API:** The `channel` object delivers complete data payloads via the `on('message', ...)` event, providing a predictable and consistent interface for incoming data handling.
- **Built-in Transfer Progress Monitoring:** Supports an `on('progress', ...)` event for real-time monitoring of large data transfers without extra implementation.
- **Incomparable Network-Level Robustness:** Data transmission includes automatic timeouts and intelligent retries to prevent deadlocks and ensure reliability under unstable network conditions.
- **Encapsulated and Organized Communication:** Each communication type is fully encapsulated within its own `channel` object, formalizing data flow, reducing complexity, and strengthening overall system stability.

## [0.5.0] - 2025-08-10

### 🚀 Features & Major Enhancements

- **Introduced Recursive Graph Traversal Queries:** The query engine has been fundamentally enhanced with the new, recursive `$edge` operator. This powerful feature allows you to use an initial query to find starting points, then explore the entire descendant graph to return a complete list of all connected nodes that match a powerful sub-query. It resolves complex, multi-hop traversal logic within a single, declarative statement, eliminating the need for manual, client-side lookups.

### Changed

- **Internal Query Engine Architecture:** The core query processor has been re-architected to natively support recursive graph traversal. This architectural enhancement allows the query engine to evaluate and follow relational paths, making the new `$edge` operator possible within the `.map()` method.

## [0.4.3] - 2025‑08‑09

### 🚀 Features & Enhancements

- **Added `relayUrls` option to `GDB` constructor** — When provided, this replaces the default relay list and overrides relayRedundancy.

## [0.4.2] - 2025-08-08

### 🐛 Bug Fixes & Security Improvements

- **Fixed Critical P2P Authority Bug for Super Admins:** Resolved a fundamental flaw where a `superadmin` was incorrectly treated as a `guest` by receiving peers, causing legitimate administrative actions to be rejected. The permission system now correctly recognizes `superadmin` authority directly from the static configuration, allowing them to operate across the network without needing a pre-existing user node in the database.
- **Refactored and Simplified Permission Verification Logic:** The `verifyIncomingOperations` method in the `SecurityManager` has been significantly refactored. The complex, multi-stage logic for determining a sender's role has been replaced with a cleaner, hierarchical model. This not only fixes the Super Admin bug but also makes the entire permission validation process more robust and easier to audit for all roles.

### 🏛️ Architectural Notes & Security Design

- **Clarified "Source of Truth" for Permissions:** This version solidifies the security model for role-based permissions:
  1.  **Static Source of Truth (for Super Admins):** The ultimate authority for `superadmin` roles is the static list provided in the client configuration. This list is immutable during runtime and acts as the "root of trust" for the entire network, following a **Gobernanza por Consenso de Software** model. Each peer independently validates incoming super-admin actions against its own local copy of this list.
  2.  **Dynamic Source of Truth (for all other roles):** The authority for all other roles (`admin`, `manager`, `user`, etc.) is derived from data written to the distributed database itself (i.e., `user:*` nodes). These roles can only be assigned by a user who already holds the `assignRole` permission (typically a `superadmin`), creating a secure and auditable chain of trust.

## [0.4.1] - 2025-08-07

### 🐛 Bug Fixes & Stability Improvements

- **Fixed Critical RBAC Signature Verification Failure:** Resolved a bug where signature validation for incoming operations would incorrectly fail. The process for reconstructing the data payload for verification now correctly matches the payload that was originally signed, making P2P security checks reliable.
- **Resolved Distributed Permission Paradox in Delta Sync:** Corrected a critical logic flaw where a user could not receive their own role update from an authorized peer. The `SecurityManager` now correctly bases all permission checks for operations inside a delta on the **sender's role**, not the receiver's, ensuring permission changes propagate correctly across the network.
- **Enhanced RBAC Action Mapping:** Improved the `mapChangeTypeToRbacAction` helper function to be context-aware. It can now correctly distinguish a specific `assignRole` action from a generic `write` action, which was essential for fixing the permission paradox.

### Changed

- **Refactored Permission Logic:** The core permission validation logic within the `SecurityManager` has been refactored to be clearer and more robust, consistently using the sender's authority as the single source of truth for all permission checks.

## [0.4.0] - 2025-08-06

### 🚀 Features & Major Enhancements

- **Delta Synchronization Engine:** This version introduces a complete architectural overhaul of the P2P synchronization mechanism. GenosDB now uses a sliding-window Operation Log (Oplog) to exchange only the minimal set of required changes (deltas) between peers. This drastically improves network efficiency, reduces bandwidth consumption by up to 90%+, and makes real-time sync significantly faster, especially for large databases.
- **Robust Full-State Sync Fallback:** A smart fallback system has been implemented. If a peer is too far out of sync to be updated via deltas (e.g., after being offline for a long time), the system automatically detects this and sends the full, current state of the graph. This guarantees eventual consistency under all circumstances.
- **Compressed Delta Payloads:** All delta-sync network payloads are now compressed using `pako` (deflate) before transmission, further optimizing network performance and reducing latency.

### 🐛 Bug Fixes & Stability Improvements

- **Resolved Cross-Session Sync Corruption:** Fixed a critical bug where a rejoining peer could accidentally overwrite a more recent database state due to incorrect timestamp management on initialization. The system is now fully resilient to this scenario.
- **Eliminated Repetitive Sync Loops:** Corrected an issue where a peer could get stuck in a loop requesting deltas it had just received. `globalTimestamp` management is now more robust, ensuring a peer only requests data it genuinely lacks.
- **Enforced Strict Conflict Resolution:** Conflict resolution logic (LWW-CRDT) is now rigorously applied to all remote write operations (`upsert`, `remove`, `link`), preventing outdated messages from causing data loss.

### Changed

- **Internal Sync Protocol:** The internal `sync` message now initiates the new, more sophisticated delta-sync handshake protocol.

## [0.3.0] - 2025-08-05

### Changed

- Internal write operations now use a more descriptive `upsert` type instead of `insert`.
- Added backward compatibility to accept `insert` operations from older clients to ensure smooth network transition.

### Added

- Improved clarity and robustness in the internal write logic.

## [0.2.4] - 2025‑07‑30

### ⚠️ Breaking Change

- Package renamed from `gdb-p2p@0.2.3` to `genosdb@0.2.4`.
- Update imports accordingly:
  ```diff
  - import { GDB } from "gdb-p2p"
  + import { GDB } from "genosdb"
  ```

## [0.2.0] - 2025-07-30

### ⚠️ Breaking Change

- The database class has been renamed:

  ```js
  // Before
  import { GraphDB } from "gdb-p2p"
  const db = new GraphDB "todoList"

  // Now
  import { GDB } from "gdb-p2p"
  const db = new GDB "todoList"
  ```

## [0.0.31] - 2025-03-15

### Added

- New `put()` method for node creation.
- Link functionality for relationships between nodes.

### Fixed

- Fixed data deletion bug causing synchronization corruption with OPFS.

## [0.0.2] - 2025-05-05

### Changed

- Improved OPFS Worker module.
