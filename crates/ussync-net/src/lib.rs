//! Clientes de red compartidos por el PC y, en el futuro, por otras plataformas.
//!
//! Este crate encapsula el acceso a Enseñanza Virtual (Blackboard) y a SEVIUS.
//! No conoce Tauri ni Android: recibe cookies ya obtenidas por el mecanismo de
//! login de cada plataforma.

pub mod cookies;
pub mod ev;
pub mod sevius;

pub use cookies::SessionCookies;
pub use ev::{
    EvClient, EvCourse, EvDocument, EvUser, ProfileResult, ScanOptions,
};
pub use sevius::{
    automatic_subject_match, normalize_subject_name, SeviusClient, SeviusSubject, TeachingDocument,
};
