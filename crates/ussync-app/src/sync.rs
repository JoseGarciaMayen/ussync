//! Orquestación: reconciliar la biblioteca, planificar descargas y publicarlas.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::{Duration, Utc};
use serde::Serialize;

use ussync_core::hash::sha256_file;
use ussync_core::index::LibraryIndex;
use ussync_core::layout::LibraryLayout;
use ussync_core::manifest::{ManifestStore, MANIFEST_SCHEMA};
use ussync_core::model::{ChangeKind, Course, Document, DownloadAction, DownloadRecord, Rule, Source};
use ussync_core::publish::{Publication, Publisher};
use ussync_core::reconcile::{grace_elapsed, MatchKind, Reconciler};
use ussync_core::rules::{evaluate, RuleContext};

use ussync_net::ev::{self, EvClient, EvUser};

use crate::store::{now, Store, StoreError};

#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    #[error("base de datos: {0}")]
    Store(#[from] StoreError),
    #[error("manifiesto: {0}")]
    Manifest(#[from] ussync_core::manifest::ManifestError),
    #[error("red: {0}")]
    Net(#[from] ev::EvError),
    #[error("publicación: {0}")]
    Publish(#[from] ussync_core::publish::PublishError),
    #[error("E/S: {0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Message(String),
}

pub type Result<T> = std::result::Result<T, SyncError>;

/// Motivo por el que un documento aparece en el plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PlanAction {
    New,
    Update,
    Present,
    Unavailable,
    Missing,
    Ignored,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanItem {
    pub key: String,
    pub course_id: String,
    pub course_name: String,
    pub filename: String,
    pub relative_path: String,
    pub ev_path: String,
    pub source: Source,
    pub revision: Option<String>,
    pub size: Option<u64>,
    pub action: PlanAction,
    pub present: bool,
    /// El PC ya tiene una versión; el móvil u otro dispositivo también la tiene.
    pub available_from: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ReconcileSummary {
    pub relinked: usize,
    pub missing: usize,
    pub cleared: usize,
    pub present: usize,
}

pub struct SyncEngine {
    pub store: Arc<Store>,
    pub account_id: String,
    pub device_id: String,
    pub library_root: PathBuf,
}

impl SyncEngine {
    pub fn new(
        store: Arc<Store>,
        account_id: impl Into<String>,
        device_id: impl Into<String>,
        library_root: impl Into<PathBuf>,
    ) -> Self {
        Self {
            store,
            account_id: account_id.into(),
            device_id: device_id.into(),
            library_root: library_root.into(),
        }
    }

    pub fn manifest(&self) -> ManifestStore {
        ManifestStore::new(self.library_root.clone(), self.account_id.clone())
    }

    /// Estructura efectiva compartida por la cuenta.
    pub fn layout(&self) -> LibraryLayout {
        self.manifest()
            .effective_config()
            .map(|effective| effective.config.layout)
            .unwrap_or_default()
    }

    pub fn layout_for(&self, course_id: &str) -> LibraryLayout {
        self.manifest()
            .effective_config()
            .map(|effective| effective.config.layout_for(course_id))
            .unwrap_or_default()
    }

    /// Guarda la estructura en el shard de este dispositivo.
    pub fn save_layout(&self, layout: &LibraryLayout) -> Result<()> {
        let mut effective = self.manifest().effective_config()?;
        effective.config.layout = layout.clone();
        effective.config.updated_at = now();
        effective.config.updated_by = self.device_id.clone();
        effective.config.schema = MANIFEST_SCHEMA;
        self.manifest().write_config(&effective.config)?;
        Ok(())
    }

    pub fn save_course_folder(&self, course_id: &str, folder: Option<String>) -> Result<()> {
        let mut effective = self.manifest().effective_config()?;
        let entry = effective
            .config
            .course_overrides
            .entry(course_id.to_string())
            .or_default();
        entry.folder = folder;
        effective.config.updated_at = now();
        effective.config.updated_by = self.device_id.clone();
        self.manifest().write_config(&effective.config)?;
        Ok(())
    }

    pub fn rules(&self) -> Vec<Rule> {
        self.manifest()
            .effective_config()
            .map(|effective| effective.config.rules)
            .unwrap_or_default()
    }

    pub fn set_ignore(
        &self,
        course_id: &str,
        path_prefix: Option<&str>,
        filename: Option<&str>,
        ignored: bool,
    ) -> Result<()> {
        let mut effective = self.manifest().effective_config()?;
        let norm_prefix = path_prefix
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        let norm_name = filename
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        let eq_opt = |left: Option<&str>, right: Option<&str>| -> bool {
            match (left, right) {
                (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
                (None, None) => true,
                _ => false,
            }
        };
        effective.config.rules.retain(|rule| {
            let same_course = rule
                .course_id
                .as_deref()
                .is_some_and(|id| id.eq_ignore_ascii_case(course_id));
            if !same_course {
                return true;
            }
            let same_exact = eq_opt(rule.path_prefix.as_deref(), norm_prefix.as_deref())
                && eq_opt(rule.name_contains.as_deref(), norm_name.as_deref());
            let same_file_ignore = !ignored
                && rule.action == DownloadAction::Ignore
                && norm_name.is_some()
                && eq_opt(rule.name_contains.as_deref(), norm_name.as_deref());
            !(same_exact || same_file_ignore)
        });
        if ignored {
            effective.config.rules.push(Rule {
                id: format!("ignore:{}:{}", course_id, now()),
                priority: if norm_name.is_some() { 100 } else { 50 },
                source: Some(Source::Ev),
                course_id: Some(course_id.to_string()),
                path_prefix: norm_prefix,
                extension: None,
                name_contains: norm_name,
                min_size: None,
                max_size: None,
                change_kind: None,
                action: DownloadAction::Ignore,
                enabled: true,
                created_at: now(),
            });
        } else if let Some(ref name) = norm_name {
            let still_covered_by_folder = effective.config.rules.iter().any(|rule| {
                rule.enabled
                    && rule.action == DownloadAction::Ignore
                    && rule
                        .course_id
                        .as_deref()
                        .is_some_and(|id| id.eq_ignore_ascii_case(course_id))
                    && rule.name_contains.is_none()
            });
            if still_covered_by_folder {
                effective.config.rules.push(Rule {
                    id: format!("allow:{}:{}", course_id, now()),
                    priority: 200,
                    source: Some(Source::Ev),
                    course_id: Some(course_id.to_string()),
                    path_prefix: norm_prefix,
                    extension: None,
                    name_contains: Some(name.clone()),
                    min_size: None,
                    max_size: None,
                    change_kind: None,
                    action: DownloadAction::AutoDownload,
                    enabled: true,
                    created_at: now(),
                });
            }
        }
        effective.config.updated_at = now();
        effective.config.updated_by = self.device_id.clone();
        effective.config.schema = MANIFEST_SCHEMA;
        self.manifest().write_config(&effective.config)?;
        Ok(())
    }

    /// Índice de la biblioteca, respetando las carpetas ignoradas.
    pub fn index(&self) -> Result<LibraryIndex> {
        Ok(LibraryIndex::scan(&self.library_root)?)
    }

    /// Repara enlaces muertos cuando el usuario mueve archivos y marca los que
    /// faltan de verdad. Solo libera un registro tras el periodo de gracia.
    pub fn reconcile(&self) -> Result<ReconcileSummary> {
        let index = self.index()?;
        let reconciler = Reconciler::new(&index);
        let records = self.store.records()?;
        let mut summary = ReconcileSummary::default();
        let mut excluded: HashSet<String> = HashSet::new();

        for record in &records {
            let Some(document) = self.store.document(&record.document_key)? else {
                continue;
            };
            let layout = self.layout_for(&document.course_id);
            let result = reconciler.find(
                &document,
                Some(record),
                &layout,
                document.course_folder.as_deref(),
                &excluded,
            );
            if let Some(found) = result.found {
                excluded.insert(found.relative_path.clone());
                if !found.relative_path.eq_ignore_ascii_case(&record.relative_path) {
                    self.store.update_download_link(
                        &record.document_key,
                        &found.relative_path,
                        &found.name,
                    )?;
                    summary.relinked += 1;
                } else {
                    self.store.clear_missing(&record.document_key)?;
                }
                summary.present += 1;
                if result.revision_changed {
                    // El archivo sigue ahí; se tratará como actualización en el plan.
                }
                let _ = MatchKind::Name;
            } else if grace_elapsed(record, Utc::now(), Duration::hours(12)) {
                self.store.delete_record(&record.document_key)?;
                summary.cleared += 1;
            } else {
                self.store.mark_missing(&record.document_key, &now())?;
                summary.missing += 1;
            }
        }
        Ok(summary)
    }

    /// Calcula qué haría falta descargar, sin tocar la red.
    pub fn plan(&self) -> Result<Vec<PlanItem>> {
        let index = self.index()?;
        let reconciler = Reconciler::new(&index);
        let rules = self.rules();
        let effective = self.manifest().effective_config().ok();
        let mut layouts: HashMap<String, LibraryLayout> = HashMap::new();
        let records: HashMap<String, ussync_core::model::DownloadRecord> = self
            .store
            .records()?
            .into_iter()
            .map(|record| (record.document_key.clone(), record))
            .collect();
        let all_courses = self.store.courses(&self.account_id)?;
        let has_courses = !all_courses.is_empty();
        let selected_courses: HashSet<String> = all_courses
            .into_iter()
            .filter(|course| course.selected)
            .map(|course| course.id)
            .collect();
        let documents = self.store.documents(&self.account_id)?;
        let mut items = Vec::with_capacity(documents.len());
        let mut excluded: HashSet<String> = HashSet::new();
        for document in documents {
            if has_courses && !selected_courses.contains(&document.course_id) {
                continue;
            }
            let layout = layouts
                .entry(document.course_id.clone())
                .or_insert_with(|| {
                    effective
                        .as_ref()
                        .map(|sheet| sheet.config.layout_for(&document.course_id))
                        .unwrap_or_default()
                })
                .clone();
            let ev_path = document.path.join("/");
            let record = records.get(&document.key).cloned();
            let found = reconciler
                .find(
                    &document,
                    record.as_ref(),
                    &layout,
                    document.course_folder.as_deref(),
                    &excluded,
                )
                .found;
            if let Some(ref file) = found {
                excluded.insert(file.relative_path.clone());
            }
            let exists = found.is_some();
            let is_ignored = evaluate(
                &rules,
                &RuleContext {
                    source: document.source,
                    course_id: &document.course_id,
                    relative_path: &ev_path,
                    filename: &document.filename,
                    size: document.size,
                    change_kind: ChangeKind::New,
                },
            ) == DownloadAction::Ignore;
            let action = if is_ignored {
                PlanAction::Ignored
            } else if !document.remote_available {
                PlanAction::Unavailable
            } else if let Some(record) = &record {
                let same_revision = record.revision.as_deref() == document.revision.as_deref();
                if exists && same_revision {
                    PlanAction::Present
                } else if exists {
                    PlanAction::Update
                } else if record.missing_since.is_some() {
                    PlanAction::Missing
                } else {
                    PlanAction::New
                }
            } else if exists {
                PlanAction::Present
            } else {
                PlanAction::New
            };
            items.push(PlanItem {
                key: document.key.clone(),
                course_id: document.course_id.clone(),
                course_name: document.course_name.clone(),
                filename: document.filename.clone(),
                relative_path: found
                    .map(|file| file.relative_path)
                    .or_else(|| record.map(|record| record.relative_path))
                    .unwrap_or_else(|| layout.relative_path(&document)),
                ev_path,
                source: document.source,
                revision: document.revision.clone(),
                size: document.size,
                action,
                present: exists,
                available_from: document.available_from.clone(),
            });
        }
        items.sort_by(|left, right| {
            left.course_name
                .cmp(&right.course_name)
                .then_with(|| left.relative_path.cmp(&right.relative_path))
        });
        Ok(items)
    }

    /// Descarga un documento de EV y lo publica en la biblioteca.
    pub async fn download_ev(
        &self,
        client: &EvClient,
        user: &EvUser,
        document: &Document,
        temp_dir: &Path,
    ) -> Result<Publication> {
        if document.source != Source::Ev {
            return Err(SyncError::Message(
                "El documento no pertenece a Enseñanza Virtual.".to_string(),
            ));
        }
        let temporary = ev::temp_download_path(temp_dir, &document.key);
        let result = client
            .download(user, document, &temporary, |_, _| {})
            .await;
        if let Err(error) = result {
            let _ = tokio::fs::remove_file(&temporary).await;
            return Err(error.into());
        }
        let previous = self.store.latest_record(&document.key)?;
        let layout = self.layout_for(&document.course_id);
        let publisher = Publisher::new(&self.library_root);
        let publication = publisher.publish(document, &temporary, previous.as_ref(), &layout, None)?;
        let _ = tokio::fs::remove_file(&temporary).await;
        self.record_publication(document, &publication)?;
        Ok(publication)
    }

    fn record_publication(&self, document: &Document, publication: &Publication) -> Result<()> {
        self.store.record_download(&DownloadRecord {
            document_key: document.key.clone(),
            revision: document.revision.clone(),
            relative_path: publication.state.relative_path.clone(),
            filename: publication.state.filename.clone(),
            sha256: publication.state.sha256.clone(),
            bytes: publication.state.bytes,
            result: "DOWNLOADED".to_string(),
            created_at: now(),
            missing_since: None,
        })?;
        Ok(())
    }

    /// Reorganiza la biblioteca moviendo archivos registrados a su ruta canónica.
    pub fn reorganize(&self, apply: bool) -> Result<ReorganizeSummary> {
        let index = self.index()?;
        let documents = self.store.documents(&self.account_id)?;
        let mut summary = ReorganizeSummary::default();
        let mut moved_from: HashSet<String> = HashSet::new();

        for document in &documents {
            let Some(record) = self.store.latest_record(&document.key)? else {
                continue;
            };
            let layout = self.layout_for(&document.course_id);
            let expected = layout.relative_path(document);
            let current = record.relative_path.clone();
            if expected.eq_ignore_ascii_case(&current) || expected.is_empty() {
                continue;
            }
            let current_abs = match ussync_core::index::safe_join(&self.library_root, &current) {
                Some(path) if path.is_file() => path,
                _ => continue,
            };
            let expected_abs = match ussync_core::index::safe_join(&self.library_root, &expected) {
                Some(path) => path,
                None => continue,
            };
            let current_hash = match sha256_file(&current_abs) {
                Ok(hash) => hash,
                Err(_) => continue,
            };
            // Solo se mueve lo que USSync conoce y no ha modificado el usuario.
            if record.sha256 != current_hash {
                summary.skipped += 1;
                continue;
            }
            summary.planned += 1;
            summary.entries.push(ReorganizeEntry {
                key: document.key.clone(),
                from: current.clone(),
                to: expected.clone(),
            });
            if apply && !moved_from.contains(&current) {
                self.apply_move(&current_abs, &expected_abs, &current_hash)?;
                self.store
                    .update_download_link(&document.key, &expected, &document.filename)?;
                moved_from.insert(current.clone());
                summary.moved += 1;
            }
            let _ = &index;
        }
        Ok(summary)
    }

    fn apply_move(&self, from: &Path, to: &Path, expected_hash: &str) -> Result<()> {
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent)?;
        }
        if to.exists() {
            let existing_hash = sha256_file(to).ok();
            if existing_hash.as_deref() == Some(expected_hash) {
                std::fs::remove_file(from)?;
                return Ok(());
            }
            return Err(SyncError::Message(format!(
                "Ya existe un archivo distinto en {}.",
                to.display()
            )));
        }
        std::fs::rename(from, to).or_else(|_| {
            // Distintos sistemas de archivos: copiar, verificar y borrar.
            std::fs::copy(from, to)?;
            let copied = sha256_file(to)?;
            if copied != expected_hash {
                std::fs::remove_file(to)?;
                return Err(SyncError::Message(
                    "La copia no coincide con el original.".to_string(),
                ));
            }
            std::fs::remove_file(from)?;
            Ok(())
        })?;
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReorganizeEntry {
    pub key: String,
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReorganizeSummary {
    pub planned: usize,
    pub moved: usize,
    pub skipped: usize,
    pub entries: Vec<ReorganizeEntry>,
}

fn same_name_and_size(file: &ussync_core::index::LibraryFile, document: &Document) -> bool {
    let wanted = ussync_core::names::safe_name(&document.filename);
    file.name.eq_ignore_ascii_case(&wanted)
        && document
            .size
            .map(|size| size == 0 || file.size == size)
            .unwrap_or(false)
        && document.size.is_some()
}

/// Descarga toda la cola pendiente de EV.
pub struct DownloadReport {
    pub downloaded: usize,
    pub failed: Vec<(String, String)>,
    pub skipped: usize,
}

impl SyncEngine {
    pub async fn download_pending(
        &self,
        client: &EvClient,
        user: &EvUser,
        temp_dir: &Path,
        on_progress: &(dyn Fn(&str, PlanAction) + Send + Sync),
    ) -> Result<DownloadReport> {
        let plan = self.plan()?;
        let mut report = DownloadReport {
            downloaded: 0,
            failed: Vec::new(),
            skipped: 0,
        };
        let mut pending_docs = Vec::new();
        for item in plan {
            if !matches!(item.action, PlanAction::New | PlanAction::Update) {
                report.skipped += 1;
                continue;
            }
            if let Some(document) = self.store.document(&item.key)? {
                pending_docs.push((document, item.action, item.filename));
            }
        }
        use futures::stream::{self, StreamExt};
        let results = stream::iter(pending_docs)
            .map(|(document, action, filename)| async move {
                on_progress(&document.key, action);
                let res = self.download_ev(client, user, &document, temp_dir).await;
                (filename, res)
            })
            .buffer_unordered(4)
            .collect::<Vec<_>>()
            .await;
        for (filename, res) in results {
            match res {
                Ok(_) => report.downloaded += 1,
                Err(error) => report.failed.push((filename, error.to_string())),
            }
        }
        Ok(report)
    }
}

/// Reúne los cursos de EV en la base de datos y conserva carpetas y selección.
pub async fn refresh_courses(
    store: &Store,
    account_id: &str,
    client: &EvClient,
    user: &EvUser,
    source: Source,
) -> Result<Vec<Course>> {
    let existing = store.courses(account_id)?;
    let remote = client.courses(user).await?;
    let courses: Vec<Course> = remote
        .into_iter()
        .map(|course| {
            let previous = existing.iter().find(|known| known.id == course.id);
            let selected = previous.map(|known| known.selected).unwrap_or_else(|| {
                ussync_core::layout::AcademicYear::is_current(&course.name, &course.course_id)
            });
            Course {
                id: course.id,
                source,
                remote_id: course.course_id,
                name: course.name,
                folder: previous.and_then(|known| known.folder.clone()),
                selected,
                last_seen: now(),
            }
        })
        .collect();
    store.replace_courses(account_id, &courses)?;
    Ok(courses)
}
