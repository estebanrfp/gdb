# rpc-peer — a full peer from any language, zero linking

The third consumption pattern. The todolist example links `libgenosdb` for
the graph; the cursor example links it for channels; this one links
**nothing**: it spawns the `genosdb` CLI in `serve --rpc` mode and speaks
line-delimited JSON-RPC over stdin/stdout. Write a line, read lines — every
language that can start a process has full GenosDB.

Two equivalent scripts, pick your dialect:

- [`rpc-peer.sh`](rpc-peer.sh) — bash + jq (portable to macOS's stock
  bash 3.2)
- [`rpc-peer.mjs`](rpc-peer.mjs) — Node, dependency-free

Both join the same `todoList` room as `examples/todolist.html`, write the
task you pass as argument, print the list, then stream live room events
until Ctrl-C. Open the browser page next to them and watch the task land.

## Run

1. Get the `genosdb` CLI for your platform from a
   [GenosDB Native release](https://github.com/estebanrfp/gdb/releases/latest).
2. ```sh
   GENOSDB_BIN=/path/to/genosdb ./rpc-peer.sh "buy milk"
   # or
   GENOSDB_BIN=/path/to/genosdb node rpc-peer.mjs "buy milk"
   ```

## The protocol (all of it)

```jsonc
← {"event":"ready","peers":0}                 // the peer is in the room
→ {"id":1,"method":"put","params":{"value":{…},"id":"a"}}
← {"id":1,"result":{"id":"a"}}                // replies carry your id
← {"event":"peer-join","peerId":"…"}          // pushes interleave anytime
```

Methods: `put`, `get`, `nodes`, `map`, `remove`, `link`, `unlink`, `scope`,
`peers`, `mesh`, `gateRefused`, `announce`, `exit` — plus `smPut` / `smGet` / `smEncrypt` / `smDecrypt` when the
peer runs with Security Manager flags; the full table is in
[docs/cli.md](../../docs/cli.md#serve---rpc--the-zero-linking-integration).
Replies carry `result` or `error`. Pushes: `ready`, `governance`, `peer-join`,
`peer-lost`, `peer-leave`, `channel-message`.

Notes worth knowing:

- The RPC `map` takes a **filter** (`params.query`); sorting and paging are
  yours client-side today. Both scripts sort by `createdAt`, the same order
  the browser pages show.
- `--local` instead of the default relays gives a working offline replica —
  handy for testing the dialogue without a network.
- `--sqlite ./data.sqlite` makes the peer persistent; `--cells`, `--sm-key`
  and friends are all available (see [docs/cli.md](../../docs/cli.md)).
