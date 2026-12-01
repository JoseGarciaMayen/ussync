use std::path::{Path, PathBuf};
use std::time::Duration;

use tauri::State;
use tauri_plugin_dialog::DialogExt;

use ussync_app::store::{now, AccountRow};
use ussync_app::sync::SyncEngine;
use ussync_core::layout::{FolderLink, LibraryLayout};
use ussync_core::manifest::account_id_for_remote;
use ussync_core::model::Source;
use ussync_net::ev::{EvClient, EvCourse, EvUser, ProfileResult};
use ussync_net::SessionCookies;

use crate::dto::{CourseDto, LayoutDto, ScanResultDto, StatusDto, TreeDirDto, TreeFileDto};
use crate::login;
use crate::state::AppState;

type CommandResult<T> = Result<T, String>;

fn session_cookies(state: &AppState) -> CommandResult<SessionCookies> {
    let account_id = state
        .account_id()
        .ok_or_else(|| "Inicia sesión primero.".to_string())?;
    state
        .store
        .session(&account_id)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "No hay ninguna sesión guardada.".to_string())
}

fn user_from_account(account: &AccountRow) -> EvUser {
    EvUser {
        id: account.remote_user_id.clone().unwrap_or_else(|| account.id.clone()),
        display_name: account.display_name.clone(),
        api_prefix: if account.api_prefix.trim().is_empty() {
            "/learn/api/public/v1".to_string()
        } else {
            account.api_prefix.clone()
        },
    }
}

fn require_engine(state: &AppState) -> CommandResult<SyncEngine> {
    let root = state
        .library_root()
        .ok_or_else(|| "Elige primero una carpeta de biblioteca en Ajustes.".to_string())?;
    state
        .engine(&root)
        .ok_or_else(|| "Inicia sesión primero.".to_string())
}

