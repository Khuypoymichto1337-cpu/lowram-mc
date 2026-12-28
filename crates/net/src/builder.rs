//! Instance directory builder producing ready-to-launch low-RAM MC 26.2 Fabric folders.

use crate::api::{FabricMeta, HttpClient};
use crate::store::ContentStore;
use lowram_asset_stripper::{StripPlan, apply_overlay};
use lowram_core::{InstanceConfig, InstanceKind};
use lowram_jvm_tuner::{JvmTunerOptions, synthesize_java25_flags};
use lowram_modstack::{
    generate_modernfix_properties, generate_options_txt, generate_server_properties,
    generate_sodium_options_json, resolve_mods,
};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Summary returned after building an instance directory.
#[derive(Debug, Clone)]
pub struct BuiltInstance {
    pub dir: PathBuf,
    pub mod_count: usize,
    pub jvm_flag_count: usize,
    pub server_jar_downloaded: bool,
    pub hardlinked: Option<bool>,
}

/// Starter Scarpet script for Tier 0 Carpet fake-player AFK automation.
pub const STARTER_SCARPET_AFK: &str = "\
// lowram-mc starter Scarpet module (Tier 0 Carpet bots)
// Usage in-game: /player afk_01 spawn | /player afk_01 attack interval 12
__config() -> {'stay_loaded' -> true};
__command() -> 'lowram_afk ready: use /player <name> spawn|attack|use|stop';
";

/// Build an instance folder under `instances_root/<cfg.name>`.
/// If `download_fabric` is `Some((http, store, fabric))`, downloads (or reuses cache)
/// and hardlinks `fabric-server-launch.jar` into dedicated server instances.
pub fn build_instance(
    instances_root: &Path,
    cfg: &InstanceConfig,
    jvm_opts: &JvmTunerOptions,
    download_fabric: Option<(&dyn HttpClient, &ContentStore, &FabricMeta)>,
) -> io::Result<BuiltInstance> {
    let dir = instances_root.join(&cfg.name);
    fs::create_dir_all(dir.join("mods"))?;
    fs::create_dir_all(dir.join("config"))?;

    let tuned = synthesize_java25_flags(&cfg.budget, jvm_opts);
    let mods = resolve_mods(cfg);

    // 1. instance.toml manifest
    let mod_slugs: Vec<&str> = mods.iter().map(|m| m.slug).collect();
    let toml = format!(
        "name = \"{}\"\n\
         mc_version = \"{}\"\n\
         java_major = {}\n\
         preset = \"{}\"\n\
         kind = \"{:?}\"\n\
         target_total_mb = {}\n\
         estimated_peak_mb = {}\n\
         gc = \"{:?}\"\n\
         graphics_backend = \"{}\"\n\
         strip_profile = \"{}\"\n\
         audio_mode = \"{}\"\n\
         render_distance = {}\n\
         simulation_distance = {}\n\
         offline_mode = {}\n\
         bind_addr = \"{}\"\n\
         port = {}\n\
         mods = [{}]\n",
        cfg.name,
        cfg.mc_version,
        cfg.java_major,
        cfg.preset_id,
        cfg.kind,
        cfg.budget.target_total_mb,
        cfg.budget.estimated_peak_total_mb(),
        tuned.gc,
        cfg.graphics_backend.label(),
        cfg.strip_profile.label(),
        cfg.audio_mode.label(),
        cfg.render_distance,
        cfg.simulation_distance,
        cfg.offline_mode,
        cfg.bind_addr,
        cfg.port,
        mod_slugs
            .iter()
            .map(|s| format!("\"{s}\""))
            .collect::<Vec<_>>()
            .join(", ")
    );
    fs::write(dir.join("instance.toml"), toml)?;

    // 2. Java 25 @jvm.args argfile
    fs::write(dir.join("jvm.args"), format!("{}\n", tuned.flags.join("\n")))?;

    // 3. Shared + side-specific tuned mod configs
    fs::write(
        dir.join("config/modernfix-mixins.properties"),
        generate_modernfix_properties(cfg),
    )?;

    match cfg.kind {
        InstanceKind::Client => {
            fs::write(dir.join("options.txt"), generate_options_txt(cfg))?;
            fs::write(
                dir.join("config/sodium-options.json"),
                generate_sodium_options_json(cfg),
            )?;
            let plan = StripPlan::from_config(cfg, "en_us");
            apply_overlay(&dir, &cfg.mc_version, &plan)?;
            fs::write(
                dir.join("launch.bat"),
                "@echo off\r\nrem lowram-mc client launcher placeholder (M1)\r\njava @jvm.args -version\r\npause\r\n",
            )?;
            fs::write(
                dir.join("launch.sh"),
                "#!/usr/bin/env bash\nset -euo pipefail\n# lowram-mc client launcher placeholder (M1)\njava @jvm.args -version\n",
            )?;
        }
        InstanceKind::DedicatedServer => {
            fs::write(dir.join("server.properties"), generate_server_properties(cfg))?;
            fs::write(dir.join("eula.txt"), "eula=true\n")?;
            if cfg.enable_carpet {
                let scripts_dir = dir.join("world/scripts");
                fs::create_dir_all(&scripts_dir)?;
                fs::write(scripts_dir.join("lowram_afk.sc"), STARTER_SCARPET_AFK)?;
            }
            fs::write(
                dir.join("launch.bat"),
                "@echo off\r\njava @jvm.args -jar fabric-server-launch.jar nogui\r\npause\r\n",
            )?;
            fs::write(
                dir.join("launch.sh"),
                "#!/usr/bin/env bash\nset -euo pipefail\nexec java @jvm.args -jar fabric-server-launch.jar nogui\n",
            )?;
        }
    }

    // 4. Optional Fabric server JAR download + hardlink from content store
    let mut server_jar_downloaded = false;
    let mut hardlinked = None;
    if cfg.kind == InstanceKind::DedicatedServer
        && let Some((http, store, fabric)) = download_fabric
    {
        let key = fabric.cache_key();
        if !store.contains(&key) {
            let tmp = dir.join(".fabric-server.tmp");
            http.download_file(&fabric.server_jar_url(), &tmp)?;
            store.commit_file(&key, &tmp)?;
        }
        let linked = store.link_into(&key, &dir.join("fabric-server-launch.jar"))?;
        server_jar_downloaded = true;
        hardlinked = Some(linked);
    }

    Ok(BuiltInstance {
        dir,
        mod_count: mods.len(),
        jvm_flag_count: tuned.flags.len(),
        server_jar_downloaded,
        hardlinked,
    })
}

