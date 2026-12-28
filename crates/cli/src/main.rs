//! `lowram` CLI — Minecraft 26.2 Fabric low-RAM launcher & bot swarm orchestrator.

use lowram_bot_ipc::{DEFAULT_WIN_PIPE, SwarmCommand, parse_chat_command};
use lowram_bot_swarm::SwarmCoordinator;
use lowram_core::{
    AudioMode, AuthProvider, BotTier, GraphicsBackend, InstanceConfig, OfflineAuthProvider,
    StripProfile, TARGET_JAVA_MAJOR, TARGET_MC_VERSION, builtin_presets, find_preset,
};
use lowram_jvm_tuner::{JvmTunerOptions, synthesize_java25_flags};
use lowram_modstack::{generate_options_txt, generate_server_properties, resolve_mods};
use lowram_net::{
    ContentStore, CurlHttpClient, build_instance, export_windows_bundle, fetch_adoptium_jre,
    fetch_fabric_meta, fetch_mojang_version, format_modlock_toml, list_instances, resolve_mod_list,
};
use lowram_win_supervisor::triage_exit;
use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let Some(cmd) = args.first().map(String::as_str) else {
        print_help();
        return ExitCode::SUCCESS;
    };

    match cmd {
        "help" | "-h" | "--help" => {
            print_help();
            ExitCode::SUCCESS
        }
        "presets" => {
            cmd_presets();
            ExitCode::SUCCESS
        }
        "explain" => cmd_explain(&args[1..]),
        "create" => cmd_create(&args[1..]),
        "export" => cmd_export(&args[1..]),
        "list" => cmd_list(&args[1..]),
        "meta" => cmd_meta(&args[1..]),
        "mods-resolve" => cmd_mods_resolve(&args[1..]),
        "triage" => cmd_triage(&args[1..]),
        "swarm-demo" => {
            cmd_swarm_demo();
            ExitCode::SUCCESS
        }
        "uuid" => cmd_uuid(&args[1..]),
        other => {
            eprintln!("Unknown command: {other}\n");
            print_help();
            ExitCode::FAILURE
        }
    }
}

fn print_help() {
    println!(
        "lowram-mc v{} (Minecraft {TARGET_MC_VERSION} Fabric, Java {TARGET_JAVA_MAJOR})\n\
         \n\
         USAGE:\n\
         \x20 lowram presets                       List built-in RAM presets and total Working Set math\n\
         \x20 lowram explain <preset> [options]    Show JVM flags, curated mods, and generated configs\n\
         \x20 lowram create <name> --preset <id>   Build an instance folder (configs, jvm.args, scripts)\n\
         \x20     --dir <path>                     Instances root directory (default: ./instances)\n\
         \x20     --cache <path>                   Content-addressed store path (default: ./cache)\n\
         \x20     --download                       Fetch & hardlink Fabric server JAR into instance\n\
         \x20     --cores <n>                      CPU core count for GC selection (default: 4)\n\
         \x20     --c1-only                        Enable -XX:TieredStopAtLevel=1 (extreme RAM mode)\n\
         \x20     --backend <opengl|vulkan>        Client rendering backend (default: opengl)\n\
         \x20     --strip <none|balanced|extreme>  Override asset stripping preset\n\
         \x20     --audio <full|compact|silent>    Override audio preset\n\
         \x20 lowram list [--dir <path>]           List created instances\n\
         \x20 lowram meta [--os <windows|linux>]   Fetch live Mojang 26.2, Fabric & JRE 25 metadata\n\
         \x20 lowram mods-resolve <preset>         Resolve live Modrinth 26.2 lockfile for preset\n\
         \x20 lowram triage [--exit <code>] [--log <file>]  Diagnose Windows exit code or JVM OOM log\n\
         \x20 lowram swarm-demo                    Simulate a 20-bot Carpet+Azalea swarm & chunk guard\n\
         \x20 lowram uuid <username>               Compute deterministic offline Minecraft UUID v3\n",
        env!("CARGO_PKG_VERSION")
    );
}

fn cmd_presets() {
    println!(
        "{:<22} {:>7} {:>7} {:>9} {:>9}  {}",
        "PRESET", "TARGET", "-Xmx", "NON-HEAP", "EST.PEAK", "NOTES"
    );
    println!("{}", "-".repeat(100));
    for p in builtin_presets() {
        let b = p.budget;
        let non_heap = b.max_metaspace_mb
            + b.code_cache_mb
            + b.max_direct_memory_mb
            + b.est_thread_stacks_mb
            + b.est_native_overhead_mb;
        let flag = if b.fits_target() { "" } else { "*" };
        println!(
            "{:<22} {:>5}MB {:>5}MB {:>7}MB {:>6}MB{:<2} {}",
            p.id,
            b.target_total_mb,
            b.xmx_mb,
            non_heap,
            b.estimated_peak_total_mb(),
            flag,
            p.notes
        );
    }
    println!("\n* Client GPU drivers on Windows map ~80-180 MB outside JVM control.");
}

