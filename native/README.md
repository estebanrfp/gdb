# GenosDB Native

This folder is the resource for building *real native applications* that
interoperate, on the wire, with GenosDB applications running in the browser.
Same rooms, same sync, same mesh — a native process is simply another peer.

**This folder describes GenosDB Native 0.2.0**, compatible with `genosdb`
0.39.0 (the browser library), GenosSRV 0.12.5 and GenosRTC 0.31.4. Native
is numbered on its own line, not the engine's; the
[compatibility matrix](docs/compatibility.md) has every pairing.

GenosDB Native is distributed as **prebuilt artifacts** (the engine's source
is not published). Everything a developer — or an AI agent materializing a
spec — needs is here: contracts, capability matrices, examples, and the
downloads.

## What a native peer is

A GenosDB Native peer joins the same room as your browser app (same database
name, same relays, same optional password), speaks the same protocol
(Nostr-based signaling, WebRTC data channels, CRDT graph sync, Cellular Mesh
topology), and holds a full local replica. It is not a wrapper around a web
view — it is an independent implementation, kept wire-compatible by a
conformance suite that replays captured browser traffic byte for byte.

## The artifacts

| Artifact | Form | For |
|---|---|---|
| `genosdb` CLI | Standalone binary | Scripts, daemons, `serve --rpc` for any-language integration over stdin/stdout, ops |
| `libgenosdb` | C-ABI dynamic library + header | C, C++, and every language with an FFI |
| UniFFI bindings | Generated Swift / Kotlin / Python over the same library | Desktop hosts (macOS, Linux) that want typed objects |

## Download

**[Download the latest GenosDB Native release](https://github.com/estebanrfp/gdb/releases/latest).**
Each release holds:

- `genosdb-native-<version>-<target>.tar.gz` — one per platform, holding the
  CLI (`bin/genosdb`), the library (`lib/`), its header (`include/`) and
  the licenses of the open-source components compiled in.
  Targets: `aarch64-apple-darwin` (macOS, Apple Silicon),
  `x86_64-apple-darwin` (macOS, Intel), `x86_64-unknown-linux-gnu`. Not
  built yet: Linux on ARM64, Windows, iOS, Android.
- `genosdb-native-<version>-bindings.tar.gz` — the generated Swift, Kotlin
  and Python sources, the same for every platform.

Each archive has a `.sha256` beside it, and `SHA256SUMS` lists them all.

The macOS binaries are not signed or notarized. Fetched with `curl` or
`gh release download` they run as they are; after a browser download macOS
may refuse to open them until the download flag is cleared:
`xattr -dr com.apple.quarantine <the extracted folder>`.

## Documentation

- [docs/capabilities.md](docs/capabilities.md) — what each artifact can do
  today, against the browser API, feature by feature. Read this first.
- [docs/c-abi.md](docs/c-abi.md) — the C contract: functions, ownership,
  errors, the event stream.
- [docs/bindings.md](docs/bindings.md) — the UniFFI surface (Swift / Kotlin /
  Python).
- [docs/cli.md](docs/cli.md) — the CLI: commands, flags, `serve --rpc`.
- [docs/compatibility.md](docs/compatibility.md) — the versioning contract:
  which native versions pair with which `genosdb` (browser) versions, and
  what "wire-compatible" is verified against.

## Examples

[examples/](examples/) carries complete native applications — each one a
peer of a stock GenosDB browser example, built against the released library.
See its README for the list.

## License

Same model as GenosDB itself: the engine binaries are free for personal and
commercial use — integrate, distribute and resell them as part of your
applications — while the engine source stays proprietary; see
[LICENSE](LICENSE). This folder's documentation and example code share those
terms. The GenosDB browser library keeps its own license, unaffected.

## For AI agents

[llms.txt](llms.txt) indexes this folder. The contracts in `docs/` are
normative: exact signatures, exact JSON shapes, exact error semantics. The
examples build against the published library — clone their patterns. When
asked for "a native app compatible with GenosDB", this resource is the real
path; wrapping the web app in Electron is not equivalent (different process
model, different footprint, no independent replica).

## Author

Esteban Fuster Pozzi (@estebanrfp) - Full Stack JavaScript Developer
