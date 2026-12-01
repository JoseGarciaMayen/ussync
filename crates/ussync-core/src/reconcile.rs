use std::collections::HashSet;

use chrono::{DateTime, Duration, Utc};

use crate::index::{FindQuery, LibraryFile, LibraryIndex};
use crate::layout::LibraryLayout;
use crate::model::{Document, DownloadRecord};
use crate::names::{normalize, safe_name};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchKind {
    ExactPath,
    Name,
    Size,
    Hash,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReconcileResult {
    pub document_key: String,
    pub expected_relative_path: String,
    pub found: Option<LibraryFile>,
    pub kind: Option<MatchKind>,
    pub revision_changed: bool,
    pub missing: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum ReconcileError {
    #[error("no se pudo recorrer la biblioteca: {0}")]
    Io(#[from] std::io::Error),
}

/// Repara la relación entre un registro de descarga y su archivo antes de
/// decidir que el documento falta.
#[derive(Debug, Clone)]
pub struct Reconciler<'a> {
    index: &'a LibraryIndex,
}

impl<'a> Reconciler<'a> {
    pub fn new(index: &'a LibraryIndex) -> Self {
        Self { index }
    }

    pub fn find(
        &self,
        document: &Document,
        record: Option<&DownloadRecord>,
        layout: &LibraryLayout,
        preferred_folder: Option<&str>,
        exclude: &HashSet<String>,
    ) -> ReconcileResult {
        let expected_relative_path = record
            .map(|record| record.relative_path.clone())
            .filter(|path| !path.is_empty())
            .unwrap_or_else(|| layout.relative_path(document));
        let preferred = preferred_folder
            .map(str::to_string)
            .or_else(|| document.course_folder.clone())
            .or_else(|| {
                record
                    .map(|record| record.relative_path.as_str())
                    .and_then(|path| path.split('/').next())
                    .filter(|segment| !segment.is_empty())
                    .map(str::to_string)
            })
            .or_else(|| Some(document.course_name.clone()));

        let query = FindQuery {
            filename: document.filename.clone(),
            size: document
                .size
                .filter(|size| *size > 0)
                .or_else(|| record.map(|record| record.bytes).filter(|bytes| *bytes > 0)),
            expected_relative_path: Some(expected_relative_path.clone()),
            preferred_folder: preferred,
            sha256: record
                .map(|record| record.sha256.clone())
                .filter(|hash| !hash.is_empty()),
            exclude_relative_paths: exclude.clone(),
        };
        let found = self.index.find_existing(&query);
        let kind = found.as_ref().map(|file| classify(file, document, &expected_relative_path));
        let revision_changed = found.is_some()
            && record.is_some_and(|record| {
                record.revision.as_deref() != document.revision.as_deref()
            });
        ReconcileResult {
            document_key: document.key.clone(),
            expected_relative_path,
            missing: found.is_none(),
            found,
            kind,
            revision_changed,
        }
    }
}

fn classify(file: &LibraryFile, document: &Document, expected_relative_path: &str) -> MatchKind {
    if crate::names::same_relative_path(&file.relative_path, expected_relative_path) {
        return MatchKind::ExactPath;
    }
    let safe = safe_name(&document.filename);
    let normalized = normalize(&document.filename);
    if file.name.eq_ignore_ascii_case(&document.filename)
        || file.name.eq_ignore_ascii_case(&safe)
        || file.normalized_name == normalized
        || file.normalized_name == normalize(&safe)
    {
        return MatchKind::Name;
    }
    if document.size.is_some_and(|size| size > 0 && file.size == size) {
        return MatchKind::Size;
    }
    MatchKind::Hash
}

/// Un archivo que desaparece no se considera borrado hasta que pasa el periodo
/// de gracia. Así una sincronización lenta no provoca una descarga duplicada.
pub fn grace_elapsed(
    record: &DownloadRecord,
    now: DateTime<Utc>,
    grace: Duration,
) -> bool {
    let Some(since) = record.missing_since.as_deref() else {
        return false;
    };
    let Ok(since) = DateTime::parse_from_rfc3339(since) else {
        return false;
    };
    now.signed_duration_since(since.with_timezone(&Utc)) >= grace
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Source;
    use std::fs;

    fn document() -> Document {
        Document {
            key: "ev:course:content:webdav_/x".to_string(),
            source: Source::Ev,
            course_id: "course".to_string(),
            course_name: "202627-Inferencia".to_string(),
            course_folder: Some("Inferencia".to_string()),
            path: vec!["Tema 1".to_string()],
            filename: "Tema1.pdf".to_string(),
            revision: Some("r2".to_string()),
            size: Some(3),
            available_from: None,
            remote_available: true,
            last_seen: String::new(),
        }
    }

    fn record(relative_path: &str, revision: Option<&str>) -> DownloadRecord {
        DownloadRecord {
            document_key: "ev:course:content:webdav_/x".to_string(),
            revision: revision.map(str::to_string),
            relative_path: relative_path.to_string(),
            filename: "Tema1.pdf".to_string(),
            sha256: String::new(),
            bytes: 3,
            result: "DOWNLOADED".to_string(),
            created_at: String::new(),
            missing_since: None,
        }
    }

    #[test]
    fn finds_moved_file_and_detects_new_revision() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("Reorganizado/Tema1.pdf");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"abc").unwrap();
        let index = LibraryIndex::scan(directory.path()).unwrap();
        let reconciler = Reconciler::new(&index);
        let result = reconciler.find(
            &document(),
            Some(&record("Inferencia/Tema1.pdf", Some("r1"))),
            &LibraryLayout::default(),
            None,
            &HashSet::new(),
        );
        assert!(result.found.is_some());
        assert!(!result.missing);
        assert!(result.revision_changed);
        assert_eq!(result.found.unwrap().relative_path, "Reorganizado/Tema1.pdf");
    }

    #[test]
    fn missing_file_is_reported() {
        let directory = tempfile::tempdir().unwrap();
        let index = LibraryIndex::scan(directory.path()).unwrap();
        let reconciler = Reconciler::new(&index);
        let result = reconciler.find(
            &document(),
            Some(&record("Inferencia/Tema1.pdf", Some("r1"))),
            &LibraryLayout::default(),
            None,
            &HashSet::new(),
        );
        assert!(result.missing);
        assert!(result.found.is_none());
    }

    #[test]
    fn grace_period_works() {
        let mut record = record("Inferencia/Tema1.pdf", Some("r1"));
        record.missing_since = Some("2026-01-01T00:00:00Z".to_string());
        let eleven_hours = DateTime::parse_from_rfc3339("2026-01-01T11:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let thirteen_hours = DateTime::parse_from_rfc3339("2026-01-01T13:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        assert!(!grace_elapsed(&record, eleven_hours, Duration::hours(12)));
        assert!(grace_elapsed(&record, thirteen_hours, Duration::hours(12)));
    }
}
