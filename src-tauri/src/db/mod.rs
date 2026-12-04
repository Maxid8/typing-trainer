//! SQLite storage (design doc section 6).

pub mod analytics;
pub mod blocks;
pub mod drill;
pub mod export;
mod keyboard;
pub mod migrations;
pub mod repo;
mod seed;
pub mod stats;

use std::fmt;
use std::path::Path;
use std::sync::Mutex;

use rusqlite::Connection;
use serde::{Serialize, Serializer};

/// The single connection, shared through Tauri managed state.
pub struct Db(pub Mutex<Connection>);

#[derive(Debug)]
pub enum AppError {
    Db(rusqlite::Error),
    Invalid(String),
    Internal(String),
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AppError::Db(e) => write!(f, "database error: {e}"),
            AppError::Invalid(msg) => write!(f, "invalid input: {msg}"),
            AppError::Internal(msg) => write!(f, "internal error: {msg}"),
        }
    }
}

impl std::error::Error for AppError {}

impl From<rusqlite::Error> for AppError {
    fn from(e: rusqlite::Error) -> Self {
        AppError::Db(e)
    }
}

/// Tauri sends command errors to the frontend as plain strings.
impl Serialize for AppError {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

/// Sets the connection pragmas used everywhere, including tests.
pub fn configure(conn: &Connection) -> Result<(), AppError> {
    conn.pragma_update(None, "foreign_keys", true)?;
    // journal_mode returns a row, so it is read with query_row.
    conn.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
    Ok(())
}

/// Opens the database file, configures it and applies pending migrations.
pub fn open(path: &Path) -> Result<Connection, AppError> {
    let mut conn = Connection::open(path)?;
    configure(&conn)?;
    migrations::run(&mut conn)?;
    Ok(conn)
}

#[cfg(test)]
pub(crate) fn test_conn() -> Connection {
    let mut conn = Connection::open_in_memory().expect("in-memory db");
    configure(&conn).expect("pragmas");
    migrations::run(&mut conn).expect("migrations");
    conn
}
