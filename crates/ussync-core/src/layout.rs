use std::fmt;
use std::sync::OnceLock;

use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};

use crate::model::Document;
use crate::names::{safe_name, sanitize_segment};

/// Redirección persistente de una carpeta origen a otra carpeta destino.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderLink {
    pub from: String,
    pub to: String,
}

/// Estructura elegida para la biblioteca.
///
/// `ignore_segments` permite aplanar carpetas publicadas por la plataforma sin
/// depender de la profundidad, por ejemplo `Tema *` o `Tema 2 - Bloque *`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryLayout {
    pub template: String,
    #[serde(default)]
    pub ignore_segments: Vec<String>,
    #[serde(default)]
    pub max_depth: Option<usize>,
    #[serde(default)]
    pub flatten_prefixes: Vec<String>,
    #[serde(default)]
    pub folder_links: Vec<FolderLink>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayoutPreview {
    pub relative_path: String,
    pub segments: Vec<String>,
    pub filename: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcademicYear {
    pub start: String,
    pub end: String,
}

impl fmt::Display for AcademicYear {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}-{}", self.start, self.end)
    }
}

impl Default for LibraryLayout {
    fn default() -> Self {
        Self::new(Self::DEFAULT_TEMPLATE)
    }
}

impl LibraryLayout {
    pub const DEFAULT_TEMPLATE: &'static str = "{asignatura}/{ruta}";
    pub const MAX_DEPTH: usize = 12;

    pub fn new(template: impl Into<String>) -> Self {
        let template = template.into();
        let template = template.trim();
        Self {
            template: if template.is_empty() {
                Self::DEFAULT_TEMPLATE.to_string()
            } else {
                template.to_string()
            },
            ignore_segments: Vec::new(),
            max_depth: None,
            flatten_prefixes: Vec::new(),
            folder_links: Vec::new(),
        }
    }

    pub fn with_ignore_segments(mut self, ignore_segments: Vec<String>) -> Self {
        self.ignore_segments = ignore_segments;
        self
    }

    pub fn with_max_depth(mut self, max_depth: Option<usize>) -> Self {
        self.max_depth = max_depth;
        self
    }

    pub fn from_setting(value: Option<&str>) -> Self {
        match value.map(str::trim).filter(|value| !value.is_empty()) {
            Some(value) => Self::new(value),
            None => Self::default(),
        }
    }

    /// Resuelve la ruta completa del documento, incluido el nombre del archivo.
    pub fn preview(&self, document: &Document) -> LayoutPreview {
        let segments = self.folder_segments(document);
        let filename = safe_name(&document.filename);
        let relative_path = if segments.is_empty() {
            filename.clone()
        } else {
            format!("{}/{}", segments.join("/"), filename)
        };
        LayoutPreview {
            relative_path,
            segments,
            filename,
        }
    }

    pub fn relative_path(&self, document: &Document) -> String {
        self.preview(document).relative_path
    }

