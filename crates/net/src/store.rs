//! Content-addressed shared store using hardlinks (NTFS on Windows, POSIX on Linux).
//!
//! Stores shared binaries (MC JARs, Fabric server JARs, JRE archives, mods) once
//! and hardlinks them into each instance directory, falling back to copy on
//! cross-device link errors.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Content-addressed blob cache keyed by an arbitrary verified identifier (e.g., SHA-1/SHA-256 hex).
#[derive(Debug, Clone)]
pub struct ContentStore {
    root: PathBuf,
}

impl ContentStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Resolve the storage path for `key` (sharded by its first 2 lowercase hex chars).
    pub fn object_path(&self, key: &str) -> PathBuf {
        let normalized = sanitize_key(key);
        let shard = if normalized.len() >= 2 {
            &normalized[..2]
        } else {
            "__"
        };
        self.root.join("objects").join(shard).join(normalized)
    }

    /// True if an object with `key` is already cached.
    pub fn contains(&self, key: &str) -> bool {
        self.object_path(key).is_file()
    }

    /// Insert bytes into the store if absent and return the cached path.
    pub fn put_bytes(&self, key: &str, data: &[u8]) -> io::Result<PathBuf> {
        let path = self.object_path(key);
        if path.is_file() {
            return Ok(path);
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("tmp");
        fs::write(&tmp, data)?;
        fs::rename(&tmp, &path)?;
        Ok(path)
    }

    /// Move an already-downloaded temporary file into the store if absent.
    pub fn commit_file(&self, key: &str, src: &Path) -> io::Result<PathBuf> {
        let dest = self.object_path(key);
        if dest.is_file() {
            let _ = fs::remove_file(src);
            return Ok(dest);
        }
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        match fs::rename(src, &dest) {
            Ok(()) => Ok(dest),
            Err(_) => {
                fs::copy(src, &dest)?;
                let _ = fs::remove_file(src);
                Ok(dest)
            }
        }
    }

    /// Hardlink a cached object into `dest` (creating parent dirs; falls back to copy).
    /// Returns `Ok(true)` if linked, `Ok(false)` if copied due to filesystem limit.
    pub fn link_into(&self, key: &str, dest: &Path) -> io::Result<bool> {
        let src = self.object_path(key);
        if !src.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("object not found in store: {key}"),
            ));
        }
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        if dest.exists() {
            fs::remove_file(dest)?;
        }
        match fs::hard_link(&src, dest) {
            Ok(()) => Ok(true),
            Err(_) => {
                fs::copy(&src, dest)?;
                Ok(false)
            }
        }
    }
}

fn sanitize_key(key: &str) -> String {
    key.chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_' || *c == '.')
        .collect::<String>()
        .to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("lowram_store_test_{label}_{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn puts_and_hardlinks_object() {
        let root = temp_dir("link");
        let store = ContentStore::new(root.join("cache"));
        let key = "abc123def456";
        assert!(!store.contains(key));

        let cached = store.put_bytes(key, b"fabric-server-bytes").unwrap();
        assert!(cached.is_file());
        assert!(store.contains(key));

        let dest = root.join("instances/demo/server.jar");
        let linked = store.link_into(key, &dest).unwrap();
        assert!(linked);
        assert_eq!(fs::read(&dest).unwrap(), b"fabric-server-bytes");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn link_missing_returns_not_found() {
        let root = temp_dir("missing");
        let store = ContentStore::new(root.join("cache"));
        let err = store.link_into("doesnotexist", &root.join("out.jar")).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
        let _ = fs::remove_dir_all(&root);
    }
}
