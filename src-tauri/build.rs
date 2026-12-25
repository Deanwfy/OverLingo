use std::path::Path;
use std::process::Command;

fn main() {
    #[cfg(target_os = "macos")]
    println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        build_apple_engine();
    }
    tauri_build::build()
}

/// The on-device engine ships beside the app as an `externalBin` (tauri.macos.conf.json),
/// which has to be at `binaries/<name>-<target triple>` before the app itself is built.
fn build_apple_engine() {
    const NAME: &str = "overlingo-engine-apple";
    let package = Path::new("../engines/apple");
    for watched in ["Sources", "Package.swift"] {
        println!("cargo:rerun-if-changed={}", package.join(watched).display());
    }
    let target = std::env::var("TARGET").expect("cargo names the target");
    let arch = if target.starts_with("aarch64") {
        "arm64"
    } else {
        "x86_64"
    };
    let swift = |extra: &[&str]| {
        Command::new("swift")
            .args(["build", "-c", "release", "--arch", arch, "--product", NAME])
            .args(extra)
            .current_dir(package)
            // The app's own minimum, which the bundler exports; the engine's is in its manifest.
            .env_remove("MACOSX_DEPLOYMENT_TARGET")
            .output()
            .expect("the on-device engine needs the Swift toolchain (Xcode 26 or later)")
    };
    let built = swift(&[]);
    assert!(
        built.status.success(),
        "building engines/apple failed:\n{}{}",
        String::from_utf8_lossy(&built.stdout),
        String::from_utf8_lossy(&built.stderr)
    );
    // Where the product lands differs between toolchains, so the toolchain is asked.
    let products = swift(&["--show-bin-path"]).stdout;
    let binary = Path::new(String::from_utf8_lossy(&products).trim()).join(NAME);
    std::fs::create_dir_all("binaries").expect("binaries/ can be created");
    std::fs::copy(binary, format!("binaries/{NAME}-{target}")).expect("the engine was built");
}
