//! CSV export for the analysis notebook (design 7.6, decision D16).
//!
//! Writes one new folder per export, so an older export is never overwritten.
//! Passage text is not exported. Keystrokes carry the expected characters,
//! so the export as a whole still holds the typed text: it stays local.

use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::types::ValueRef;
use rusqlite::Connection;
use serde::Serialize;

use super::analytics::{CLEAN_MAX_MS, SITTING_GAP_MS};
use super::stats::{self, Filter, Kpi};
use super::AppError;

/// Bumped when a file or column changes, so the notebook can refuse an old export.
/// 2: `books.kind` and the drill files (F5a). 3: `blocks.csv` and `sessions.block_id` (F5b).
pub const EXPORT_FORMAT: i64 = 3;

/// (file name, query). Column names in the query become the CSV header.
const FILES: &[(&str, &str)] = &[
    (
        "books.csv",
        "SELECT id AS book_id, title, author, lang, source_type, kind,
                CASE WHEN file_hash LIKE 'bundled:%' THEN 1 ELSE 0 END AS bundled, imported_at_ms
         FROM books ORDER BY id",
    ),
    (
        "passages.csv",
        "SELECT p.id AS passage_id, c.book_id, p.chapter_id, c.idx AS chapter_idx, p.idx AS passage_idx,
                p.char_count
         FROM passages p JOIN chapters c ON c.id = p.chapter_id
         ORDER BY p.id",
    ),
    (
        "sessions.csv",
        "SELECT id AS session_id, passage_id, book_id, start_pos, end_pos, completed, started_at_ms,
                ended_at_ms, tz_offset_min,
                date(started_at_ms / 1000, 'unixepoch', tz_offset_min || ' minutes') AS local_day,
                duration_ms, wpm, accuracy, consistency, errors, keystroke_count, mode, sitting_id, block_id
         FROM v_session_sittings ORDER BY started_at_ms, id",
    ),
    (
        "keystrokes.csv",
        "SELECT session_id, seq, passage_id, book_id, at_ms, t_ms, pos, expected, typed, correct,
                local_day, local_hour, prev_expected, next_expected, interval_ms, clean, error_type
         FROM v_keystroke_facts ORDER BY session_id, seq",
    ),
    (
        "blocks.csv",
        "SELECT id AS block_id, started_at_ms, ended_at_ms, tz_offset_min,
                date(started_at_ms / 1000, 'unixepoch', tz_offset_min || ' minutes') AS local_day,
                planned_ms, active_ms, completed, break_skipped
         FROM practice_blocks ORDER BY id",
    ),
    (
        "drills.csv",
        "SELECT passage_id, created_at_ms, tz_offset_min, source_book_id FROM drills ORDER BY passage_id",
    ),
    (
        "drill_targets.csv",
        "SELECT passage_id, kind, unit, n, value, overall, weakness FROM drill_targets
         ORDER BY passage_id, kind, unit",
    ),
    (
        "drill_sources.csv",
        "SELECT passage_id, seq, source_passage_id, start, end FROM drill_sources ORDER BY passage_id, seq",
    ),
];

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportedFile {
    pub name: String,
    pub rows: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportReport {
    pub dir: String,
    pub files: Vec<ExportedFile>,
}

/// Written next to the CSV files. The notebook checks its results against `app_kpi`.
#[derive(Debug, Serialize)]
struct Manifest<'a> {
    export_format: i64,
    schema_version: i64,
    exported_at_ms: i64,
    clean_max_ms: i64,
    sitting_gap_ms: i64,
    files: &'a [ExportedFile],
    /// All sessions of all books, as the Stats tab shows them for "All time".
    app_kpi: Kpi,
}

fn io_err(path: &Path, e: impl std::fmt::Display) -> AppError {
    AppError::Internal(format!("{}: {e}", path.display()))
}

/// Writes the rows of `sql` to `path`. Reals keep full precision; NULL is an empty field.
fn write_query(conn: &Connection, sql: &str, path: &Path) -> Result<u64, AppError> {
    let mut stmt = conn.prepare(sql)?;
    let names: Vec<String> = stmt.column_names().into_iter().map(String::from).collect();
    let mut w = csv::Writer::from_path(path).map_err(|e| io_err(path, e))?;
    w.write_record(&names).map_err(|e| io_err(path, e))?;

    let mut rows = stmt.query([])?;
    let mut n = 0;
    let mut record: Vec<String> = Vec::with_capacity(names.len());
    while let Some(row) = rows.next()? {
        record.clear();
        for i in 0..names.len() {
            record.push(match row.get_ref(i)? {
                ValueRef::Null => String::new(),
                ValueRef::Integer(v) => v.to_string(),
                ValueRef::Real(v) => v.to_string(),
                ValueRef::Text(t) => String::from_utf8_lossy(t).into_owned(),
                ValueRef::Blob(_) => return Err(AppError::Internal(format!("blob in {}", path.display()))),
            });
        }
        w.write_record(&record).map_err(|e| io_err(path, e))?;
        n += 1;
    }
    w.flush().map_err(|e| io_err(path, e))?;
    Ok(n)
}

