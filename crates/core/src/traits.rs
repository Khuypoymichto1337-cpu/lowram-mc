//! Extension traits isolating platform-, auth-, and bot-engine-specific code.

use std::collections::HashMap;
use std::path::PathBuf;

/// Authenticated (or offline) player session injected into Minecraft launch args.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthSession {
    pub username: String,
    pub uuid: String,
    pub access_token: String,
    pub user_type: &'static str,
}

/// Pluggable authentication provider (offline first; Microsoft auth can plug in later).
pub trait AuthProvider {
    fn authenticate(&self, username: &str) -> AuthSession;
}

/// Offline-mode auth provider generating deterministic UUID v3 values.
#[derive(Debug, Default, Clone, Copy)]
pub struct OfflineAuthProvider;

impl AuthProvider for OfflineAuthProvider {
    fn authenticate(&self, username: &str) -> AuthSession {
        AuthSession {
            username: username.to_owned(),
            uuid: crate::uuid_v3::offline_player_uuid(username),
            access_token: "0".to_owned(),
            user_type: "legacy",
        }
    }
}

/// Memory enforcement policy for launched processes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemoryCapMode {
    /// Warn when Working Set / Private Commit approaches target (default, safe).
    SoftWarn,
    /// Enforce OS memory ceiling (Win32 Job Object) at `target_mb + headroom_pct`.
    HardCap { headroom_pct: u8 },
}

/// Live OS memory sample returned by a [`ProcessSupervisor`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemorySample {
    pub working_set_mb: u32,
    pub peak_working_set_mb: u32,
    pub private_commit_mb: u32,
}

/// Spec describing how to spawn a supervised JVM or bot-swarm process.
#[derive(Debug, Clone)]
pub struct LaunchSpec {
    pub executable: PathBuf,
    pub args: Vec<String>,
    pub working_dir: PathBuf,
    pub env: HashMap<String, String>,
    pub target_total_mb: u32,
    pub cap_mode: MemoryCapMode,
}

/// Platform-agnostic process supervision trait (Win32 Job Objects in M3).
pub trait ProcessSupervisor {
    fn sample_memory(&self) -> Option<MemorySample>;
    fn check_budget(&self, sample: MemorySample, target_mb: u32) -> bool {
        sample.working_set_mb <= target_mb
    }
}

/// Bot execution tier in our unified two-tier swarm architecture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BotTier {
    /// In-server `fabric-carpet` fake player (~5-15 MB, AFK/chunk loading).
    Carpet,
    /// Headless Rust Azalea client inside shared `lowram-swarm` daemon (~10-25 MB).
    Azalea,
}

/// Abstract handle for controlling bots across Carpet and Azalea backends.
pub trait BotEngine {
    fn tier(&self) -> BotTier;
    fn active_bot_count(&self) -> usize;
    fn estimated_overhead_mb(&self) -> u32;
}
