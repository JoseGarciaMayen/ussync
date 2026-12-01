use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use walkdir::WalkDir;

use crate::hash::sha256_file;
use crate::names::{normalize, safe_name, sanitize_segment};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryFile {
    pub path: PathBuf,
    pub relative_path: String,
    pub name: String,
    pub normalized_name: String,
    pub size: u64,
    pub extension: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryDirectory {
    pub path: PathBuf,
    pub relative_path: String,
    pub name: String,
    pub depth: usize,
}

#[derive(Debug, Clone)]
pub struct IndexOptions {
    pub max_depth: usize,
    /// Patrones glob aplicados al nombre de una carpeta. Se suman a los ignorados
    /// por defecto.
    pub ignore_directories: Vec<String>,
}

impl Default for IndexOptions {
    fn default() -> Self {
        Self {
            max_depth: 24,
            ignore_directories: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct FindQuery {
    pub filename: String,
    pub size: Option<u64>,
    pub expected_relative_path: Option<String>,
    pub preferred_folder: Option<String>,
    pub sha256: Option<String>,
    pub exclude_relative_paths: HashSet<String>,
}

/// Foto recursiva de la biblioteca. Ignora carpetas ocultas, `Versiones`,
/// `.stversions`, temporales y archivos de conflicto de Syncthing.
#[derive(Debug, Clone)]
pub struct LibraryIndex {
    pub root: PathBuf,
    pub files: Vec<LibraryFile>,
    pub directories: Vec<LibraryDirectory>,
    file_count_by_directory: HashMap<String, usize>,
    file_by_rel_lower: HashMap<String, usize>,
    files_by_normalized_name: HashMap<String, Vec<usize>>,
}

impl LibraryIndex {
    pub fn scan(root: impl Into<PathBuf>) -> std::io::Result<Self> {
        Self::scan_with_options(root, &IndexOptions::default())
    }

    pub fn scan_with_options(
        root: impl Into<PathBuf>,
        options: &IndexOptions,
    ) -> std::io::Result<Self> {
        let root = root.into();
        if !root.is_dir() {
            return Ok(Self::empty(root));
        }
        let mut files = Vec::new();
        let mut directories = vec![LibraryDirectory {
            path: root.clone(),
            relative_path: String::new(),
            name: String::new(),
            depth: 0,
        }];

        let walker = WalkDir::new(&root)
            .max_depth(options.max_depth)
            .follow_links(false)
            .into_iter()
            .filter_entry(|entry| {
                entry.depth() == 0
                    || entry
                        .file_name()
                        .to_str()
                        .is_some_and(|name| {
                            !is_ignored_directory(name)
                                && !options
                                    .ignore_directories
                                    .iter()
                                    .any(|pattern| crate::layout::glob_match(pattern, name))
                        })
            });

        for entry in walker.filter_map(Result::ok) {
            if entry.depth() == 0 {
                continue;
            }
            let Some(relative_path) = relative_path(&root, entry.path()) else {
                continue;
            };
            let Some(name) = entry.file_name().to_str().map(str::to_string) else {
                continue;
            };
            if entry.file_type().is_dir() {
                let depth = relative_path.chars().filter(|character| *character == '/').count() + 1;
                directories.push(LibraryDirectory {
                    path: entry.path().to_path_buf(),
                    relative_path,
                    name,
                    depth,
                });
            } else if entry.file_type().is_file() {
                if is_ignored_file(&name) {
                    continue;
                }
                let size = entry.metadata().map(|metadata| metadata.len()).unwrap_or(0);
                files.push(LibraryFile {
                    path: entry.path().to_path_buf(),
                    relative_path,
                    normalized_name: normalize(&name),
                    extension: extension_of(&name),
                    name,
                    size,
                });
            }
        }

        let mut file_count_by_directory: HashMap<String, usize> = HashMap::new();
        let mut file_by_rel_lower: HashMap<String, usize> = HashMap::with_capacity(files.len());
        let mut files_by_normalized_name: HashMap<String, Vec<usize>> =
            HashMap::with_capacity(files.len());
        for (idx, file) in files.iter().enumerate() {
            file_by_rel_lower.insert(
                file.relative_path.replace('\\', "/").to_ascii_lowercase(),
                idx,
            );
            files_by_normalized_name
                .entry(file.normalized_name.clone())
                .or_default()
                .push(idx);
            let mut path = parent_of(&file.relative_path);
            loop {
                *file_count_by_directory.entry(path.clone()).or_default() += 1;
                if path.is_empty() {
                    break;
                }
                path = parent_of(&path);
            }
        }

        Ok(Self {
            root,
            files,
            directories,
            file_count_by_directory,
            file_by_rel_lower,
            files_by_normalized_name,
        })
    }

    fn empty(root: PathBuf) -> Self {
        Self {
            root,
            files: Vec::new(),
            directories: Vec::new(),
            file_count_by_directory: HashMap::new(),
            file_by_rel_lower: HashMap::new(),
            files_by_normalized_name: HashMap::new(),
        }
    }

    pub fn file_count_in(&self, relative_path: &str) -> usize {
        self.file_count_by_directory
            .get(relative_path)
            .copied()
            .unwrap_or(0)
    }

    pub fn find_existing(&self, query: &FindQuery) -> Option<LibraryFile> {
        self.find_existing_with(query, |path| sha256_file(path).ok())
    }

    pub fn find_existing_with(
        &self,
        query: &FindQuery,
        hash: impl Fn(&Path) -> Option<String>,
    ) -> Option<LibraryFile> {
        if query.filename.trim().is_empty() || self.files.is_empty() {
            return None;
        }
        let excluded_keys: HashSet<String> = query
            .exclude_relative_paths
            .iter()
            .map(|value| value.replace('\\', "/").to_ascii_lowercase())
            .collect();
        let is_excluded = |file: &LibraryFile| -> bool {
            if excluded_keys.is_empty() {
                return false;
            }
            let rel = file.relative_path.replace('\\', "/").to_ascii_lowercase();
            if excluded_keys.contains(&rel) {
                return true;
            }
            let abs = file
                .path
                .to_string_lossy()
                .replace('\\', "/")
                .to_ascii_lowercase();
            excluded_keys.contains(&abs)
        };

        if let Some(expected) = query
            .expected_relative_path
            .as_deref()
            .filter(|value| !value.trim().is_empty())
        {
            let expected_key = expected.replace('\\', "/").to_ascii_lowercase();
            if let Some(&idx) = self.file_by_rel_lower.get(&expected_key) {
                let file = &self.files[idx];
                if !is_excluded(file) {
                    return Some(file.clone());
                }
            }
        }

        let safe = safe_name(&query.filename);
        let normalized = normalize(&query.filename);
        let normalized_safe = normalize(&safe);
        let mut by_name: Vec<&LibraryFile> = Vec::new();
        if let Some(indices) = self.files_by_normalized_name.get(&normalized) {
            for &idx in indices {
                let file = &self.files[idx];
                if !is_excluded(file) {
                    by_name.push(file);
                }
            }
        }
        if normalized_safe != normalized {
            if let Some(indices) = self.files_by_normalized_name.get(&normalized_safe) {
                for &idx in indices {
                    let file = &self.files[idx];
                    if !is_excluded(file) && !by_name.iter().any(|existing| existing.relative_path == file.relative_path) {
                        by_name.push(file);
                    }
                }
            }
        }
        if let Some(file) = self.pick(&by_name, query, &hash) {
            return Some(file);
        }

        if query.size.is_none_or(|size| size == 0)
            && query.sha256.as_deref().is_none_or(str::is_empty)
        {
            return None;
        }

        let available: Vec<&LibraryFile> = if excluded_keys.is_empty() {
            self.files.iter().collect()
        } else {
            self.files.iter().filter(|file| !is_excluded(file)).collect()
        };
        if available.is_empty() {
            return None;
        }

        if let Some(size) = query.size.filter(|size| *size > 0) {
            let extension = extension_of(&query.filename);
            let mut by_size: Vec<&LibraryFile> = available
                .iter()
                .copied()
                .filter(|file| file.size == size)
                .collect();
            if !extension.is_empty() {
                by_size.retain(|file| file.extension == extension);
            }
            let verified: Vec<&LibraryFile> = match query
                .sha256
                .as_deref()
                .filter(|value| !value.is_empty())
            {
                Some(expected) => by_size
                    .into_iter()
                    .filter(|file| hash(&file.path).as_deref() == Some(expected))
                    .collect(),
                None => by_size,
            };
            if verified.len() == 1 {
                return Some(verified[0].clone());
            }
            let in_folder = preferred_candidates(&verified, query.preferred_folder.as_deref());
            if in_folder.len() == 1 {
                return Some(in_folder[0].clone());
            }
        }

        if let Some(expected) = query.sha256.as_deref().filter(|value| !value.is_empty()) {
            let candidates: Vec<&LibraryFile> = available
                .iter()
                .copied()
                .filter(|file| query.size.is_none_or(|size| size == 0 || file.size == size))
                .take(24)
                .collect();
            if let Some(file) = candidates
                .into_iter()
                .find(|file| hash(&file.path).as_deref() == Some(expected))
            {
                return Some(file.clone());
            }
        }

        None
    }

    fn pick(
        &self,
        candidates: &[&LibraryFile],
        query: &FindQuery,
        hash: &impl Fn(&Path) -> Option<String>,
    ) -> Option<LibraryFile> {
        if candidates.is_empty() {
            return None;
        }
        let mut pool = candidates.to_vec();
        if let Some(size) = query.size.filter(|size| *size > 0) {
            let same_size: Vec<&LibraryFile> = pool
                .iter()
                .copied()
                .filter(|file| file.size == size)
                .collect();
            if same_size.len() == 1 {
                return Some(same_size[0].clone());
            }
            if !same_size.is_empty() {
                pool = same_size;
            }
        }
        let in_folder = preferred_candidates(&pool, query.preferred_folder.as_deref());
        if in_folder.len() == 1 {
            return Some(in_folder[0].clone());
        }
        if !in_folder.is_empty() {
            pool = in_folder;
        }
        if pool.len() > 1 {
            if let Some(expected) = query
                .expected_relative_path
                .as_deref()
                .filter(|value| !value.trim().is_empty())
            {
                let exp_dirs: Vec<String> = parent_of(expected)
                    .split(['/', '\\'])
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_ascii_lowercase())
                    .collect();
                if !exp_dirs.is_empty() {
                    let mut best_score = 0usize;
                    let mut best: Vec<&LibraryFile> = Vec::new();
                    for file in &pool {
                        let cand_dirs = parent_of(&file.relative_path);
                        let score = cand_dirs
                            .split(['/', '\\'])
                            .filter(|s| !s.is_empty())
                            .map(|s| s.to_ascii_lowercase())
                            .zip(&exp_dirs)
                            .take_while(|(a, b)| a == *b)
                            .count();
                        if score > best_score {
                            best_score = score;
                            best.clear();
                            best.push(file);
                        } else if score == best_score && score > 0 {
                            best.push(file);
                        }
                    }
                    if best.len() == 1 {
                        return Some(best[0].clone());
                    }
                }
            }
        }
        if let Some(expected) = query.sha256.as_deref().filter(|value| !value.is_empty()) {
            if pool.len() > 1 {
                if let Some(file) = pool
                    .iter()
                    .take(24)
                    .find(|file| hash(&file.path).as_deref() == Some(expected))
                {
                    return Some((*file).clone());
                }
            }
        }
        if pool.len() == 1 {
            Some(pool[0].clone())
        } else {
            None
        }
    }

    /// Devuelve las carpetas de primer nivel que parecen contener una asignatura.
    pub fn top_level_directories(&self) -> Vec<&LibraryDirectory> {
        self.directories
            .iter()
            .filter(|directory| directory.depth == 1)
            .collect()
    }
}

fn preferred_candidates<'a>(
    pool: &[&'a LibraryFile],
    preferred_folder: Option<&str>,
) -> Vec<&'a LibraryFile> {
    let Some(folder) = preferred_folder
        .map(normalize)
        .filter(|value| !value.is_empty())
    else {
        return Vec::new();
    };
    pool.iter()
        .copied()
        .filter(|file| {
            file.relative_path
                .split('/')
                .any(|segment| normalize(segment) == folder)
        })
        .collect()
}

fn relative_path(root: &Path, path: &Path) -> Option<String> {
    let relative = path.strip_prefix(root).ok()?;
    let segments: Vec<String> = relative
        .components()
        .filter_map(|component| component.as_os_str().to_str().map(str::to_string))
        .collect();
    Some(segments.join("/"))
}

fn parent_of(relative_path: &str) -> String {
    relative_path
        .rsplit_once('/')
        .map(|(parent, _)| parent.to_string())
        .unwrap_or_default()
}

pub fn extension_of(filename: &str) -> String {
    filename
        .rsplit_once('.')
        .map(|(_, extension)| extension.trim().to_lowercase())
        .filter(|extension| {
            !extension.is_empty()
                && extension
                    .chars()
                    .all(|character| character.is_ascii_alphanumeric())
        })
        .unwrap_or_default()
}

pub fn is_ignored_directory(name: &str) -> bool {
    name.starts_with('.')
        || name.eq_ignore_ascii_case("Versiones")
        || name.eq_ignore_ascii_case(".stversions")
        || name.starts_with("~syncthing")
        || name.eq_ignore_ascii_case("$RECYCLE.BIN")
        || name.eq_ignore_ascii_case("System Volume Information")
}

pub fn is_ignored_file(name: &str) -> bool {
    name.starts_with('.')
        || name.starts_with("~syncthing")
        || name.ends_with(".tmp")
        || name.ends_with(".part")
        || name.contains(".sync-conflict-")
        || name.eq_ignore_ascii_case("thumbs.db")
        || name.eq_ignore_ascii_case("desktop.ini")
}

/// Comprueba que una ruta relativa no intente salir de la biblioteca.
pub fn safe_join(root: &Path, relative_path: &str) -> Option<PathBuf> {
    let mut result = root.to_path_buf();
    for segment in relative_path.replace('\\', "/").split('/') {
        let segment = sanitize_segment(segment);
        if segment.is_empty() {
            continue;
        }
        result.push(segment);
    }
    if result.starts_with(root) {
        Some(result)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn create(root: &Path, relative: &str, content: &str) {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    #[test]
    fn scans_recursively_and_ignores_backups() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        create(root, "TAI/Material de Teoría/Tema1.pdf", "a");
        create(root, "TAI/Versiones/Tema1.pdf", "a");
        create(root, ".stversions/Tema1.pdf", "a");
        create(root, "TAI/.hidden/Tema1.pdf", "a");
        create(root, "TAI/Tema1.pdf.sync-conflict-2026.pdf", "a");

        let index = LibraryIndex::scan(root).unwrap();
        assert_eq!(index.files.len(), 1);
        assert_eq!(
            index.files[0].relative_path,
            "TAI/Material de Teoría/Tema1.pdf"
        );
        assert_eq!(index.files[0].extension, "pdf");
        assert_eq!(index.file_count_in("TAI"), 1);
    }

    #[test]
    fn finds_by_exact_path_then_name() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        create(root, "TAI/Tema1.pdf", "a");
        create(root, "Otro/Tema1.pdf", "b");
        let index = LibraryIndex::scan(root).unwrap();

        let query = FindQuery {
            filename: "Tema1.pdf".to_string(),
            size: Some(1),
            expected_relative_path: Some("Otro/Tema1.pdf".to_string()),
            ..Default::default()
        };
        let found = index.find_existing(&query).unwrap();
        assert_eq!(found.relative_path, "Otro/Tema1.pdf");

        let query = FindQuery {
            filename: "Tema1.pdf".to_string(),
            preferred_folder: Some("TAI".to_string()),
            ..Default::default()
        };
        let found = index.find_existing(&query).unwrap();
        assert_eq!(found.relative_path, "TAI/Tema1.pdf");
    }

    #[test]
    fn ambiguous_name_returns_none() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        create(root, "A/Tema1.pdf", "a");
        create(root, "B/Tema1.pdf", "b");
        let index = LibraryIndex::scan(root).unwrap();
        let query = FindQuery {
            filename: "Tema1.pdf".to_string(),
            ..Default::default()
        };
        assert!(index.find_existing(&query).is_none());
    }

    #[test]
    fn prefers_closest_expected_parent_when_duplicated_in_course() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        create(root, "PD/Temas/T1.pdf", "a");
        create(root, "PD/materiales/Temas/T1.pdf", "a");
        let index = LibraryIndex::scan(root).unwrap();
        let query = FindQuery {
            filename: "T1.pdf".to_string(),
            expected_relative_path: Some("PD/Temas/T1 Intro/T1.pdf".to_string()),
            preferred_folder: Some("PD".to_string()),
            ..Default::default()
        };
        let found = index.find_existing(&query).unwrap();
        assert_eq!(found.relative_path, "PD/Temas/T1.pdf");
    }

    #[test]
    fn safe_join_rejects_traversal() {
        let root = Path::new("/library");
        assert_eq!(
            safe_join(root, "TAI/Tema1.pdf").unwrap(),
            PathBuf::from("/library/TAI/Tema1.pdf")
        );
        assert_eq!(
            safe_join(root, "../../etc/passwd").unwrap(),
            PathBuf::from("/library/etc/passwd")
        );
    }
}
