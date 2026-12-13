//! Link against the released libgenosdb.
//!
//! Point GENOSDB_LIB_DIR at the `lib/` folder of a GenosDB Native release
//! archive (libgenosdb.dylib on macOS, libgenosdb.so on Linux). The rpath
//! is embedded so the binary finds the library at runtime in that same
//! folder; an app shipped elsewhere bundles the library and links with an
//! rpath of its own (`@executable_path` on macOS, `$ORIGIN` on Linux).

fn main() {
    println!("cargo:rerun-if-env-changed=GENOSDB_LIB_DIR");
    let dir = std::env::var("GENOSDB_LIB_DIR").unwrap_or_else(|_| {
        panic!(
            "\n\nGENOSDB_LIB_DIR is not set.\n\
             Point it at the directory containing libgenosdb from a GenosDB \
             Native release, e.g.\n\
             \n    GENOSDB_LIB_DIR=/path/to/genosdb-native-<version>-<target>/lib cargo run\n"
        )
    });
    println!("cargo:rustc-link-search=native={dir}");
    println!("cargo:rustc-link-lib=dylib=genosdb");
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    println!("cargo:rustc-link-arg=-Wl,-rpath,{dir}");
}
