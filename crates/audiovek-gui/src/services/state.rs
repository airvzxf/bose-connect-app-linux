//! Persistent user state.
//!
//! We serialise a small JSON file at
//! `~/.config/audiovek/state.json` so the GUI remembers the
//! last-connected address and the active profile.
//!
//! Profiles bundle a noise-cancelling level, a voice-prompts on/off,
//! an auto-off value and a language. Applying a profile dispatches
//! every atomic change to the device service in sequence.

use std::path::PathBuf;

use audiovek::{AutoOff as AutoOffWire, NoiseCancelling, PromptLanguage};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PersistedState {
    #[serde(default)]
    pub last_address: Option<String>,
    #[serde(default)]
    pub active_profile: Option<ProfileName>,
    /// Last page the user was on, so the window reopens on the
    /// same view. Stored as the stable string key of the enum.
    #[serde(default)]
    pub last_page: Option<String>,
    /// The speaker last joined in party mode, so "Separate" knows
    /// which one to unlink (the speaker does not report it).
    #[serde(default)]
    pub party_peer: Option<String>,
    /// Show the features nobody has tested on the device.
    #[serde(default)]
    pub experimental: bool,
}

impl PersistedState {
    pub fn load() -> Self {
        match Self::path() {
            Some(p) if p.exists() => std::fs::read_to_string(&p)
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default(),
            _ => Self::default(),
        }
    }

    pub fn save(&self) {
        if let Some(path) = Self::path() {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if let Ok(s) = serde_json::to_string_pretty(self) {
                let _ = std::fs::write(&path, s);
            }
        }
    }

    pub fn path() -> Option<PathBuf> {
        ProjectDirs::from("com", "airvzxf", "audiovek").map(|d| {
            let mut p = d.config_dir().to_path_buf();
            p.push("state.json");
            p
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProfileName {
    Focus,
    Travel,
    Home,
    Quiet,
}

impl ProfileName {
    pub fn label(self) -> &'static str {
        match self {
            Self::Focus => "Focus",
            Self::Travel => "Travel",
            Self::Home => "Home",
            Self::Quiet => "Quiet",
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ProfileSettings {
    pub noise_cancelling: Option<NoiseCancelling>,
    pub voice_prompts: Option<bool>,
    pub auto_off: Option<AutoOffWire>,
    pub language: Option<PromptLanguage>,
}

pub struct Profiles;

impl Profiles {
    pub fn resolve(name: ProfileName) -> ProfileSettings {
        match name {
            ProfileName::Focus => ProfileSettings {
                noise_cancelling: Some(NoiseCancelling::High),
                voice_prompts: Some(false),
                auto_off: Some(AutoOffWire::Min20),
                language: Some(PromptLanguage::En),
            },
            ProfileName::Travel => ProfileSettings {
                noise_cancelling: Some(NoiseCancelling::High),
                voice_prompts: Some(true),
                auto_off: Some(AutoOffWire::Min60),
                language: Some(PromptLanguage::En),
            },
            ProfileName::Home => ProfileSettings {
                noise_cancelling: Some(NoiseCancelling::Low),
                voice_prompts: Some(true),
                auto_off: Some(AutoOffWire::Never),
                language: Some(PromptLanguage::En),
            },
            ProfileName::Quiet => ProfileSettings {
                noise_cancelling: Some(NoiseCancelling::High),
                voice_prompts: Some(false),
                auto_off: Some(AutoOffWire::Never),
                language: Some(PromptLanguage::En),
            },
        }
    }

    pub fn all() -> &'static [ProfileName] {
        &[
            ProfileName::Focus,
            ProfileName::Travel,
            ProfileName::Home,
            ProfileName::Quiet,
        ]
    }
}

/// Move the settings that versions up to 0.10.0 saved under the old
/// project name (`~/.config/bose-connect/` and the WirePlumber drop-in
/// `60-bose-connect-44100.conf`) to their new names. Each move only
/// happens when the new path does not exist yet. Returns the paths
/// that were moved.
pub fn migrate_legacy_config() -> std::io::Result<Vec<PathBuf>> {
    let mut moved = Vec::new();
    if let (Some(old), Some(new)) = (
        ProjectDirs::from("com", "airvzxf", "bose-connect"),
        ProjectDirs::from("com", "airvzxf", "audiovek"),
    ) {
        if move_if_absent(old.config_dir(), new.config_dir())? {
            moved.push(new.config_dir().to_path_buf());
        }
    }
    if let Some(dirs) = directories::BaseDirs::new() {
        let dir = dirs.config_dir().join("wireplumber/wireplumber.conf.d");
        let new = dir.join("60-audiovek-44100.conf");
        if move_if_absent(&dir.join("60-bose-connect-44100.conf"), &new)? {
            moved.push(new);
        }
    }
    Ok(moved)
}

/// Rename `old` to `new` when `old` exists and `new` does not.
fn move_if_absent(old: &std::path::Path, new: &std::path::Path) -> std::io::Result<bool> {
    if !old.exists() || new.exists() {
        return Ok(false);
    }
    if let Some(parent) = new.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::rename(old, new)?;
    Ok(true)
}

#[cfg(test)]
mod migration_tests {
    use super::move_if_absent;

    #[test]
    fn moves_the_old_folder_when_the_new_one_is_missing() {
        let tmp = tempfile::tempdir().unwrap();
        let old = tmp.path().join("bose-connect");
        let new = tmp.path().join("nested/audiovek");
        std::fs::create_dir(&old).unwrap();
        std::fs::write(old.join("state.json"), "{}").unwrap();
        assert!(move_if_absent(&old, &new).unwrap());
        assert!(!old.exists());
        assert_eq!(
            std::fs::read_to_string(new.join("state.json")).unwrap(),
            "{}"
        );
    }

    #[test]
    fn keeps_both_when_the_new_one_exists() {
        let tmp = tempfile::tempdir().unwrap();
        let old = tmp.path().join("bose-connect");
        let new = tmp.path().join("audiovek");
        std::fs::create_dir(&old).unwrap();
        std::fs::create_dir(&new).unwrap();
        assert!(!move_if_absent(&old, &new).unwrap());
        assert!(old.exists());
    }

    #[test]
    fn does_nothing_without_the_old_one() {
        let tmp = tempfile::tempdir().unwrap();
        let new = tmp.path().join("audiovek");
        assert!(!move_if_absent(&tmp.path().join("bose-connect"), &new).unwrap());
        assert!(!new.exists());
    }
}
