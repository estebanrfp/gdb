# Permissions — native peer of `examples/sm-testbed.html`

A real desktop app (egui, no web view) joining the page's own testbed.
Same room (`genosdb-sm-testbed`), same constitution, same guided
scenario: a role assignment is **signed data**, not a live permission
check — once the superadmin signs it, any peer can carry it, so it
reaches someone the signer never meets. Alice's window, left open, is
the relay.

Built **only** on the public artifact: `libgenosdb` + `include/genosdb.h`.
[src/ffi.rs](src/ffi.rs) is the consumption pattern for the governance
verbs (`gdb_assign_role`, the sm open block, `gdb_clear`);
[src/main.rs](src/main.rs) is the app shape.

## Run

```sh
GENOSDB_LIB_DIR=/path/to/genosdb-native-<version>-<target>/lib cargo run
```

`--relay ws://…` joins explicit relays instead of the published list;
`--login <name>` skips the login screen.

Browser side: serve the repository and open `examples/sm-testbed.html`.
Mix worlds freely — the scenario works with any combination of native
windows and browser tabs, because the grant is data either way.

## What to try

Follow the seven steps on screen. The key ones are 5 and 7: promote Bob
**by address while Bob is offline**, close the superadmin, reopen Bob —
Alice (not the signer) delivers the grant, and Bob's role rises,
verified against the superadmin's signature.
