//! The world aliases (#2787). The SDK, and the fixture whose `build` key
//! names this file, build against the current `knobas:adapter` world, or
//! against one frozen older world under its `v1_M` feature, the oldest
//! feature on winning. This script names that world once, as cfgs, so the
//! code gates on what its world has rather than listing every older world's
//! feature in each `cfg`:
//!
//! - `since_1_M`: the world is 1.M or newer, for each frozen minor after
//!   1.0 and the current one. What 1.4.0 added is `since_1_5`, since no
//!   1.4.0 world is kept.
//! - `world = "1.M"`: exactly that world, the current one included.
//! - `frozen_world`: a frozen older world, not the current one.
//!
//! And `KNOBAS_ADAPTER_WORLD`, that world's version (`1.M.0`), for `env!`.
//!
//! A new minor freezes the current world: its minor joins [`FROZEN`], and
//! the SDK's version moves on, which `main` holds this list to.

/// The frozen worlds' minors, oldest first: feature `v1_M` binds the SDK's
/// `wit-1.M.0/`. The current world's minor is one past the last.
const FROZEN: [u32; 19] = [
    0, 3, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21,
];

fn main() {
    let current = FROZEN[FROZEN.len() - 1] + 1;
    if std::env::var("CARGO_PKG_NAME").as_deref() == Ok("knobas-adapter-sdk") {
        assert_eq!(
            std::env::var("CARGO_PKG_VERSION").as_deref(),
            Ok(format!("1.{current}.0").as_str()),
            "the SDK's version is the current world's, one minor past build.rs's last FROZEN"
        );
    }
    // A `v1_M` feature whose minor is not in `FROZEN` would build the
    // current world under an older world's name.
    for (name, _) in std::env::vars_os() {
        let name = name.to_string_lossy();
        if let Some(minor) = name.strip_prefix("CARGO_FEATURE_V1_") {
            assert!(
                minor
                    .parse()
                    .is_ok_and(|minor: u32| FROZEN.contains(&minor)),
                "feature v1_{minor} names no frozen world in build.rs's FROZEN"
            );
        }
    }
    let world = FROZEN
        .iter()
        .copied()
        .find(|minor| std::env::var_os(format!("CARGO_FEATURE_V1_{minor}")).is_some())
        .unwrap_or(current);

    let minors = || FROZEN.iter().copied().chain([current]);
    let values: Vec<String> = minors().map(|minor| format!("\"1.{minor}\"")).collect();
    println!(
        "cargo::rustc-check-cfg=cfg(world, values({}))",
        values.join(", ")
    );
    println!("cargo::rustc-check-cfg=cfg(frozen_world)");
    for minor in minors().skip(1) {
        println!("cargo::rustc-check-cfg=cfg(since_1_{minor})");
        if world >= minor {
            println!("cargo::rustc-cfg=since_1_{minor}");
        }
    }
    println!("cargo::rustc-cfg=world=\"1.{world}\"");
    if world != current {
        println!("cargo::rustc-cfg=frozen_world");
    }
    println!("cargo::rustc-env=KNOBAS_ADAPTER_WORLD=1.{world}.0");
    println!("cargo::rerun-if-changed=Cargo.toml");
}
