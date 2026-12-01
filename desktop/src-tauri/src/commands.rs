use std::path::{Path, PathBuf};
use std::time::Duration;

use tauri::State;
use tauri_plugin_dialog::DialogExt;

use ussync_app::store::{now, AccountRow};
use ussync_app::sync::SyncEngine;
use ussync_core::layout::LibraryLayout;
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
    state.status()
}

#[tauri::command]
pub async fn login(state: State<'_, AppState>) -> CommandResult<StatusDto> {
    let profile_dir = state.data_dir.join("login-profile");
    let cookies = login::interactive_login(&profile_dir, Duration::from_secs(300))
        .await
        .map_err(|error| error.to_string())?;
    let client = EvClient::new(cookies.clone());
    match client.verify().await {
        ProfileResult::Valid(user) => {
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
        }
        ProfileResult::Expired => Err("No se completó el inicio de sesión.".to_string()),
        ProfileResult::Failed(message) => Err(message),
    }
}

#[tauri::command]
pub async fn logout(state: State<'_, AppState>) -> CommandResult<()> {
    state.set_session_state("EXPIRED");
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

    let mut documents = Vec::new();
    let mut scanned = 0usize;
    for course in &courses {
        let ev_course = EvCourse {
            id: course.id.clone(),
            name: course.name.clone(),
            course_id: course.remote_id.clone(),
            folder: course.folder.clone(),
        };
        let found = client
            .scan_course(&user, &ev_course, &|_| {})
            .await
            .map_err(|error| error.to_string())?;
        documents.extend(found);
        scanned += 1;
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
    let Some(engine) = state.library_root().and_then(|root| state.engine(&root)) else {
        return Ok(Vec::new());
    };
    engine.plan().map_err(|error| error.to_string())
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
    let Some(path) = app.dialog().file().blocking_pick_folder() else {
        return Ok(None);
    };
    let path = path
        .into_path()
        .map_err(|error| error.to_string())?;
    Ok(Some(path.to_string_lossy().to_string()))
}

#[tauri::command]
pub async fn set_library_root(
    state: State<'_, AppState>,
    path: String,
) -> CommandResult<StatusDto> {
    let path = PathBuf::from(path);
    state.set_library_root(&path)?;
    if let Some(engine) = state.engine(&path) {
        let _ = engine.manifest().ensure();
    }
    state.status()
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
