//! Pure GUI state and actions (zero windowing deps so tests run fast anywhere).

#![cfg_attr(not(feature = "desktop"), allow(dead_code))]

use lowram_bot_ipc::SwarmCommand;
use lowram_bot_swarm::SwarmCoordinator;
use lowram_core::{
    AudioMode, AuthProvider, BotTier, GraphicsBackend, InstanceConfig, OfflineAuthProvider, Preset,
    StripProfile, builtin_presets,
};
use lowram_jvm_tuner::{JvmTunerOptions, synthesize_java25_flags};
use lowram_modstack::resolve_mods;
use lowram_net::{build_instance, export_windows_bundle};
use std::path::Path;

/// Breakdown segments used to draw the honest RAM budget bar in the GUI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BudgetSegments {
    pub target_mb: u32,
    pub heap_xmx_mb: u32,
    pub non_heap_jvm_mb: u32,
    pub native_driver_mb: u32,
    pub peak_total_mb: u32,
    pub fits_target: bool,
}

impl BudgetSegments {
    pub fn from_preset(preset: &Preset) -> Self {
        let b = preset.budget;
        let non_heap_jvm_mb =
            b.max_metaspace_mb + b.code_cache_mb + b.max_direct_memory_mb + b.est_thread_stacks_mb;
        Self {
            target_mb: b.target_total_mb,
            heap_xmx_mb: b.xmx_mb,
            non_heap_jvm_mb,
            native_driver_mb: b.est_native_overhead_mb,
            peak_total_mb: b.estimated_peak_total_mb(),
            fits_target: b.fits_target(),
        }
    }
}

/// Interactive state backing the native desktop launcher GUI.
pub struct GuiState {
    pub presets: Vec<Preset>,
    pub selected_preset_idx: usize,
    pub instance_name: String,
    pub offline_username: String,
    pub instances_dir: String,
    pub export_dir: String,
    pub graphics_backend: GraphicsBackend,
    pub strip_profile: StripProfile,
    pub audio_mode: AudioMode,
    pub cpu_cores: u8,
    pub c1_only: bool,
    pub close_on_client_launch: bool,
    pub carpet_count: usize,
    pub azalea_count: usize,
    pub swarm: SwarmCoordinator,
    pub status_message: String,
}

impl Default for GuiState {
    fn default() -> Self {
        let presets = builtin_presets();
        let default_idx = presets
            .iter()
            .position(|p| p.id == "swarm-1024-server")
            .unwrap_or(0);
        let p = &presets[default_idx];
        Self {
            selected_preset_idx: default_idx,
            instance_name: "my-swarm".to_owned(),
            offline_username: "Steve".to_owned(),
            instances_dir: "instances".to_owned(),
            export_dir: "export-bundle".to_owned(),
            graphics_backend: GraphicsBackend::OpenGl,
            strip_profile: p.strip_profile,
            audio_mode: p.audio_mode,
            cpu_cores: 4,
            c1_only: false,
            close_on_client_launch: true,
            carpet_count: 5,
            azalea_count: 15,
            presets,
            swarm: SwarmCoordinator::new(4, 120, 2),
            status_message: "Ready.".to_owned(),
        }
    }
}

impl GuiState {
    pub fn selected_preset(&self) -> &Preset {
        &self.presets[self.selected_preset_idx]
    }

    pub fn select_preset(&mut self, idx: usize) {
        if idx < self.presets.len() {
            self.selected_preset_idx = idx;
            self.strip_profile = self.presets[idx].strip_profile;
            self.audio_mode = self.presets[idx].audio_mode;
        }
    }

    pub fn offline_uuid(&self) -> String {
        OfflineAuthProvider.authenticate(&self.offline_username).uuid
    }

    pub fn budget_segments(&self) -> BudgetSegments {
        BudgetSegments::from_preset(self.selected_preset())
    }

