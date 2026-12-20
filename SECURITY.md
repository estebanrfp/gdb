# Security Policy

## Introduction

Security is our priority. This document explains how we handle security issues.

## Security Model

GenosDB is **zero-trust and serverless**: every operation is cryptographically signed by its author and verified by every peer — there is no central authority to trust. Access is governed by layered, peer-enforced mechanisms:

- **RBAC** — a hierarchy of roles (`guest` → `user` → `manager` → `admin` → `superadmin`). A brand-new identity is a write-blocked `guest` until a superadmin signs a promotion.
- **Node-level ACLs** — per-node `read` / `write` / `delete` grants, enforced **against malicious peers**: the verified author of every write is checked against the node's owner and collaborators, on every path a write can arrive by — live operations and state reconciliation alike. A modified peer cannot write a node it does not own.
- **Governance** — a superadmin declares advancement rules up front; the engine resolves each user's role by **last-match-wins** (promotion and automatic demotion), signing every change for peers to verify — from a browser session, or 24/7 via the always-on [Fallback Server](docs/genosdb-fallback-server.md).
- **Confidentiality** — every peer in a room replicates the full graph, or with a [scope](docs/genosdb-scope.md) the parts it chooses to be in — and any peer may be in any part; what protects a record is encryption (`db.sm.put`), not who receives it. Selective replication cannot be a control in a serverless network: a modified peer can always re-forward what it already holds.

Full details: [cryptographic specification](CRYPTOGRAPHY.md) · [zero-trust security model](docs/zero-trust-security-model.md) · [SM architecture](docs/sm-architecture.md) · [ACLs](docs/sm-acls-module.md) · [Governance](docs/governance.md).

## Threat model

Any peer may run modified code, and the network — relays, superpeers, other peers — is hostile. A peer decides on its own copy only; every other peer verifies what it receives and applies nothing it cannot verify. Out of scope: a stolen mnemonic or an unlocked device — that is the identity itself.

What the model leaves open inside those bounds, by design: a signature is valid in every room that authorizes that address, so two rooms that share a superadmin share its authority — rooms that must stay isolated carry distinct constitutions. A tombstone lives only in the operation window, so state older than it can return through a laggard's full state. A room opened without `sm` has no gate at all. Among authorized writers last-write-wins decides; a clock more than two hours ahead of the receiver's applies nothing and moves no clock until the receiver's own time reaches it. The signaling layer authenticates nothing: a hostile relay or peer can deny discovery or observe metadata, never forge data. And a signed but unauthorized operation costs each receiver one signature recovery before it is refused.

## Network access

With `rtc` enabled, the engine connects to:

- **The relay list** — [`relays.json`](relays.json), a JSON list of `wss://` relay addresses published in this repository and served by the jsDelivr CDN. It is used when no `relayUrls` is given, and the last copy received is kept in `localStorage`.
- **Signaling relays** — WebSocket connections to the relays of that list, or to those in `relayUrls`.
- **STUN and TURN** — public STUN servers (Google and Cloudflare) so each peer can learn its own address, plus any TURN server given in `turnConfig`.
- **Peers** — direct WebRTC connections to the other peers of the room.

The [Fallback Server](docs/genosdb-fallback-server.md) uses the same transport, with `GDB_RELAY_URLS` in the place of `relayUrls`.

## Verified guarantees

Each guarantee is pinned by a conformance test run against the built engine, in real browsers over real WebRTC. Status as of 0.39.0.

| guarantee | status |
|---|---|
| Every operation is signed by its author and verified by every peer — live, delta and full state alike. What is not signed does not travel. | ✓ |
| A new identity is a write-blocked `guest` until a superadmin signs a promotion. Only a superadmin sets a role, on every path, and its newest signed decision is the role: an older one never rolls a node back, on any path or device. | ✓ |
| The priority path is the constitution's: a subject's write of its own role node never carries `priority`; only a superadmin's signature does. | ✓ |
| A promotion reaches a peer that was away through any relay, receipt intact. | ✓ |
| Node ACLs hold against a modified peer, on live operations and on state reconciliation. | ✓ |
| A collaborator writes a node's content, never its policy: a write by anyone but the owner that changes `owner`, `collaborators` or the envelope table is refused on every peer — so a `revoke` cannot be undone by a write from a copy that predates it, whatever its stamp — and an existing node without an owner takes one only from a role that could delete it. | ✓ |
| Read access to encrypted records is cryptographic: `grant` wraps a key, `revoke` rotates it. | ✓ |
| Governance promotes only with a superadmin's signature, from a browser or 24/7 from the Fallback Server. | ✓ |
| A governance time objective (`offsetTimestamp`) is met by the engine's own observation of the node — how long it has watched the node's current stamp — never by the age of a stamp the subject signed. | ✓ |
| An expired role is a guest on every peer. | ✓ |
| The Fallback Server relays proofs, never authority: it verifies incoming operations and refuses roles it cannot verify against its constitution. | ✓ |
| A passkey protects the identity's private key and post-quantum root — the key alone, when protected without the phrase — with a secret only the authenticator yields, or is refused: nothing the page persists decrypts it, and an application may keep the secret out of the tab altogether (`sm: { resume: false }`). | ✓ |
| An id that begins with its owner's address (`0x…:`) is created and written only by that owner and its collaborators, on every peer — the engine names owned nodes that way when it generates the id. Under any other id, a node the receiver has never seen belongs to whoever creates it first. | ✓ |
| Edges travel as the set their last `link`/`unlink` signed; on catch-up a peer takes a set only from an author allowed to link on that node, and only if it is newer than the one it holds. A forged, stale or unsigned set is refused; a removal rewrites no other node's set. | ✓ |
| A signed operation more than two hours ahead of a receiver's clock applies nothing and moves no clock; a catch-up envelope is a container that is never signed, never verified and carries no clock; two honest writers converge on the later write. | ✓ |
| A value an identity signs for the ephemeral channel (`db.sm.sign`) verifies on any peer as its author within a window (`db.sm.verify`); a changed value, a forged author or a stale envelope verifies to nothing, and no signed graph operation passes for one. Authorship in time — authorization stays the graph's. | ✓ |
| Every key derived from a secret is bound to its purpose: record envelopes, the self-only field and the passkey wrap derive with HKDF-SHA-256 and a purpose string, every sealed format is versioned, and a format this release does not write is refused with its reason, never opened. | ✓ |

## Supported Versions

We provide security updates for all versions of our project:

| Version | Supported          |
| ------- | ------------------ |
| All     | :white_check_mark: |

## Reporting a Vulnerability

If you find a vulnerability, report it so we can fix it quickly.

### What to Include

- Description of the issue  
- Steps to reproduce  
- Potential impact  
- Suggested fixes (if any)  

### Response Time

We’ll confirm your report within 48 hours and aim to respond within a week.

### Disclosure Policy

Do not publicly disclose the issue until we’ve fixed it.

## Security Practices

We follow these security practices to ensure the safety and reliability of our project:

- **Code Reviews:** All code changes are reviewed by the team to prevent vulnerabilities.
- **Automated Testing:** We use automated tests to detect potential security issues early.
- **Dependency Management:** We regularly update dependencies to address known vulnerabilities.
- **Secure Coding Standards:** We adhere to secure coding guidelines to minimize risks.
- **User Input Validation:** All user inputs are validated to prevent common attacks like injection.
- **Least Privilege Principle:** Access to sensitive resources is restricted to only what is necessary.