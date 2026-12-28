//! Portable Windows bundle exporter (`.bat` + `.ps1` + README) for copying
//! a built Minecraft 26.2 Fabric instance straight onto another Windows PC.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Summary returned after exporting a portable Windows bundle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportedBundle {
    pub out_dir: PathBuf,
    pub files_written: usize,
}

/// Export `instance_dir` into a self-contained portable Windows bundle at `out_dir`.
/// Copies config/script/jar/argfile entries and emits `start-all.bat`, `start-all.ps1`,
/// and `README-WINDOWS.txt`.
pub fn export_windows_bundle(instance_dir: &Path, out_dir: &Path) -> io::Result<ExportedBundle> {
    if !instance_dir.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("instance directory not found: {}", instance_dir.display()),
        ));
    }
    fs::create_dir_all(out_dir)?;

    let mut files_written = copy_dir_recursive(instance_dir, out_dir)?;

    let start_bat = "\
@echo off\r\n\
title lowram-mc 26.2 Instance\r\n\
echo Starting lowram-mc Minecraft 26.2 (Java 25)...\r\n\
if exist fabric-server-launch.jar (\r\n\
  java @jvm.args -jar fabric-server-launch.jar nogui\r\n\
) else (\r\n\
  call launch.bat\r\n\
)\r\n\
if errorlevel 1 (\r\n\
  echo.\r\n\
  echo Process exited with error %errorlevel%.\r\n\
  echo Run: lowram.exe triage --exit %errorlevel% --log logs\\latest.log\r\n\
  pause\r\n\
)\r\n";

    let start_ps1 = "\
$ErrorActionPreference = 'Stop'\n\
Write-Host '=== lowram-mc 26.2 Portable Launcher ===' -ForegroundColor Cyan\n\
if (Test-Path 'instance.toml') {\n\
  Get-Content 'instance.toml' | Select-String '^(preset|target_total_mb|estimated_peak_mb|gc) '\n\
}\n\
if (Test-Path 'fabric-server-launch.jar') {\n\
  $proc = Start-Process -FilePath 'java' -ArgumentList '@jvm.args','-jar','fabric-server-launch.jar','nogui' -NoNewWindow -PassThru -Wait\n\
  if ($proc.ExitCode -ne 0) {\n\
    Write-Warning \"Exited with code $($proc.ExitCode). Run: lowram.exe triage --exit $($proc.ExitCode) --log logs\\latest.log\"\n\
  }\n\
} else {\n\
  & .\\launch.bat\n\
}\n";

    let readme = "\
lowram-mc Portable Windows Bundle (Minecraft 26.2 Fabric, Java 25)\r\n\
==================================================================\r\n\
1. Ensure Eclipse Temurin JRE 25 (x64) is on PATH (or place jre25\\ next to this folder).\r\n\
2. Double-click start-all.bat (or run .\\start-all.ps1 in PowerShell).\r\n\
3. Default server binds to 127.0.0.1:25565 (offline-mode=false? Edit server.properties).\r\n\
4. If the game crashes, run:\r\n\
     lowram.exe triage --exit <code> --log logs\\latest.log\r\n";

    fs::write(out_dir.join("start-all.bat"), start_bat)?;
    fs::write(out_dir.join("start-all.ps1"), start_ps1)?;
    fs::write(out_dir.join("README-WINDOWS.txt"), readme)?;
    files_written += 3;

    Ok(ExportedBundle {
        out_dir: out_dir.to_path_buf(),
        files_written,
    })
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> io::Result<usize> {
    let mut count = 0usize;
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if file_type.is_dir() {
            count += copy_dir_recursive(&from, &to)?;
        } else if file_type.is_file() {
            fs::copy(&from, &to)?;
            count += 1;
        }
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::builder::build_instance;
    use lowram_core::{InstanceConfig, find_preset};
    use lowram_jvm_tuner::JvmTunerOptions;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn exports_portable_windows_bundle() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("lowram_export_test_{nanos}"));
        let instances = root.join("instances");
        let out = root.join("bundle");

        let preset = find_preset("swarm-1024-server").unwrap();
        let cfg = InstanceConfig::from_preset("swarm-srv", &preset);
        let built = build_instance(&instances, &cfg, &JvmTunerOptions::default(), None).unwrap();

        let exported = export_windows_bundle(&built.dir, &out).unwrap();
        assert!(exported.files_written >= 6);
        assert!(out.join("start-all.bat").is_file());
        assert!(out.join("start-all.ps1").is_file());
        assert!(out.join("README-WINDOWS.txt").is_file());
        assert!(out.join("jvm.args").is_file());

        let _ = fs::remove_dir_all(&root);
    }
}
