use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use chrono::Local;

use crate::hash::sha256_file;
use crate::index::{extension_of, safe_join, FindQuery, LibraryFile, LibraryIndex};
use crate::layout::LibraryLayout;
use crate::model::{Document, DownloadRecord, LocalFileState};
use crate::names::{safe_name, same_relative_path};

#[derive(Debug, thiserror::Error)]
pub enum PublishError {
    #[error("no se pudo acceder a la biblioteca: {0}")]
    Io(#[from] io::Error),
    #[error("no se pudo verificar la copia publicada")]
    HashMismatch,
    #[error("la ruta de destino no es válida")]
    InvalidPath,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Publication {
    pub state: LocalFileState,
    pub created: bool,
    pub versioned: bool,
    pub backed_up: bool,
}

/// Publica una descarga en la biblioteca.
///
/// Si el documento ya existe, se actualiza donde esté, aunque el usuario haya
/// movido o renombrado la carpeta desde otro dispositivo. Si el archivo local
/// fue modificado, la versión nueva se guarda en `Versiones/` y se conserva el
/// original.
#[derive(Debug, Clone)]
pub struct Publisher {
    root: PathBuf,
}

impl Publisher {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn publish(
        &self,
        document: &Document,
        temporary: &Path,
        previous: Option<&DownloadRecord>,
        layout: &LibraryLayout,
        existing: Option<&Path>,
    ) -> Result<Publication, PublishError> {
        fs::create_dir_all(&self.root)?;
        let preview = layout.preview(document);
        let received_hash = sha256_file(temporary)?;
        let expected_path = safe_join(&self.root, &preview.relative_path)
            .ok_or(PublishError::InvalidPath)?;

        let previous_path = previous.and_then(|record| {
            safe_join(&self.root, &record.relative_path).filter(|path| path.is_file())
        });
        let mut target = existing
            .filter(|path| path.is_file())
            .map(Path::to_path_buf)
            .or(previous_path);

        if target.is_none() && previous.is_some() {
            let index = LibraryIndex::scan(&self.root)?;
            let query = FindQuery {
                filename: document.filename.clone(),
                size: document
                    .size
                    .filter(|size| *size > 0)
                    .or_else(|| previous.map(|record| record.bytes).filter(|bytes| *bytes > 0)),
                expected_relative_path: previous
                    .map(|record| record.relative_path.clone())
                    .filter(|path| !path.is_empty())
                    .or_else(|| Some(preview.relative_path.clone())),
                preferred_folder: preferred_folder(document),
                sha256: previous
                    .map(|record| record.sha256.clone())
                    .filter(|hash| !hash.is_empty()),
                ..Default::default()
            };
            target = index
                .find_existing(&query)
                .map(|file: LibraryFile| file.path);
        }

        if target.is_none() && expected_path.is_file() {
            target = Some(expected_path.clone());
        }

        if let Some(target) = target {
            return self.publish_over_existing(
                document,
                temporary,
                previous,
                target,
                received_hash,
            );
        }

        self.publish_new(document, temporary, &preview.segments, received_hash)
    }

    fn publish_over_existing(
        &self,
        document: &Document,
        temporary: &Path,
        previous: Option<&DownloadRecord>,
        target: PathBuf,
        received_hash: String,
    ) -> Result<Publication, PublishError> {
        let current_hash = sha256_file(&target)?;
        let current_relative_path = relative_path(&self.root, &target);
        let filename = target
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_string)
            .unwrap_or_else(|| safe_name(&document.filename));

        if current_hash == received_hash {
            return Ok(Publication {
                state: LocalFileState {
                    relative_path: current_relative_path,
                    filename,
                    sha256: received_hash,
                    bytes: fs::metadata(&target)?.len(),
                },
                created: false,
                versioned: false,
                backed_up: false,
            });
        }

        let modified_by_user = previous.is_none_or(|record| record.sha256 != current_hash);
        if modified_by_user {
            let version_path =
                self.copy_to_versions(&target, &received_hash, temporary, Some(&filename))?;
            let version_relative_path = relative_path(&self.root, &version_path);
            let version_name = version_path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or(&filename)
                .to_string();
            return Ok(Publication {
                state: LocalFileState {
                    relative_path: version_relative_path,
                    filename: version_name,
                    sha256: received_hash,
                    bytes: fs::metadata(&version_path)?.len(),
                },
                created: true,
                versioned: true,
                backed_up: false,
            });
        }

        let backup = self.copy_to_versions(&target, &current_hash, &target, Some(&filename))?;
        let _ = backup;
        write_atomic(temporary, &target, &received_hash)?;
        Ok(Publication {
            state: LocalFileState {
                relative_path: current_relative_path,
                filename,
                sha256: received_hash,
                bytes: fs::metadata(&target)?.len(),
            },
            created: false,
            versioned: false,
            backed_up: true,
        })
    }

    fn publish_new(
        &self,
        document: &Document,
        temporary: &Path,
        segments: &[String],
        received_hash: String,
    ) -> Result<Publication, PublishError> {
        let mut parent = self.root.clone();
        for segment in segments {
            let segment = crate::names::sanitize_segment(segment);
            if segment.is_empty() {
                continue;
            }
            parent.push(segment);
        }
        fs::create_dir_all(&parent)?;

        let mut filename = safe_name(&document.filename);
        if parent.join(&filename).exists() {
            filename = unique_name(&parent, &filename);
        }
        let target = parent.join(&filename);
        write_atomic(temporary, &target, &received_hash)?;
        let relative_path = relative_path(&self.root, &target);
        Ok(Publication {
            state: LocalFileState {
                relative_path,
                filename,
                sha256: received_hash,
                bytes: fs::metadata(&target)?.len(),
            },
            created: true,
            versioned: false,
            backed_up: false,
        })
    }

    /// Copia un archivo a `Versiones/` junto al original. Devuelve la ruta creada.
    fn copy_to_versions(
        &self,
        existing: &Path,
        expected_hash: &str,
        source: &Path,
        current_name: Option<&str>,
    ) -> Result<PathBuf, PublishError> {
        let parent = existing.parent().unwrap_or(&self.root);
        let versions = parent.join("Versiones");
        fs::create_dir_all(&versions)?;
        let name = current_name
            .map(str::to_string)
            .or_else(|| {
                existing
                    .file_name()
                    .and_then(|name| name.to_str())
                    .map(str::to_string)
            })
            .unwrap_or_else(|| "documento".to_string());
        let version_name = version_name(&name);
        let mut target = versions.join(&version_name);
        let mut index = 2;
        while target.exists() {
            target = versions.join(version_name_with_suffix(&name, index));
            index += 1;
        }
        write_atomic(source, &target, expected_hash)?;
        Ok(target)
    }
}

fn preferred_folder(document: &Document) -> Option<String> {
    document
        .course_folder
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .map(str::to_string)
        .or_else(|| Some(document.course_name.clone()))
}

fn relative_path(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .map(|relative| {
            relative
                .components()
                .filter_map(|component| component.as_os_str().to_str())
                .collect::<Vec<_>>()
                .join("/")
        })
        .unwrap_or_else(|_| path.to_string_lossy().to_string())
}

fn unique_name(parent: &Path, name: &str) -> String {
    let extension = extension_of(name);
    let stem = if extension.is_empty() {
        name.to_string()
    } else {
        name[..name.len() - extension.len() - 1].to_string()
    };
    for index in 2..1000 {
        let candidate = if extension.is_empty() {
            format!("{stem} ({index})")
        } else {
            format!("{stem} ({index}).{extension}")
        };
        if !parent.join(&candidate).exists() {
            return candidate;
        }
    }
    format!("{stem} ({})", chrono::Utc::now().timestamp())
}

fn version_name(name: &str) -> String {
    let stamp = Local::now().format("%Y-%m-%d %H%M%S");
    match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => format!("{stem} [{stamp}].{extension}"),
        _ => format!("{name} [{stamp}]"),
    }
}

