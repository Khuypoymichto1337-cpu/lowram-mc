//! Core domain types, memory budgets, presets, and extension traits for `lowram-mc`.

pub mod traits;
pub mod uuid_v3;

pub use traits::{
    AuthProvider, AuthSession, BotEngine, BotTier, LaunchSpec, MemoryCapMode, MemorySample,
    OfflineAuthProvider, ProcessSupervisor,
};
pub use uuid_v3::offline_player_uuid;

/// Target Minecraft version pinned by this release.
pub const TARGET_MC_VERSION: &str = "26.2";
/// Required Java major version for Minecraft 26.2.
pub const TARGET_JAVA_MAJOR: u8 = 25;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstanceKind {
    Client,
    DedicatedServer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphicsBackend {
    OpenGl,
    /// Experimental Vulkan Blaze3D backend introduced in Minecraft 26.2.
    VulkanExperimental,
}

impl GraphicsBackend {
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "opengl" | "gl" => Some(Self::OpenGl),
            "vulkan" | "vk" => Some(Self::VulkanExperimental),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::OpenGl => "opengl",
            Self::VulkanExperimental => "vulkan-experimental",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StripProfile {
    None,
    Balanced,
    Extreme,
}

impl StripProfile {
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "none" => Some(Self::None),
            "balanced" => Some(Self::Balanced),
            "extreme" => Some(Self::Extreme),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Balanced => "balanced",
            Self::Extreme => "extreme",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioMode {
    Full,
    CompactSfx,
    Silent,
}

impl AudioMode {
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "full" => Some(Self::Full),
            "compact" | "sfx" => Some(Self::CompactSfx),
            "silent" | "off" | "none" => Some(Self::Silent),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::CompactSfx => "compact-sfx",
            Self::Silent => "silent",
        }
    }
}

/// Explicit total-RAM budget separating Java heap from non-heap & native driver overhead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemoryBudget {
    pub target_total_mb: u32,
    pub xms_mb: u32,
    pub xmx_mb: u32,
    pub max_metaspace_mb: u32,
    pub metaspace_init_mb: u32,
    pub code_cache_mb: u32,
    pub max_direct_memory_mb: u32,
    pub thread_stack_kb: u32,
    /// Estimated stack footprint across active JVM/game/GC threads.
    pub est_thread_stacks_mb: u32,
    /// Estimated native/LWJGL/OpenAL/GPU driver memory outside JVM control.
    pub est_native_overhead_mb: u32,
}

impl MemoryBudget {
    /// Conservative total working set estimate assuming heap fills to `-Xmx`.
    pub fn estimated_peak_total_mb(&self) -> u32 {
        self.xmx_mb
            + self.max_metaspace_mb
            + self.code_cache_mb
            + self.max_direct_memory_mb
            + self.est_thread_stacks_mb
            + self.est_native_overhead_mb
    }

    /// True if `-Xmx` plus all fixed non-heap/native estimates fits inside `target_total_mb`.
    pub fn fits_target(&self) -> bool {
        self.estimated_peak_total_mb() <= self.target_total_mb
    }

    /// Hard cap value in MB when [`MemoryCapMode::HardCap`] is opted in.
    pub fn hard_cap_mb(&self, headroom_pct: u8) -> u32 {
        let base = self.target_total_mb.max(self.estimated_peak_total_mb());
        base + (base * u32::from(headroom_pct)).div_ceil(100)
    }
}

/// Built-in low-RAM instance preset combining memory budget, game settings, and bot defaults.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preset {
    pub id: &'static str,
    pub kind: InstanceKind,
    pub budget: MemoryBudget,
    pub strip_profile: StripProfile,
    pub audio_mode: AudioMode,
    pub render_distance: u8,
    pub simulation_distance: u8,
    pub enable_carpet: bool,
    pub allow_c2me: bool,
    pub notes: &'static str,
}

