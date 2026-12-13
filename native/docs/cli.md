# The CLI — `genosdb`

A complete native peer in one binary. The graph verbs, the Security
Manager, Cellular Mesh, SQLite persistence and live watch are all reachable
from flags — and `serve --rpc` turns it into an embeddable peer for **any**
language over stdin/stdout, no linking. Channels, file transfer, media, mesh
messages and signed values need the [C ABI](c-abi.md).

The CLI joins a room's sync plane only: browser peers sync with it, but it
does not appear in their `db.room` presence.

## Commands

```
genosdb [FLAGS] put <value-json> [id]     # insert/update → {"id": "<id>"}
genosdb [FLAGS] get <id>                  # the node as JSON, or null
genosdb [FLAGS] map [query-json]          # one-shot query → {"results": [<node>, …]}
genosdb [FLAGS] remove <id>               # → {"removed": "<id>"}
genosdb [FLAGS] link <source> <target>    # → {"linked": ["<source>", "<target>"]}
genosdb [FLAGS] unlink <source> <target>  # remove the edge, both nodes stay → {"unlinked": […]}
genosdb [FLAGS] watch [query-json]        # live: prints {"results": […]} again whenever the set changes, until Ctrl-C
genosdb [FLAGS] serve [--rpc]             # long-running peer / JSON-RPC over stdio
```

One-shot commands wait for peers (`--timeout`), act, and print their result
as indented JSON on stdout. A node is `{"id", "value", "edges",
"timestamp"}`, plus `meta` — the authorship receipt — when it was written
with the Security Manager.

## Flags

```
--db <name>            database name (the room identity) — required
--relay <url>          add a relay (repeatable); default: the published relay
                       list, read at start as the browser's rtc: true does
--local                no relays at all — local replica only
--sqlite <path>        persistent storage (the browser's OPFS analog)
--password <…>         room password (end-to-end signaling encryption)
--turn <json>          TURN servers — the rtc.turnConfig array verbatim
--scope <json>         be in parts of the graph — the browser's scope option
                       verbatim: '["zone",["a","b"]]'

--cells                Cellular Mesh mode (pair with browser apps in cells mode)
--cell-size <n>        pin the cell size (default: automatic) — needs --cells

--sm-key <key>         Security Manager identity: a 0x key or a BIP-39 phrase
--super-admin <0x…>    constitution address (repeatable; needs --sm-key)
--acls                 enforce node ACLs — needs --sm-key
--roles <json>         custom role hierarchy, replacing the default whole —
                       needs --sm-key
--governance <json>    governance rules; a cycle runs every 4 s while
                       serving — needs --super-admin

--timeout <secs>       how long one-shot commands wait for peers (default 8)
-h, --help             usage
```

## Examples

```sh
# Write into the same room a browser app on ws://127.0.0.1:8080 is using:
genosdb --db my-app --relay ws://127.0.0.1:8080 put '{"text":"hi"}'

# A persistent always-on peer for your browser app's room:
genosdb --db my-app --sqlite ./data.sqlite serve
```

## `serve --rpc` — the zero-linking integration

Line-delimited JSON-RPC over stdin/stdout. Requests carry `id`, `method`,
`params`; every reply carries the same `id` and either `result` or `error`.

```jsonc
→ {"id":1,"method":"put","params":{"value":{"n":1},"id":"a"}}
← {"id":1,"result":{"id":"a"}}
```

| Method | `params` | `result` |
|---|---|---|
| `put` | `{"value": <json>, "id"?: "<id>"}` | `{"id": "<id>"}` — the given id, or a generated one |
| `get` | `{"id": "<id>"}` | the node — `{"id", "value", "edges": ["<id>", …], "timestamp": {"physical", "logical"}}`, plus `meta` when it was written with the Security Manager — or `null` |
| `nodes` | — | `{"nodes": {"<id>": <node>, …}}` — the whole replica |
| `map` | `{"query"?: <filter>}` | `{"results": [<node>, …]}` — `query` is the filter alone (the operators of `db.map`'s `query`); no sort, limit or cursor here |
| `remove` | `{"id": "<id>"}` | `{}` |
| `link` / `unlink` | `{"sourceId": "<id>", "targetId": "<id>"}` | `{}` — both nodes must be in this replica, or nothing is linked (no error) |
| `scope` | `{"field": "<name>", "values": [<json>, …]}` | `{}` — `db.scope`: be in those parts of the graph and in no other |
| `peers` | — | `{"peers": ["<peerId>", …]}` — the peers this replica is linked to |
| `mesh` | — | `{"cells": false}`, or with `--cells` `{"epoch", "cell", "cellCount", "isBridge", "bridgedCells", "peers": [{"id", "cell"}, …]}` |
| `gateRefused` | — | `{"refused": <n>}` — incoming ops the authorship gate refused |
| `announce` | — | `{}` — announce and ask for a sync now, instead of on the next 2 s tick |
| `smPut` | `{"value": <json>, "id"?: "<id>"}` | `{"id": "<id>"}` — encrypted personal data; needs `--sm-key` |
| `smGet` | `{"id": "<id>"}` | `{"value", "decrypted": <bool>, "edges"}` or `null` — someone else's payload answers `decrypted: false` with the ciphertext: the browser's own shape, because data you cannot read is a result, not an error |
| `smEncrypt` | `{"value": <json>}` | `{"secret": "<string>"}` — `encryptDataForCurrentUser`: a field sealed for this identity alone, kept inside an ordinary node |
| `smDecrypt` | `{"secret": "<string>"}` | `{"value": <json>}` — someone else's secret is an error, as the browser throws |
| `exit` | — | `{}`, then the peer persists (`--sqlite`) and exits; closing stdin does the same |

A failed request answers `{"id": …, "error": "<message>"}` and the peer keeps
running; a line that is not JSON is ignored. stdout carries replies and
events only — diagnostics go to stderr.

The peer also **pushes** room events as they happen, interleaved with
replies:

```jsonc
{"event":"governance","cycleMs":4000}        // once, first, when --governance runs
{"event":"ready","peers":0}                  // once, when the peer is up
{"event":"peer-join","peerId":"…"}
{"event":"peer-lost","peerId":"…"}           // the bye beacon — the browser's peer:lost
{"event":"peer-leave","peerId":"…"}
{"event":"channel-message","peerId":"…","channel":"…"}
```

Spawn the process, write lines, read lines — that is the whole integration.
