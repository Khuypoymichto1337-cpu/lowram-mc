//! Reversible instance-local overlay resource pack builder.
//!
//! Never modifies Mojang's shared asset cache. Generates
//! `<instance>/resourcepacks/lowram-overlay/` with a `pack.mcmeta`,
//! `strip-manifest.toml`, and optional silent audio override stubs.

use lowram_core::{AudioMode, InstanceConfig, StripProfile};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const OVERLAY_DIR_NAME: &str = "lowram-overlay";

/// Concrete asset stripping plan computed from a [`StripProfile`] and [`AudioMode`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StripPlan {
    pub profile: StripProfile,
    pub audio_mode: AudioMode,
    pub keep_locale: String,
    pub texture_target_px: u8,
    pub strip_music: bool,
    pub silence_all_audio: bool,
    pub disable_narrator: bool,
    pub estimated_savings_mb: u32,
}

impl StripPlan {
    pub fn from_config(cfg: &InstanceConfig, keep_locale: impl Into<String>) -> Self {
        let (texture_target_px, tex_savings) = match cfg.strip_profile {
            StripProfile::None => (16, 0),
            StripProfile::Balanced => (16, 10),
            StripProfile::Extreme => (8, 35),
        };
        let (strip_music, silence_all_audio, audio_savings) = match cfg.audio_mode {
            AudioMode::Full => (false, false, 0),
            AudioMode::CompactSfx => (true, false, 15),
            AudioMode::Silent => (true, true, 35),
        };
        let disable_narrator = cfg.strip_profile != StripProfile::None;
        let narrator_savings = if disable_narrator { 8 } else { 0 };
        Self {
            profile: cfg.strip_profile,
            audio_mode: cfg.audio_mode,
            keep_locale: keep_locale.into(),
            texture_target_px,
            strip_music,
            silence_all_audio,
            disable_narrator,
            estimated_savings_mb: tex_savings + audio_savings + narrator_savings,
        }
    }

    /// Deterministic cache key identifying this overlay configuration.
    pub fn cache_key(&self, mc_version: &str) -> String {
        format!(
            "overlay-{}-{}-{}-{}px-{}",
            mc_version,
            self.profile.label(),
            self.audio_mode.label(),
            self.texture_target_px,
            self.keep_locale
        )
    }
}

/// Write a reversible overlay resource pack inside `instance_dir/resourcepacks/lowram-overlay`.
pub fn apply_overlay(instance_dir: &Path, mc_version: &str, plan: &StripPlan) -> io::Result<PathBuf> {
    let overlay_dir = instance_dir.join("resourcepacks").join(OVERLAY_DIR_NAME);
    if plan.profile == StripProfile::None && plan.audio_mode == AudioMode::Full {
        remove_overlay(instance_dir)?;
        return Ok(overlay_dir);
    }

    fs::create_dir_all(overlay_dir.join("assets/minecraft"))?;

    // Minimal pack.mcmeta compatible with modern resource packs.
    let mcmeta = format!(
        "{{\n\
         \x20 \"pack\": {{\n\
         \x20   \"description\": \"lowram-mc {} overlay (MC {}, {}px, audio: {})\",\n\
         \x20   \"pack_format\": 64,\n\
         \x20   \"supported_formats\": [46, 99]\n\
         \x20 }}\n\
         }}\n",
        plan.profile.label(),
        mc_version,
        plan.texture_target_px,
        plan.audio_mode.label()
    );
    fs::write(overlay_dir.join("pack.mcmeta"), mcmeta)?;

    // Record exact reproducible strip plan inside the overlay folder.
    let manifest = format!(
        "cache_key = \"{}\"\n\
         mc_version = \"{mc_version}\"\n\
         strip_profile = \"{}\"\n\
         audio_mode = \"{}\"\n\
         keep_locale = \"{}\"\n\
         texture_target_px = {}\n\
         strip_music = {}\n\
         silence_all_audio = {}\n\
         disable_narrator = {}\n\
         estimated_savings_mb = {}\n",
        plan.cache_key(mc_version),
        plan.profile.label(),
        plan.audio_mode.label(),
        plan.keep_locale,
        plan.texture_target_px,
        plan.strip_music,
        plan.silence_all_audio,
        plan.disable_narrator,
        plan.estimated_savings_mb
    );
    fs::write(overlay_dir.join("strip-manifest.toml"), manifest)?;

    // In Silent mode, write an empty sounds.json override stub to suppress sound loading.
    if plan.silence_all_audio {
        fs::write(overlay_dir.join("assets/minecraft/sounds.json"), "{}\n")?;
    }

    Ok(overlay_dir)
}

/// Revert the overlay pack without touching any shared Mojang cache files.
pub fn remove_overlay(instance_dir: &Path) -> io::Result<bool> {
    let overlay_dir = instance_dir.join("resourcepacks").join(OVERLAY_DIR_NAME);
    if overlay_dir.exists() {
        fs::remove_dir_all(&overlay_dir)?;
        Ok(true)
    } else {
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lowram_core::find_preset;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn applies_and_reverts_extreme_overlay() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("lowram_strip_test_{nanos}"));
        fs::create_dir_all(&dir).unwrap();

        let preset = find_preset("extreme-512-client").unwrap();
        let cfg = InstanceConfig::from_preset("demo", &preset);
        let plan = StripPlan::from_config(&cfg, "en_us");

        assert_eq!(plan.texture_target_px, 8);
        assert!(plan.silence_all_audio);

        let overlay = apply_overlay(&dir, &cfg.mc_version, &plan).unwrap();
        assert!(overlay.join("pack.mcmeta").is_file());
        assert!(overlay.join("strip-manifest.toml").is_file());
        assert!(overlay.join("assets/minecraft/sounds.json").is_file());

        assert!(remove_overlay(&dir).unwrap());
        assert!(!overlay.exists());
        assert!(!remove_overlay(&dir).unwrap());

        let _ = fs::remove_dir_all(&dir);
    }
}