    pub fn current_config(&self) -> InstanceConfig {
        let mut cfg = InstanceConfig::from_preset(&self.instance_name, self.selected_preset());
        cfg.graphics_backend = self.graphics_backend;
        cfg.strip_profile = self.strip_profile;
        cfg.audio_mode = self.audio_mode;
        cfg.owner_allowlist = vec![self.offline_username.clone()];
        cfg
    }

    pub fn preview_jvm_flags(&self) -> Vec<String> {
        let cfg = self.current_config();
        synthesize_java25_flags(
            &cfg.budget,
            &JvmTunerOptions {
                cpu_cores: self.cpu_cores,
                c1_only: self.c1_only,
                ..Default::default()
            },
        )
        .flags
    }

    pub fn preview_mod_count(&self) -> usize {
        resolve_mods(&self.current_config()).len()
    }

    pub fn create_instance(&mut self) {
        let cfg = self.current_config();
        let opts = JvmTunerOptions {
            cpu_cores: self.cpu_cores,
            c1_only: self.c1_only,
            ..Default::default()
        };
        match build_instance(Path::new(&self.instances_dir), &cfg, &opts, None) {
            Ok(built) => {
                self.status_message = format!(
                    "Created '{}' at {} ({} mods, {} JVM flags)",
                    cfg.name,
                    built.dir.display(),
                    built.mod_count,
                    built.jvm_flag_count
                );
            }
            Err(e) => {
                self.status_message = format!("Create failed: {e}");
            }
        }
    }

    pub fn export_bundle(&mut self) {
        let instance_dir = Path::new(&self.instances_dir).join(&self.instance_name);
        match export_windows_bundle(&instance_dir, Path::new(&self.export_dir)) {
            Ok(exported) => {
                self.status_message = format!(
                    "Exported {} files to {}",
                    exported.files_written,
                    exported.out_dir.display()
                );
            }
            Err(e) => {
                self.status_message = format!("Export failed: {e}");
            }
        }
    }

    pub fn apply_swarm_plan(&mut self) {
        self.swarm = SwarmCoordinator::new(4, 120, 2);
        if self.carpet_count > 0 {
            self.swarm.apply(SwarmCommand::Spawn {
                tier: BotTier::Carpet,
                group: "loaders".into(),
                count: self.carpet_count,
                prefix: "afk".into(),
            });
        }
        if self.azalea_count > 0 {
            self.swarm.apply(SwarmCommand::Spawn {
                tier: BotTier::Azalea,
                group: "miners".into(),
                count: self.azalea_count,
                prefix: "miner".into(),
            });
        }
        self.status_message = format!(
            "Planned {} bots ({} Carpet + {} Azalea) — {} MB daemon est., {}/{} chunks",
            self.swarm.bots.len(),
            self.carpet_count,
            self.azalea_count,
            self.swarm.estimated_daemon_ram_mb(),
            self.swarm.chunk_budget.unique_loaded_chunks(),
            self.swarm.chunk_budget.max_unique_chunks
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn budget_segments_and_swarm_plan_work() {
        let mut state = GuiState::default();
        let seg = state.budget_segments();
        assert_eq!(seg.target_mb, 1024);
        assert!(seg.fits_target);
        assert_eq!(seg.heap_xmx_mb + seg.non_heap_jvm_mb + seg.native_driver_mb, seg.peak_total_mb);

        state.apply_swarm_plan();
        assert_eq!(state.swarm.bots.len(), 20);
        assert_eq!(state.swarm.estimated_daemon_ram_mb(), 270);
    }

    #[test]
    fn select_preset_updates_defaults() {
        let mut state = GuiState::default();
        let idx = state
            .presets
            .iter()
            .position(|p| p.id == "extreme-512-client")
            .unwrap();
        state.select_preset(idx);
        assert_eq!(state.strip_profile, StripProfile::Extreme);
        assert_eq!(state.audio_mode, AudioMode::Silent);
        assert!(!state.budget_segments().fits_target);
    }
}