fn folder_name(conn: &Connection, now_ms: i64) -> Result<String, AppError> {
    let stamp: String =
        conn.query_row("SELECT strftime('%Y%m%d-%H%M%S', ?1 / 1000, 'unixepoch')", [now_ms], |r| r.get(0))?;
    Ok(format!("typing-trainer-export-{stamp}Z"))
}

fn write_all(conn: &Connection, dir: &Path, now_ms: i64) -> Result<Vec<ExportedFile>, AppError> {
    let mut files = Vec::new();
    for (name, sql) in FILES {
        let rows = write_query(conn, sql, &dir.join(name))?;
        files.push(ExportedFile { name: (*name).to_string(), rows });
    }
    let schema_version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    let all = Filter { from_ms: 0, to_ms: i64::MAX, book_id: None, drills: false };
    let manifest = Manifest {
        export_format: EXPORT_FORMAT,
        schema_version,
        exported_at_ms: now_ms,
        clean_max_ms: CLEAN_MAX_MS,
        sitting_gap_ms: SITTING_GAP_MS,
        files: &files,
        app_kpi: stats::kpi(conn, &all)?,
    };
    let path = dir.join("manifest.json");
    let json = serde_json::to_vec_pretty(&manifest).map_err(|e| io_err(&path, e))?;
    fs::write(&path, json).map_err(|e| io_err(&path, e))?;
    Ok(files)
}

