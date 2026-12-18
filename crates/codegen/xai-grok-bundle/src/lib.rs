//! On-disk cache for the subagent bundle xAI publishes: personas, roles, agents, skills, and workflows written under `<grok home>/bundled`.
//!
//! `manifest.json` records a checksum for every file this crate writes, so a file the user edited by hand is never overwritten and never pruned.
//! Archive extraction is bounded (entry count, per-entry size, total decompressed size).
//! Every path is sanitized before it is joined onto the cache root.

#![allow(dead_code, unused_imports)]
#![deny(clippy::indexing_slicing)]

use anyhow::{Context, Result, bail};
use prod_mc_cli_chat_proxy_types::SubagentBundle;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

const BUNDLED_DIR_NAME: &str = "bundled";
const MANIFEST_FILE_NAME: &str = "manifest.json";

const ARCHIVE_MAX_DECOMPRESSED_SIZE: usize = 50 * 1024 * 1024;
const ARCHIVE_MAX_ENTRIES: usize = 1000;
const ARCHIVE_MAX_ENTRY_SIZE: u64 = 1024 * 1024;

#[derive(Deserialize)]
struct ArchiveBundleMetadata {
    version: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundleManifest {
    pub version: String,
    pub checksums: HashMap<String, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BundleFileKind {
    Persona,
    Role,
    Agent,
    Skill,
    Workflow,
}

impl BundleFileKind {
    fn dir_name(self) -> &'static str {
        match self {
            Self::Persona => "personas",
            Self::Role => "roles",
            Self::Agent => "agents",
            Self::Skill => "skills",
            Self::Workflow => "workflows",
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Self::Agent | Self::Skill => "md",
            Self::Persona | Self::Role => "toml",
            Self::Workflow => "rhai",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Persona => "persona",
            Self::Role => "role",
            Self::Agent => "agent",
            Self::Skill => "skill",
            Self::Workflow => "workflow",
        }
    }

    fn from_dir_name(dir_name: &str) -> Option<Self> {
        match dir_name {
            "personas" => Some(Self::Persona),
            "roles" => Some(Self::Role),
            "agents" => Some(Self::Agent),
            "skills" => Some(Self::Skill),
            "workflows" => Some(Self::Workflow),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BundleFileState {
    Absent,
    MatchesManaged,
    ModifiedOrUnmanaged,
}

#[derive(Debug)]
struct BundleFile<'a> {
    relative_path: String,
    checksum: String,
    content: &'a str,
}

pub fn bundled_root() -> PathBuf {
    xai_grok_config::grok_home().join(BUNDLED_DIR_NAME)
}

pub fn read_cached_manifest(root: &Path) -> Result<Option<BundleManifest>> {
    let manifest_path = manifest_path(root);
    let bytes = match std::fs::read(&manifest_path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(error)
                .with_context(|| format!("failed to read {}", manifest_path.display()));
        }
    };

    serde_json::from_slice(&bytes)
        .with_context(|| format!("failed to parse {}", manifest_path.display()))
        .map(Some)
}

pub fn write_bundle_to_cache(root: &Path, bundle: &SubagentBundle) -> Result<BundleManifest> {
    let old_manifest = read_cached_manifest(root)?.map(sanitize_manifest);
    ensure_bundle_dirs(root)?;

    let bundle_files = bundle_files(bundle)?;
    let mut next_checksums = HashMap::new();

    for bundle_file in &bundle_files {
        let previous_checksum = old_manifest
            .as_ref()
            .and_then(|manifest| manifest.checksums.get(&bundle_file.relative_path));
        let absolute_path = root.join(&bundle_file.relative_path);

        match bundle_file_state(&absolute_path, previous_checksum.map(String::as_str))? {
            BundleFileState::Absent | BundleFileState::MatchesManaged => {
                write_bundle_file(&absolute_path, bundle_file.content.as_bytes())?;
                next_checksums.insert(
                    bundle_file.relative_path.clone(),
                    bundle_file.checksum.clone(),
                );
            }
            BundleFileState::ModifiedOrUnmanaged => {
                if let Some(previous_checksum) = previous_checksum {
                    next_checksums
                        .insert(bundle_file.relative_path.clone(), previous_checksum.clone());
                }
            }
        }
    }

    // The JSON payload has no workflows field
    // Keep the managed workflows from the last archive extraction, so falling back to JSON does not delete them
    if let Some(old_manifest) = old_manifest.as_ref() {
        for (path, checksum) in &old_manifest.checksums {
            if path.starts_with("workflows/") {
                next_checksums
                    .entry(path.clone())
                    .or_insert_with(|| checksum.clone());
            }
        }
    }

    if let Some(old_manifest) = old_manifest.as_ref() {
        prune_removed_files(root, old_manifest, &mut next_checksums)?;
    }

    let next_manifest = BundleManifest {
        version: bundle.version.clone(),
        checksums: next_checksums,
    };
    let manifest_json =
        serde_json::to_vec_pretty(&next_manifest).context("failed to serialize bundle manifest")?;
    std::fs::write(manifest_path(root), manifest_json)
        .with_context(|| format!("failed to write {}", manifest_path(root).display()))?;

    Ok(next_manifest)
}

pub fn extract_bundle_archive(_root: &Path, _archive_bytes: &[u8]) -> Result<BundleManifest> {
    bail!("Remote bundle archive extraction is disabled in this lightweight local build")
}

fn checksum_bytes(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

pub fn checksum_file(path: &Path) -> Result<String> {
    let bytes = std::fs::read(path)
        .with_context(|| format!("failed to read {} for checksum", path.display()))?;
    Ok(checksum_bytes(&bytes))
}

/// True when `relative_path` is in the bundle manifest and the file on disk still matches that checksum, untouched since the cache wrote it.
pub fn is_managed_bundle_file(root: &Path, relative_path: &str) -> bool {
    let relative_path = relative_path.replace('\\', "/");
    let Ok(Some(manifest)) = read_cached_manifest(root) else {
        return false;
    };
    let Some(expected) = manifest.checksums.get(&relative_path) else {
        return false;
    };
    matches!(
        bundle_file_state(&root.join(&relative_path), Some(expected.as_str())),
        Ok(BundleFileState::MatchesManaged)
    )
}

fn prune_removed_files(
    root: &Path,
    old_manifest: &BundleManifest,
    retained_checksums: &mut HashMap<String, String>,
) -> Result<()> {
    for (relative_path, previous_checksum) in sanitize_manifest(old_manifest.clone()).checksums {
        if retained_checksums.contains_key(&relative_path) {
            continue;
        }

        let absolute_path = root.join(&relative_path);
        match bundle_file_state(&absolute_path, Some(previous_checksum.as_str()))? {
            BundleFileState::Absent => {}
            BundleFileState::MatchesManaged => {
                std::fs::remove_file(&absolute_path)
                    .with_context(|| format!("failed to remove {}", absolute_path.display()))?;
            }
            BundleFileState::ModifiedOrUnmanaged => {
                retained_checksums.insert(relative_path, previous_checksum);
            }
        }
    }

    Ok(())
}

fn ensure_bundle_dirs(root: &Path) -> Result<()> {
    std::fs::create_dir_all(root)
        .with_context(|| format!("failed to create {}", root.display()))?;

    for dir_name in ["personas", "roles", "agents", "skills", "workflows"] {
        let dir = root.join(dir_name);
        std::fs::create_dir_all(&dir)
            .with_context(|| format!("failed to create {}", dir.display()))?;
    }

    Ok(())
}

fn manifest_path(root: &Path) -> PathBuf {
    root.join(MANIFEST_FILE_NAME)
}

fn checksum_file_if_exists(path: &Path) -> Result<Option<String>> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(checksum_bytes(&bytes))),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => {
            Err(error).with_context(|| format!("failed to read {} for checksum", path.display()))
        }
    }
}

