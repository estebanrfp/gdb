# Governance ladder — native peer of `examples/governance.html`

The merit ladder, natively: log in as any demo identity, vote points onto
your own node, and watch roles resolve by last-match-wins — guest → user
after ~5 s online, manager at 2 points, admin at 4, auto-demotion below a
threshold. The engine runs INSIDE the library on the reference's
4-second cycle, and only decides while the superadmin identity is signed
in — the browser's own gate.

This is the **Security Manager pattern** — the browser's call, verbatim
([src/ffi.rs](src/ffi.rs) is the whole surface):

```js
gdb(name, { sm: { privateKey, superAdmins, governanceRules } })
```

Every write signed, every incoming op verified, the ladder in the
constitution.

## Run

1. Get `libgenosdb` for your platform from a
   [GenosDB Native release](https://github.com/estebanrfp/gdb/releases/latest).
2. Build and run, pointing at it:

   ```sh
   GENOSDB_LIB_DIR=/path/to/genosdb-native-<version>-<target>/lib cargo run
   ```

3. Browser side: serve this repository, open `examples/governance.html`
   in a couple of windows, and log in with the page's demo identities —
   the same throwaway phrases this app ships.

`--login alice|bob|superadmin` skips the login screen;
`--relay ws://…` joins explicit relays instead of the published list.

## What to look at

- **Roles arrive signed, not asserted**: promotions appear only while the
  superadmin is online somewhere — close that window and the ladder
  pauses, exactly like the page.
- **Offline promotion**: vote Bob up while he is away; he receives his
  role on return without ever meeting the superadmin online.
- **One constitution, two worlds**: a browser tab and this window agree
  on every role because both verify the same signed assignments.
