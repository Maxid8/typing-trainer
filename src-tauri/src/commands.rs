//! Tauri commands. Thin wrappers: the logic lives in `db::repo`.

use std::time::{SystemTime, UNIX_EPOCH};

use tauri::State;

use crate::db::repo::{self, Book, NewSession, Passage, SessionRow};
use crate::db::{AppError, Db};

const MAX_HISTORY: i64 = 1000;

fn lock(db: &Db) -> Result<std::sync::MutexGuard<'_, rusqlite::Connection>, AppError> {
    db.0.lock().map_err(|_| AppError::Internal("database lock poisoned".into()))
}

fn now_ms() -> Result<i64, AppError> {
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
pub fn list_passages(db: State<Db>, book_id: i64) -> Result<Vec<Passage>, AppError> {
    let conn = lock(&db)?;
    repo::list_passages(&conn, book_id)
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