fn cmd_explain(args: &[String]) -> ExitCode {
    let Some(preset_id) = args.first() else {
        eprintln!("Missing preset id. Run `lowram presets` to see available presets.");
        return ExitCode::FAILURE;
    };
    let Some(preset) = find_preset(preset_id) else {
        eprintln!("Unknown preset: {preset_id}. Run `lowram presets` to list valid presets.");
        return ExitCode::FAILURE;
    };

    let mut cfg = InstanceConfig::from_preset(preset_id, &preset);
    let mut cpu_cores: u8 = 4;
    let mut c1_only = false;

    if let Err(code) = apply_common_flags(&args[1..], &mut cfg, &mut cpu_cores, &mut c1_only) {
        return code;
    }

    let tuned = synthesize_java25_flags(
        &cfg.budget,
        &JvmTunerOptions {
            cpu_cores,
            c1_only,
            ..Default::default()
        },
    );
    let mods = resolve_mods(&cfg);

    println!("Preset: {} (MC {} / Java {})", cfg.preset_id, cfg.mc_version, cfg.java_major);
    println!(
        "Kind: {:?} | Backend: {} | Strip: {} | Audio: {}",
        cfg.kind,
        cfg.graphics_backend.label(),
        cfg.strip_profile.label(),
        cfg.audio_mode.label()
    );
    println!(
        "Budget: target={} MB | est_peak={} MB | hard_cap(+15%)={} MB | GC={:?}",
        cfg.budget.target_total_mb,
        cfg.budget.estimated_peak_total_mb(),
        cfg.budget.hard_cap_mb(15),
        tuned.gc
    );
    println!("\nJava 25 Flags:\n  {}", tuned.flags.join("\n  "));
    println!("\nCurated 26.2 Fabric Mods ({}):", mods.len());
    for m in mods {
        println!("  - {:<18} {}", m.slug, m.purpose);
    }

    println!("\nGenerated Config Preview:");
    match cfg.kind {
        lowram_core::InstanceKind::Client => print!("{}", generate_options_txt(&cfg)),
        lowram_core::InstanceKind::DedicatedServer => print!("{}", generate_server_properties(&cfg)),
    }

    ExitCode::SUCCESS
}

fn cmd_create(args: &[String]) -> ExitCode {
    let Some(name) = args.first() else {
        eprintln!("Usage: lowram create <name> --preset <id> [--dir <path>] [--cache <path>] [--download]");
        return ExitCode::FAILURE;
    };

    let mut preset_id = String::new();
    let mut instances_dir = PathBuf::from("instances");
    let mut cache_dir = PathBuf::from("cache");
    let mut download = false;
    let mut passthrough = Vec::new();

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--preset" => {
                if let Some(v) = args.get(i + 1) {
                    preset_id = v.clone();
                    i += 1;
                }
            }
            "--dir" => {
                if let Some(v) = args.get(i + 1) {
                    instances_dir = PathBuf::from(v);
                    i += 1;
                }
            }
            "--cache" => {
                if let Some(v) = args.get(i + 1) {
                    cache_dir = PathBuf::from(v);
                    i += 1;
                }
            }
            "--download" => download = true,
            other => passthrough.push(other.to_owned()),
        }
        i += 1;
    }

    let Some(preset) = find_preset(&preset_id) else {
        eprintln!("Missing or unknown --preset '{preset_id}'. Run `lowram presets`.");
        return ExitCode::FAILURE;
    };

    let mut cfg = InstanceConfig::from_preset(name.clone(), &preset);
    let mut cpu_cores: u8 = 4;
    let mut c1_only = false;
    if let Err(code) = apply_common_flags(&passthrough, &mut cfg, &mut cpu_cores, &mut c1_only) {
        return code;
    }

    let jvm_opts = JvmTunerOptions {
        cpu_cores,
        c1_only,
        ..Default::default()
    };

    let built = if download {
        let http = CurlHttpClient;
        let store = ContentStore::new(&cache_dir);
        let fabric = match fetch_fabric_meta(&http, &cfg.mc_version) {
            Ok(f) => f,
            Err(e) => {
                eprintln!("Failed to fetch Fabric metadata: {e}");
                return ExitCode::FAILURE;
            }
        };
        build_instance(&instances_dir, &cfg, &jvm_opts, Some((&http, &store, &fabric)))
    } else {
        build_instance(&instances_dir, &cfg, &jvm_opts, None)
    };

    match built {
        Ok(b) => {
            println!("Created instance '{}' at {}", cfg.name, b.dir.display());
            println!("  Preset: {} | Target: {} MB | Est. peak: {} MB", cfg.preset_id, cfg.budget.target_total_mb, cfg.budget.estimated_peak_total_mb());
            println!("  Mods planned: {} | Java 25 flags: {}", b.mod_count, b.jvm_flag_count);
            if b.server_jar_downloaded {
                println!(
                    "  Fabric server JAR: ready (hardlinked={})",
                    b.hardlinked.unwrap_or(false)
                );
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("Failed to create instance: {e}");
            ExitCode::FAILURE
        }
    }
}

