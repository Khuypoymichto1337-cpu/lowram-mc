# lowram-mc

Ultra-low-RAM **Minecraft 26.2 (Fabric, Java 25)** launcher, instance builder, and **20+ worker bot swarm** orchestrator — built in Rust, **Windows-first**.

## Architecture

- **Tier 0 Bots:** `fabric-carpet` v26.2 + Scarpet scripts (~5–15 MB inside the server, AFK & chunk loaders)
- **Tier 1 Bots:** **Azalea** headless Rust swarm daemon (~10–25 MB per bot in one shared process, full task suite)
- **Zero Baritone dependency** — unified bot coordination, spatial reservations, chunk-budget guarding, and Wave 1–3 task planners live in `crates/bot-tasks` & `crates/bot-swarm`.

## Workspace Crates

| Crate | Purpose |
| :--- | :--- |
| `crates/core` | Instance config, presets, RAM budget math, offline UUID v3 (`AuthProvider`), `ProcessSupervisor`, and `BotEngine` traits |
| `crates/jvm-tuner` | Java 25 flag synthesizer (JEP 519 Compact Object Headers, SerialGC / tuned G1GC / Shenandoah, caps, AppCDS/AOT hooks) |
| `crates/modstack` | Curated Minecraft 26.2 Fabric mod catalog & config generators (`options.txt`, `server.properties`, Sodium, ModernFix) |
| `crates/asset-stripper` | Reversible overlay resource pack builder (`resourcepacks/lowram-overlay/`) |
| `crates/net` | Content-addressed hardlink store, Mojang/Fabric/Adoptium/Modrinth `26.2` clients, instance builder, Windows bundle exporter |
| `crates/win-supervisor` | Windows-only Job Objects (`windows-sys` behind `#[cfg(windows)]`), memory budget alerts, OOM/crash triage |
| `crates/bot-tasks` | Wave 1–3 tasks, `ReservationBoard`, `ChunkBudgetTracker`, `CraftPlanner`, `FuelType`, farm/schematic partitioners, `GuardZone` |
| `crates/bot-ipc` | Windows Named Pipe protocol (`\\.\pipe\lowram-swarm`), owner-allowlisted `!` chat parser, Carpet `/player` bridge |
| `crates/bot-swarm` | Shared-process `SwarmCoordinator`, `PathBudget`, and feature-gated `azalea-live` runner (MC `26.2`, nightly) |
| `crates/cli` | `lowram` CLI (`presets`, `explain`, `create`, `export`, `list`, `meta`, `mods-resolve`, `triage`, `swarm-demo`, `uuid`) |
| `crates/gui` | Lightweight native Windows UI (`eframe`/`egui` behind `--features desktop`) |

## Quick Start

```bash
# Default stable build & all 40 unit tests
cargo test --workspace

# Inspect presets, live 26.2 metadata, Modrinth lockfile, swarm demo
cargo run -p lowram-cli -- presets
cargo run -p lowram-cli -- meta
cargo run -p lowram-cli -- mods-resolve swarm-1024-server
cargo run -p lowram-cli -- swarm-demo
cargo run -p lowram-cli -- triage --exit 0xC0000005

# Create & export a portable Windows bundle
cargo run -p lowram-cli -- create my-swarm --preset swarm-1024-server --download
cargo run -p lowram-cli -- export my-swarm --out ./my-swarm-windows

# Windows native GUI (builds cleanly on windows-latest in CI)
cargo build --release -p lowram-gui --features desktop

# Optional live Azalea 26.2 runner (requires Rust nightly)
cargo +nightly check -p lowram-bot-swarm --features azalea-live
```

## CI
[`.github/workflows/ci.yml`](.github/workflows/ci.yml) verifies:
1. `ubuntu-latest` (stable): `cargo test --workspace`
2. `windows-latest` (stable): `cargo test --workspace`, release `lowram-cli`, and release `lowram-gui --features desktop`
3. `windows-latest` (nightly, non-blocking): `cargo +nightly check -p lowram-bot-swarm --features azalea-live`