    pub fn folder_segments(&self, document: &Document) -> Vec<String> {
        let source_path: Vec<String> = document
            .path
            .iter()
            .map(|segment| sanitize_segment(segment))
            .filter(|segment| !segment.is_empty())
            .filter(|segment| !self.is_ignored(segment))
            .collect();

        let extension = document
            .filename
            .rsplit_once('.')
            .map(|(_, extension)| extension)
            .unwrap_or("")
            .chars()
            .filter(|character| character.is_ascii_alphanumeric())
            .collect::<String>()
            .to_lowercase();
        let origin = document.source_key();
        let course_folder = document
            .course_folder
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or(&document.course_name);
        let year = AcademicYear::extract(&document.course_name)
            .map(|year| year.to_string())
            .unwrap_or_default();

        let mut resolved = self.template.clone();
        let path_levels = path_regex();
        resolved = path_levels
            .replace_all(&resolved, |captures: &regex::Captures<'_>| {
                let levels = captures
                    .get(1)
                    .and_then(|value| value.as_str().parse::<usize>().ok())
                    .unwrap_or(0);
                source_path
                    .iter()
                    .take(levels)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("/")
            })
            .to_string();
        let path_levels_short = path_short_regex();
        resolved = path_levels_short
            .replace_all(&resolved, |captures: &regex::Captures<'_>| {
                let levels = captures
                    .get(1)
                    .and_then(|value| value.as_str().parse::<usize>().ok())
                    .unwrap_or(0);
                source_path
                    .iter()
                    .take(levels)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("/")
            })
            .to_string();

        resolved = replace_token(&resolved, "{ruta}", &source_path.join("/"));
        resolved = replace_token(
            &resolved,
            "{asignatura}",
            &sanitize_segment(course_folder),
        );
        resolved = replace_token(&resolved, "{curso}", &year);
        resolved = replace_token(&resolved, "{extension}", &extension);
        resolved = replace_token(&resolved, "{origen}", origin);
        resolved = replace_token(&resolved, "{fuente}", origin);
        // Los tokens desconocidos se ignoran para no filtrar llaves a las carpetas.
        resolved = unknown_token_regex().replace_all(&resolved, "").to_string();

        let mut segments: Vec<String> = resolved
            .split(['/', '\\', '\n'])
            .map(sanitize_segment)
            .filter(|segment| !segment.is_empty())
            .collect();
        if !self.folder_links.is_empty() {
            for link in &self.folder_links {
                let from_segs: Vec<String> = link
                    .from
                    .split(['/', '\\'])
                    .map(sanitize_segment)
                    .filter(|s| !s.is_empty())
                    .collect();
                if !from_segs.is_empty()
                    && segments.len() >= from_segs.len()
                    && segments[..from_segs.len()]
                        .iter()
                        .zip(&from_segs)
                        .all(|(a, b)| crate::names::normalize(a) == crate::names::normalize(b))
                {
                    let to_segs: Vec<String> = link
                        .to
                        .split(['/', '\\'])
                        .map(sanitize_segment)
                        .filter(|s| !s.is_empty())
                        .collect();
                    let rest = segments.split_off(from_segs.len());
                    segments = to_segs;
                    segments.extend(rest);
                    break;
                }
            }
        }
        if !self.flatten_prefixes.is_empty() {
            for prefix in &self.flatten_prefixes {
                let prefix_segs: Vec<String> = prefix
                    .split(['/', '\\'])
                    .map(sanitize_segment)
                    .filter(|s| !s.is_empty())
                    .collect();
                if !prefix_segs.is_empty()
                    && segments.len() >= prefix_segs.len()
                    && segments[..prefix_segs.len()]
                        .iter()
                        .zip(&prefix_segs)
                        .all(|(a, b)| crate::names::normalize(a) == crate::names::normalize(b))
                {
                    segments.truncate(prefix_segs.len() - 1);
                    break;
                }
            }
        }
        if let Some(max_depth) = self.max_depth {
            segments.truncate(max_depth.min(Self::MAX_DEPTH));
        } else {
            segments.truncate(Self::MAX_DEPTH);
        }
        segments
    }

    fn is_ignored(&self, segment: &str) -> bool {
        self.ignore_segments.iter().any(|pattern| {
            let pattern = pattern.trim();
            !pattern.is_empty() && glob_match(pattern, segment)
        })
    }
}

impl AcademicYear {
    /// Extrae el año de nombres como `202627-Inferencia`, `2024-2025 Cálculo`
    /// o `2024-25`. Los códigos de asignatura como `1050012` no se confunden
    /// porque los cuatro primeros dígitos deben ser `20xx`.
    pub fn extract(course_name: &str) -> Option<Self> {
        if let Some(captures) = year_range_regex().captures(course_name) {
            let start = captures.get(1)?.as_str().to_string();
            let end_full = captures.get(2)?.as_str();
            let end = end_full
                .chars()
                .rev()
                .take(2)
                .collect::<String>()
                .chars()
                .rev()
                .collect::<String>();
            return Some(Self { start, end });
        }
        let captures = year_compact_regex().captures(course_name)?;
        Some(Self {
            start: captures.get(1)?.as_str().to_string(),
            end: captures.get(2)?.as_str().to_string(),
        })
    }

    pub fn start_year(&self) -> Option<i32> {
        self.start.parse::<i32>().ok()
    }

    pub fn current_start_year() -> i32 {
        use chrono::Datelike;
        let today = chrono::Local::now().date_naive();
        if today.month() >= 8 {
            today.year()
        } else {
            today.year() - 1
        }
    }

    pub fn is_current(course_name: &str, remote_id: &str) -> bool {
        let year = Self::extract(course_name).or_else(|| Self::extract(remote_id));
        match year.and_then(|value| value.start_year()) {
            Some(start) => start == Self::current_start_year(),
            None => true,
        }
    }
}

/// Coincidencia de segmentos con `*` y `?`, sin distinguir mayúsculas ni acentos.
pub fn glob_match(pattern: &str, text: &str) -> bool {
    let pattern = normalize_glob(pattern);
    let text = crate::names::normalize(text);
    glob_match_normalized(&pattern, &text)
}