fn temp_dir(state: &AppState) -> PathBuf {
    let dir = state.data_dir.join("tmp");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

#[tauri::command]
pub async fn status(state: State<'_, AppState>) -> CommandResult<StatusDto> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || state.status())
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn login(state: State<'_, AppState>) -> CommandResult<StatusDto> {
    let profile_dir = state.data_dir.join("login-profile");
    let _ = std::fs::remove_dir_all(&profile_dir);
    let (cookies, user) = login::interactive_login(&profile_dir, Duration::from_secs(300))
        .await
        .map_err(|error| error.to_string())?;
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let account_id = account_id_for_remote("EV", &user.id);
        let account = AccountRow {
            id: account_id.clone(),
            display_name: user.display_name.clone(),
            source: "EV".to_string(),
            remote_user_id: Some(user.id.clone()),
            api_prefix: user.api_prefix.clone(),
            created_at: now(),
            last_used_at: now(),
        };
        state
            .store
            .upsert_account(&account)
            .map_err(|error| error.to_string())?;
        state
            .store
            .save_session(&account_id, &cookies)
            .map_err(|error| error.to_string())?;
        state
            .store
            .put_setting("account_id", &account_id)
            .map_err(|error| error.to_string())?;
        state.set_session_state("CONNECTED");
        state.status()
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn logout(state: State<'_, AppState>) -> CommandResult<()> {
    state.set_session_state("EXPIRED");
    let _ = std::fs::remove_dir_all(state.data_dir.join("login-profile"));
    if let Some(account_id) = state.account_id() {
        let _ = state
            .store
            .save_session(&account_id, &SessionCookies::default());
    }
    Ok(())
}

#[tauri::command]
pub async fn verify_session(state: State<'_, AppState>) -> CommandResult<bool> {
    let cookies = match session_cookies(&state) {
        Ok(cookies) => cookies,
        Err(_) => {
            state.set_session_state("EXPIRED");
            return Ok(false);
        }
    };
    let valid = matches!(
        EvClient::new(cookies).verify().await,
        ProfileResult::Valid(_)
    );
    state.set_session_state(if valid { "CONNECTED" } else { "EXPIRED" });
    Ok(valid)
}

fn course_to_dto(course: ussync_core::model::Course) -> CourseDto {
    let academic_start = ussync_core::layout::AcademicYear::extract(&course.name)
        .or_else(|| ussync_core::layout::AcademicYear::extract(&course.remote_id))
        .and_then(|year| year.start_year());
    let is_current_academic =
        ussync_core::layout::AcademicYear::is_current(&course.name, &course.remote_id);
    CourseDto {
        id: course.id,
        name: course.name,
        folder: course.folder,
        selected: course.selected,
        academic_start,
        is_current_academic,
    }
}

#[tauri::command]
pub async fn refresh_courses(state: State<'_, AppState>) -> CommandResult<Vec<CourseDto>> {
    let cookies = session_cookies(&state)?;
    let account = state
        .current_account()
        .ok_or_else(|| "Inicia sesión primero.".to_string())?;
    let user = user_from_account(&account);
    let client = EvClient::new(cookies);
    let courses = ussync_app::sync::refresh_courses(
        &state.store,
        &account.id,
        &client,
        &user,
        Source::Ev,
    )
    .await
    .map_err(|error| error.to_string())?;
    Ok(courses.into_iter().map(course_to_dto).collect())
}

#[tauri::command]
pub async fn list_courses(state: State<'_, AppState>) -> CommandResult<Vec<CourseDto>> {
    let Some(account_id) = state.account_id() else {
        return Ok(Vec::new());
    };
    let courses = state
        .store
        .courses(&account_id)
        .map_err(|error| error.to_string())?;
    Ok(courses.into_iter().map(course_to_dto).collect())
}

#[tauri::command]
pub async fn set_course_folder(
    state: State<'_, AppState>,
    id: String,
    folder: Option<String>,
) -> CommandResult<()> {
    state
        .store
        .set_course_folder(&id, folder.as_deref())
        .map_err(|error| error.to_string())?;
    if let Some(engine) = state.library_root().and_then(|root| state.engine(&root)) {
        engine
            .save_course_folder(&id, folder)
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[tauri::command]
pub async fn set_course_selected(
    state: State<'_, AppState>,
    id: String,
    selected: bool,
) -> CommandResult<()> {
    state
        .store
        .set_course_selected(&id, selected)
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn scan(state: State<'_, AppState>) -> CommandResult<ScanResultDto> {
    let cookies = session_cookies(&state)?;
    let account = state
        .current_account()
        .ok_or_else(|| "Inicia sesión primero.".to_string())?;
    let user = user_from_account(&account);
    let client = EvClient::new(cookies);
    let mut stored_courses = state
        .store
        .courses(&account.id)
        .map_err(|error| error.to_string())?;
    if stored_courses.is_empty() {
        stored_courses = ussync_app::sync::refresh_courses(
            &state.store,
            &account.id,
            &client,
            &user,
            Source::Ev,
        )
        .await
        .map_err(|error| error.to_string())?;
    }
    let courses = stored_courses
        .into_iter()
        .filter(|course| course.selected)
        .collect::<Vec<_>>();

    let scan_futs = courses.iter().map(|course| {
        let ev_course = EvCourse {
            id: course.id.clone(),
            name: course.name.clone(),
            course_id: course.remote_id.clone(),
            folder: course.folder.clone(),
        };
        let client_ref = &client;
        let user_ref = &user;
        async move { client_ref.scan_course(user_ref, &ev_course, &|_| {}).await }
    });
    let scan_results = futures_util::future::join_all(scan_futs).await;
    let mut documents = Vec::new();
    let mut scanned = 0usize;
    let mut forbidden_count = 0usize;
    for res in scan_results {
        match res {
            Ok(found) => {
                documents.extend(found);
                scanned += 1;
            }
            Err(ussync_net::ev::EvError::Forbidden) => {
                forbidden_count += 1;
            }
            Err(error) => return Err(error.to_string()),
        }
    }
    if scanned == 0 && forbidden_count > 0 {
        return Err("Enseñanza Virtual ha denegado el acceso a las asignaturas seleccionadas. Prueba a renovar la sesión.".to_string());
    }
    state
        .store
        .upsert_documents(&account.id, &documents)
        .map_err(|error| error.to_string())?;
    Ok(ScanResultDto {
        documents: documents.len(),
        courses: scanned,
    })
}

#[tauri::command]
pub async fn plan(state: State<'_, AppState>) -> CommandResult<Vec<ussync_app::sync::PlanItem>> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let Some(engine) = state.library_root().and_then(|root| state.engine(&root)) else {
            return Ok(Vec::new());
        };
        engine.plan().map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn reconcile(
    state: State<'_, AppState>,
) -> CommandResult<ussync_app::sync::ReconcileSummary> {
    let engine = require_engine(&state)?;
    engine.reconcile().map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn download_pending(state: State<'_, AppState>) -> CommandResult<usize> {
    let engine = require_engine(&state)?;
    let cookies = session_cookies(&state)?;
    let account = state
        .current_account()
        .ok_or_else(|| "Inicia sesión primero.".to_string())?;
    let user = user_from_account(&account);
    let client = EvClient::new(cookies);
    let report = engine
        .download_pending(&client, &user, &temp_dir(&state), &|_, _| {})
        .await
        .map_err(|error| error.to_string())?;
    if !report.failed.is_empty() {
        let detail = report
            .failed
            .iter()
            .map(|(name, error)| format!("{name}: {error}"))
            .collect::<Vec<_>>()
            .join("; ");
        return Err(format!(
            "Descargados {}, con {} fallos: {}",
            report.downloaded,
            report.failed.len(),
            detail
        ));
    }
    Ok(report.downloaded)
}

#[tauri::command]
pub async fn download_one(state: State<'_, AppState>, key: String) -> CommandResult<()> {
    let engine = require_engine(&state)?;
    let cookies = session_cookies(&state)?;
    let account = state
        .current_account()
        .ok_or_else(|| "Inicia sesión primero.".to_string())?;
    let user = user_from_account(&account);
    let document = state
        .store
        .document(&key)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "El documento ya no está en el catálogo.".to_string())?;
    let client = EvClient::new(cookies);
    engine
        .download_ev(&client, &user, &document, &temp_dir(&state))
        .await
        .map_err(|error| error.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn get_layout(state: State<'_, AppState>) -> CommandResult<LayoutDto> {
    Ok(state.layout().into())
}

#[tauri::command]
pub async fn set_layout(state: State<'_, AppState>, layout: LayoutDto) -> CommandResult<()> {
    let engine = require_engine(&state)?;
    engine
        .save_layout(&LibraryLayout::from(layout))
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn preview_layout(
    state: State<'_, AppState>,
    template: String,
    ignore_segments: Option<Vec<String>>,
    max_depth: Option<usize>,
) -> CommandResult<Vec<String>> {
    let layout = LibraryLayout::new(template)
        .with_ignore_segments(ignore_segments.unwrap_or_default())
        .with_max_depth(max_depth);
    let documents = state
        .account_id()
        .and_then(|account_id| state.store.documents(&account_id).ok())
        .unwrap_or_default();
    let mut samples = documents
        .into_iter()
        .map(|document| layout.relative_path(&document))
        .collect::<Vec<_>>();
    if samples.is_empty() {
        let sample_docs = vec![
            ussync_core::model::Document {
                key: "sample-1".to_string(),
                source: Source::Ev,
                course_id: "c1".to_string(),
                course_name: "TAI".to_string(),
                course_folder: None,
                path: vec!["Material de Teoría".to_string(), "Tema 1".to_string()],
                filename: "Tema1.pdf".to_string(),
                revision: None,
                size: None,
                available_from: None,
                remote_available: true,
                last_seen: String::new(),
            },
            ussync_core::model::Document {
                key: "sample-2".to_string(),
                source: Source::Ev,
                course_id: "c1".to_string(),
                course_name: "TAI".to_string(),
                course_folder: None,
                path: vec!["Exámenes".to_string()],
                filename: "Parcial 1.pdf".to_string(),
                revision: None,
                size: None,
                available_from: None,
                remote_available: true,
                last_seen: String::new(),
            },
        ];
        samples = sample_docs
            .iter()
            .map(|document| layout.relative_path(document))
            .collect();
    }
    samples.sort();
    samples.dedup();
    samples.truncate(12);
    Ok(samples)
}

#[tauri::command]
pub async fn pick_library_root(app: tauri::AppHandle) -> CommandResult<Option<String>> {
    let picked = tokio::task::spawn_blocking(move || app.dialog().file().blocking_pick_folder())
        .await
        .map_err(|error| error.to_string())?;
    let Some(path) = picked else {
        return Ok(None);
    };
    let path = path.into_path().map_err(|error| error.to_string())?;
    Ok(Some(path.to_string_lossy().to_string()))
}

#[tauri::command]
pub async fn set_library_root(
    state: State<'_, AppState>,
    path: String,
) -> CommandResult<StatusDto> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let path = PathBuf::from(path);
        state.set_library_root(&path)?;
        if let Some(engine) = state.engine(&path) {
            let _ = engine.manifest().ensure();
        }
        state.status()
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn reorganize(
    state: State<'_, AppState>,
    apply: bool,
) -> CommandResult<ussync_app::sync::ReorganizeSummary> {
    let engine = require_engine(&state)?;
    engine.reorganize(apply).map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn tree(state: State<'_, AppState>) -> CommandResult<Option<TreeDirDto>> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let Some(root) = state.library_root() else {
            return Ok(None);
        };
        let index = match state.engine(&root) {
            Some(engine) => engine.index().map_err(|error| error.to_string())?,
            None => ussync_core::index::LibraryIndex::scan(&root).map_err(|error| error.to_string())?,
        };
        Ok(Some(TreeDirDto {
            name: String::new(),
            path: String::new(),
            directories: build_tree(&index, ""),
            files: index.file_count_in(""),
            file_items: files_in(&index, ""),
        }))
    })
    .await
    .map_err(|error| error.to_string())?
}

fn files_in(index: &ussync_core::index::LibraryIndex, parent: &str) -> Vec<TreeFileDto> {
    let mut items: Vec<TreeFileDto> = index
        .files
        .iter()
        .filter(|file| parent_of(&file.relative_path) == parent)
        .map(|file| TreeFileDto {
            name: file.name.clone(),
            relative_path: file.relative_path.clone(),
            size: file.size,
        })
        .collect();
    items.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    items
}

fn build_tree(
    index: &ussync_core::index::LibraryIndex,
    parent: &str,
) -> Vec<TreeDirDto> {
    let mut dirs: Vec<TreeDirDto> = index
        .directories
        .iter()
        .filter(|directory| {
            !directory.relative_path.is_empty() && parent_of(&directory.relative_path) == parent
        })
        .map(|directory| TreeDirDto {
            name: directory.name.clone(),
            path: directory.relative_path.clone(),
            directories: build_tree(index, &directory.relative_path),
            files: index.file_count_in(&directory.relative_path),
            file_items: files_in(index, &directory.relative_path),
        })
        .collect();
    dirs.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    dirs
}

fn parent_of(path: &str) -> &str {
    path.rsplit_once('/').map(|(parent, _)| parent).unwrap_or("")
}

#[tauri::command]
pub async fn open_path(path: String) -> CommandResult<()> {
    open_with_system(Path::new(&path), false)
}

#[tauri::command]
pub async fn reveal_path(path: String) -> CommandResult<()> {
    open_with_system(Path::new(&path), true)
}

fn open_with_system(path: &Path, reveal: bool) -> CommandResult<()> {
    #[cfg(target_os = "linux")]
    {
        let target = if reveal {
            path.parent().unwrap_or(path)
        } else {
            path
        };
        std::process::Command::new("xdg-open")
            .arg(target)
            .spawn()
            .map_err(|error| error.to_string())?;
    }
    #[cfg(target_os = "macos")]
    {
        let mut command = std::process::Command::new("open");
        if reveal {
            command.arg("-R");
        }
        command.arg(path).spawn().map_err(|error| error.to_string())?;
    }
    #[cfg(target_os = "windows")]
    {
        if reveal {
            std::process::Command::new("explorer")
                .arg(format!("/select,{}", path.display()))
                .spawn()
                .map_err(|error| error.to_string())?;
        } else {
            std::process::Command::new("cmd")
                .args(["/C", "start", ""])
                .arg(path)
                .spawn()
                .map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

fn safe_library_path(root: &Path, rel: &str) -> CommandResult<PathBuf> {
    let mut out = root.to_path_buf();
    for part in rel.split(['/', '\\']) {
        let trimmed = part.trim();
        if trimmed.is_empty() || trimmed == "." {
            continue;
        }
        if trimmed == ".." {
            return Err("Ruta inválida fuera de la biblioteca.".to_string());
        }
        out.push(trimmed);
    }
    Ok(out)
}

fn move_path_safe(from: &Path, to: &Path) -> CommandResult<()> {
    if from == to {
        return Ok(());
    }
    if to.exists() {
        return Err(format!("Ya existe «{}» en el destino.", to.display()));
    }
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    if std::fs::rename(from, to).is_err() {
        if from.is_dir() {
            return Err("No se pudo mover la carpeta entre distintos volúmenes.".to_string());
        }
        std::fs::copy(from, to).map_err(|error| error.to_string())?;
        std::fs::remove_file(from).map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> CommandResult<()> {
    std::fs::create_dir_all(dst).map_err(|error| error.to_string())?;
    for entry in std::fs::read_dir(src).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        let target = dst.join(entry.file_name());
        if path.is_dir() {
            copy_dir_recursive(&path, &target)?;
        } else {
            std::fs::copy(&path, &target).map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn copy_library_entry(
    state: State<'_, AppState>,
    from: String,
    to_dir: String,
) -> CommandResult<()> {
    let root = state
        .library_root()
        .ok_or_else(|| "Elige primero una carpeta de biblioteca en Ajustes.".to_string())?;
    let src = safe_library_path(&root, &from)?;
    if !src.exists() {
        return Err("El archivo o carpeta de origen no existe.".to_string());
    }
    let name = src
        .file_name()
        .ok_or_else(|| "Nombre de origen inválido.".to_string())?;
    let dest_dir = safe_library_path(&root, &to_dir)?;
    if src.is_dir() && dest_dir.starts_with(&src) {
        return Err("No puedes copiar una carpeta dentro de sí misma.".to_string());
    }
    let mut dest = dest_dir.join(name);
    if dest.exists() {
        let stem = src
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("copia");
        let ext = src
            .extension()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty());
        let mut n = 1usize;
        loop {
            let candidate_name = match (n, ext) {
                (1, Some(e)) => format!("{stem} (copia).{e}"),
                (1, None) => format!("{stem} (copia)"),
                (k, Some(e)) => format!("{stem} (copia {k}).{e}"),
                (k, None) => format!("{stem} (copia {k})"),
            };
            let candidate = dest_dir.join(candidate_name);
            if !candidate.exists() {
                dest = candidate;
                break;
            }
            n += 1;
        }
    }
    if src.is_dir() {
        copy_dir_recursive(&src, &dest)?;
    } else {
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        std::fs::copy(&src, &dest).map_err(|error| error.to_string())?;
    }
    if let Some(engine) = state.engine(&root) {
        let _ = engine.reconcile();
    }
    Ok(())
}

#[tauri::command]
pub async fn move_library_entry(
    state: State<'_, AppState>,
    from: String,
    to_dir: String,
) -> CommandResult<()> {
    let root = state
        .library_root()
        .ok_or_else(|| "Elige primero una carpeta de biblioteca en Ajustes.".to_string())?;
    let src = safe_library_path(&root, &from)?;
    if !src.exists() {
        return Err("El archivo o carpeta de origen no existe.".to_string());
    }
    let name = src
        .file_name()
        .ok_or_else(|| "Nombre de origen inválido.".to_string())?;
    let dest_dir = safe_library_path(&root, &to_dir)?;
    if src.is_dir() && dest_dir.starts_with(&src) {
        return Err("No puedes mover una carpeta dentro de sí misma.".to_string());
    }
    let dest = dest_dir.join(name);
    move_path_safe(&src, &dest)?;
    if let Some(engine) = state.engine(&root) {
        let _ = engine.reconcile();
    }
    Ok(())
}

#[tauri::command]
pub async fn rename_library_entry(
    state: State<'_, AppState>,
    path: String,
    new_name: String,
) -> CommandResult<()> {
    let root = state
        .library_root()
        .ok_or_else(|| "Elige primero una carpeta de biblioteca en Ajustes.".to_string())?;
    let clean = new_name.trim();
    if clean.is_empty() || clean.contains('/') || clean.contains('\\') || clean == "." || clean == ".." {
        return Err("Nombre inválido.".to_string());
    }
    let src = safe_library_path(&root, &path)?;
    if !src.exists() {
        return Err("El archivo o carpeta no existe.".to_string());
    }
    let parent = src.parent().unwrap_or(&root);
    let dest = parent.join(clean);
    move_path_safe(&src, &dest)?;
    if let Some(engine) = state.engine(&root) {
        let _ = engine.reconcile();
    }
    Ok(())
}

#[tauri::command]
pub async fn create_library_dir(
    state: State<'_, AppState>,
    parent: String,
    name: String,
) -> CommandResult<()> {
    let root = state
        .library_root()
        .ok_or_else(|| "Elige primero una carpeta de biblioteca en Ajustes.".to_string())?;
    let clean = name.trim();
    if clean.is_empty() || clean.contains('/') || clean.contains('\\') || clean == "." || clean == ".." {
        return Err("Nombre de carpeta inválido.".to_string());
    }
    let target = safe_library_path(&root, &parent)?.join(clean);
    std::fs::create_dir_all(&target).map_err(|error| error.to_string())?;
    Ok(())
}

#[tauri::command]
pub async fn delete_library_entry(state: State<'_, AppState>, path: String) -> CommandResult<()> {
    let root = state
        .library_root()
        .ok_or_else(|| "Elige primero una carpeta de biblioteca en Ajustes.".to_string())?;
    if path.trim().is_empty() {
        return Err("No se puede eliminar la carpeta raíz de la biblioteca.".to_string());
    }
    let target = safe_library_path(&root, &path)?;
    if target == root || !target.exists() {
        return Err("El archivo o carpeta no existe.".to_string());
    }
    if trash::delete(&target).is_err() {
        if target.is_dir() {
            std::fs::remove_dir_all(&target).map_err(|error| error.to_string())?;
        } else {
            std::fs::remove_file(&target).map_err(|error| error.to_string())?;
        }
    }
    if let Some(engine) = state.engine(&root) {
        let _ = engine.reconcile();
    }
    Ok(())
}

fn collect_nested_files(dir: &Path, base: &Path, out: &mut Vec<PathBuf>) -> CommandResult<()> {
    for entry in std::fs::read_dir(dir).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str.starts_with('.') || name_str.eq_ignore_ascii_case("Versiones") {
            continue;
        }
        if path.is_dir() {
            collect_nested_files(&path, base, out)?;
        } else if path.is_file() && path.parent() != Some(base) {
            out.push(path);
        }
    }
    Ok(())
}

fn remove_empty_subdirs(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str.starts_with('.') || name_str.eq_ignore_ascii_case("Versiones") {
            continue;
        }
        if path.is_dir() {
            remove_empty_subdirs(&path);
            let _ = std::fs::remove_dir(&path);
        }
    }
}

fn tagged_filename(filename: &std::ffi::OsStr, tag: &str, mode: &str) -> std::ffi::OsString {
    if mode == "none" || tag.is_empty() {
        return filename.to_os_string();
    }
    let path = Path::new(filename);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
    let ext = path.extension().and_then(|s| s.to_str());
    let tagged = match (mode, ext) {
        ("prefix", Some(e)) if !e.is_empty() => format!("{tag} - {stem}.{e}"),
        ("prefix", _) => format!("{tag} - {}", filename.to_string_lossy()),
        ("suffix", Some(e)) if !e.is_empty() => format!("{stem} - {tag}.{e}"),
        ("suffix", _) => format!("{} - {tag}", filename.to_string_lossy()),
        _ => filename.to_string_lossy().to_string(),
    };
    std::ffi::OsString::from(tagged)
}

#[tauri::command]
pub async fn flatten_library_dir(
    state: State<'_, AppState>,
    dir: String,
    subdirs: Vec<String>,
    remove_empty: bool,
    tag_mode: Option<String>,
) -> CommandResult<usize> {
    let tag_mode = tag_mode.unwrap_or_else(|| "none".to_string());
    let root = state
        .library_root()
        .ok_or_else(|| "Elige primero una carpeta de biblioteca en Ajustes.".to_string())?;
    let target = safe_library_path(&root, &dir)?;
    if !target.is_dir() {
        return Err("La carpeta seleccionada no existe en el disco.".to_string());
    }
    if subdirs.is_empty() {
        return Err("Selecciona al menos una subcarpeta para aplanar.".to_string());
    }

    let mut moved = 0usize;
    let mut persisted = Vec::new();
    for sub in &subdirs {
        let clean_sub = sub.trim();
        if clean_sub.is_empty()
            || clean_sub.contains('/')
            || clean_sub.contains('\\')
            || clean_sub == "."
            || clean_sub == ".."
        {
            continue;
        }
        let sub_path = target.join(clean_sub);
        if sub_path.is_dir() {
            let mut nested = Vec::new();
            collect_nested_files(&sub_path, &target, &mut nested)?;
            let mut deferred: Vec<(PathBuf, PathBuf)> = Vec::new();
            for (idx, src) in nested.into_iter().enumerate() {
                let Some(filename) = src.file_name() else {
                    continue;
                };
                let rel_parent = src
                    .parent()
                    .and_then(|p| p.strip_prefix(&target).ok())
                    .map(|p| {
                        p.components()
                            .filter_map(|c| c.as_os_str().to_str())
                            .collect::<Vec<_>>()
                            .join(" - ")
                    })
                    .unwrap_or_else(|| clean_sub.to_string());
                let out_name = tagged_filename(filename, &rel_parent, &tag_mode);
                let dest = target.join(&out_name);
                if dest == sub_path {
                    let tmp = target.join(format!(".ussync-flatten-tmp-{idx}-{}", out_name.to_string_lossy()));
                    move_path_safe(&src, &tmp)?;
                    deferred.push((tmp, dest));
                } else if !dest.exists() {
                    move_path_safe(&src, &dest)?;
                    moved += 1;
                }
            }
            if remove_empty || !deferred.is_empty() {
                remove_empty_subdirs(&sub_path);
                let _ = std::fs::remove_dir(&sub_path);
            }
            for (tmp, dest) in deferred {
                if !dest.exists() {
                    move_path_safe(&tmp, &dest)?;
                    moved += 1;
                } else if let Some(name) = dest.file_name() {
                    let _ = move_path_safe(&tmp, &sub_path.join(name));
                }
            }
        }
        let clean_dir = dir.trim_matches(['/', '\\']);
        let full_prefix = if clean_dir.is_empty() {
            clean_sub.to_string()
        } else {
            format!("{clean_dir}/{clean_sub}")
        };
        persisted.push(full_prefix);
    }

    if let Some(engine) = state.engine(&root) {
        if !persisted.is_empty() {
            let mut layout = engine.layout();
            for prefix in persisted {
                if !layout
                    .flatten_prefixes
                    .iter()
                    .any(|existing| existing.eq_ignore_ascii_case(&prefix))
                {
                    layout.flatten_prefixes.push(prefix);
                }
            }
            let _ = engine.save_layout(&layout);
        }
        let _ = engine.reconcile();
    }

    Ok(moved)
}

#[tauri::command]
pub async fn link_library_dirs(
    state: State<'_, AppState>,
    sources: Vec<String>,
    target_dir: String,
    remove_empty: bool,
) -> CommandResult<usize> {
    let root = state
        .library_root()
        .ok_or_else(|| "Elige primero una carpeta de biblioteca en Ajustes.".to_string())?;
    let clean_target = target_dir.trim_matches(['/', '\\']).to_string();
    let target_abs = safe_library_path(&root, &clean_target)?;
    std::fs::create_dir_all(&target_abs).map_err(|error| error.to_string())?;
    if sources.is_empty() {
        return Err("Selecciona al menos una carpeta de origen.".to_string());
    }

    let mut moved = 0usize;
    let mut links = Vec::new();
    for src_rel in &sources {
        let clean_src = src_rel.trim_matches(['/', '\\']).to_string();
        if clean_src.is_empty() || clean_src.eq_ignore_ascii_case(&clean_target) {
            continue;
        }
        let src_abs = safe_library_path(&root, &clean_src)?;
        if src_abs.is_dir() {
            let mut nested = Vec::new();
            collect_nested_files(&src_abs, &target_abs, &mut nested)?;
            for file in nested {
                let Some(filename) = file.file_name() else {
                    continue;
                };
                let dest = target_abs.join(filename);
                if !dest.exists() {
                    move_path_safe(&file, &dest)?;
                    moved += 1;
                }
            }
            if remove_empty {
                remove_empty_subdirs(&src_abs);
                let _ = std::fs::remove_dir(&src_abs);
            }
        }
        links.push(FolderLink {
            from: clean_src,
            to: clean_target.clone(),
        });
    }

    if let Some(engine) = state.engine(&root) {
        if !links.is_empty() {
            let mut layout = engine.layout();
            for link in links {
                layout
                    .folder_links
                    .retain(|existing| !existing.from.eq_ignore_ascii_case(&link.from));
                layout.folder_links.push(link);
            }
            let _ = engine.save_layout(&layout);
        }
        let _ = engine.reconcile();
    }

    Ok(moved)
}

#[tauri::command]
pub async fn set_ev_ignore(
    state: State<'_, AppState>,
    course_id: String,
    path_prefix: Option<String>,
    filename: Option<String>,
    ignored: bool,
) -> CommandResult<()> {
    let engine = require_engine(&state)?;
    engine
        .set_ignore(
            &course_id,
            path_prefix.as_deref(),
            filename.as_deref(),
            ignored,
        )
        .map_err(|error| error.to_string())
}
