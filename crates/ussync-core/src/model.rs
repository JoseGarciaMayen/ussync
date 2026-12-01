use serde::{Deserialize, Serialize};

/// Origen del documento.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Source {
    Ev,
    Sevius,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Source::Ev => "EV",
            Source::Sevius => "SEVIUS",
        }
    }
}

impl std::fmt::Display for Source {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// Una cuenta universitaria. El identificador se deriva del id remoto de EV,
/// nunca de las credenciales.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub id: String,
    pub display_name: String,
    pub source: Source,
    pub remote_user_id: Option<String>,
    pub created_at: String,
    pub last_used_at: String,
}

/// Asignatura conocida.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Course {
    pub id: String,
    pub source: Source,
    pub remote_id: String,
    pub name: String,
    pub folder: Option<String>,
    pub selected: bool,
    pub last_seen: String,
}

/// Documento remoto, independiente de dónde esté descargado.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Document {
    pub key: String,
    pub source: Source,
    /// Identificador de la asignatura dentro de la fuente.
    pub course_id: String,
    /// Nombre completo publicado por la plataforma.
    pub course_name: String,
    /// Carpeta elegida por el usuario para la asignatura.
    pub course_folder: Option<String>,
    /// Ruta de carpetas publicada por la plataforma, sin el nombre del archivo.
    pub path: Vec<String>,
    pub filename: String,
    pub revision: Option<String>,
    pub size: Option<u64>,
    pub available_from: Option<String>,
    pub remote_available: bool,
    pub last_seen: String,
}

impl Document {
    /// Clave de origen usada por la plantilla `{origen}`.
    pub fn source_key(&self) -> &'static str {
        self.source.as_str()
    }
}

/// Registro de una descarga concreta en un dispositivo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DownloadRecord {
    pub document_key: String,
    pub revision: Option<String>,
    /// Ruta relativa a la raíz de la biblioteca.
    pub relative_path: String,
    pub filename: String,
    pub sha256: String,
    pub bytes: u64,
    pub result: String,
    pub created_at: String,
    /// Primer escaneo en el que el archivo no apareció.
    pub missing_since: Option<String>,
}

/// Estado de un archivo publicado en la biblioteca local.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalFileState {
    pub relative_path: String,
    pub filename: String,
    pub sha256: String,
    pub bytes: u64,
}

/// Clase de cambio detectada al comparar el catálogo remoto.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChangeKind {
    New,
    Updated,
    Unchanged,
    Removed,
}

/// Acción que puede aplicar una regla.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DownloadAction {
    AutoDownload,
    Ask,
    Ignore,
    NotifyOnly,
}

impl DownloadAction {
    pub fn as_str(self) -> &'static str {
        match self {
            DownloadAction::AutoDownload => "AUTO_DOWNLOAD",
            DownloadAction::Ask => "ASK",
            DownloadAction::Ignore => "IGNORE",
            DownloadAction::NotifyOnly => "NOTIFY_ONLY",
        }
    }
}

/// Regla de descarga ordenada por prioridad.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    pub id: String,
    pub priority: i64,
    pub source: Option<Source>,
    pub course_id: Option<String>,
    pub path_prefix: Option<String>,
    pub extension: Option<String>,
    pub name_contains: Option<String>,
    pub min_size: Option<u64>,
    pub max_size: Option<u64>,
    pub change_kind: Option<ChangeKind>,
    pub action: DownloadAction,
    pub enabled: bool,
    pub created_at: String,
}
