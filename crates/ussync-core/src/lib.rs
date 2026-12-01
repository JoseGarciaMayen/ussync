//! Núcleo compartido de USSync.
//!
//! Este crate no depende de Android, Tauri ni de ninguna interfaz. Contiene las
//! reglas que deben ser idénticas en el PC y en el móvil: nombres seguros,
//! estructura de carpetas, manifiesto de cuenta, índice de biblioteca,
//! reconciliación de archivos movidos y publicación de descargas.

pub mod hash;
pub mod index;
pub mod layout;
pub mod manifest;
pub mod model;
pub mod names;
pub mod publish;
pub mod reconcile;
pub mod rules;

pub use hash::{sha256_file, sha256_reader};
pub use index::{LibraryFile, LibraryIndex};
pub use layout::{AcademicYear, LibraryLayout, LayoutPreview};
pub use manifest::{
    AccountConfig, CatalogSnapshot, Claim, DevicePresence, ManifestStore, PresenceEntry,
};
pub use model::{
    Account, ChangeKind, Course, Document, DownloadAction, DownloadRecord, LocalFileState, Rule,
    Source,
};
pub use publish::{Publication, PublishError, Publisher};
pub use reconcile::{MatchKind, ReconcileError, ReconcileResult, Reconciler};
