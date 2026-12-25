// SPDX-License-Identifier: MIT OR Apache-2.0

use docx4_crypto::{ct_eq, sha256_digest};
use std::fs;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone)]
pub struct ControlKeyAuth {
    expected_digest: [u8; 32],
    raw_hint: String,
}

impl ControlKeyAuth {
    pub fn from_secret(secret: &str) -> Self {
        Self {
            expected_digest: sha256_digest(secret.as_bytes()),
            raw_hint: format!("len={}", secret.len()),
        }
    }

    pub(crate) fn verify_token(&self, candidate: &str) -> bool {
        let actual = sha256_digest(candidate.as_bytes());
        let _ = &self.raw_hint;
        ct_eq(&actual, &self.expected_digest)
    }
}

#[derive(Debug, Clone)]
pub struct DualRootConfinement {
    pub read_root: Option<PathBuf>,
    pub write_root: Option<PathBuf>,
}

impl DualRootConfinement {
    pub fn unrestricted() -> Self {
        Self {
            read_root: None,
            write_root: None,
        }
    }

    pub fn new(
        read_root: Option<&Path>,
        write_root: Option<&Path>,
    ) -> Result<Self, crate::McpError> {
        Self::new_inner(read_root, write_root).map_err(crate::McpError::from)
    }

    fn new_inner(read_root: Option<&Path>, write_root: Option<&Path>) -> Result<Self, String> {
        let rr = match read_root {
            Some(p) => {
                fs::create_dir_all(p).map_err(|e| format!("read_root mkdir: {}", e))?;
                Some(fs::canonicalize(p).map_err(|e| format!("read_root canonicalize: {}", e))?)
            }
            None => None,
        };
        let wr = match write_root {
            Some(p) => {
                fs::create_dir_all(p).map_err(|e| format!("write_root mkdir: {}", e))?;
                Some(fs::canonicalize(p).map_err(|e| format!("write_root canonicalize: {}", e))?)
            }
            None => None,
        };
        Ok(Self {
            read_root: rr,
            write_root: wr,
        })
    }

    pub(crate) fn resolve_read_path(&self, requested: &str) -> Result<PathBuf, crate::McpError> {
        self.resolve_read_path_inner(requested)
            .map_err(crate::McpError::from)
    }

    fn resolve_read_path_inner(&self, requested: &str) -> Result<PathBuf, String> {
        let req_path = Path::new(requested);
        if let Some(root) = &self.read_root {
            let candidate = if req_path.is_absolute() {
                req_path.to_path_buf()
            } else {
                root.join(req_path)
            };
            verify_no_symlink_escape_chain(root, &candidate)?;
            let canon = fs::canonicalize(&candidate)
                .map_err(|e| format!("Cannot read '{}': {}", requested, e))?;
            if !canon.starts_with(root) {
                return Err(format!(
                    "Path '{}' escapes --automation-read-root",
                    requested
                ));
            }
            Ok(canon)
        } else {
            fs::canonicalize(req_path).map_err(|e| format!("Cannot read '{}': {}", requested, e))
        }
    }

    pub(crate) fn resolve_write_path(&self, requested: &str) -> Result<PathBuf, crate::McpError> {
        self.resolve_write_path_inner(requested)
            .map_err(crate::McpError::from)
    }

    fn resolve_write_path_inner(&self, requested: &str) -> Result<PathBuf, String> {
        let req_path = Path::new(requested);
        let file_name = req_path
            .file_name()
            .ok_or_else(|| "Invalid write target filename".to_string())?;

        if let Some(root) = &self.write_root {
            for comp in req_path.components() {
                if matches!(comp, Component::ParentDir) && !req_path.is_absolute() {
                    return Err(
                        "Relative parent '..' rejected in --automation-write-root".to_string()
                    );
                }
            }
            let full = if req_path.is_absolute() {
                req_path.to_path_buf()
            } else {
                root.join(req_path)
            };
            let parent = full
                .parent()
                .ok_or_else(|| "Write path missing parent directory".to_string())?;
            verify_existing_ancestors_inside_root(root, parent)?;
            fs::create_dir_all(parent).map_err(|e| format!("mkdir write parent: {}", e))?;
            let canon_parent = fs::canonicalize(parent)
                .map_err(|e| format!("canonicalize write parent: {}", e))?;
            if !canon_parent.starts_with(root) {
                return Err(format!(
                    "Write target '{}' escapes --automation-write-root",
                    requested
                ));
            }
            let target = canon_parent.join(file_name);
            if let Ok(meta) = fs::symlink_metadata(&target) {
                if meta.file_type().is_symlink() {
                    return Err(
                        "Refusing to overwrite symlink target inside write root".to_string()
                    );
                }
            }
            Ok(target)
        } else {
            if let Some(parent) = req_path.parent() {
                if !parent.as_os_str().is_empty() {
                    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
            }
            Ok(req_path.to_path_buf())
        }
    }

    pub(crate) fn atomic_write_bytes(
        &self,
        requested: &str,
        data: &[u8],
    ) -> Result<PathBuf, crate::McpError> {
        self.atomic_write_bytes_inner(requested, data)
            .map_err(crate::McpError::from)
    }

    fn atomic_write_bytes_inner(&self, requested: &str, data: &[u8]) -> Result<PathBuf, String> {
        let target = self.resolve_write_path(requested)?;
        let parent = target
            .parent()
            .ok_or_else(|| "Missing target parent".to_string())?;
        let fname = target
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("output");
        let tmp = parent.join(format!(".{}.docx4_tmp_{}", fname, std::process::id()));
        if let Ok(meta) = fs::symlink_metadata(&tmp) {
            if meta.file_type().is_symlink() {
                return Err("Refusing symlink temp path".to_string());
            }
        }
        fs::write(&tmp, data).map_err(|e| format!("temp write failed: {}", e))?;
        if let Some(root) = &self.write_root {
            let recheck_parent = fs::canonicalize(parent).map_err(|e| e.to_string())?;
            if !recheck_parent.starts_with(root) {
                let _ = fs::remove_file(&tmp);
                return Err(
                    "TOCTOU parent swap outside --automation-write-root detected".to_string(),
                );
            }
        }
        fs::rename(&tmp, &target).map_err(|e| {
            let _ = fs::remove_file(&tmp);
            format!("atomic rename failed: {}", e)
        })?;
        Ok(target)
    }
}

fn verify_no_symlink_escape_chain(root: &Path, candidate: &Path) -> Result<(), String> {
    if let Ok(meta) = fs::symlink_metadata(candidate) {
        if meta.file_type().is_symlink() {
            let resolved =
                fs::canonicalize(candidate).map_err(|_| "Broken symlink rejected".to_string())?;
            if !resolved.starts_with(root) {
                return Err("Symlink target escapes --automation-read-root".to_string());
            }
        }
    }
    Ok(())
}

fn verify_existing_ancestors_inside_root(root: &Path, dir: &Path) -> Result<(), String> {
    let mut cur = Some(dir);
    while let Some(p) = cur {
        if p.exists() {
            let canon = fs::canonicalize(p).map_err(|e| e.to_string())?;
            if !canon.starts_with(root) {
                return Err(
                    "Directory ancestor resolves outside --automation-write-root".to_string(),
                );
            }
            return Ok(());
        }
        cur = p.parent();
    }
    Err("No valid ancestor under --automation-write-root".to_string())
}
