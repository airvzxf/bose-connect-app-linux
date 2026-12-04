//! Whether the app runs inside a Flatpak sandbox.
//!
//! The sandbox has no `systemctl`, does not see the host's processes
//! and may not own bus names outside its application id.

/// `true` inside a Flatpak sandbox, which always has this file.
pub fn is_flatpak() -> bool {
    std::path::Path::new("/.flatpak-info").exists()
}