fn version_name_with_suffix(name: &str, index: u32) -> String {
    let stamp = Local::now().format("%Y-%m-%d %H%M%S");
    match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => {
            format!("{stem} [{stamp}] ({index}).{extension}")
        }
        _ => format!("{name} [{stamp}] ({index})"),
    }
}

fn write_atomic(source: &Path, target: &Path, expected_hash: &str) -> Result<(), PublishError> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary = target.with_file_name(format!(
        ".ussync-tmp-{}-{}",
        std::process::id(),
        target
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("archivo")
    ));
    fs::copy(source, &temporary)?;
    let copied_hash = sha256_file(&temporary)?;
    if copied_hash != expected_hash {
        let _ = fs::remove_file(&temporary);
        return Err(PublishError::HashMismatch);
    }
    if let Err(error) = fs::rename(&temporary, target) {
        if target.exists() {
            fs::remove_file(target)?;
            fs::rename(&temporary, target)?;
        } else {
            let _ = fs::remove_file(&temporary);
            return Err(error.into());
        }
    }
    Ok(())
}

/// Repara la ruta de un registro cuando el archivo se ha movido.
pub fn same_document_path(left: &str, right: &str) -> bool {
    same_relative_path(left, right)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Source;

    fn document() -> Document {
        Document {
            key: "ev:course:content:webdav_/x".to_string(),
            source: Source::Ev,
            course_id: "course".to_string(),
            course_name: "202627-Inferencia".to_string(),
            course_folder: Some("Inferencia".to_string()),
            path: vec!["Material de Teoría".to_string(), "Tema 1".to_string()],
            filename: "Tema1.pdf".to_string(),
            revision: Some("r2".to_string()),
            size: Some(3),
            available_from: None,
            remote_available: true,
            last_seen: String::new(),
        }
    }

    fn record(relative_path: &str, sha256: &str) -> DownloadRecord {
        DownloadRecord {
            document_key: "ev:course:content:webdav_/x".to_string(),
            revision: Some("r1".to_string()),
            relative_path: relative_path.to_string(),
            filename: "Tema1.pdf".to_string(),
            sha256: sha256.to_string(),
            bytes: 3,
            result: "DOWNLOADED".to_string(),
            created_at: String::new(),
            missing_since: None,
        }
    }

    #[test]
    fn new_document_uses_layout() {
        let library = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let temporary = work.path().join("download.pdf");
        fs::write(&temporary, b"new").unwrap();
        let publisher = Publisher::new(library.path());
        let published = publisher
            .publish(
                &document(),
                &temporary,
                None,
                &LibraryLayout::new("{asignatura}/{ruta:1}"),
                None,
            )
            .unwrap();
        assert!(published.created);
        assert_eq!(
            published.state.relative_path,
            "Inferencia/Material de Teoría/Tema1.pdf"
        );
        assert!(library.path().join(&published.state.relative_path).is_file());
    }

    #[test]
    fn updates_file_in_place_after_move() {
        let library = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let moved = library.path().join("Reorganizado/Tema1.pdf");
        fs::create_dir_all(moved.parent().unwrap()).unwrap();
        fs::write(&moved, b"old").unwrap();
        let old_hash = sha256_file(&moved).unwrap();
        let temporary = work.path().join("download.pdf");
        fs::write(&temporary, b"new").unwrap();

        let publisher = Publisher::new(library.path());
        let published = publisher
            .publish(
                &document(),
                &temporary,
                Some(&record("Inferencia/Tema1.pdf", &old_hash)),
                &LibraryLayout::default(),
                None,
            )
            .unwrap();

        assert_eq!(published.state.relative_path, "Reorganizado/Tema1.pdf");
        assert_eq!(fs::read(&moved).unwrap(), b"new");
        assert!(moved.parent().unwrap().join("Versiones").is_dir());
    }

    #[test]
    fn preserves_user_modified_file() {
        let library = tempfile::tempdir().unwrap();
        let work = tempfile::tempdir().unwrap();
        let target = library.path().join("Inferencia/Tema1.pdf");
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&target, b"notas").unwrap();
        let temporary = work.path().join("download.pdf");
        fs::write(&temporary, b"new").unwrap();

        let publisher = Publisher::new(library.path());
        let published = publisher
            .publish(
                &document(),
                &temporary,
                Some(&record("Inferencia/Tema1.pdf", "hash-anterior")),
                &LibraryLayout::default(),
                None,
            )
            .unwrap();

        assert!(published.versioned);
        assert_eq!(fs::read(&target).unwrap(), b"notas");
        assert!(published.state.relative_path.contains("Versiones/"));
    }
}
