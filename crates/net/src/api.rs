//! Upstream metadata resolution for Mojang, Fabric Meta, and Adoptium Temurin JRE 25.

use std::io;
use std::path::Path;
use std::process::Command;

pub const USER_AGENT: &str = "lowram-mc/0.1.0";
pub const MOJANG_MANIFEST_URL: &str =
    "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";

/// Pluggable HTTP transport (`curl` default works out-of-the-box on Windows 10/11 & Linux).
pub trait HttpClient {
    fn get_text(&self, url: &str) -> io::Result<String>;
    fn download_file(&self, url: &str, dest: &Path) -> io::Result<()>;
}

/// Default transport invoking system `curl` with explicit User-Agent and retries.
#[derive(Debug, Default, Clone, Copy)]
pub struct CurlHttpClient;

impl HttpClient for CurlHttpClient {
    fn get_text(&self, url: &str) -> io::Result<String> {
        let output = Command::new("curl")
            .args([
                "-fsSL",
                "--retry",
                "2",
                "--max-time",
                "20",
                "-A",
                USER_AGENT,
                url,
            ])
            .output()?;
        if !output.status.success() {
            return Err(io::Error::other(format!(
                "curl GET failed for {url}: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }
        String::from_utf8(output.stdout)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
    }

    fn download_file(&self, url: &str, dest: &Path) -> io::Result<()> {
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let status = Command::new("curl")
            .args([
                "-fsSL",
                "--retry",
                "3",
                "--max-time",
                "120",
                "-A",
                USER_AGENT,
                "-o",
            ])
            .arg(dest)
            .arg(url)
            .status()?;
        if !status.success() {
            return Err(io::Error::other(format!(
                "curl download failed for {url} (exit {status})"
            )));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McVersionMeta {
    pub id: String,
    pub url: String,
    pub sha1: String,
    pub release_time: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FabricMeta {
    pub mc_version: String,
    pub loader_version: String,
    pub installer_version: String,
}

impl FabricMeta {
    pub fn server_jar_url(&self) -> String {
        format!(
            "https://meta.fabricmc.net/v2/versions/loader/{}/{}/{}/server/jar",
            self.mc_version, self.loader_version, self.installer_version
        )
    }

    pub fn cache_key(&self) -> String {
        format!(
            "fabric-server-{}-{}-{}.jar",
            self.mc_version, self.loader_version, self.installer_version
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JreAsset {
    pub release_name: String,
    pub os: String,
    pub arch: String,
    pub url: String,
    pub sha256: String,
    pub size_bytes: u64,
}

/// Fetch Mojang version metadata entry for `mc_version` (e.g., `"26.2"`).
pub fn fetch_mojang_version(client: &dyn HttpClient, mc_version: &str) -> io::Result<McVersionMeta> {
    let body = client.get_text(MOJANG_MANIFEST_URL)?;
    parse_mojang_version(&body, mc_version).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            format!("Minecraft version {mc_version} not found in Mojang manifest"),
        )
    })
}

/// Fetch latest stable Fabric loader + installer versions for `mc_version`.
pub fn fetch_fabric_meta(client: &dyn HttpClient, mc_version: &str) -> io::Result<FabricMeta> {
    let loader_url = format!("https://meta.fabricmc.net/v2/versions/loader/{mc_version}");
    let loader_body = client.get_text(&loader_url)?;
    let loader_version = parse_first_fabric_loader_version(&loader_body).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            format!("no Fabric loader found for Minecraft {mc_version}"),
        )
    })?;

    let inst_body = client.get_text("https://meta.fabricmc.net/v2/versions/installer")?;
    let installer_version = parse_first_string_field(&inst_body, "version").ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidData, "missing Fabric installer version")
    })?;

    Ok(FabricMeta {
        mc_version: mc_version.to_owned(),
        loader_version,
        installer_version,
    })
}

/// Fetch latest Eclipse Temurin JRE asset for `major` (e.g., `25`), `os` (`windows`/`linux`), and `arch` (`x64`).
pub fn fetch_adoptium_jre(
    client: &dyn HttpClient,
    major: u8,
    os: &str,
    arch: &str,
) -> io::Result<JreAsset> {
    let url = format!(
        "https://api.adoptium.net/v3/assets/latest/{major}/hotspot?os={os}&architecture={arch}&image_type=jre"
    );
    let body = client.get_text(&url)?;
    parse_adoptium_jre(&body, os, arch).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("failed to parse Adoptium JRE {major} ({os}/{arch}) response"),
        )
    })
}