/// Exports everything into a new folder inside `parent`. All files come from
/// one read transaction, so they are consistent with each other. On failure
/// the new folder is removed.
pub fn export_csv(conn: &Connection, parent: &Path, now_ms: i64) -> Result<ExportReport, AppError> {
    if !parent.is_dir() {
        return Err(AppError::Invalid(format!("{} is not a folder", parent.display())));
    }
    let dir: PathBuf = parent.join(folder_name(conn, now_ms)?);
    fs::create_dir(&dir).map_err(|e| io_err(&dir, e))?;

    let tx = conn.unchecked_transaction()?;
    let result = write_all(&tx, &dir, now_ms);
    drop(tx); // read only: nothing to commit
    match result {
        Ok(files) => Ok(ExportReport { dir: dir.display().to_string(), files }),
        Err(e) => {
            let _ = fs::remove_dir_all(&dir);
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::repo::{self, NewKeystroke, NewSession};
    use crate::db::test_conn;
    use crate::import::{PreparedBook, PreparedChapter};

    const TEXT: &str = "He said \"hi, there\".";

    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tt-export-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn setup() -> Connection {
        let mut conn = test_conn();
        let book = PreparedBook {
            title: "A, \"quoted\" title".into(),
            author: None,
            lang: "en".into(),
            chapters: vec![PreparedChapter { title: "C".into(), passages: vec![TEXT.into()] }],
            removed_chars: 0,
        };
        let book_id = repo::insert_book(&mut conn, &book, "epub", None, 0).unwrap();
        let pid = repo::list_passages(&conn, book_id).unwrap()[0].id;
        // "He said " then a wrong key on '"', then '"' and 'h'.
        let typed = ['H', 'e', ' ', 's', 'a', 'i', 'd', ' ', 'x', '"', 'h'];
        let mut pos = 0i64;
        let chars: Vec<char> = TEXT.chars().collect();
        let mut ks = Vec::new();
        for (i, &t) in typed.iter().enumerate() {
            let expected = chars[pos as usize];
            ks.push(NewKeystroke {
                seq: i as i64,
                t_ms: i as i64 * 150,
                pos,
                expected: expected.to_string(),
                typed: t.to_string(),
                correct: t == expected,
            });
            if t == expected {
                pos += 1;
            }
        }
        let s = NewSession {
            passage_id: pid,
            start_pos: 0,
            end_pos: pos,
            completed: false,
            tz_offset_min: 60,
            duration_ms: 1500,
            wpm: 40.0,
            accuracy: 10.0 / 11.0,
            consistency: None,
            mode: "blocking".into(),
            block_id: None,
            keystrokes: ks,
        };
        repo::save_session(&mut conn, &s, 1_767_310_200_000).unwrap();
        conn
    }

    fn read_csv(path: &Path) -> (Vec<String>, Vec<Vec<String>>) {
        let mut r = csv::Reader::from_path(path).unwrap();
        let header = r.headers().unwrap().iter().map(String::from).collect();
        let rows = r.records().map(|x| x.unwrap().iter().map(String::from).collect()).collect();
        (header, rows)
    }

    #[test]
    fn writes_every_file_with_matching_row_counts() {
        let conn = setup();
        let parent = temp_dir("counts");
        let rep = export_csv(&conn, &parent, 1_767_310_300_000).unwrap();
        let dir = PathBuf::from(&rep.dir);
        assert_eq!(dir.file_name().unwrap(), "typing-trainer-export-20260101-233140Z");

        let counts: Vec<(String, u64)> = rep.files.iter().map(|f| (f.name.clone(), f.rows)).collect();
        assert_eq!(
            counts,
            vec![
                ("books.csv".into(), 2), // the built-in samples book and the test book
                ("passages.csv".into(), repo_passages(&conn)),
                ("sessions.csv".into(), 1),
                ("keystrokes.csv".into(), 11),
                ("blocks.csv".into(), 0),
                ("drills.csv".into(), 0),
                ("drill_targets.csv".into(), 0),
                ("drill_sources.csv".into(), 0),
            ]
        );
        for f in &rep.files {
            assert_eq!(read_csv(&dir.join(&f.name)).1.len() as u64, f.rows, "{}", f.name);
        }

        let manifest: serde_json::Value = serde_json::from_slice(&fs::read(dir.join("manifest.json")).unwrap()).unwrap();
        assert_eq!(manifest["export_format"], EXPORT_FORMAT);
        assert_eq!(manifest["clean_max_ms"], CLEAN_MAX_MS);
        assert_eq!(manifest["app_kpi"]["sessions"], 1);
        assert_eq!(manifest["app_kpi"]["chars"], 10);
        fs::remove_dir_all(&parent).unwrap();
    }

    fn repo_passages(conn: &Connection) -> u64 {
        conn.query_row("SELECT COUNT(*) FROM passages", [], |r| r.get::<_, i64>(0)).unwrap() as u64
    }

    #[test]
    fn quotes_survive_and_no_passage_text_is_exported() {
        let conn = setup();
        let parent = temp_dir("quotes");
        let dir = PathBuf::from(export_csv(&conn, &parent, 1000).unwrap().dir);

        let (header, books) = read_csv(&dir.join("books.csv"));
        let title = header.iter().position(|h| h == "title").unwrap();
        assert!(books.iter().any(|b| b[title] == "A, \"quoted\" title"));

        let (header, _) = read_csv(&dir.join("passages.csv"));
        assert!(!header.iter().any(|h| h == "text"), "{header:?}");
        let all = fs::read_to_string(dir.join("passages.csv")).unwrap();
        assert!(!all.contains("He said"));

        let (header, ks) = read_csv(&dir.join("keystrokes.csv"));
        let col = |name: &str| header.iter().position(|h| h == name).unwrap();
        let wrong = ks.iter().find(|k| k[col("correct")] == "0").unwrap();
        assert_eq!((wrong[col("expected")].as_str(), wrong[col("typed")].as_str()), ("\"", "x"));
        assert_eq!(wrong[col("error_type")], "other");
        // The first keystroke has no interval: an empty field, not "0".
        assert_eq!(ks[0][col("interval_ms")], "");
        assert_eq!(ks[0][col("local_day")], "2026-01-02");
        fs::remove_dir_all(&parent).unwrap();
    }

    #[test]
    fn refuses_a_missing_parent_and_never_reuses_a_folder() {
        let conn = setup();
        assert!(matches!(
            export_csv(&conn, Path::new("Z:/does/not/exist"), 1000),
            Err(AppError::Invalid(_))
        ));
        let parent = temp_dir("twice");
        export_csv(&conn, &parent, 1000).unwrap();
        assert!(export_csv(&conn, &parent, 1000).is_err(), "same second, same folder");
        fs::remove_dir_all(&parent).unwrap();
    }
}

/// Exports a copy of a real database: `TT_DB=<copy> TT_OUT=<folder> cargo test --lib export_copy -- --ignored`.
/// Never point TT_DB at the live file: opening it applies migrations.
#[cfg(test)]
mod export_copy {
    #[test]
    #[ignore]
    fn export_a_database_copy() {
        let (Ok(db), Ok(out)) = (std::env::var("TT_DB"), std::env::var("TT_OUT")) else { return };
        let conn = crate::db::open(std::path::Path::new(&db)).unwrap();
        let now = crate::commands::now_ms().unwrap();
        let rep = super::export_csv(&conn, std::path::Path::new(&out), now).unwrap();
        println!("{rep:?}");
    }
}