/// Normaliza un patrón conservando los comodines `*` y `?`.
fn normalize_glob(pattern: &str) -> String {
    use unicode_normalization::char::is_combining_mark;
    use unicode_normalization::UnicodeNormalization;
    pattern
        .nfd()
        .filter(|character| !is_combining_mark(*character))
        .flat_map(char::to_lowercase)
        .filter(|character| character.is_ascii_alphanumeric() || *character == '*' || *character == '?')
        .collect()
}

fn glob_match_normalized(pattern: &str, text: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let text: Vec<char> = text.chars().collect();
    let mut pattern_index = 0;
    let mut text_index = 0;
    let mut star: Option<usize> = None;
    let mut star_text = 0;

    while text_index < text.len() {
        if pattern_index < pattern.len()
            && (pattern[pattern_index] == '?' || pattern[pattern_index] == text[text_index])
        {
            pattern_index += 1;
            text_index += 1;
        } else if pattern_index < pattern.len() && pattern[pattern_index] == '*' {
            star = Some(pattern_index);
            star_text = text_index;
            pattern_index += 1;
        } else if let Some(star_index) = star {
            pattern_index = star_index + 1;
            star_text += 1;
            text_index = star_text;
        } else {
            return false;
        }
    }
    while pattern_index < pattern.len() && pattern[pattern_index] == '*' {
        pattern_index += 1;
    }
    pattern_index == pattern.len()
}

fn replace_token(text: &str, token: &str, value: &str) -> String {
    if !text.contains(token) {
        return text.to_string();
    }
    let pattern = RegexBuilder::new(&regex::escape(token))
        .case_insensitive(true)
        .build()
        .expect("token regex");
    pattern.replace_all(text, value).to_string()
}

fn path_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| Regex::new(r"(?i)\{ruta\s*:\s*(\d+)\}").expect("ruta regex"))
}

fn path_short_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| Regex::new(r"(?i)\{ruta(\d+)\}").expect("ruta short regex"))
}

fn unknown_token_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| Regex::new(r"\{[^}]*\}").expect("unknown token regex"))
}

fn year_range_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| {
        Regex::new(r"^\s*(20\d{2})\s*[-\x{2013}\x{2014}/]\s*(\d{2,4})")
            .expect("year range regex")
    })
}

fn year_compact_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| Regex::new(r"^\s*(20\d{2})(\d{2})").expect("year compact regex"))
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
            course_name: "202627-Inferencia Estadística".to_string(),
            course_folder: Some("Inferencia Estadística".to_string()),
            path: vec!["Material de Teoría".to_string(), "Tema 1".to_string()],
            filename: "Ejercicios.pdf".to_string(),
            revision: None,
            size: None,
            available_from: None,
            remote_available: true,
            last_seen: String::new(),
        }
    }

    #[test]
    fn default_layout_keeps_full_ev_path() {
        let layout = LibraryLayout::default();
        assert_eq!(
            layout.relative_path(&document()),
            "Inferencia Estadística/Material de Teoría/Tema 1/Ejercicios.pdf"
        );
    }

    #[test]
    fn path_levels_flatten_topics() {
        let layout = LibraryLayout::new("{asignatura}/{ruta:1}");
        assert_eq!(
            layout.relative_path(&document()),
            "Inferencia Estadística/Material de Teoría/Ejercicios.pdf"
        );
    }

    #[test]
    fn ignores_matching_segments() {
        let layout = LibraryLayout::new("{asignatura}/{ruta}")
            .with_ignore_segments(vec!["Tema *".to_string()]);
        assert_eq!(
            layout.relative_path(&document()),
            "Inferencia Estadística/Material de Teoría/Ejercicios.pdf"
        );
    }

    #[test]
    fn academic_year_forms() {
        assert_eq!(
            AcademicYear::extract("202627-Inferencia").unwrap().to_string(),
            "2026-27"
        );
        assert_eq!(
            AcademicYear::extract("2024-2025 Cálculo").unwrap().to_string(),
            "2024-25"
        );
        assert_eq!(
            AcademicYear::extract("2024-25").unwrap().to_string(),
            "2024-25"
        );
        assert!(AcademicYear::extract("1050012").is_none());
    }

    #[test]
    fn unknown_tokens_are_removed() {
        let layout = LibraryLayout::new("{asignatura}/{desconocido}/{ruta}");
        let path = layout.relative_path(&document());
        assert!(!path.contains('{'));
        assert_eq!(
            path,
            "Inferencia Estadística/Material de Teoría/Tema 1/Ejercicios.pdf"
        );
    }

    #[test]
    fn max_depth_flattens_everything() {
        let layout = LibraryLayout::new("{asignatura}/{ruta}").with_max_depth(Some(1));
        assert_eq!(
            layout.relative_path(&document()),
            "Inferencia Estadística/Ejercicios.pdf"
        );
    }
}
