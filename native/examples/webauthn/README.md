# Passkeys — native peer of `examples/webauthn.html`

The same identity lifecycle as the page: create an identity, save its
twelve words, protect it on this device, come back later and unlock it
without typing them, or recover it anywhere from the phrase. The
identity is wire-identical — the same words produce the same account
here and in the browser, so an identity created in this window signs in
on the page and vice versa.

**What protects the key here is NOT WebAuthn** — it is the OS credential
store (Keychain / Secret Service), behind Touch ID on a Mac that has
one.
The UI says so rather than borrowing a name that would misdescribe it:
same guarantee — the key is never at rest in the clear — reached the way
a native app can actually reach it.

Built **only** on the public artifact: `libgenosdb` + `include/genosdb.h`.
[src/ffi.rs](src/ffi.rs) is the consumption pattern for the identity
lifecycle (`gdb_sm_generate`, the `gdb_vault_*` family);
[src/main.rs](src/main.rs) is the app shape.

## Run

```sh
GENOSDB_LIB_DIR=/path/to/genosdb-native-<version>-<target>/lib cargo run
```

`--relay ws://…` joins explicit relays instead of the published list.

## What to try

- **Generate new identity** — the twelve words appear once, with the
  warning the page gives: save them, there is no reset.
- **Protect with the OS vault**, then log out and **Login with vault** —
  the machine's biometric gate opens the session without the phrase.
- Take the same twelve words to `examples/webauthn.html` in a browser:
  the same address signs in. No server issued it; none can revoke it.
