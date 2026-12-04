//! Minimal migration runner on `PRAGMA user_version` (decision D8).
//! Migration N sets user_version to N. Each one runs in its own transaction.

use rusqlite::{Connection, Transaction};

use super::{analytics, blocks, drill, seed, AppError};

type Migration = fn(&Transaction) -> rusqlite::Result<()>;

/// Ordered list. Never edit or reorder a released migration; add a new one.
const MIGRATIONS: &[Migration] = &[
    m001_schema,
    seed::m002_builtin_passages,
    m003_session_passage_index,
    analytics::m004_analysis_views,
    drill::m005_drills,
    blocks::m006_blocks,
];

pub fn latest_version() -> i64 {
    MIGRATIONS.len() as i64
}

pub fn current_version(conn: &Connection) -> rusqlite::Result<i64> {
    conn.query_row("PRAGMA user_version", [], |r| r.get(0))
}

/// Applies all pending migrations. Returns how many were applied.
pub fn run(conn: &mut Connection) -> Result<usize, AppError> {
    let current = current_version(conn)?;
    let latest = latest_version();
    if current > latest {
        return Err(AppError::Internal(format!(
            "database version {current} is newer than this app ({latest})"
        )));
    }
    let mut applied = 0;
    for (i, migration) in MIGRATIONS.iter().enumerate().skip(current as usize) {
        let tx = conn.transaction()?;
        migration(&tx)?;
        tx.pragma_update(None, "user_version", (i + 1) as i64)?;
        tx.commit()?;
        applied += 1;
    }
    Ok(applied)
}

fn m001_schema(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        "
        CREATE TABLE books (
            id              INTEGER PRIMARY KEY,
            title           TEXT    NOT NULL,
            author          TEXT,
            lang            TEXT    NOT NULL DEFAULT 'en',
            source_type     TEXT    NOT NULL CHECK (source_type IN ('builtin', 'epub', 'pdf')),
            file_hash       TEXT    UNIQUE,
            imported_at_ms  INTEGER NOT NULL
        );

        CREATE TABLE chapters (
            id       INTEGER PRIMARY KEY,
            book_id  INTEGER NOT NULL REFERENCES books(id) ON DELETE CASCADE,
            idx      INTEGER NOT NULL,
            title    TEXT,
            UNIQUE (book_id, idx)
        );

        -- char_count is the number of Unicode scalar values. The normalizer
        -- (F3) keeps text in the Basic Multilingual Plane, where this equals
        -- the JavaScript string length used by the typing engine.
        CREATE TABLE passages (
            id          INTEGER PRIMARY KEY,
            chapter_id  INTEGER NOT NULL REFERENCES chapters(id) ON DELETE CASCADE,
            idx         INTEGER NOT NULL,
            text        TEXT    NOT NULL,
            char_count  INTEGER NOT NULL,
            UNIQUE (chapter_id, idx)
        );

        CREATE TABLE sessions (
            id               INTEGER PRIMARY KEY,
            passage_id       INTEGER NOT NULL REFERENCES passages(id) ON DELETE CASCADE,
            start_pos        INTEGER NOT NULL,
            end_pos          INTEGER NOT NULL,
            completed        INTEGER NOT NULL CHECK (completed IN (0, 1)),
            started_at_ms    INTEGER NOT NULL,
            ended_at_ms      INTEGER NOT NULL,
            tz_offset_min    INTEGER NOT NULL,
            duration_ms      INTEGER NOT NULL CHECK (duration_ms >= 0),
            wpm              REAL    NOT NULL,
            accuracy         REAL    NOT NULL,
            consistency      REAL,
            errors           INTEGER NOT NULL,
            keystroke_count  INTEGER NOT NULL,
            mode             TEXT    NOT NULL,
            CHECK (start_pos >= 0 AND start_pos < end_pos)
        );

        CREATE INDEX ix_sessions_started ON sessions (started_at_ms);

        CREATE TABLE keystrokes (
            session_id  INTEGER NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
            seq         INTEGER NOT NULL,
            t_ms        INTEGER NOT NULL,
            pos         INTEGER NOT NULL,
            expected    TEXT    NOT NULL,
            typed       TEXT    NOT NULL,
            correct     INTEGER NOT NULL CHECK (correct IN (0, 1)),
            PRIMARY KEY (session_id, seq)
        ) WITHOUT ROWID;

        CREATE TABLE progress (
            book_id        INTEGER PRIMARY KEY REFERENCES books(id) ON DELETE CASCADE,
            passage_id     INTEGER NOT NULL REFERENCES passages(id) ON DELETE CASCADE,
            char_pos       INTEGER NOT NULL,
            updated_at_ms  INTEGER NOT NULL
        );
        ",
    )
}

/// F3: "done" marks per passage look up finished sessions by passage.
fn m003_session_passage_index(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE INDEX ix_sessions_passage ON sessions (passage_id, completed);")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::configure;

    fn fresh() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        configure(&conn).unwrap();
        conn
    }

    #[test]
    fn fresh_database_reaches_latest_version() {
        let mut conn = fresh();
        assert_eq!(current_version(&conn).unwrap(), 0);
        let applied = run(&mut conn).unwrap();
        assert_eq!(applied as i64, latest_version());
        assert_eq!(current_version(&conn).unwrap(), latest_version());
    }

    #[test]
    fn second_run_applies_nothing_and_keeps_data() {
        let mut conn = fresh();
        run(&mut conn).unwrap();
        let books_before: i64 = conn.query_row("SELECT COUNT(*) FROM books", [], |r| r.get(0)).unwrap();
        assert_eq!(run(&mut conn).unwrap(), 0);
        let books_after: i64 = conn.query_row("SELECT COUNT(*) FROM books", [], |r| r.get(0)).unwrap();
        assert_eq!(books_before, books_after);
    }

    #[test]
    fn all_tables_exist() {
        let mut conn = fresh();
        run(&mut conn).unwrap();
        for table in ["books", "chapters", "passages", "sessions", "keystrokes", "progress"] {
            let n: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
                    [table],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(n, 1, "missing table {table}");
        }
    }

    #[test]
    fn newer_database_is_refused() {
        let mut conn = fresh();
        conn.pragma_update(None, "user_version", latest_version() + 1).unwrap();
        assert!(matches!(run(&mut conn), Err(AppError::Internal(_))));
    }
}