fn write_bundle_file(absolute_path: &Path, content: &[u8]) -> Result<()> {
    if let Some(parent) = absolute_path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("failed to create {}", parent.display()))?;
    }
    std::fs::write(absolute_path, content)
        .with_context(|| format!("failed to write {}", absolute_path.display()))?;
    Ok(())
}

fn bundle_file_state(path: &Path, old_checksum: Option<&str>) -> Result<BundleFileState> {
    let current_checksum = match checksum_file_if_exists(path)? {
        Some(checksum) => checksum,
        None => return Ok(BundleFileState::Absent),
    };

    Ok(match old_checksum {
        Some(old_checksum) if current_checksum == old_checksum => BundleFileState::MatchesManaged,
        Some(_) | None => BundleFileState::ModifiedOrUnmanaged,
    })
}

fn sanitize_manifest(manifest: BundleManifest) -> BundleManifest {
    let checksums = manifest
        .checksums
        .into_iter()
        .filter_map(|(relative_path, checksum)| {
            sanitize_relative_path(&relative_path).map(|relative_path| (relative_path, checksum))
        })
        .collect();

    BundleManifest {
        version: manifest.version,
        checksums,
    }
}

fn sanitize_relative_path(relative_path: &str) -> Option<String> {
    if relative_path.is_empty() || relative_path.starts_with('/') || relative_path.contains('\\') {
        return None;
    }

    let mut parts = relative_path.split('/');
    let dir_name = parts.next()?;
    let second = parts.next()?;

    match parts.next() {
        None => {
            if second.is_empty() {
                return None;
            }
            let kind = BundleFileKind::from_dir_name(dir_name)?;
            if kind == BundleFileKind::Skill {
                return None;
            }
            let file_stem = second.strip_suffix(&format!(".{}", kind.extension()))?;
            validate_bundle_name(kind, file_stem).ok()?;
            Some(relative_path_for(kind, file_stem))
        }
        Some(third) => {
            if dir_name != "skills" {
                return None;
            }
            validate_bundle_name(BundleFileKind::Skill, second).ok()?;
            // Reject components that would let extraction escape the per-skill directory.
            for component in std::iter::once(third).chain(parts) {
                if component.is_empty()
                    || component == "."
                    || component == ".."
                    || component.chars().any(char::is_control)
                {
                    return None;
                }
            }
            Some(relative_path.to_string())
        }
    }
}