/// Returns all built-in presets tuned for Minecraft 26.2 Fabric (Java 25).
pub fn builtin_presets() -> Vec<Preset> {
    vec![
        Preset {
            id: "extreme-512-client",
            kind: InstanceKind::Client,
            budget: MemoryBudget {
                target_total_mb: 512,
                xms_mb: 128,
                xmx_mb: 256,
                max_metaspace_mb: 96,
                metaspace_init_mb: 48,
                code_cache_mb: 48,
                max_direct_memory_mb: 48,
                thread_stack_kb: 256,
                est_thread_stacks_mb: 10,
                est_native_overhead_mb: 120,
            },
            strip_profile: StripProfile::Extreme,
            audio_mode: AudioMode::Silent,
            render_distance: 3,
            simulation_distance: 3,
            enable_carpet: false,
            allow_c2me: false,
            notes: "Stretch 512 MB client goal; Windows GPU driver (~80-180 MB) may push total slightly above 512 MB.",
        },
        Preset {
            id: "ultra-768-client",
            kind: InstanceKind::Client,
            budget: MemoryBudget {
                target_total_mb: 768,
                xms_mb: 192,
                xmx_mb: 448,
                max_metaspace_mb: 128,
                metaspace_init_mb: 48,
                code_cache_mb: 64,
                max_direct_memory_mb: 64,
                thread_stack_kb: 384,
                est_thread_stacks_mb: 16,
                est_native_overhead_mb: 140,
            },
            strip_profile: StripProfile::Balanced,
            audio_mode: AudioMode::CompactSfx,
            render_distance: 5,
            simulation_distance: 4,
            enable_carpet: false,
            allow_c2me: false,
            notes: "Balanced low-RAM client with SFX intact and comfortable GC headroom.",
        },
        Preset {
            id: "low-1024-client",
            kind: InstanceKind::Client,
            budget: MemoryBudget {
                target_total_mb: 1024,
                xms_mb: 256,
                xmx_mb: 640,
                max_metaspace_mb: 160,
                metaspace_init_mb: 64,
                code_cache_mb: 96,
                max_direct_memory_mb: 96,
                thread_stack_kb: 512,
                est_thread_stacks_mb: 24,
                est_native_overhead_mb: 160,
            },
            strip_profile: StripProfile::Balanced,
            audio_mode: AudioMode::CompactSfx,
            render_distance: 6,
            simulation_distance: 5,
            enable_carpet: false,
            allow_c2me: false,
            notes: "Smooth 1 GB client ideal for connecting to a co-located bot swarm server.",
        },
        Preset {
            id: "extreme-512-server",
            kind: InstanceKind::DedicatedServer,
            budget: MemoryBudget {
                target_total_mb: 512,
                xms_mb: 128,
                xmx_mb: 320,
                max_metaspace_mb: 88,
                metaspace_init_mb: 48,
                code_cache_mb: 40,
                max_direct_memory_mb: 32,
                thread_stack_kb: 256,
                est_thread_stacks_mb: 8,
                est_native_overhead_mb: 20,
            },
            strip_profile: StripProfile::Extreme,
            audio_mode: AudioMode::Silent,
            render_distance: 4,
            simulation_distance: 3,
            enable_carpet: true,
            allow_c2me: false,
            notes: "Dedicated headless 512 MB server with Carpet fake-player support (keep bots co-located).",
        },
        Preset {
            id: "swarm-1024-server",
            kind: InstanceKind::DedicatedServer,
            budget: MemoryBudget {
                target_total_mb: 1024,
                xms_mb: 256,
                xmx_mb: 672,
                max_metaspace_mb: 128,
                metaspace_init_mb: 48,
                code_cache_mb: 64,
                max_direct_memory_mb: 64,
                thread_stack_kb: 384,
                est_thread_stacks_mb: 20,
                est_native_overhead_mb: 25,
            },
            strip_profile: StripProfile::Extreme,
            audio_mode: AudioMode::Silent,
            render_distance: 4,
            simulation_distance: 3,
            enable_carpet: true,
            allow_c2me: false,
            notes: "Recommended host for 20+ Carpet + Azalea worker bots with VMP entity tracking.",
        },
    ]
}

pub fn find_preset(id: &str) -> Option<Preset> {
    builtin_presets().into_iter().find(|p| p.id == id)
}

/// Top-level instance configuration written per managed Minecraft 26.2 instance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstanceConfig {
    pub name: String,
    pub mc_version: String,
    pub java_major: u8,
    pub preset_id: String,
    pub kind: InstanceKind,
    pub budget: MemoryBudget,
    pub graphics_backend: GraphicsBackend,
    pub strip_profile: StripProfile,
    pub audio_mode: AudioMode,
    pub render_distance: u8,
    pub simulation_distance: u8,
    pub enable_carpet: bool,
    pub allow_c2me: bool,
    pub bind_addr: String,
    pub port: u16,
    pub offline_mode: bool,
    pub owner_allowlist: Vec<String>,
    pub cap_mode: MemoryCapMode,
}

impl InstanceConfig {
    pub fn from_preset(name: impl Into<String>, preset: &Preset) -> Self {
        Self {
            name: name.into(),
            mc_version: TARGET_MC_VERSION.to_owned(),
            java_major: TARGET_JAVA_MAJOR,
            preset_id: preset.id.to_owned(),
            kind: preset.kind,
            budget: preset.budget,
            graphics_backend: GraphicsBackend::OpenGl,
            strip_profile: preset.strip_profile,
            audio_mode: preset.audio_mode,
            render_distance: preset.render_distance,
            simulation_distance: preset.simulation_distance,
            enable_carpet: preset.enable_carpet,
            allow_c2me: preset.allow_c2me,
            bind_addr: "127.0.0.1".to_owned(),
            port: 25565,
            offline_mode: true,
            owner_allowlist: Vec::new(),
            cap_mode: MemoryCapMode::SoftWarn,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extreme_512_server_fits_inside_512mb_budget() {
        let preset = find_preset("extreme-512-server").unwrap();
        assert!(
            preset.budget.fits_target(),
            "extreme-512-server estimated peak {} MB exceeds {} MB",
            preset.budget.estimated_peak_total_mb(),
            preset.budget.target_total_mb
        );
    }

    #[test]
    fn swarm_1024_server_fits_inside_1024mb_budget() {
        let preset = find_preset("swarm-1024-server").unwrap();
        assert!(preset.budget.fits_target());
        assert!(preset.enable_carpet);
        assert!(!preset.allow_c2me);
    }

    #[test]
    fn hard_cap_adds_headroom() {
        let preset = find_preset("extreme-512-server").unwrap();
        let cap = preset.budget.hard_cap_mb(15);
        assert!(cap > preset.budget.target_total_mb);
        assert_eq!(cap, 589);
    }
}