fn cmd_list(args: &[String]) -> ExitCode {
    let mut dir = PathBuf::from("instances");
    if let Some(pos) = args.iter().position(|a| a == "--dir")
        && let Some(v) = args.get(pos + 1)
    {
        dir = PathBuf::from(v);
    }
    match list_instances(&dir) {
        Ok(names) if names.is_empty() => {
            println!("No instances found in {}", dir.display());
            ExitCode::SUCCESS
        }
        Ok(names) => {
            for name in names {
                println!("{name}");
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("Failed to list instances: {e}");
            ExitCode::FAILURE
        }
    }
}

fn cmd_meta(args: &[String]) -> ExitCode {
    let mut os = "windows";
    if let Some(pos) = args.iter().position(|a| a == "--os")
        && let Some(v) = args.get(pos + 1)
    {
        os = v.as_str();
    }
    let http = CurlHttpClient;
    match (
        fetch_mojang_version(&http, TARGET_MC_VERSION),
        fetch_fabric_meta(&http, TARGET_MC_VERSION),
        fetch_adoptium_jre(&http, TARGET_JAVA_MAJOR, os, "x64"),
    ) {
        (Ok(mc), Ok(fab), Ok(jre)) => {
            println!("Minecraft {}: {} (sha1={})", mc.id, mc.url, mc.sha1);
            println!(
                "Fabric: loader={} installer={} server_jar={}",
                fab.loader_version,
                fab.installer_version,
                fab.server_jar_url()
            );
            println!(
                "Adoptium JRE {} ({}/x64): {} ({:.1} MB, sha256={})",
                TARGET_JAVA_MAJOR,
                jre.os,
                jre.release_name,
                jre.size_bytes as f64 / (1024.0 * 1024.0),
                jre.sha256
            );
            ExitCode::SUCCESS
        }
        (mc, fab, jre) => {
            if let Err(e) = mc {
                eprintln!("Mojang error: {e}");
            }
            if let Err(e) = fab {
                eprintln!("Fabric error: {e}");
            }
            if let Err(e) = jre {
                eprintln!("Adoptium error: {e}");
            }
            ExitCode::FAILURE
        }
    }
}

fn apply_common_flags(
    args: &[String],
    cfg: &mut InstanceConfig,
    cpu_cores: &mut u8,
    c1_only: &mut bool,
) -> Result<(), ExitCode> {
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--cores" => {
                if let Some(v) = args.get(i + 1).and_then(|s| s.parse::<u8>().ok()) {
                    *cpu_cores = v;
                    i += 1;
                }
            }
            "--c1-only" => *c1_only = true,
            "--backend" => {
                if let Some(v) = args.get(i + 1).and_then(|s| GraphicsBackend::parse(s)) {
                    cfg.graphics_backend = v;
                    i += 1;
                }
            }
            "--strip" => {
                if let Some(v) = args.get(i + 1).and_then(|s| StripProfile::parse(s)) {
                    cfg.strip_profile = v;
                    i += 1;
                }
            }
            "--audio" => {
                if let Some(v) = args.get(i + 1).and_then(|s| AudioMode::parse(s)) {
                    cfg.audio_mode = v;
                    i += 1;
                }
            }
            other => {
                eprintln!("Unknown option: {other}");
                return Err(ExitCode::FAILURE);
            }
        }
        i += 1;
    }
    Ok(())
}

