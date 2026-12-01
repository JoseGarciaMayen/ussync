//! Lógica de la app de escritorio de USSync.
//!
//! Este crate une el núcleo (`ussync-core`), los clientes de red
//! (`ussync-net`) y el almacenamiento local. No depende de Tauri, de modo que
//! los comandos de la interfaz solo tienen que adaptar tipos.

pub mod store;
pub mod sync;

pub use store::{AccountRow, Store, StoreError};
pub use sync::{
    PlanAction, PlanItem, ReconcileSummary, ReorganizeEntry, ReorganizeSummary, SyncEngine,
    SyncError,
};

/// Identificador de dispositivo estable a partir de una ruta de configuración.
pub fn device_id_for(name: &str) -> String {
    let normalized = ussync_core::names::normalize(name);
    if normalized.is_empty() {
        "pc".to_string()
    } else {
        normalized
    }
}

/// Descubre la configuración de usuario por plataforma.
pub fn default_data_dir() -> std::path::PathBuf {
    if let Ok(value) = std::env::var("XDG_CONFIG_HOME") {
        if !value.trim().is_empty() {
            return std::path::PathBuf::from(value).join("ussync");
        }
    }
    if cfg!(windows) {
        if let Ok(value) = std::env::var("APPDATA") {
            return std::path::PathBuf::from(value).join("USSync");
        }
    }
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_default();
    std::path::PathBuf::from(home).join(".config").join("ussync")
}
