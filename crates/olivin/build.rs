//! The program file's own icon, on the one system where the program file has one.
//!
//! macOS takes the icon of an app bundle (`packaging/macos/`) and Linux that of a
//! desktop entry (`packaging/linux/`); only a Windows program file carries it.

use std::path::Path;

/// The icon of the program file, from `assets/app-icon/` (the same file the test
/// `the_windows_icon_the_build_script_names_is_there` looks for).
const ICON: &str = "../../assets/app-icon/olivin.ico";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={ICON}");

    // The target, never the machine the script runs on: a build script is the
    // host's program, and it builds for the target.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let icon = Path::new(env!("CARGO_MANIFEST_DIR")).join(ICON);
    let mut resource = winresource::WindowsResource::new();
    // Resource 1, which is the number gpui's window class loads the icon by.
    resource.set_icon(&icon.display().to_string());
    if let Err(error) = resource.compile() {
        println!("cargo:warning=cannot put the icon into the program file: {error}");
        std::process::exit(1);
    }
}
