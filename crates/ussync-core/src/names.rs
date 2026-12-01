use unicode_normalization::char::is_combining_mark;
use unicode_normalization::UnicodeNormalization;

/// Caracteres que SAF, Windows, macOS y Syncthing no aceptan en un nombre.
const ILLEGAL: &[char] = &['\\', '/', ':', '*', '?', '"', '<', '>', '|'];

const MAX_SEGMENT_CHARS: usize = 120;

/// Nombres reservados por Windows, sin extensión.
const WINDOWS_RESERVED: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Quita acentos, puntuación y mayúsculas para comparar nombres de archivo.
pub fn normalize(text: &str) -> String {
    text.nfd()
        .filter(|character| !is_combining_mark(*character))
        .flat_map(char::to_lowercase)
        .filter(|character| character.is_ascii_alphanumeric())
        .collect()
}

/// Convierte un nombre de archivo en uno seguro para SAF, Windows y Syncthing.
pub fn safe_name(name: &str) -> String {
    let replaced: String = name
        .chars()
        .map(|character| if ILLEGAL.contains(&character) { '-' } else { character })
        .collect();
    let trimmed = replaced.trim();
    if trimmed.is_empty() {
        return "Sin título".to_string();
    }
    let limited: String = trimmed.chars().take(MAX_SEGMENT_CHARS).collect();
    disambiguate_windows(&limited)
}

/// Sanea un nivel de carpeta. Puede devolver cadena vacía para que la plantilla
/// omita el nivel en lugar de crear una carpeta llamada "Sin título".
pub fn sanitize_segment(segment: &str) -> String {
    let replaced: String = segment
        .trim()
        .chars()
        .map(|character| if ILLEGAL.contains(&character) { '-' } else { character })
        .collect();
    let trimmed = replaced.trim().trim_end_matches([' ', '.']);
    // Las carpetas ocultas no se indexan, así que una plantilla nunca debe
    // colocar la biblioteca dentro de una por accidente.
    let visible = trimmed.trim_start_matches('.');
    if visible.is_empty() || visible == "." || visible == ".." {
        return String::new();
    }
    let limited: String = visible.chars().take(MAX_SEGMENT_CHARS).collect();
    disambiguate_windows(limited.trim())
}

fn disambiguate_windows(name: &str) -> String {
    let stem = name.split('.').next().unwrap_or(name).trim().to_uppercase();
    if WINDOWS_RESERVED.contains(&stem.as_str()) {
        format!("_{name}")
    } else {
        name.to_string()
    }
}

/// Comprueba si dos rutas relativas representan el mismo archivo. En Windows y
/// macOS el sistema de archivos suele ignorar mayúsculas, y Syncthing puede
/// sincronizar entre sistemas con reglas distintas. Comparamos sin distinguir
/// mayúsculas para ser conservadores.
pub fn same_relative_path(left: &str, right: &str) -> bool {
    left.replace('\\', "/").eq_ignore_ascii_case(&right.replace('\\', "/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_removes_accents_and_punctuation() {
        assert_eq!(normalize("Inferencia Estadística.pdf"), "inferenciaestadisticapdf");
        assert_eq!(normalize("Tema 2 - Bloque I.pdf"), "tema2bloqueipdf");
    }

    #[test]
    fn safe_name_replaces_illegal_characters() {
        assert_eq!(safe_name("Tema: 1/2?.pdf"), "Tema- 1-2-.pdf");
        assert_eq!(safe_name("   "), "Sin título");
    }

    #[test]
    fn sanitize_segment_omits_empty_and_hidden_levels() {
        assert_eq!(sanitize_segment("Material de Teoría"), "Material de Teoría");
        assert_eq!(sanitize_segment("  ..  "), "");
        assert_eq!(sanitize_segment(".oculta"), "oculta");
        assert_eq!(sanitize_segment("CON"), "_CON");
    }

    #[test]
    fn paths_compare_without_case() {
        assert!(same_relative_path("TAI/Tema1.pdf", "tai/tema1.pdf"));
        assert!(!same_relative_path("TAI/Tema1.pdf", "TAI/Tema2.pdf"));
    }
}
