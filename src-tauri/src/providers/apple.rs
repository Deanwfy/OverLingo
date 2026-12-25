//! Apple's on-device engine: the process built from `engines/apple`. It belongs on macOS
//! and runs from macOS 26 on Apple silicon.

use std::path::PathBuf;

const BINARY: &str = "overlingo-engine-apple";

/// The engine's executable, where this machine can run it. It ships beside the app's own.
pub fn binary() -> Option<PathBuf> {
    if !runs_here() {
        return None;
    }
    let path = std::env::current_exe().ok()?.parent()?.join(BINARY);
    path.is_file().then_some(path)
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn runs_here() -> bool {
    const FIRST_MACOS: isize = 26;
    let version = objc2_foundation::NSProcessInfo::processInfo().operatingSystemVersion();
    version.majorVersion >= FIRST_MACOS
}

#[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
fn runs_here() -> bool {
    false
}
