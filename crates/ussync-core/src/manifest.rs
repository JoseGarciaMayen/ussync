use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::layout::LibraryLayout;
use crate::model::{Document, Rule};
use crate::names::sanitize_segment;

pub const MANIFEST_SCHEMA: u32 = 1;

#[derive(Debug, thiserror::Error)]
pub enum ManifestError {
    #[error("no se pudo acceder al manifiesto: {0}")]
    Io(#[from] std::io::Error),
    #[error("manifiesto inválido: {0}")]
    Json(#[from] serde_json::Error),
    #[error("identificador de cuenta inválido")]
    InvalidAccountId,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CourseOverride {
    #[serde(default)]
    pub folder: Option<String>,
    #[serde(default)]
    pub layout: Option<LibraryLayout>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountConfig {
    pub schema: u32,
    pub account_id: String,
    pub display_name: String,
    #[serde(default)]
    pub layout: LibraryLayout,
    #[serde(default)]
    pub course_overrides: BTreeMap<String, CourseOverride>,
    #[serde(default)]
    pub selected_courses: BTreeSet<String>,
    #[serde(default)]
    pub rules: Vec<Rule>,
    pub updated_at: String,
    pub updated_by: String,
}

impl AccountConfig {
    pub fn new(account_id: impl Into<String>, device_id: impl Into<String>) -> Self {
        let now = now();
        Self {
            schema: MANIFEST_SCHEMA,
            account_id: account_id.into(),
            display_name: String::new(),
            layout: LibraryLayout::default(),
            course_overrides: BTreeMap::new(),
            selected_courses: BTreeSet::new(),
            rules: Vec::new(),
            updated_at: now,
            updated_by: device_id.into(),
        }
    }

    pub fn layout_for(&self, course_id: &str) -> LibraryLayout {
        self.course_overrides
            .get(course_id)
            .and_then(|overrides| overrides.layout.clone())
            .unwrap_or_else(|| self.layout.clone())
    }

    pub fn folder_for(&self, course_id: &str) -> Option<&str> {
        self.course_overrides
            .get(course_id)
            .and_then(|overrides| overrides.folder.as_deref())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigShard {
    pub device_id: String,
    pub config: AccountConfig,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectiveConfig {
    pub config: AccountConfig,
    /// Dispositivos que cambiaron la configuración con la misma marca de tiempo.
    pub conflicts: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogSnapshot {
    pub schema: u32,
    pub device_id: String,
    pub generated_at: String,
    pub documents: BTreeMap<String, Document>,
}

impl CatalogSnapshot {
    pub fn new(device_id: impl Into<String>) -> Self {
        Self {
            schema: MANIFEST_SCHEMA,
            device_id: device_id.into(),
            generated_at: now(),
            documents: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresenceEntry {
    pub relative_path: String,
    pub filename: String,
    pub sha256: String,
    pub revision: Option<String>,
    pub bytes: u64,
    pub present: bool,
    pub verified_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum SessionState {
    Connected,
    Expired,
    Unknown,
}

impl Default for SessionState {
    fn default() -> Self {
        Self::Unknown
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DevicePresence {
    pub schema: u32,
    pub device_id: String,
    pub device_name: String,
    pub platform: String,
    pub last_seen: String,
    #[serde(default)]
    pub library_root: Option<String>,
    #[serde(default)]
    pub session: SessionState,
    #[serde(default)]
    pub files: BTreeMap<String, PresenceEntry>,
}

impl DevicePresence {
    pub fn new(
        device_id: impl Into<String>,
        device_name: impl Into<String>,
        platform: impl Into<String>,
    ) -> Self {
        Self {
            schema: MANIFEST_SCHEMA,
            device_id: device_id.into(),
            device_name: device_name.into(),
            platform: platform.into(),
            last_seen: now(),
            library_root: None,
            session: SessionState::Unknown,
            files: BTreeMap::new(),
        }
    }

    pub fn has(&self, document_key: &str, revision: Option<&str>) -> bool {
        self.files.get(document_key).is_some_and(|entry| {
            entry.present
                && match (revision, entry.revision.as_deref()) {
                    (Some(expected), Some(actual)) => expected == actual,
                    (Some(_), None) => false,
                    (None, _) => true,
                }
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claim {
    pub document_key: String,
    pub revision: Option<String>,
    pub device_id: String,
    pub started_at: String,
    pub expires_at: String,
    pub state: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaimShard {
    pub schema: u32,
    pub device_id: String,
    pub updated_at: String,
    #[serde(default)]
    pub claims: BTreeMap<String, Claim>,
}

impl ClaimShard {
    pub fn new(device_id: impl Into<String>) -> Self {
        Self {
            schema: MANIFEST_SCHEMA,
            device_id: device_id.into(),
            updated_at: now(),
            claims: BTreeMap::new(),
        }
    }
}

/// Lee y escribe los shards de una cuenta dentro de la biblioteca.
///
/// Cada dispositivo escribe solo su propio archivo, de modo que Syncthing no
/// tenga dos escritores sobre la misma ruta.
#[derive(Debug, Clone)]
pub struct ManifestStore {
    library_root: PathBuf,
    account_id: String,
}

impl ManifestStore {
    pub fn new(library_root: impl Into<PathBuf>, account_id: impl Into<String>) -> Self {
        Self {
            library_root: library_root.into(),
            account_id: account_id.into(),
        }
    }

    pub fn library_root(&self) -> &Path {
        &self.library_root
    }

    pub fn account_id(&self) -> &str {
        &self.account_id
    }

    pub fn manifest_root(&self) -> PathBuf {
        self.library_root
            .join(".ussync")
            .join("accounts")
            .join(sheet_name(&self.account_id))
    }

    pub fn config_dir(&self) -> PathBuf {
        self.manifest_root().join("config")
    }

    pub fn catalog_dir(&self) -> PathBuf {
        self.manifest_root().join("catalog")
    }

    pub fn devices_dir(&self) -> PathBuf {
        self.manifest_root().join("devices")
    }

    pub fn claims_dir(&self) -> PathBuf {
        self.manifest_root().join("claims")
    }

    pub fn journal_dir(&self) -> PathBuf {
        self.manifest_root().join("journal")
    }

    pub fn ensure(&self) -> Result<(), ManifestError> {
        for directory in [
            self.config_dir(),
            self.catalog_dir(),
            self.devices_dir(),
            self.claims_dir(),
            self.journal_dir(),
        ] {
            fs::create_dir_all(directory)?;
        }
        Ok(())
    }

    pub fn write_config(&self, config: &AccountConfig) -> Result<PathBuf, ManifestError> {
        self.ensure()?;
        let path = self.config_dir().join(format!("{}.json", sheet_name(&config.updated_by)));
        write_json_atomic(&path, config)?;
        Ok(path)
    }

    pub fn read_configs(&self) -> Result<Vec<ConfigShard>, ManifestError> {
        read_json_dir(&self.config_dir())
            .map(|values: Vec<AccountConfig>| {
                values
                    .into_iter()
                    .map(|config| ConfigShard {
                        device_id: config.updated_by.clone(),
                        config,
                    })
                    .collect()
            })
    }

    pub fn effective_config(&self) -> Result<EffectiveConfig, ManifestError> {
        let mut shards = self.read_configs()?;
        if shards.is_empty() {
            return Ok(EffectiveConfig {
                config: AccountConfig::new(self.account_id.clone(), "default"),
                conflicts: Vec::new(),
            });
        }
        shards.sort_by(|left, right| {
            right
                .config
                .updated_at
                .cmp(&left.config.updated_at)
                .then_with(|| right.config.updated_by.cmp(&left.config.updated_by))
        });
        let newest = shards[0].clone();
        let conflicts = shards
            .iter()
            .skip(1)
            .filter(|shard| shard.config.updated_at == newest.config.updated_at)
            .filter(|shard| shard.config != newest.config)
            .map(|shard| shard.device_id.clone())
            .collect();
        Ok(EffectiveConfig {
            config: newest.config,
            conflicts,
        })
    }

    pub fn write_catalog(&self, snapshot: &CatalogSnapshot) -> Result<PathBuf, ManifestError> {
        self.ensure()?;
        let path = self
            .catalog_dir()
            .join(format!("{}.json", sheet_name(&snapshot.device_id)));
        write_json_atomic(&path, snapshot)?;
        Ok(path)
    }

    /// Fusiona el catálogo de todos los dispositivos. Para cada documento gana
    /// la observación más reciente.
    pub fn merged_catalog(&self) -> Result<CatalogSnapshot, ManifestError> {
        let snapshots: Vec<CatalogSnapshot> = read_json_dir(&self.catalog_dir())?;
        let mut merged = CatalogSnapshot::new("merged");
        let mut seen_at = BTreeMap::<String, String>::new();
        for snapshot in snapshots {
            for (key, document) in snapshot.documents {
                let newer = seen_at
                    .get(&key)
                    .is_none_or(|current| document.last_seen >= *current);
                if newer {
                    seen_at.insert(key.clone(), document.last_seen.clone());
                    merged.documents.insert(key, document);
                }
            }
        }
        Ok(merged)
    }

    pub fn write_presence(&self, presence: &DevicePresence) -> Result<PathBuf, ManifestError> {
        self.ensure()?;
        let path = self
            .devices_dir()
            .join(format!("{}.json", sheet_name(&presence.device_id)));
        write_json_atomic(&path, presence)?;
        Ok(path)
    }

    pub fn read_presence(&self) -> Result<BTreeMap<String, DevicePresence>, ManifestError> {
        let values: Vec<DevicePresence> = read_json_dir(&self.devices_dir())?;
        Ok(values
            .into_iter()
            .map(|presence| (presence.device_id.clone(), presence))
            .collect())
    }

    pub fn write_claims(&self, shard: &ClaimShard) -> Result<PathBuf, ManifestError> {
        self.ensure()?;
        let path = self
            .claims_dir()
            .join(format!("{}.json", sheet_name(&shard.device_id)));
        write_json_atomic(&path, shard)?;
        Ok(path)
    }

    pub fn active_claims(&self) -> Result<Vec<Claim>, ManifestError> {
        let shards: Vec<ClaimShard> = read_json_dir(&self.claims_dir())?;
        let now = Utc::now().to_rfc3339();
        let mut claims = Vec::new();
        for shard in shards {
            for claim in shard.claims.into_values() {
                if claim.state == "ACTIVE" && claim.expires_at >= now {
                    claims.push(claim);
                }
            }
        }
        claims.sort_by(|left, right| left.started_at.cmp(&right.started_at));
        Ok(claims)
    }
}

/// Identificador estable y no reversible para una cuenta de EV.
pub fn account_id_for_remote(source: &str, remote_user_id: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(source.as_bytes());
    hasher.update(b":");
    hasher.update(remote_user_id.as_bytes());
    let digest = hex::encode(hasher.finalize());
    digest[..16].to_string()
}

pub fn now() -> String {
    Utc::now().to_rfc3339()
}

fn sheet_name(value: &str) -> String {
    let sanitized = sanitize_segment(value);
    if sanitized.is_empty() {
        "default".to_string()
    } else {
        sanitized
    }
}

fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<(), ManifestError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension(format!("json.tmp.{}", std::process::id()));
    {
        let mut file = fs::File::create(&temporary)?;
        let bytes = serde_json::to_vec_pretty(value)?;
        file.write_all(&bytes)?;
        file.write_all(b"\n")?;
        file.sync_all()?;
    }
    if let Err(error) = fs::rename(&temporary, path) {
        // En Windows un rename no reemplaza un archivo existente.
        if path.exists() {
            fs::remove_file(path)?;
            fs::rename(&temporary, path)?;
        } else {
            let _ = fs::remove_file(&temporary);
            return Err(error.into());
        }
    }
    Ok(())
}

fn read_json_dir<T: for<'de> Deserialize<'de>>(directory: &Path) -> Result<Vec<T>, ManifestError> {
    let mut values = Vec::new();
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(values),
        Err(error) => return Err(error.into()),
    };
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if name.starts_with('.') || name.contains(".tmp.") || !name.ends_with(".json") {
            continue;
        }
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(_) => continue,
        };
        if let Ok(value) = serde_json::from_slice::<T>(&bytes) {
            values.push(value);
        }
    }
    Ok(values)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Source;

    fn document(key: &str, last_seen: &str) -> Document {
        Document {
            key: key.to_string(),
            source: Source::Ev,
            course_id: "course".to_string(),
            course_name: "202627-Inferencia".to_string(),
            course_folder: Some("Inferencia".to_string()),
            path: vec!["Tema 1".to_string()],
            filename: "Tema1.pdf".to_string(),
            revision: Some("r1".to_string()),
            size: Some(10),
            available_from: None,
            remote_available: true,
            last_seen: last_seen.to_string(),
        }
    }

    #[test]
    fn account_ids_are_stable_and_short() {
        let first = account_id_for_remote("EV", "user-1");
        let second = account_id_for_remote("EV", "user-1");
        assert_eq!(first, second);
        assert_eq!(first.len(), 16);
        assert_ne!(first, account_id_for_remote("EV", "user-2"));
    }

    #[test]
    fn config_roundtrip_and_latest_wins() {
        let directory = tempfile::tempdir().unwrap();
        let store = ManifestStore::new(directory.path(), "account");
        let mut first = AccountConfig::new("account", "pc");
        first.display_name = "PC".to_string();
        first.updated_at = "2026-01-01T00:00:00Z".to_string();
        store.write_config(&first).unwrap();

        let mut second = AccountConfig::new("account", "phone");
        second.layout = LibraryLayout::new("{asignatura}");
        second.updated_at = "2026-01-02T00:00:00Z".to_string();
        store.write_config(&second).unwrap();

        let effective = store.effective_config().unwrap();
        assert_eq!(effective.config.layout.template, "{asignatura}");
        assert!(effective.conflicts.is_empty());
    }

    #[test]
    fn catalog_merge_keeps_newest_revision() {
        let directory = tempfile::tempdir().unwrap();
        let store = ManifestStore::new(directory.path(), "account");
        let mut pc = CatalogSnapshot::new("pc");
        pc.documents
            .insert("a".to_string(), document("a", "2026-01-01T00:00:00Z"));
        store.write_catalog(&pc).unwrap();

        let mut phone = CatalogSnapshot::new("phone");
        let mut newer = document("a", "2026-01-02T00:00:00Z");
        newer.revision = Some("r2".to_string());
        phone.documents.insert("a".to_string(), newer);
        store.write_catalog(&phone).unwrap();

        let merged = store.merged_catalog().unwrap();
        assert_eq!(merged.documents["a"].revision.as_deref(), Some("r2"));
    }

    #[test]
    fn presence_reports_matching_revision() {
        let mut presence = DevicePresence::new("pc", "PC", "linux");
        presence.files.insert(
            "a".to_string(),
            PresenceEntry {
                relative_path: "TAI/a.pdf".to_string(),
                filename: "a.pdf".to_string(),
                sha256: "hash".to_string(),
                revision: Some("r1".to_string()),
                bytes: 10,
                present: true,
                verified_at: now(),
            },
        );
        assert!(presence.has("a", Some("r1")));
        assert!(!presence.has("a", Some("r2")));
        assert!(!presence.has("b", Some("r1")));
    }
}