/// List instance names containing an `instance.toml` inside `instances_root`.
pub fn list_instances(instances_root: &Path) -> io::Result<Vec<String>> {
    if !instances_root.is_dir() {
        return Ok(Vec::new());
    }
    let mut names = Vec::new();
    for entry in fs::read_dir(instances_root)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() && path.join("instance.toml").is_file()
            && let Some(name) = path.file_name().and_then(|n| n.to_str())
        {
            names.push(name.to_owned());
        }
    }
    names.sort();
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lowram_core::find_preset;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn builds_extreme_server_instance_files() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("lowram_builder_test_{nanos}"));
        let preset = find_preset("extreme-512-server").unwrap();
        let cfg = InstanceConfig::from_preset("my-srv", &preset);

        let built = build_instance(
            &root,
            &cfg,
            &JvmTunerOptions {
                cpu_cores: 2,
                ..Default::default()
            },
            None,
        )
        .unwrap();

        assert!(built.dir.join("instance.toml").is_file());
        assert!(built.dir.join("jvm.args").is_file());
        assert!(built.dir.join("server.properties").is_file());
        assert!(built.dir.join("world/scripts/lowram_afk.sc").is_file());
        assert!(built.dir.join("launch.bat").is_file());
        assert!(built.dir.join("launch.sh").is_file());
        assert_eq!(list_instances(&root).unwrap(), vec!["my-srv"]);

        let _ = fs::remove_dir_all(&root);
    }
}
