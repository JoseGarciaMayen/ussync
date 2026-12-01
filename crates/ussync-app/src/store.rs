//! Almacenamiento local del PC con SQLite.
//!
//! Guarda catálogo, cursos, registros de descarga y ajustes. La configuración
//! compartida (estructura de carpetas, reglas) vive en `.ussync`, no aquí.

use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use rusqlite::{params, Connection, OptionalExtension};

use ussync_core::model::{Course, Document, DownloadRecord, Source};
use ussync_net::SessionCookies;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("base de datos: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, StoreError>;

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS accounts (
    id TEXT PRIMARY KEY,
    display_name TEXT NOT NULL,
    source TEXT NOT NULL,
    remote_user_id TEXT,
    api_prefix TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    last_used_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS sessions (
    account_id TEXT PRIMARY KEY,
    cookies TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS courses (
    id TEXT PRIMARY KEY,
    account_id TEXT NOT NULL,
    source TEXT NOT NULL DEFAULT 'EV',
    remote_id TEXT NOT NULL,
    name TEXT NOT NULL,
    folder TEXT,
    selected INTEGER NOT NULL DEFAULT 1,
    last_seen TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS documents (
    key TEXT PRIMARY KEY,
    account_id TEXT NOT NULL,
    source TEXT NOT NULL,
    course_id TEXT NOT NULL,
    course_name TEXT NOT NULL,
    course_folder TEXT,
    path TEXT NOT NULL,
    filename TEXT NOT NULL,
    revision TEXT,
    size INTEGER,
    available_from TEXT,
    remote_available INTEGER NOT NULL DEFAULT 1,
    last_seen TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS download_records (
    document_key TEXT PRIMARY KEY,
    revision TEXT,
    relative_path TEXT NOT NULL,
    filename TEXT NOT NULL,
    sha256 TEXT NOT NULL,
    bytes INTEGER NOT NULL,
    result TEXT NOT NULL,
    created_at TEXT NOT NULL,
    missing_since TEXT
);
CREATE TABLE IF NOT EXISTS settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
"#;

pub struct Store {
    connection: Mutex<Connection>,
}

impl Store {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        if let Some(parent) = path.as_ref().parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let connection = Connection::open(path)?;
        connection.busy_timeout(std::time::Duration::from_secs(5))?;
        connection.execute_batch(SCHEMA)?;
        Ok(Self {
            connection: Mutex::new(connection),
        })
    }

    pub fn open_in_memory() -> Result<Self> {
        let connection = Connection::open_in_memory()?;
        connection.execute_batch(SCHEMA)?;
        Ok(Self {
            connection: Mutex::new(connection),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Connection> {
        self.connection.lock().unwrap_or_else(|poison| poison.into_inner())
    }

    pub fn upsert_account(&self, account: &AccountRow) -> Result<()> {
        self.lock().execute(
            "INSERT INTO accounts (id, display_name, source, remote_user_id, api_prefix, created_at, last_used_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(id) DO UPDATE SET display_name=excluded.display_name, source=excluded.source,
               remote_user_id=excluded.remote_user_id, api_prefix=excluded.api_prefix, last_used_at=excluded.last_used_at",
            params![
                account.id,
                account.display_name,
                account.source,
                account.remote_user_id,
                account.api_prefix,
                account.created_at,
                account.last_used_at,
            ],
        )?;
        Ok(())
    }

    pub fn account(&self, id: &str) -> Result<Option<AccountRow>> {
        Ok(self
            .lock()
            .query_row(
                "SELECT id, display_name, source, remote_user_id, api_prefix, created_at, last_used_at
                 FROM accounts WHERE id = ?1",
                params![id],
                |row| {
                    Ok(AccountRow {
                        id: row.get(0)?,
                        display_name: row.get(1)?,
                        source: row.get(2)?,
                        remote_user_id: row.get(3)?,
                        api_prefix: row.get(4)?,
                        created_at: row.get(5)?,
                        last_used_at: row.get(6)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn accounts(&self) -> Result<Vec<AccountRow>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT id, display_name, source, remote_user_id, api_prefix, created_at, last_used_at
             FROM accounts ORDER BY last_used_at DESC",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(AccountRow {
                id: row.get(0)?,
                display_name: row.get(1)?,
                source: row.get(2)?,
                remote_user_id: row.get(3)?,
                api_prefix: row.get(4)?,
                created_at: row.get(5)?,
                last_used_at: row.get(6)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn save_session(&self, account_id: &str, cookies: &SessionCookies) -> Result<()> {
        self.lock().execute(
            "INSERT INTO sessions (account_id, cookies, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(account_id) DO UPDATE SET cookies=excluded.cookies, updated_at=excluded.updated_at",
            params![account_id, serde_json::to_string(cookies)?, now()],
        )?;
        Ok(())
    }

    pub fn session(&self, account_id: &str) -> Result<Option<SessionCookies>> {
        let raw: Option<String> = self
            .lock()
            .query_row(
                "SELECT cookies FROM sessions WHERE account_id = ?1",
                params![account_id],
                |row| row.get(0),
            )
            .optional()?;
        Ok(match raw {
            Some(raw) => Some(serde_json::from_str(&raw)?),
            None => None,
        })
    }

    pub fn replace_courses(&self, account_id: &str, courses: &[Course]) -> Result<()> {
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        transaction.execute("DELETE FROM courses WHERE account_id = ?1", params![account_id])?;
        for course in courses {
            transaction.execute(
                "INSERT INTO courses (id, account_id, source, remote_id, name, folder, selected, last_seen)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(id) DO UPDATE SET source=excluded.source, name=excluded.name, folder=excluded.folder,
                   selected=excluded.selected, last_seen=excluded.last_seen",
                params![
                    course.id,
                    account_id,
                    course.source.as_str(),
                    course.remote_id,
                    course.name,
                    course.folder,
                    course.selected as i64,
                    course.last_seen,
                ],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }

    pub fn courses(&self, account_id: &str) -> Result<Vec<Course>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT id, source, remote_id, name, folder, selected, last_seen
             FROM courses WHERE account_id = ?1 ORDER BY name",
        )?;
        let rows = statement.query_map(params![account_id], |row| {
            Ok(Course {
                id: row.get(0)?,
                source: row.get::<_, String>(1)?.parse_source(),
                remote_id: row.get(2)?,
                name: row.get(3)?,
                folder: row.get(4)?,
                selected: row.get::<_, i64>(5)? != 0,
                last_seen: row.get(6)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn set_course_folder(&self, course_id: &str, folder: Option<&str>) -> Result<()> {
        self.lock()
            .execute(
                "UPDATE courses SET folder = ?2 WHERE id = ?1",
                params![course_id, folder],
            )?;
        Ok(())
    }

    pub fn set_course_selected(&self, course_id: &str, selected: bool) -> Result<()> {
        self.lock().execute(
            "UPDATE courses SET selected = ?2 WHERE id = ?1",
            params![course_id, selected as i64],
        )?;
        Ok(())
    }

    pub fn upsert_documents(&self, account_id: &str, documents: &[Document]) -> Result<()> {
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        for document in documents {
            transaction.execute(
                "INSERT INTO documents (key, account_id, source, course_id, course_name, course_folder,
                    path, filename, revision, size, available_from, remote_available, last_seen)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
                 ON CONFLICT(key) DO UPDATE SET course_name=excluded.course_name, course_folder=excluded.course_folder,
                   path=excluded.path, filename=excluded.filename, revision=excluded.revision, size=excluded.size,
                   available_from=excluded.available_from, remote_available=excluded.remote_available,
                   last_seen=excluded.last_seen",
                params![
                    document.key,
                    account_id,
                    document.source.as_str(),
                    document.course_id,
                    document.course_name,
                    document.course_folder,
                    serde_json::to_string(&document.path)?,
                    document.filename,
                    document.revision,
                    document.size.map(|size| size as i64),
                    document.available_from,
                    document.remote_available as i64,
                    document.last_seen,
                ],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }

    pub fn documents(&self, account_id: &str) -> Result<Vec<Document>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT key, source, course_id, course_name, course_folder, path, filename, revision, size,
                    available_from, remote_available, last_seen
             FROM documents WHERE account_id = ?1 ORDER BY course_name, path, filename",
        )?;
        let rows = statement.query_map(params![account_id], |row| {
            let path: String = row.get(5)?;
            Ok(Document {
                key: row.get(0)?,
                source: row.get::<_, String>(1)?.parse_source(),
                course_id: row.get(2)?,
                course_name: row.get(3)?,
                course_folder: row.get(4)?,
                path: serde_json::from_str(&path).unwrap_or_default(),
                filename: row.get(6)?,
                revision: row.get(7)?,
                size: row.get::<_, Option<i64>>(8)?.map(|size| size as u64),
                available_from: row.get(9)?,
                remote_available: row.get::<_, i64>(10)? != 0,
                last_seen: row.get(11)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn document(&self, key: &str) -> Result<Option<Document>> {
        Ok(self
            .documents_by_key(key)?
            .into_iter()
            .next())
    }

    fn documents_by_key(&self, key: &str) -> Result<Vec<Document>> {
        let all = self.documents_all()?;
        Ok(all.into_iter().filter(|document| document.key == key).collect())
    }

    fn documents_all(&self) -> Result<Vec<Document>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT key, source, course_id, course_name, course_folder, path, filename, revision, size,
                    available_from, remote_available, last_seen FROM documents",
        )?;
        let rows = statement.query_map([], |row| {
            let path: String = row.get(5)?;
            Ok(Document {
                key: row.get(0)?,
                source: row.get::<_, String>(1)?.parse_source(),
                course_id: row.get(2)?,
                course_name: row.get(3)?,
                course_folder: row.get(4)?,
                path: serde_json::from_str(&path).unwrap_or_default(),
                filename: row.get(6)?,
                revision: row.get(7)?,
                size: row.get::<_, Option<i64>>(8)?.map(|size| size as u64),
                available_from: row.get(9)?,
                remote_available: row.get::<_, i64>(10)? != 0,
                last_seen: row.get(11)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn latest_record(&self, key: &str) -> Result<Option<DownloadRecord>> {
        Ok(self
            .lock()
            .query_row(
                "SELECT document_key, revision, relative_path, filename, sha256, bytes, result, created_at, missing_since
                 FROM download_records WHERE document_key = ?1",
                params![key],
                map_record,
            )
            .optional()?)
    }

    pub fn records(&self) -> Result<Vec<DownloadRecord>> {
        let connection = self.lock();
        let mut statement = connection.prepare(
            "SELECT document_key, revision, relative_path, filename, sha256, bytes, result, created_at, missing_since
             FROM download_records",
        )?;
        let rows = statement.query_map([], map_record)?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn record_download(&self, record: &DownloadRecord) -> Result<()> {
        self.lock().execute(
            "INSERT INTO download_records (document_key, revision, relative_path, filename, sha256, bytes, result, created_at, missing_since)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(document_key) DO UPDATE SET revision=excluded.revision, relative_path=excluded.relative_path,
               filename=excluded.filename, sha256=excluded.sha256, bytes=excluded.bytes, result=excluded.result,
               created_at=excluded.created_at, missing_since=excluded.missing_since",
            params![
                record.document_key,
                record.revision,
                record.relative_path,
                record.filename,
                record.sha256,
                record.bytes as i64,
                record.result,
                record.created_at,
                record.missing_since,
            ],
        )?;
        Ok(())
    }

    pub fn update_download_link(&self, key: &str, relative_path: &str, filename: &str) -> Result<()> {
        self.lock().execute(
            "UPDATE download_records SET relative_path = ?2, filename = ?3, missing_since = NULL
             WHERE document_key = ?1",
            params![key, relative_path, filename],
        )?;
        Ok(())
    }

    pub fn mark_missing(&self, key: &str, since: &str) -> Result<()> {
        self.lock().execute(
            "UPDATE download_records SET missing_since = COALESCE(missing_since, ?2)
             WHERE document_key = ?1",
            params![key, since],
        )?;
        Ok(())
    }

    pub fn clear_missing(&self, key: &str) -> Result<()> {
        self.lock().execute(
            "UPDATE download_records SET missing_since = NULL WHERE document_key = ?1",
            params![key],
        )?;
        Ok(())
    }

    pub fn delete_record(&self, key: &str) -> Result<()> {
        self.lock()
            .execute("DELETE FROM download_records WHERE document_key = ?1", params![key])?;
        Ok(())
    }

    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .lock()
            .query_row("SELECT value FROM settings WHERE key = ?1", params![key], |row| {
                row.get(0)
            })
            .optional()?)
    }

    pub fn put_setting(&self, key: &str, value: &str) -> Result<()> {
        self.lock().execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![key, value],
        )?;
        Ok(())
    }
}

fn map_record(row: &rusqlite::Row<'_>) -> rusqlite::Result<DownloadRecord> {
    Ok(DownloadRecord {
        document_key: row.get(0)?,
        revision: row.get(1)?,
        relative_path: row.get(2)?,
        filename: row.get(3)?,
        sha256: row.get(4)?,
        bytes: row.get::<_, i64>(5)? as u64,
        result: row.get(6)?,
        created_at: row.get(7)?,
        missing_since: row.get(8)?,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountRow {
    pub id: String,
    pub display_name: String,
    pub source: String,
    pub remote_user_id: Option<String>,
    pub api_prefix: String,
    pub created_at: String,
    pub last_used_at: String,
}

/// Convierte el texto de la base de datos al enum de origen.
pub trait ParseSource {
    fn parse_source(self) -> Source;
}

impl ParseSource for String {
    fn parse_source(self) -> Source {
        match self.as_str() {
            "SEVIUS" => Source::Sevius,
            _ => Source::Ev,
        }
    }
}

pub fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn document(key: &str) -> Document {
        Document {
            key: key.to_string(),
            source: Source::Ev,
            course_id: "c1".to_string(),
            course_name: "202627-Inferencia".to_string(),
            course_folder: Some("Inferencia".to_string()),
            path: vec!["Tema 1".to_string()],
            filename: "Tema1.pdf".to_string(),
            revision: Some("r1".to_string()),
            size: Some(10),
            available_from: None,
            remote_available: true,
            last_seen: now(),
        }
    }

    fn record(key: &str) -> DownloadRecord {
        DownloadRecord {
            document_key: key.to_string(),
            revision: Some("r1".to_string()),
            relative_path: "Inferencia/Tema1.pdf".to_string(),
            filename: "Tema1.pdf".to_string(),
            sha256: "abc".to_string(),
            bytes: 10,
            result: "DOWNLOADED".to_string(),
            created_at: now(),
            missing_since: None,
        }
    }

    #[test]
    fn documents_roundtrip() {
        let store = Store::open_in_memory().unwrap();
        store
            .upsert_documents("acc", &[document("ev:c1:x:y")])
            .unwrap();
        let loaded = store.documents("acc").unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].path, vec!["Tema 1".to_string()]);
        assert_eq!(loaded[0].source, Source::Ev);
    }

    #[test]
    fn records_update_and_missing() {
        let store = Store::open_in_memory().unwrap();
        store.record_download(&record("ev:c1:x:y")).unwrap();
        store.mark_missing("ev:c1:x:y", "2026-01-01T00:00:00Z").unwrap();
        let missing = store.latest_record("ev:c1:x:y").unwrap().unwrap();
        assert_eq!(missing.missing_since.as_deref(), Some("2026-01-01T00:00:00Z"));
        store
            .update_download_link("ev:c1:x:y", "Otro/Tema1.pdf", "Tema1.pdf")
            .unwrap();
        let fixed = store.latest_record("ev:c1:x:y").unwrap().unwrap();
        assert_eq!(fixed.relative_path, "Otro/Tema1.pdf");
        assert!(fixed.missing_since.is_none());
    }

    #[test]
    fn courses_roundtrip() {
        let store = Store::open_in_memory().unwrap();
        let course = Course {
            id: "c1".to_string(),
            source: Source::Ev,
            remote_id: "r1".to_string(),
            name: "Inferencia".to_string(),
            folder: None,
            selected: true,
            last_seen: now(),
        };
        store.replace_courses("acc", std::slice::from_ref(&course)).unwrap();
        let courses = store.courses("acc").unwrap();
        assert_eq!(courses.len(), 1);
        assert!(courses[0].selected);
    }
}