// --- Lightweight targeted JSON field extractors (zero external deps in M1) ---

fn parse_mojang_version(json: &str, mc_version: &str) -> Option<McVersionMeta> {
    let needle = format!("\"id\":\"{mc_version}\"");
    let needle_sp = format!("\"id\": \"{mc_version}\"");
    let pos = json.find(&needle).or_else(|| json.find(&needle_sp))?;
    let end = json[pos..].find('}').map(|o| pos + o + 1)?;
    let obj = &json[pos..end];
    Some(McVersionMeta {
        id: mc_version.to_owned(),
        url: parse_first_string_field(obj, "url")?,
        sha1: parse_first_string_field(obj, "sha1")?,
        release_time: parse_first_string_field(obj, "releaseTime").unwrap_or_default(),
    })
}

fn parse_first_fabric_loader_version(json: &str) -> Option<String> {
    let loader_idx = json.find("\"loader\"")?;
    parse_first_string_field(&json[loader_idx..], "version")
}

fn parse_adoptium_jre(json: &str, os: &str, arch: &str) -> Option<JreAsset> {
    let pkg_idx = json.find("\"package\"")?;
    let pkg = &json[pkg_idx..];
    Some(JreAsset {
        release_name: parse_first_string_field(json, "release_name")?,
        os: os.to_owned(),
        arch: arch.to_owned(),
        url: parse_first_string_field(pkg, "link")?,
        sha256: parse_first_string_field(pkg, "checksum")?,
        size_bytes: parse_first_u64_field(pkg, "size")?,
    })
}

fn parse_first_string_field(json: &str, field: &str) -> Option<String> {
    let key = format!("\"{field}\"");
    let mut idx = json.find(&key)? + key.len();
    let bytes = json.as_bytes();
    while idx < bytes.len() && (bytes[idx].is_ascii_whitespace() || bytes[idx] == b':') {
        idx += 1;
    }
    if bytes.get(idx) != Some(&b'"') {
        return None;
    }
    idx += 1;
    let start = idx;
    while idx < bytes.len() {
        if bytes[idx] == b'\\' {
            idx += 2;
            continue;
        }
        if bytes[idx] == b'"' {
            return Some(json[start..idx].to_owned());
        }
        idx += 1;
    }
    None
}

fn parse_first_u64_field(json: &str, field: &str) -> Option<u64> {
    let key = format!("\"{field}\"");
    let mut idx = json.find(&key)? + key.len();
    let bytes = json.as_bytes();
    while idx < bytes.len() && (bytes[idx].is_ascii_whitespace() || bytes[idx] == b':') {
        idx += 1;
    }
    let start = idx;
    while idx < bytes.len() && bytes[idx].is_ascii_digit() {
        idx += 1;
    }
    if start == idx {
        return None;
    }
    json[start..idx].parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mojang_26_2_entry() {
        let sample = r#"{"versions":[{"id":"26.2","type":"release","url":"https://piston-meta.mojang.com/v1/packages/abc/26.2.json","releaseTime":"2026-06-16T12:03:33+00:00","sha1":"abc123"}]}"#;
        let meta = parse_mojang_version(sample, "26.2").unwrap();
        assert_eq!(meta.id, "26.2");
        assert_eq!(meta.sha1, "abc123");
        assert!(meta.url.ends_with("/26.2.json"));
    }

    #[test]
    fn parses_fabric_loader_version() {
        let sample = r#"[{"loader":{"separator":".","build":1,"maven":"net.fabricmc:fabric-loader:0.20.1","version":"0.20.1","stable":true}}]"#;
        assert_eq!(parse_first_fabric_loader_version(sample).as_deref(), Some("0.20.1"));
    }

    #[test]
    fn parses_adoptium_jre_asset() {
        let sample = r#"[{"release_name":"jdk-25.0.5.1+2","binary":{"package":{"checksum":"deadbeef","link":"https://example.com/jre25.zip","size":58599439}}}]"#;
        let jre = parse_adoptium_jre(sample, "windows", "x64").unwrap();
        assert_eq!(jre.release_name, "jdk-25.0.5.1+2");
        assert_eq!(jre.size_bytes, 58599439);
        assert_eq!(jre.sha256, "deadbeef");
    }
}