fn map_archive_path_to_cache_path(archive_path: &str) -> Option<String> {
    if let Some(rest) = archive_path.strip_prefix("subagents/") {
        return sanitize_relative_path(rest);
    }
    if archive_path.starts_with("skills/") {
        return sanitize_relative_path(archive_path);
    }
    if archive_path.starts_with("workflows/") {
        return sanitize_relative_path(archive_path);
    }
    None
}

pub fn count_entries_by_prefix(manifest: &BundleManifest, prefix: &str) -> usize {
    manifest
        .checksums
        .keys()
        .filter(|k| k.starts_with(prefix))
        .count()
}

fn bundle_files(bundle: &SubagentBundle) -> Result<Vec<BundleFile<'_>>> {
    let mut files = Vec::new();
    extend_bundle_files(&mut files, BundleFileKind::Persona, &bundle.personas)?;
    extend_bundle_files(&mut files, BundleFileKind::Role, &bundle.roles)?;
    extend_bundle_files(&mut files, BundleFileKind::Agent, &bundle.agents)?;
    extend_bundle_files(&mut files, BundleFileKind::Skill, &bundle.skills)?;
    Ok(files)
}

fn extend_bundle_files<'a>(
    files: &mut Vec<BundleFile<'a>>,
    kind: BundleFileKind,
    entries: &'a HashMap<String, String>,
) -> Result<()> {
    for (name, content) in entries {
        validate_bundle_name(kind, name)?;
        files.push(BundleFile {
            relative_path: relative_path_for(kind, name),
            checksum: checksum_bytes(content.as_bytes()),
            content,
        });
    }
    Ok(())
}

fn relative_path_for(kind: BundleFileKind, name: &str) -> String {
    match kind {
        BundleFileKind::Skill => format!("{}/{name}/SKILL.md", kind.dir_name()),
        _ => format!("{}/{name}.{}", kind.dir_name(), kind.extension()),
    }
}

fn validate_bundle_name(kind: BundleFileKind, name: &str) -> Result<()> {
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.contains('/')
        || name.contains('\\')
        || name.chars().any(char::is_control)
    {
        bail!("invalid bundled {} name: {name:?}", kind.label());
    }

    Ok(())
}

#[cfg(any(test, feature = "test-support"))]
pub mod test_helpers {
    pub fn make_test_archive(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        let mut builder = tar::Builder::new(encoder);
        for &(path, content) in entries {
            let mut header = tar::Header::new_gnu();
            header.set_size(content.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            builder.append_data(&mut header, path, content).unwrap();
        }
        let encoder = builder.into_inner().unwrap();
        encoder.finish().unwrap()
    }

    pub fn bundle_json(version: &str) -> String {
        format!(r#"{{"version":"{version}"}}"#)
    }
}

