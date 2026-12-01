mod commands;
mod dto;
mod login;
mod state;

use tauri::Manager;

use crate::state::AppState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let data_dir = ussync_app::default_data_dir();
            let state = AppState::open(data_dir).map_err(|error| {
                Box::<dyn std::error::Error>::from(std::io::Error::other(error))
            })?;
            app.manage(state);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::status,
            commands::login,
            commands::logout,
            commands::verify_session,
            commands::refresh_courses,
            commands::list_courses,
            commands::set_course_folder,
            commands::set_course_selected,
            commands::scan,
            commands::plan,
            commands::reconcile,
            commands::download_pending,
            commands::download_one,
            commands::get_layout,
            commands::set_layout,
            commands::preview_layout,
            commands::pick_library_root,
            commands::set_library_root,
            commands::reorganize,
            commands::tree,
            commands::open_path,
            commands::reveal_path,
            commands::move_library_entry,
            commands::copy_library_entry,
            commands::rename_library_entry,
            commands::create_library_dir,
            commands::delete_library_entry,
            commands::flatten_library_dir,
            commands::link_library_dirs,
            commands::set_ev_ignore,
        ])
        .run(tauri::generate_context!())
        .expect("error al iniciar USSync");
}
