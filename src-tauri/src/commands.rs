//! Tauri commands. Thin wrappers: the logic lives in `db::repo`.

use std::time::{SystemTime, UNIX_EPOCH};

use tauri::State;

use crate::db::repo::{self, Book, Chapter, NewSession, PassageMeta, PassageText, SessionRow};
use crate::import::{self, ImportReport};
use crate::db::blocks::{self, Block, BlockSettings, BlockStatus};
use crate::db::drill::{self, DrillPlan, TargetResult};
use crate::db::export::{self, ExportReport};
use crate::db::stats::{self, StatsReport};
use crate::db::{AppError, Db};

const MAX_HISTORY: i64 = 1000;

fn lock(db: &Db) -> Result<std::sync::MutexGuard<'_, rusqlite::Connection>, AppError> {
    db.0.lock().map_err(|_| AppError::Internal("database lock poisoned".into()))
}

pub fn now_ms() -> Result<i64, AppError> {
    let d = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| AppError::Internal("system clock before 1970".into()))?;
    Ok(d.as_millis() as i64)
}

#[tauri::command]
pub fn list_books(db: State<Db>) -> Result<Vec<Book>, AppError> {
    let conn = lock(&db)?;
    repo::list_books(&conn)
}

#[tauri::command]
pub fn list_passages(db: State<Db>, book_id: i64) -> Result<Vec<PassageMeta>, AppError> {
    let conn = lock(&db)?;
    repo::list_passages(&conn, book_id)
}

#[tauri::command]
pub fn list_chapters(db: State<Db>, book_id: i64) -> Result<Vec<Chapter>, AppError> {
    let conn = lock(&db)?;
    repo::list_chapters(&conn, book_id)
}

#[tauri::command]
pub fn get_passage(db: State<Db>, passage_id: i64) -> Result<PassageText, AppError> {
    let conn = lock(&db)?;
    repo::get_passage(&conn, passage_id)
}

#[tauri::command]
pub fn set_progress(db: State<Db>, book_id: i64, passage_id: i64) -> Result<(), AppError> {
    let conn = lock(&db)?;
    repo::set_progress(&conn, book_id, passage_id, now_ms()?)
}

/// Async, so parsing a large book does not block the UI thread.
#[tauri::command]
pub async fn import_epub(db: State<'_, Db>, path: String) -> Result<ImportReport, AppError> {
    let bytes = std::fs::read(&path)
        .map_err(|e| AppError::Invalid(format!("cannot read {path}: {e}")))?;
    let now = now_ms()?;
    let mut conn = lock(&db)?;
    import::import_epub_bytes(&mut conn, bytes, now)
}

#[tauri::command]
pub fn save_session(db: State<Db>, session: NewSession) -> Result<i64, AppError> {
    let ended_at_ms = now_ms()?;
    let mut conn = lock(&db)?;
    repo::save_session(&mut conn, &session, ended_at_ms)
}

#[tauri::command]
pub fn list_sessions(db: State<Db>, limit: i64) -> Result<Vec<SessionRow>, AppError> {
    let conn = lock(&db)?;
    repo::list_sessions(&conn, limit.clamp(1, MAX_HISTORY))
}

/// `days`: 7 or 30 for a recent window, None for all time.
#[tauri::command]
/// `drills`: drill sessions only (design 8.3); otherwise book sessions only.
pub fn get_stats(
    db: State<Db>,
    days: Option<i64>,
    book_id: Option<i64>,
    drills: bool,
) -> Result<StatsReport, AppError> {
    let now = now_ms()?;
    let conn = lock(&db)?;
    stats::report(&conn, days, book_id, drills, now)
}

/// Async, so a large export does not block the UI thread.
#[tauri::command]
pub async fn export_csv(db: State<'_, Db>, dir: String) -> Result<ExportReport, AppError> {
    let now = now_ms()?;
    let conn = lock(&db)?;
    export::export_csv(&conn, std::path::Path::new(&dir), now)
}

/// Plans and stores a drill from the current book (design 8.2). Async: it scans the book.
#[tauri::command]
pub async fn create_drill(db: State<'_, Db>, book_id: i64, tz_offset_min: i64) -> Result<DrillPlan, AppError> {
    let now = now_ms()?;
    let mut conn = lock(&db)?;
    drill::create_drill(&mut conn, book_id, now, tz_offset_min)
}

#[tauri::command]
pub fn drill_result(db: State<Db>, passage_id: i64) -> Result<Vec<TargetResult>, AppError> {
    let conn = lock(&db)?;
    drill::drill_result(&conn, passage_id)
}

#[tauri::command]
pub fn block_status(db: State<Db>, tz_offset_min: i64) -> Result<BlockStatus, AppError> {
    let now = now_ms()?;
    let conn = lock(&db)?;
    blocks::status(&conn, now, tz_offset_min)
}

#[tauri::command]
pub fn start_block(db: State<Db>, tz_offset_min: i64) -> Result<Block, AppError> {
    let now = now_ms()?;
    let conn = lock(&db)?;
    blocks::start(&conn, now, tz_offset_min)
}

#[tauri::command]
pub fn finish_block(db: State<Db>, block_id: i64, completed: bool) -> Result<(), AppError> {
    let now = now_ms()?;
    let conn = lock(&db)?;
    blocks::finish(&conn, block_id, completed, now)
}

#[tauri::command]
pub fn record_break(db: State<Db>, block_id: i64, skipped: bool) -> Result<(), AppError> {
    let conn = lock(&db)?;
    blocks::record_break(&conn, block_id, skipped)
}

#[tauri::command]
pub fn set_block_settings(db: State<Db>, settings: BlockSettings) -> Result<(), AppError> {
    let conn = lock(&db)?;
    blocks::set_settings(&conn, &settings)
}
