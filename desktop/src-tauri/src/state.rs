use std::path::{Path, PathBuf};
use std::sync::Arc;

use ussync_app::store::{AccountRow, Store};
use ussync_app::sync::SyncEngine;

use crate::dto::{AccountDto, LayoutDto, StatusDto};
use ussync_core::layout::LibraryLayout;
use ussync_core::manifest::account_id_for_remote;

#[derive(Clone)]
pub struct AppState {
    pub store: Arc<Store>,
    pub data_dir: PathBuf,
}

impl AppState {
    pub fn open(data_dir: PathBuf) -> Result<Self, String> {
        std::fs::create_dir_all(&data_dir).map_err(|error| error.to_string())?;
        let store = Store::open(data_dir.join("ussync.db")).map_err(|error| error.to_string())?;
        Ok(Self {
            store: Arc::new(store),
            data_dir,
        })
    }

    pub fn device_id(&self) -> String {
        if let Ok(Some(value)) = self.store.setting("device_id") {
            if !value.trim().is_empty() {
                return value;
            }
        }
        let host = std::env::var("COMPUTERNAME")
            .or_else(|_| std::env::var("HOSTNAME"))
            .unwrap_or_default();
        let base = if host.trim().is_empty() {
            "pc".to_string()
        } else {
            host.trim().to_string()
        };
        let id = format!(
            "{}-{}",
            ussync_app::device_id_for(&base),
            account_id_for_remote("device", &base)
        );
        let _ = self.store.put_setting("device_id", &id);
        id
    }

    pub fn account_id(&self) -> Option<String> {
        self.store
            .setting("account_id")
            .ok()
            .flatten()
            .filter(|value| !value.trim().is_empty())
    }

    pub fn library_root(&self) -> Option<PathBuf> {
        self.store
            .setting("library_root")
            .ok()
            .flatten()
            .map(PathBuf::from)
            .filter(|path| !path.as_os_str().is_empty())
    }

    pub fn set_library_root(&self, path: &Path) -> Result<(), String> {
        self.store
            .put_setting("library_root", &path.to_string_lossy())
            .map_err(|error| error.to_string())
    }

    pub fn current_account(&self) -> Option<AccountRow> {
        let id = self.account_id()?;
        self.store.account(&id).ok().flatten()
    }

    pub fn engine(&self, library_root: &Path) -> Option<SyncEngine> {
        let account_id = self.account_id()?;
        Some(SyncEngine::new(
            self.store.clone(),
            account_id,
            self.device_id(),
            library_root.to_path_buf(),
        ))
    }

    pub fn session_ok(&self) -> bool {
        self.store
            .setting("session_state")
            .ok()
            .flatten()
            .as_deref()
            == Some("CONNECTED")
    }

    pub fn set_session_state(&self, state: &str) {
        let _ = self.store.put_setting("session_state", state);
    }

    pub fn layout(&self) -> LibraryLayout {
        match self.library_root() {
            Some(root) => self
                .engine(&root)
                .map(|engine| engine.layout())
                .unwrap_or_default(),
            None => LibraryLayout::default(),
        }
    }

    pub fn status(&self) -> Result<StatusDto, String> {        let account = self.current_account().map(|account| AccountDto {
            id: account.id,
            display_name: account.display_name,
            source: account.source,
        });
        let layout: LayoutDto = self.layout().into();
        let (documents, courses, downloaded) = match self.account_id() {
            Some(account_id) => (
                self.store.documents(&account_id).map(|items| items.len()).unwrap_or(0),
                self.store.courses(&account_id).map(|items| items.len()).unwrap_or(0),
                self.store.records().map(|items| items.len()).unwrap_or(0),
            ),
            None => (0, 0, 0),
        };
        let pending = match self.library_root().and_then(|root| self.engine(&root)) {
            Some(engine) => engine
                .plan()
                .map(|items| {
                    items
                        .into_iter()
                        .filter(|item| {
                            matches!(
                                item.action,
                                ussync_app::sync::PlanAction::New
                                    | ussync_app::sync::PlanAction::Update
                                    | ussync_app::sync::PlanAction::Missing
                            )
                        })
                        .count()
                })
                .unwrap_or(0),
            None => 0,
        };
        Ok(StatusDto {
            account,
            device_id: self.device_id(),
            library_root: self
                .library_root()
                .map(|path| path.to_string_lossy().to_string()),
            layout,
            documents,
            courses,
            downloaded,
            pending,
            session_ok: self.session_ok(),
        })
    }
}
