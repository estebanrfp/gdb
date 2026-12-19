# Compatibility — the versioning contract

"Wire-compatible" is a verified property here, not a promise. The native
engine is developed against a conformance suite that replays captured
browser traffic — topic derivation, signaling payloads, AES-GCM signaling
encryption, the sync dialogue, frame encoding, file-transfer framing,
Cellular Mesh routing and sealing — byte for byte where the protocol is
deterministic, and live against the published browser bundle where it is
not. A native release is cut only when that suite is green against the
browser version it pairs with.

## Pairing matrix

| Native | `genosdb` (npm) | GenosSRV | GenosRTC | Notes |
|---|---|---|---|---|
| 0.1.0 | 0.38.1 | 0.12.4 | 0.31.4 | genosdb 0.38 writes the same bytes as 0.37, and a `deltaSync` whose `operations` is not a plain array is ignored, as GenosSRV 0.12.4 does; `db.scope` (genosdb 0.37) — a replica in parts of the graph, one room per value; a difference that comes back is answered with everything; the genosdb 0.36 key derivations and containers (HKDF, versioned formats); the genosdb 0.36.1 authorship gate and governance; Cellular Mesh topology (epoch-sealed). The loser's rescue (genosdb 0.34) is browser behaviour: a native peer applies the rescued write by the clock and performs none |
| 0.2.0 | 0.39.0 | 0.12.5 | 0.31.4 | Post-quantum key envelopes, as genosdb 0.39: v3 (ECDH secp256k1 + ML-KEM-768) for each reader with a published ML-KEM key and v4 for the owner, keys derived from the recovery phrase; one form of signature and address on the wire; `grant` and `revoke` read a collaborator's address as `assignRole` does. Native 0.1.0 opens neither v3 nor v4: update a room's native peers along with its browsers. |

The matrix grows one row per native release. A row means: every capability
marked ✓ in the [capabilities matrix](capabilities.md) has been verified
against that browser version.

## What "same room" means

Two peers meet when they share all three of:

1. **Database name** — `gdb('my-app', …)` in the browser, `--db my-app` /
   `{"name":"my-app"}` natively. The name derives the room topics.
2. **Relays** — at least one relay in common. With none given, browser and
   native peers read the same published default list.
3. **Password** — same value or both absent. The password derives the
   signaling encryption key; mismatched peers simply never complete a
   handshake (no error — that is the protocol's privacy property).

Mode must also agree where it changes topology: a room running Cellular
Mesh (`cells`) and a room running plain full-mesh are both valid, but pair
peers in the same mode.

## Platforms

| Target | Built on | Needs at run time |
|---|---|---|
| `aarch64-apple-darwin` | macOS 15 | nothing — system frameworks only |
| `x86_64-apple-darwin` | macOS 15 (cross-compiled) | nothing — system frameworks only |
| `x86_64-unknown-linux-gnu` | Ubuntu 22.04 (glibc 2.35) | `libasound2` for the library (audio capture); the CLI needs nothing |

`x86_64-apple-darwin` is cross-compiled on Apple Silicon: CI builds and
packages it but runs no tests on it. It was checked by hand under Rosetta 2,
not on an Intel Mac: the Intel CLI served a room with a SQLite replica and
exchanged writes with the Apple Silicon CLI both ways, and a C program built
for x86_64 against the Intel library joined the room, read and wrote.

Everything else — opus, VP8, SQLite, TLS — is compiled in. Not built yet:
Linux on ARM64, Windows, iOS, Android.

## Version discipline

- Native versions are their own line — they do not track npm versions
  number for number; the matrix is the source of truth.
- A protocol-affecting browser release gets a verifying native release (or
  an explicit matrix note) before the row is extended.
- `gdb_version()` / `version()` report the artifact's version for support
  and bug reports.
