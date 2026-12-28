//! Java 25 JVM flag synthesizer tailored for 512 MB - 1 GB Minecraft 26.2 instances.

use lowram_core::MemoryBudget;
use std::path::PathBuf;

/// Garbage collector selection for constrained Java 25 heaps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GcStrategy {
    /// Lowest metadata & thread overhead; default for 512 MB budgets on <= 4 cores.
    Serial,
    /// Tuned G1GC with periodic uncommit to return idle heap to Windows.
    G1LowRam,
    /// Opt-in experimental Shenandoah with aggressive uncommit delay.
    ShenandoahUncommit,
}

/// Optional tuning toggles exposed by the launcher/CLI.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct JvmTunerOptions {
    pub cpu_cores: u8,
    pub gc_override: Option<GcStrategy>,
    /// Opt-in C1-only mode (`-XX:TieredStopAtLevel=1`) trading peak FPS/TPS for ~20-40 MB saved.
    pub c1_only: bool,
    /// Optional AppCDS/AOT archive path generated for the current instance mod-set.
    pub aot_cache_path: Option<PathBuf>,
    /// Crash dump file path for OOM diagnostics.
    pub error_file: Option<PathBuf>,
    /// Enable compact GC log lines for benchmark harness parsing.
    pub gc_log_path: Option<PathBuf>,
}

/// Synthesized JVM argument list and selected strategy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TunedJvmArgs {
    pub gc: GcStrategy,
    pub flags: Vec<String>,
}

/// Pick the lowest-overhead GC matching the target memory budget and core count.
pub fn select_gc(budget: &MemoryBudget, cpu_cores: u8) -> GcStrategy {
    if budget.target_total_mb <= 512 && cpu_cores <= 4 {
        GcStrategy::Serial
    } else {
        GcStrategy::G1LowRam
    }
}

/// Build the full Java 25 command-line flag list for an instance.
pub fn synthesize_java25_flags(budget: &MemoryBudget, opts: &JvmTunerOptions) -> TunedJvmArgs {
    let cores = opts.cpu_cores.max(1);
    let gc = opts.gc_override.unwrap_or_else(|| select_gc(budget, cores));

    let mut flags = vec![
        // Explicit heap & non-heap boundaries
        format!("-Xms{}m", budget.xms_mb),
        format!("-Xmx{}m", budget.xmx_mb),
        format!("-Xss{}k", budget.thread_stack_kb),
        format!("-XX:MetaspaceSize={}m", budget.metaspace_init_mb),
        format!("-XX:MaxMetaspaceSize={}m", budget.max_metaspace_mb),
        format!("-XX:ReservedCodeCacheSize={}m", budget.code_cache_mb),
        "-XX:+UseCodeCacheFlushing".to_owned(),
        format!("-XX:MaxDirectMemorySize={}m", budget.max_direct_memory_mb),
        // Java 25 JEP 519 Compact Object Headers (stable product flag): 12 B -> 8 B headers
        "-XX:+UseCompactObjectHeaders".to_owned(),
        // Lower JIT thread footprint and avoid hsperfdata mmap overhead
        format!("-XX:CICompilerCount={}", cores.clamp(1, 2)),
        "-XX:+PerfDisableSharedMem".to_owned(),
    ];

    match gc {
        GcStrategy::Serial => {
            flags.push("-XX:+UseSerialGC".to_owned());
        }
        GcStrategy::G1LowRam => {
            let region_mb = if budget.xmx_mb <= 512 { 1 } else { 2 };
            flags.extend([
                "-XX:+UseG1GC".to_owned(),
                format!("-XX:G1HeapRegionSize={region_mb}m"),
                "-XX:MaxGCPauseMillis=100".to_owned(),
                "-XX:InitiatingHeapOccupancyPercent=35".to_owned(),
                "-XX:G1PeriodicGCInterval=15000".to_owned(),
                "-XX:G1PeriodicGCSystemLoadThreshold=0.0".to_owned(),
                "-XX:-ShrinkHeapInSteps".to_owned(),
            ]);
        }
        GcStrategy::ShenandoahUncommit => {
            flags.extend([
                "-XX:+UseShenandoahGC".to_owned(),
                "-XX:ShenandoahUncommitDelay=5000".to_owned(),
                "-XX:ShenandoahGuaranteedGCInterval=15000".to_owned(),
            ]);
        }
    }

    if opts.c1_only {
        flags.push("-XX:TieredStopAtLevel=1".to_owned());
    }

    if let Some(cache) = &opts.aot_cache_path {
        flags.push(format!("-XX:AOTCache={}", cache.display()));
    }

    if let Some(err) = &opts.error_file {
        flags.push(format!("-XX:ErrorFile={}", err.display()));
        flags.push("-XX:+ExitOnOutOfMemoryError".to_owned());
    }

    if let Some(gc_log) = &opts.gc_log_path {
        flags.push(format!("-Xlog:gc*:file={}:time,level,tags", gc_log.display()));
    }

    TunedJvmArgs { gc, flags }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lowram_core::find_preset;

    #[test]
    fn picks_serial_gc_for_512mb_low_core() {
        let preset = find_preset("extreme-512-server").unwrap();
        let tuned = synthesize_java25_flags(
            &preset.budget,
            &JvmTunerOptions {
                cpu_cores: 2,
                ..Default::default()
            },
        );
        assert_eq!(tuned.gc, GcStrategy::Serial);
        assert!(tuned.flags.contains(&"-XX:+UseCompactObjectHeaders".to_owned()));
        assert!(tuned.flags.contains(&"-XX:+UseSerialGC".to_owned()));
        assert!(tuned.flags.contains(&"-XX:MaxDirectMemorySize=32m".to_owned()));
    }

    #[test]
    fn picks_g1_with_uncommit_for_1gb_swarm_server() {
        let preset = find_preset("swarm-1024-server").unwrap();
        let tuned = synthesize_java25_flags(
            &preset.budget,
            &JvmTunerOptions {
                cpu_cores: 4,
                ..Default::default()
            },
        );
        assert_eq!(tuned.gc, GcStrategy::G1LowRam);
        assert!(tuned.flags.contains(&"-XX:+UseG1GC".to_owned()));
        assert!(tuned.flags.contains(&"-XX:G1PeriodicGCInterval=15000".to_owned()));
    }

    #[test]
    fn never_emits_zgc_by_default() {
        for preset in lowram_core::builtin_presets() {
            let tuned = synthesize_java25_flags(
                &preset.budget,
                &JvmTunerOptions {
                    cpu_cores: 8,
                    ..Default::default()
                },
            );
            assert!(!tuned.flags.iter().any(|f| f.contains("UseZGC")));
        }
    }
}
