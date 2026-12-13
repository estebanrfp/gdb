# UniFFI bindings — Swift, Kotlin, Python

The same library, held as a real object: typed methods, typed errors, no
manual `free`. Generated with [UniFFI](https://mozilla.github.io/uniffi-rs/)
from the engine itself, so the bindings can never drift from the binary
they wrap.

Node **values still cross as JSON strings** — deliberately. GenosDB node
values are arbitrary JSON, and mapping them into a fixed dictionary type
would flatten what the wire preserves. Hosts parse with their own JSON
library (`JSONSerialization`, `kotlinx.serialization`, `json`), which is
what they would do anyway.

## The surface

```
Gdb.open(name, relayUrls, password, scopeJson) -> Gdb   // constructor; throws GdbError.
                                                // password may be null; scopeJson defaults to null
gdb.put(valueJson, id) -> String                // throws GdbError; returns the node id (generated when id is null)
gdb.get(id) -> Node?                            // null when absent
gdb.map(Query) -> [Node]                        // throws GdbError
gdb.remove(id)
gdb.link(sourceId, targetId)
gdb.unlink(sourceId, targetId)                  // the edge goes, both nodes stay
gdb.clear()                                     // local only
gdb.scope(field, valuesJson)                    // db.scope — be in parts of the graph; throws GdbError
gdb.announce()
gdb.resync()
gdb.peers() -> [String]
version() -> String
defaultRelays() -> [String]   // what the browser's rtc: true connects to, read from the published
                              // list; may block up to 5 s once per process, [] when unreachable
```

```
Node  { id, value /* JSON string */, edges: [String],
        timestampPhysical, timestampLogical }
Query { filter /* JSON string, "" or "{}" = all */, field?, order? /* "asc"|"desc"; absent = "asc" */,
        limit?, after?, before? }
GdbError = Network | InvalidInput | Query | Internal   // each with a reason
```

Empty `relayUrls` is the browser's `rtc: false` mode: a working local
replica that never meets peers. `scopeJson` is the browser's `scope`
option, `["field", [values]]`: a replica in parts of the graph, each a
sync room of its own.

## Threading

Every method blocks on the instance's own runtime. Call from a background
thread / coroutine / executor, exactly as you would any I/O API. There is
no event stream on this surface yet — no room events, no reactive `get` or
`map` (see the [capabilities matrix](capabilities.md)): a host that needs
them uses the [C ABI](c-abi.md), whose handle is a peer of its own.

## Swift example

```swift
let db = try Gdb.open(name: "my-app", relayUrls: ["wss://…"], password: nil)
let id = try db.put(valueJson: #"{"text":"hello from Swift"}"#, id: nil)
if let node = db.get(id: id) {
    let value = try JSONSerialization.jsonObject(with: Data(node.value.utf8))
}
```

The Kotlin and Python shapes are the same surface under each language's
conventions.

## Using the generated sources

Each release carries `genosdb-native-<version>-bindings.tar.gz` beside the
platform archives: `swift/`, `kotlin/` and `python/`, generated from that
release's library and the same for every platform. They are sources — add
them to your build and load the library from the platform archive's `lib/`.

```sh
# Python — the module looks for the library in its own folder
cp python/genosdb.py lib/libgenosdb.dylib my_app/      # libgenosdb.so on Linux
python3 -c 'import genosdb; print(genosdb.version())'

# Swift — the module map names the C module the Swift file imports
swiftc -I swift -Xcc -fmodule-map-file=swift/genosdbFFI.modulemap \
       -L lib -lgenosdb -Xlinker -rpath -Xlinker "$PWD/lib" \
       swift/genosdb.swift main.swift -o app

# Kotlin — JNA loads the library; point it at the folder that holds it
kotlinc kotlin/uniffi/genosdb/genosdb.kt Main.kt -classpath jna.jar -include-runtime -d app.jar
java -Djna.library.path=lib -cp app.jar:jna.jar MainKt
```