fn cmd_mods_resolve(args: &[String]) -> ExitCode {
    let Some(preset_id) = args.first() else {
        eprintln!("Usage: lowram mods-resolve <preset>");
        return ExitCode::FAILURE;
    };
    let Some(preset) = find_preset(preset_id) else {
        eprintln!("Unknown preset: {preset_id}. Run `lowram presets`.");
        return ExitCode::FAILURE;
    };
    let cfg = InstanceConfig::from_preset(preset_id, &preset);
    let slugs: Vec<&str> = resolve_mods(&cfg).into_iter().map(|m| m.slug).collect();
    let http = CurlHttpClient;
    let (resolved, errs) = resolve_mod_list(&http, &slugs, &cfg.mc_version);

    print!("{}", format_modlock_toml(&cfg.mc_version, &resolved));
    if !errs.is_empty() {
        for (slug, msg) in errs {
            eprintln!("WARN: failed to resolve {slug}: {msg}");
        }
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn cmd_triage(args: &[String]) -> ExitCode {
    let mut exit_code: Option<i32> = None;
    let mut log_tail = String::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--exit" => {
                if let Some(v) = args.get(i + 1) {
                    let parsed = if let Some(hex) = v.strip_prefix("0x").or_else(|| v.strip_prefix("0X")) {
                        u32::from_str_radix(hex, 16).ok().map(|u| u as i32)
                    } else {
                        v.parse::<i32>().ok()
                    };
                    exit_code = parsed;
                    i += 1;
                }
            }
            "--log" => {
                if let Some(path) = args.get(i + 1) {
                    match std::fs::read_to_string(path) {
                        Ok(content) => log_tail = content,
                        Err(e) => {
                            eprintln!("Failed to read log file '{path}': {e}");
                            return ExitCode::FAILURE;
                        }
                    }
                    i += 1;
                }
            }
            other => {
                eprintln!("Unknown option: {other}");
                return ExitCode::FAILURE;
            }
        }
        i += 1;
    }

    let report = triage_exit(exit_code, &log_tail);
    println!("Cause: {:?}", report.cause);
    println!("Summary: {}", report.summary);
    println!("Next step: {}", report.recommendation);
    ExitCode::SUCCESS
}

fn cmd_swarm_demo() {
    let mut coord = SwarmCoordinator::new(4, 120, 2);
    let owners = vec!["Steve".to_owned()];

    let r_carpet = coord.apply(SwarmCommand::Spawn {
        tier: BotTier::Carpet,
        group: "loaders".into(),
        count: 5,
        prefix: "afk".into(),
    });
    let _r_azalea = coord.apply(SwarmCommand::Spawn {
        tier: BotTier::Azalea,
        group: "miners".into(),
        count: 15,
        prefix: "miner".into(),
    });

    println!("IPC pipe: {DEFAULT_WIN_PIPE}");
    println!(
        "Spawned {} bots (5 Carpet + 15 Azalea) | Daemon est. RAM: {} MB | Loaded chunks: {}/{}",
        coord.bots.len(),
        coord.estimated_daemon_ram_mb(),
        coord.chunk_budget.unique_loaded_chunks(),
        coord.chunk_budget.max_unique_chunks
    );
    println!("Sample Carpet spawn cmd: {}", r_carpet.carpet_commands[0]);

    for (sender, msg) in [
        ("Steve", "!@loaders afk attack 12"),
        ("Steve", "!@miners quarry 8 64 8 24 48 24"),
        ("Steve", "!miner_01 goto 1600 64 1600"),
        ("Griefer", "!all stop"),
    ] {
        match parse_chat_command(sender, msg, &owners) {
            Ok(cmd) => {
                let rep = coord.apply(cmd);
                println!(
                    "[OK] {sender}: '{msg}' -> affected={} carpet_cmds={} warnings={}",
                    rep.affected_bots.len(),
                    rep.carpet_commands.len(),
                    rep.warnings.len()
                );
                for w in rep.warnings {
                    println!("     WARN: {w}");
                }
            }
            Err(e) => println!("[DENY] {sender}: '{msg}' -> {e:?}"),
        }
    }
}

fn cmd_export(args: &[String]) -> ExitCode {
    let Some(name) = args.first() else {
        eprintln!("Usage: lowram export <name> --out <path> [--dir <instances_dir>]");
        return ExitCode::FAILURE;
    };
    let mut instances_dir = PathBuf::from("instances");
    let mut out_dir: Option<PathBuf> = None;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--dir" => {
                if let Some(v) = args.get(i + 1) {
                    instances_dir = PathBuf::from(v);
                    i += 1;
                }
            }
            "--out" => {
                if let Some(v) = args.get(i + 1) {
                    out_dir = Some(PathBuf::from(v));
                    i += 1;
                }
            }
            other => {
                eprintln!("Unknown option: {other}");
                return ExitCode::FAILURE;
            }
        }
        i += 1;
    }
    let Some(out) = out_dir else {
        eprintln!("Missing --out <path>.");
        return ExitCode::FAILURE;
    };
    match export_windows_bundle(&instances_dir.join(name), &out) {
        Ok(b) => {
            println!("Exported '{}' to {} ({} files)", name, b.out_dir.display(), b.files_written);
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("Export failed: {e}");
            ExitCode::FAILURE
        }
    }
}

fn cmd_uuid(args: &[String]) -> ExitCode {
    let Some(username) = args.first() else {
        eprintln!("Usage: lowram uuid <username>");
        return ExitCode::FAILURE;
    };
    let session = OfflineAuthProvider.authenticate(username);
    println!("Username: {}", session.username);
    println!("Offline UUID v3: {}", session.uuid);
    ExitCode::SUCCESS
}
