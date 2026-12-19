# GenosDB (GDB) – Decentralized P2P Graph Database

A lightweight, decentralized graph database designed for modern web applications, offering real-time peer-to-peer synchronization, SM ([Security Manager](https://github.com/estebanrfp/gdb/blob/main/docs/sm-architecture.md)) Provides WebAuthn-based authentication, role-based access control (RBAC), Access Control Lists ([ACLs](https://github.com/estebanrfp/gdb/blob/main/docs/sm-acls-module.md)), rule-based role promotion & demotion ([Governance](https://github.com/estebanrfp/gdb/blob/main/docs/governance.md)), and efficient local storage utilizing OPFS.

[![GenosDB live demo — Cellular Mesh P2P sync](assets/genosdb-hero.gif)](https://github.com/estebanrfp/gdb/blob/main/docs/genosdb-examples.md)

---

[![NPM Version](https://img.shields.io/npm/v/genosdb.svg?style=for-the-badge)](https://www.npmjs.org/package/genosdb)
[![License-SourceCode-Proprietary](https://img.shields.io/badge/Source%20Code-Proprietary-blue.svg?style=for-the-badge)](https://github.com/estebanrfp/gdb/blob/main/LICENSE)

[![Production Build](https://img.shields.io/badge/Production%20Build-Free%20for%20personal%20%26%20commercial%20use-brightgreen.svg?style=for-the-badge)](https://github.com/estebanrfp/gdb/blob/main/docs/index.md)

![Downloads on NPM](https://img.shields.io/npm/dm/genosdb)
[![jsDelivr](https://img.shields.io/jsdelivr/npm/hm/genosdb)](https://www.jsdelivr.com/package/npm/genosdb)

[![Tests](https://img.shields.io/badge/Tests-passing-brightgreen)](https://estebanrfp.github.io/gdb/tests/report.html)
[![Security](https://img.shields.io/badge/security-socket.dev-success)](https://socket.dev/npm/package/genosdb)
[![Post-Quantum Encrypted Records](https://img.shields.io/badge/encrypted%20records-post--quantum-success)](https://github.com/estebanrfp/gdb/blob/main/CRYPTOGRAPHY.md#76-post-quantum-envelopes-v3-v4)
![Project Status](https://img.shields.io/badge/status-stable--beta-blue)

![NPM Unpacked Size (with version)](https://img.shields.io/npm/unpacked-size/genosdb/latest)
![npm package minimized gzipped size](https://img.shields.io/bundlejs/size/genosdb)


<!-- ### Nostr.band Followers

![Nostr.band Followers](https://img.shields.io/nostr-band/followers/npub18c556t7n8xa3df2q82rwxejfglw5przds7sqvefylzjh8tjne28qld0we7) -->

## Table of Contents
- [How it works](#how-it-works)
- [Main Features](#main-features)
- [Project Status](#project-status)
- [Verification and Audits](#verification-and-audits)
- [Installation](#installation)
- [Documentation](#documentation)
- [Contributing](#contributing)
- [License](#license)
- [Business Inquiries Collaboration](#business-inquiries--collaboration)


## How it works

GenosDB runs **entirely in your browser** — there is no central database server. The Security Manager signs every operation with your key, nodes are stored locally in OPFS, and changes replicate **peer-to-peer over WebRTC** through [GenosRTC](https://github.com/estebanrfp/gdb/blob/main/docs/genosrtc-api-reference.md), GenosDB's own networking layer. Nostr relays only help peers discover each other — they never see your data.

```ascii
Nostr Relays
    │
    │ peer discovery only
    ▼

Browser + GenosDB
│
├─► Security Manager      (signs operations)
│
├─► Graph Store (OPFS)    (stores nodes)
│    │
│    ├─► Other Peers      (GenosRTC / WebRTC sync)
│    │
│    └─► BroadcastChannel (cross-tab)
│
└─► db.map subscriptions  (reactive queries)
```

## Main Features

### ✅ **GenosDB Core**

- **High-Performance Engine & Efficient Storage:** Utilizes OPFS for fast, local-first storage. The engine is optimized for extreme write loads, capable of processing tens of thousands of operations per second without blocking the main UI thread.
- **Powerful & Flexible Queries:** Supports standard CRUD operations for nodes and relationships, plus advanced, multi-hop recursive graph traversals to discover deep connections.
- **Real-time Synchronization:**
    - **Between Devices (P2P):** Employs an intelligent hybrid system (via GenosRTC) that combines real-time delta updates with a full-state fallback to ensure data consistency across all peers. This feature is enabled by initializing the database with the `{ rtc: true }` option.
    - **Between Tabs:** Uses BroadcastChannel for instant, local synchronization.
    - **Massive Scalability:** Optional Cellular Mesh topology (`{ rtc: { cells: true } }`) enables horizontal scaling to large-scale networks by organizing peers into cells with bridge interconnections. ([GenosRTC Cells](https://github.com/estebanrfp/gdb/blob/main/docs/genosrtc-cells.md))
    - **In Parts (Scope):** `db.scope(field, values)` puts a replica in parts of the graph — the channels it follows, the lands around it — each a sync room of its own: replicas that share no part are never connected. ([Scope](https://github.com/estebanrfp/gdb/blob/main/docs/genosdb-scope.md))
- **Optional Fallback Server (GenosSRV):** A zero-dependency superpeer (`dist/genossrv.min.js`) that keeps the room always available — durable memory, catch-up for returning peers, 24/7 governance, and optionally the room's own signaling. One file, one command, one-click deployable. ([Fallback Server](https://github.com/estebanrfp/gdb/blob/main/docs/genosdb-fallback-server.md))
- **Native Peers (GenosDB Native):** Desktop apps, services and always-on peers for macOS and Linux that join the same rooms as your web apps — a CLI, a C library, and Swift, Kotlin and Python bindings. ([GenosDB Native](https://github.com/estebanrfp/gdb/blob/main/native/README.md))
- **Optimized Data Handling:** Efficiently serializes data with the engine's own MessagePack codec and compresses it with the browser's native DEFLATE streams to reduce storage footprint and network payload.
- **Extensible & Modular:** The core is lightweight and carries no third-party library — serialization is the engine's own code, compression the browser's — and its capabilities can be easily extended with optional modules like the Security Manager.

## Project Status

- **Phase**: Stable Beta
- **Current Focus**: The project has completed its major feature development and has entered a hardening phase. Our current focus is on rigorous testing, performance tuning, and solidifying API stability for the first stable release.
- **Completed Features**:
  - Basic queries.
  - Advanced queries.
  - **Recursive Graph Traversal Queries:**
    Execute complex, multi-hop graph traversals using the recursive $edge operator. This operator uses the source nodes as a starting point to discover and return all connected nodes that match a powerful sub-query, regardless of their relational distance. The entire traversal logic is resolved within a single, declarative query, eliminating the need for manual, multi-step lookups in the application code. The query engine is designed to handle deeply nested relational paths with exceptional speed.
  - Distributed storage.
  - Conflict resolution module (LWW).
  - Performance optimization.
  - **Intelligent Hybrid Synchronization:**
    GenosDB overcomes the limitations of naive P2P sync with an intelligent, dual-mode engine. It automatically exchanges tiny, compressed Deltas between active peers using a sliding-window Oplog for blazing-fast, low-latency updates. For peers that are too far out of sync, it seamlessly switches to a robust Full-State Fallback, guaranteeing absolute data consistency for everyone, no matter how long they've been offline.
  - **Access Control Lists (ACLs):** Optional submodule for fine-grained, node-level permissions, allowing owners to grant/revoke specific permissions ('read', 'write', 'delete') to other users per node, complementing the existing RBAC system. On encrypted (`db.sm.put`) records these are cryptographic: `grant` shares a per-record key envelope and `revoke` rotates the key, so revoked readers cannot decrypt anything written afterwards.
  - **Governance (Role Promotion & Demotion):** Optional engine that resolves each user's role from declarative rules (native GenosDB queries) using **last-match-wins** — a merit ladder where climbing overrides lower tiers and losing the condition auto-demotes. Every change is signed by a superadmin — from a browser session, or by the always-on Fallback Server. ([Governance](https://github.com/estebanrfp/gdb/blob/main/docs/governance.md))
  - **Fallback Server (GenosSRV):** Optional always-on superpeer shipped with the dist as a single zero-dependency file — durable memory, availability anchor for peers that reconnect, both transports (full mesh and Cellular Mesh), **24/7 governance**, and optionally the room's **signaling**, so discovery itself runs on your infrastructure. The entire stack in one deployable file: one command anywhere Bun runs, or a one-click deploy on any container platform. ([Fallback Server](https://github.com/estebanrfp/gdb/blob/main/docs/genosdb-fallback-server.md))

### 🧪 API Status: Stable Beta

> The GenosDB API is currently in a stable beta. We are actively adding features and improving stability.
> We recommend checking the [CHANGELOG](https://github.com/estebanrfp/gdb/blob/main/CHANGELOG.md) as we continue to refine the API for its first stable release.

### ✅ **Role Based Access Control (RBAC)**

- Customizable role hierarchy (`superadmin`, `admin`, etc)
- Biometric Registration and Authentication with WebAuthn
- Granular permissions (`read`/`write`/`delete`/`publish`)
- Role assignment with automatic expiration
- Cryptographic transaction verification

### ✅ **Security**

- Post-quantum encrypted records: hybrid ML-KEM-768 + ECDH key envelopes for every reader who has published an ML-KEM key; keys derived from your recovery phrase. [Spec](https://github.com/estebanrfp/gdb/blob/main/CRYPTOGRAPHY.md#76-post-quantum-envelopes-v3-v4)
- Digital signature of critical operations
- Real-time permission validation
- Secure storage of roles in internal graph
- [Security Manager (SM Architecture)](https://github.com/estebanrfp/gdb/blob/main/docs/sm-architecture.md)

## A Note on P2P System Reliability

GenosDB operates in a real-world P2P environment, which exposes the system to network uncertainties by design. Our engineering focus is on mitigating these uncertainties within our software through robust conflict resolution — last-write-wins per node with hybrid logical clocks, no CRDT library to run — and synchronization logic. While we cannot control external network conditions, our commitment is to the continuous research and development required to ensure the highest possible resilience of the GenosDB engine.

For deployments that need guaranteed availability on top of that, the optional [Fallback Server](https://github.com/estebanrfp/gdb/blob/main/docs/genosdb-fallback-server.md) adds an always-on superpeer — and can even host the room's signaling — without centralizing anything.

---

## Verification and Audits

GenosDB is closed source by design; what it does cryptographically is not. [CRYPTOGRAPHY.md](https://github.com/estebanrfp/gdb/blob/main/CRYPTOGRAPHY.md) specifies the protocol end to end — identity, operation signing, verification and authorization, ordering and replay, encrypted records, WebAuthn key protection, signaling and transport, persistence — and states the boundaries of the security model as design decisions with their reasons. Its last section is a set of commands anyone can run against the published npm bundle to confirm that it carries every primitive, parameter and format the document names: checking that requires no trust in the maintainer. [`tests/vectors/`](https://github.com/estebanrfp/gdb/tree/main/tests/vectors) carries conformance vectors executed from the reference with public test keys and a verifier that re-derives them from the specification alone — `node tests/vectors/verify.mjs`, or open [`verify.html`](https://estebanrfp.github.io/gdb/tests/vectors/verify.html) to run the published bundle over them in the browser.

- **Guarantees and their status** — [SECURITY.md](https://github.com/estebanrfp/gdb/blob/main/SECURITY.md) lists every guarantee, each pinned by a conformance test run in real browsers over real WebRTC, and how to report a vulnerability.
- **Independent review** — security researchers, auditors and organizations evaluating GenosDB are invited to review the specification against the bundle. Published audit reports are listed in [docs/audits](https://github.com/estebanrfp/gdb/blob/main/docs/audits/index.md), with date, reviewer and scope. To coordinate a review, see [Business Inquiries & Collaboration](#business-inquiries--collaboration).
- **Audit toolkit** — [genosdb-audit](https://github.com/estebanrfp/genosdb-audit) is open source (MIT): passive provenance checks against the official CDN release and review of Zero Trust evidence. Pull requests are welcome from anyone.

---

## Installation

### 1. Via NPM

```bash
npm install genosdb
```

```javascript
import { gdb } from "genosdb"
```

### 2. Direct use in browser from a CDN

```html
<script type="module">
  import { gdb } from "https://cdn.jsdelivr.net/npm/genosdb@latest/dist/index.min.js"
</script>
```

## Documentation

- **Technical Docs**: Find API references and guides in [/docs](https://github.com/estebanrfp/gdb/blob/main/docs/index.md).

- **Articles & Tutorials**: Explore concepts and use cases on [genosdb.com](https://genosdb.com).


For interactive, AI-assisted GenosDB documentation: 

[![Ask DeepWiki](https://img.shields.io/badge/Ask%20DeepWiki-007ec6)](https://deepwiki.com/estebanrfp/gdb)

Building with an AI coding agent? Install the official GenosDB skill — the frozen API, the patterns, the security model and the testing rules, maintained in its own repository and kept in step with every release:

```bash
npx skills add https://github.com/estebanrfp/genosdb-skill --skill genosdb --global
```

## Examples

We’ve created a collection of interactive examples to help you understand how GDB works in real-world scenarios. These examples cover everything from basic setup to advanced features like RBAC and P2P synchronization.

👉 [Explore /docs/Examples](https://github.com/estebanrfp/gdb/blob/main/docs/genosdb-examples.md)

Built something with GenosDB? Promote it in [Projects built with GenosDB](https://github.com/estebanrfp/gdb/blob/main/docs/genosdb-examples.md#awesome-projects--showcases) by opening an [issue](https://github.com/estebanrfp/gdb/issues) — your AI assistant can draft it for you.

## Project Documentation
- 🧭 [ROADMAP.md](https://github.com/estebanrfp/gdb/blob/main/ROADMAP.md) (Planned features and milestones)
- 📄 [WHITEPAPER.md](https://github.com/estebanrfp/gdb/blob/main/WHITEPAPER.md) (Architecture and design paper)
- 📜 [PHILOSOPHY.md](https://github.com/estebanrfp/gdb/blob/main/PHILOSOPHY.md) (Project philosophy, founder history, and coreprinciples)
- 🏠 [README.md](https://github.com/estebanrfp/gdb/blob/main/README.md) (Project overview, installation, and docs)
- 🧾 [CHANGELOG.md](https://github.com/estebanrfp/gdb/blob/main/CHANGELOG.md) (Release notes and version history)
- 🤝 [CONTRIBUTING.md](https://github.com/estebanrfp/gdb/blob/main/CONTRIBUTING.md) (How to contribute examples and guidelines)
- 🔀 [MIGRATION.md](https://github.com/estebanrfp/gdb/blob/main/MIGRATION.md) (Migrate from "new GDB()" to "await gdb(..)")
- 🛡️ [SECURITY.md](https://github.com/estebanrfp/gdb/blob/main/SECURITY.md) (Security policy and vulnerability reporting)
- 🔐 [CRYPTOGRAPHY.md](https://github.com/estebanrfp/gdb/blob/main/CRYPTOGRAPHY.md) (Cryptographic specification: what is signed, verified and encrypted, and how to verify the bundle)

---

### **Internal Dependencies**

Below is a list of internal dependencies and their purposes within the project:

| Dependency         | Usage                                                                                   |
| ------------------ | ---------------------------------------------------------------------------------------|
| MessagePack        | Data serialization/deserialization, by the engine's own code.                          |
| `CompressionStream` | Data compression/decompression (zlib), native to the browser.                        |
| `genosrtc`         | New Internal Module for P2P synchronization for sharing changes in real-time between tabs/devices.            |
| `BroadcastChannel` | Communication between browser tabs to notify local changes.                           |

#### Additional Information

- **MessagePack**:  
  The engine's own codec, with no dependencies: it reads and writes standard MessagePack — byte for byte what earlier releases wrote — and the Fallback Server runs the same file.

- **`CompressionStream`**:  
  The browser's native zlib streams compress what is stored and what is sent: nothing to download, and the same format as before.

- **`GenosRTC`** (Internal Module for GenosDB) :  
  GenosRTC is the real-time communication module for GenosDB, implementing peer-to-peer connections via WebRTC with signaling over the Nostr protocol. For large-scale applications (100+ peers), GenosRTC includes an optional Cellular Mesh overlay that reduces connection complexity from O(N²) to O(N), enabling large-scale networks.

  This module was developed internally for the specific needs of GenosDB and leverages state-of-the-art cryptographic dependencies, such as `@noble/curves`, to ensure maximum security and performance.

  Enables peer-to-peer synchronization, ensuring real-time updates across multiple instances of the application.  
  > **Note**: Among the available networks supported by GenosRTC, this project specifically uses the **Nostr** protocol for decentralized communication.  
  >
  > **What is Nostr?**  
  > Nostr (Notes and Other Stuff Transmitted by Relays) is a decentralized protocol designed for censorship-resistant global communication. It operates without relying on centralized servers, instead using a network of relays to transmit signed messages between peers. Nostr is particularly well-suited for applications requiring secure, private, and scalable peer-to-peer interactions, such as social networks, messaging systems, or collaborative tools.

- **`BroadcastChannel`**:  
  Facilitates lightweight communication between browser tabs, allowing seamless updates without relying on external servers.

> **General Note**: These dependencies are integral to the project's performance and functionality, ensuring efficient data handling and real-time synchronization while leveraging decentralized technologies like Nostr.

## Presentation Video

<div align="center">
  <a href="https://www.youtube.com/watch?v=Lkw4hQpgt50">
    <img src="https://img.youtube.com/vi/Lkw4hQpgt50/0.jpg" alt="GenosDB Presentation" width="100%" />
  </a>
</div>

## Contributing

We value community contributions and welcome your help in improving GenosDB! Currently, contributions are focused on:

- 📝 Improving our documentation.
- 💡 Submitting usage examples and tutorials.
- 🔍 Extending the open-source audit toolkit, [genosdb-audit](https://github.com/estebanrfp/genosdb-audit).
- 🐞 Reporting bugs or suggesting new features.

Please read our [Contribution Guidelines](https://github.com/estebanrfp/gdb/blob/main/CONTRIBUTING.md) for more details.

## Community

We value community contributions — get involved through:

- [Issues](https://github.com/estebanrfp/gdb/issues) — report bugs or request features  
- [Discussions](https://github.com/estebanrfp/gdb/discussions) — ask questions or share ideas
- ⭐ [Star the repo](https://github.com/estebanrfp/gdb) — if GenosDB saves you a backend, it helps other developers find it

See the discussion on Product Hunt:

<a href="https://www.producthunt.com/products/genosdb?embed=true&utm_source=badge-featured&utm_medium=badge&utm_source=badge-genosdb" target="_blank"><img src="https://api.producthunt.com/widgets/embed-image/v1/featured.svg?post_id=1015741&theme=light&t=1757737737388" alt="GenosDB - GenosDB&#0032;&#0040;GDB&#0041;&#0032;–&#0032;Distributed&#0032;P2P&#0032;Graph&#0032;Database | Product Hunt" style="width: 250px; height: 54px;" width="250" height="54" /></a>

<a href="https://www.proofstories.io/directory/products/genosdb/" target="_blank" rel="noopener" style="height: 60px;"><img src="https://www.proofstories.io/directory/badges/l/genosdb.svg" alt="GenosDB badge" style="height: 60px;" /></a>

Feel free to ask questions, share ideas, or just say hello! 👋

For more details on contributing, check out our [Contributing Guidelines](https://github.com/estebanrfp/gdb/blob/main/CONTRIBUTING.md).

## Special Thanks

Being part of the GunDB community has given me the opportunity to contribute to and take part in incredible projects. GunDB and GenosDB belong to the same research effort in distributed systems. My sincerest gratitude to [Mark Nadal](https://github.com/amark/gun), Founder of GunDB, for his friendship and unconditional support.

A special mention to [William Blankenship](https://webai.com), Network Fellow at WebAI, for his initial support and kind words about the vision for GenosDB.

## License

### Project License

The production builds of GenosDB (GDB) are free to use for both personal and commercial projects. You can integrate them into your applications without any licensing fees.

However, the source code for GenosDB is proprietary and is not available under an open-source license. You do not have the right to decompile, reverse-engineer, or modify the core source code.

### Third-Party Licenses

This project includes third-party dependencies with their own respective licenses. For detailed information, see the [Third-Party Licenses page](https://github.com/estebanrfp/gdb/blob/main/THIRD_PARTY_LICENSES.md).

## Maintenance

This repository provides production builds of GenosDB (GDB), a decentralized P2P graph database designed for modern web applications. These builds are freely available for anyone to use and integrate into their projects. Please note that the source code is proprietary by design; the production builds are provided. The project is actively maintained by Esteban Fuster Pozzi ([@estebanrfp](https://github.com/estebanrfp)), with development and verification support from AI systems audited under the Spec Driven Development (SDD) methodology. Future maintenance may also involve qualified developers aligned with our vision. For more information on development continuity, see [CONTINUITY.md](https://github.com/estebanrfp/gdb/blob/main/CONTINUITY.md).

## Author

[Esteban Fuster Pozzi (@estebanrfp)](https://estebanrfp.com) — Full Stack JavaScript Developer and creator of [GenosDB (GDB)](https://www.npmjs.com/package/genosdb), a free-to-use real-time graph database built entirely with modern vanilla JavaScript.

[![FOSSA Status](https://app.fossa.com/api/projects/git%2Bgithub.com%2Festebanrfp%2Fgdb.svg?type=shield&issueType=security)](https://app.fossa.com/projects/git%2Bgithub.com%2Festebanrfp%2Fgdb?ref=badge_shield&issueType=security)

[![FOSSA Status](https://app.fossa.com/api/projects/git%2Bgithub.com%2Festebanrfp%2Fgdb.svg?type=large&issueType=license)](https://app.fossa.com/projects/git%2Bgithub.com%2Festebanrfp%2Fgdb?ref=badge_large&issueType=license)

---

## Business Inquiries & Collaboration

GenosDB is an independently developed project with a long-term vision to power the next generation of secure, decentralized, and real-time applications.

For strategic partnerships, enterprise support inquiries, or discussions regarding the project's roadmap and future, please feel free to reach out directly.

**Contact:** [estebanrfp@gmail.com](mailto:estebanrfp@gmail.com) or start a conversation in [GitHub Discussions](https://github.com/estebanrfp/gdb/discussions).
