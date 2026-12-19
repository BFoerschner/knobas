/// The stack the Windows executable reserves for its main thread: 8 MB, what
/// Linux and the Mac give theirs, where the MSVC linker's default is 1 MB.
/// Tauri builds and moves a command's future on that thread, in a release
/// build by value, and v3.2.9-ux21 ended there at the launcher's first letter
/// (#3121, `docs/decisions/2026-11-19-a-search-fits-the-windows-main-thread.md`).
/// `scripts/check-main-stack.ps1` holds the built executable to the same number.
const MAIN_STACK: usize = 8 * 1024 * 1024;

fn main() {
    // What is built for, not what builds: a build script runs on the host.
    let target = |key: &str| std::env::var(key).unwrap_or_default();
    if target("CARGO_CFG_TARGET_OS") == "windows" && target("CARGO_CFG_TARGET_ENV") == "msvc" {
        println!("cargo::rustc-link-arg-bins=/STACK:{MAIN_STACK}");
    }
    tauri_build::build();
}
