mod commands;
// Public so the bundle-books tool can use the import pipeline.
pub mod db;
pub mod import;

use std::sync::Mutex;

use tauri::Manager;

const DB_FILE: &str = "typing-trainer.db";

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let path = dir.join(DB_FILE);
            println!("Database: {}", path.display());
            let mut conn = db::open(&path)?;
            // Bundled books are optional: a failure is logged, the app still starts.
            match import::bundled::seed_bundled(&mut conn, import::bundled::BUNDLED, commands::now_ms()?) {
                Ok(0) => {}
                Ok(n) => println!("Loaded {n} bundled books"),
                Err(e) => eprintln!("Bundled books not loaded: {e}"),
            }
            // A block left open by the last run (closed app) ends as not completed.
            if let Err(e) = db::blocks::close_open(&conn, commands::now_ms()?) {
                eprintln!("Open practice blocks not closed: {e}");
            }
            app.manage(db::Db(Mutex::new(conn)));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_books,
            commands::list_passages,
            commands::list_chapters,
            commands::get_passage,
            commands::set_progress,
            commands::import_epub,
            commands::save_session,
            commands::list_sessions,
            commands::get_stats,
            commands::export_csv,
            commands::create_drill,
            commands::drill_result,
            commands::block_status,
            commands::start_block,
            commands::finish_block,
            commands::record_break,
            commands::set_block_settings,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
