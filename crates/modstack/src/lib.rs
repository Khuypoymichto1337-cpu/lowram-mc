//! Curated Minecraft 26.2 Fabric mod stack catalog and config generators.
//!
//! No Baritone dependency: Tier 0 uses `fabric-carpet` v26.2 on the server and
//! Tier 1 uses headless Rust Azalea bots in one shared daemon process.

use lowram_core::{AudioMode, GraphicsBackend, InstanceConfig, InstanceKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModSide {
    Both,
    Client,
    Server,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModEntry {
    pub slug: &'static str,
    pub side: ModSide,
    pub required: bool,
    pub purpose: &'static str,
}

/// Canonical curated Fabric 26.2 optimization & bot-support catalog.
pub const CATALOG_26_2: &[ModEntry] = &[
    ModEntry {
        slug: "fabric-api",
        side: ModSide::Both,
        required: true,
        purpose: "Core Fabric loader hooks",
    },
    ModEntry {
        slug: "ferrite-core",
        side: ModSide::Both,
        required: true,
        purpose: "Blockstate/model/data deduplication",
    },
    ModEntry {
        slug: "lithium",
        side: ModSide::Both,
        required: true,
        purpose: "Zero-RAM-cost tick, AI, and physics optimization",
    },
    ModEntry {
        slug: "modernfix-mvus",
        side: ModSide::Both,
        required: true,
        purpose: "Dynamic resources & startup/memory fixes",
    },
    ModEntry {
        slug: "krypton",
        side: ModSide::Both,
        required: true,
        purpose: "Optimized Netty networking buffers",
    },
    ModEntry {
        slug: "sodium",
        side: ModSide::Client,
        required: true,
        purpose: "Efficient chunk meshing and reduced buffer churn",
    },
    ModEntry {
        slug: "sodium-extra",
        side: ModSide::Client,
        required: false,
        purpose: "Disable particle/animation/fog/sky bloat",
    },
    ModEntry {
        slug: "immediatelyfast",
        side: ModSide::Client,
        required: true,
        purpose: "Batch HUD/text/immediate rendering",
    },
    ModEntry {
        slug: "entityculling",
        side: ModSide::Client,
        required: true,
        purpose: "Skip occluded entities and block entities",
    },
    ModEntry {
        slug: "badoptimizations",
        side: ModSide::Client,
        required: true,
        purpose: "Cache lightmap, sky color, and debug checks",
    },
    ModEntry {
        slug: "carpet",
        side: ModSide::Server,
        required: false,
        purpose: "Tier 0 fake-player bots & Scarpet automation scripts",
    },
    ModEntry {
        slug: "vmp-fabric",
        side: ModSide::Server,
        required: false,
        purpose: "Entity tracking scaling for 20+ co-located players/bots",
    },
    ModEntry {
        slug: "c2me-fabric",
        side: ModSide::Both,
        required: false,
        purpose: "Multi-threaded chunk gen/IO (OFF on <= 768 MB budgets)",
    },
];

/// Resolve the active mod list for a specific instance configuration.
pub fn resolve_mods(cfg: &InstanceConfig) -> Vec<&'static ModEntry> {
    CATALOG_26_2
        .iter()
        .filter(|m| {
            let side_match = match (cfg.kind, m.side) {
                (_, ModSide::Both) => true,
                (InstanceKind::Client, ModSide::Client) => true,
                (InstanceKind::DedicatedServer, ModSide::Server) => true,
                _ => false,
            };
            if !side_match {
                return false;
            }
            match m.slug {
                "carpet" => cfg.enable_carpet,
                "vmp-fabric" => cfg.kind == InstanceKind::DedicatedServer && cfg.budget.target_total_mb >= 768,
                "c2me-fabric" => cfg.allow_c2me && cfg.budget.target_total_mb >= 1024,
                _ => true,
            }
        })
        .collect()
}

/// Generate a tuned `options.txt` for low-RAM Minecraft 26.2 client instances.
pub fn generate_options_txt(cfg: &InstanceConfig) -> String {
    let music_vol = match cfg.audio_mode {
        AudioMode::Full => "1.0",
        AudioMode::CompactSfx | AudioMode::Silent => "0.0",
    };
    let master_vol = match cfg.audio_mode {
        AudioMode::Silent => "0.0",
        AudioMode::Full | AudioMode::CompactSfx => "0.8",
    };
    let vulkan = if cfg.graphics_backend == GraphicsBackend::VulkanExperimental {
        "true"
    } else {
        "false"
    };

    format!(
        "renderDistance:{}\n\
         simulationDistance:{}\n\
         mipmapLevels:0\n\
         biomeBlendRadius:0\n\
         entityShadows:false\n\
         particles:2\n\
         graphicsMode:0\n\
         ao:false\n\
         enableVsync:true\n\
         maxFps:60\n\
         narrator:0\n\
         onboardAccessibility:false\n\
         pauseOnLostFocus:true\n\
         soundCategory_master:{master_vol}\n\
         soundCategory_music:{music_vol}\n\
         preferVulkan:{vulkan}\n",
        cfg.render_distance, cfg.simulation_distance
    )
}

/// Generate a safe, low-RAM `server.properties` for offline swarm hosts.
pub fn generate_server_properties(cfg: &InstanceConfig) -> String {
    format!(
        "server-ip={}\n\
         server-port={}\n\
         online-mode={}\n\
         view-distance={}\n\
         simulation-distance={}\n\
         max-players=32\n\
         network-compression-threshold=512\n\
         spawn-protection=0\n\
         white-list=false\n\
         motd=lowram-mc 26.2 swarm ({} MB target)\n",
        cfg.bind_addr,
        cfg.port,
        if cfg.offline_mode { "false" } else { "true" },
        cfg.render_distance,
        cfg.simulation_distance,
        cfg.budget.target_total_mb
    )
}

/// Generate a low-RAM `config/sodium-options.json` for client instances.
pub fn generate_sodium_options_json(cfg: &InstanceConfig) -> String {
    let chunk_threads = if cfg.budget.target_total_mb <= 768 { 1 } else { 2 };
    let render_ahead = if cfg.budget.target_total_mb <= 512 { 1 } else { 2 };
    format!(
        "{{\n\
         \x20 \"performance\": {{\n\
         \x20   \"chunk_builder_threads\": {chunk_threads},\n\
         \x20   \"cpu_render_ahead_limit\": {render_ahead},\n\
         \x20   \"use_compact_vertex_format\": true,\n\
         \x20   \"use_block_face_culling\": true,\n\
         \x20   \"use_fog_occlusion\": true,\n\
         \x20   \"use_entity_culling\": true\n\
         \x20 }}\n\
         }}\n"
    )
}

/// Generate a tuned `config/modernfix-mixins.properties` enabling dynamic resources and deduplication.
pub fn generate_modernfix_properties(cfg: &InstanceConfig) -> String {
    let dyn_resources = cfg.kind == InstanceKind::Client;
    format!(
        "# Generated by lowram-mc for MC {} ({} MB target)\n\
         mixin.perf.dynamic_resources={dyn_resources}\n\
         mixin.perf.deduplicate_location=true\n\
         mixin.perf.deduplicate_climate_parameters=true\n\
         mixin.perf.compact_bit_storage=true\n\
         mixin.perf.faster_item_rendering=true\n",
        cfg.mc_version, cfg.budget.target_total_mb
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use lowram_core::find_preset;

    #[test]
    fn no_baritone_in_catalog() {
        assert!(!CATALOG_26_2.iter().any(|m| m.slug.contains("baritone")));
    }

    #[test]
    fn extreme_server_includes_carpet_and_excludes_c2me_and_sodium() {
        let preset = find_preset("extreme-512-server").unwrap();
        let cfg = InstanceConfig::from_preset("test", &preset);
        let slugs: Vec<&str> = resolve_mods(&cfg).into_iter().map(|m| m.slug).collect();
        assert!(slugs.contains(&"carpet"));
        assert!(slugs.contains(&"ferrite-core"));
        assert!(!slugs.contains(&"c2me-fabric"));
        assert!(!slugs.contains(&"sodium"));
    }

    #[test]
    fn swarm_1024_server_binds_localhost_and_includes_vmp() {
        let preset = find_preset("swarm-1024-server").unwrap();
        let cfg = InstanceConfig::from_preset("swarm", &preset);
        let slugs: Vec<&str> = resolve_mods(&cfg).into_iter().map(|m| m.slug).collect();
        assert!(slugs.contains(&"vmp-fabric"));
        let props = generate_server_properties(&cfg);
        assert!(props.contains("server-ip=127.0.0.1"));
        assert!(props.contains("online-mode=false"));
    }
}
