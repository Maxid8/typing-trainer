//! Queries and the session save transaction (design doc 6.5 and 6.6).

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::{blocks, AppError};
use crate::import::{ImportReport, PreparedBook};

/// Book with counts and reading progress (F3).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Book {
    pub id: i64,
    pub title: String,
    pub author: Option<String>,
    pub source_type: String,
    /// Shipped with the app (F3b, D15).
    pub bundled: bool,
    pub chapter_count: i64,
    pub passage_count: i64,
    pub done_count: i64,
    pub progress_passage_id: Option<i64>,
    pub progress_char_pos: Option<i64>,
    pub progress_updated_at_ms: Option<i64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Chapter {
    pub id: i64,
    pub idx: i64,
    pub title: Option<String>,
}

/// Passage list entry, without the full text (a novel has over 1000).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PassageMeta {
    pub id: i64,
    pub chapter_id: i64,
    pub idx: i64,
    pub preview: String,
    pub char_count: i64,
    /// A finished session exists for this passage.
    pub done: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PassageText {
    pub id: i64,
    pub book_id: i64,
    pub chapter_title: Option<String>,
    pub text: String,
    pub char_count: i64,
}

const PREVIEW_CHARS: i64 = 60;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewKeystroke {
    pub seq: i64,
    pub t_ms: i64,
    pub pos: i64,
    pub expected: String,
    pub typed: String,
    pub correct: bool,
}

/// Payload from the frontend. Errors and keystroke count are derived here,
/// so they always match the stored keystrokes.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewSession {
    pub passage_id: i64,
    pub start_pos: i64,
    pub end_pos: i64,
    pub completed: bool,
    pub tz_offset_min: i64,
    pub duration_ms: i64,
    pub wpm: f64,
    pub accuracy: f64,
    pub consistency: Option<f64>,
    pub mode: String,
    /// The open practice block, if any (design 8.5).
    #[serde(default)]
    pub block_id: Option<i64>,
    pub keystrokes: Vec<NewKeystroke>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionRow {
    pub id: i64,
    pub passage_id: i64,
    pub book_title: String,
    pub chapter_title: Option<String>,
    pub start_pos: i64,
    pub end_pos: i64,
    pub completed: bool,
    pub started_at_ms: i64,
    pub tz_offset_min: i64,
    pub duration_ms: i64,
    pub wpm: f64,
    pub accuracy: f64,
    pub consistency: Option<f64>,
    pub errors: i64,
    pub keystroke_count: i64,
}

/// Books with the most recently read first, then by id.
pub fn list_books(conn: &Connection) -> Result<Vec<Book>, AppError> {
    let mut stmt = conn.prepare(
        "SELECT b.id, b.title, b.author, b.source_type,
                COALESCE(b.file_hash LIKE 'bundled:%', 0),
                (SELECT COUNT(*) FROM chapters c WHERE c.book_id = b.id),
                (SELECT COUNT(*) FROM passages p JOIN chapters c ON c.id = p.chapter_id
                  WHERE c.book_id = b.id),
                (SELECT COUNT(*) FROM passages p JOIN chapters c ON c.id = p.chapter_id
                  WHERE c.book_id = b.id
                    AND EXISTS (SELECT 1 FROM sessions s WHERE s.passage_id = p.id AND s.completed = 1)),
                g.passage_id, g.char_pos, g.updated_at_ms
         FROM books b LEFT JOIN progress g ON g.book_id = b.id
         WHERE b.kind = 'book'
         ORDER BY g.updated_at_ms IS NULL, g.updated_at_ms DESC, b.id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(Book {
            id: r.get(0)?,
            title: r.get(1)?,
            author: r.get(2)?,
            source_type: r.get(3)?,
            bundled: r.get(4)?,
            chapter_count: r.get(5)?,
            passage_count: r.get(6)?,
            done_count: r.get(7)?,
            progress_passage_id: r.get(8)?,
            progress_char_pos: r.get(9)?,
            progress_updated_at_ms: r.get(10)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn list_chapters(conn: &Connection, book_id: i64) -> Result<Vec<Chapter>, AppError> {
    let mut stmt =
        conn.prepare("SELECT id, idx, title FROM chapters WHERE book_id = ?1 ORDER BY idx")?;
    let rows = stmt.query_map([book_id], |r| Ok(Chapter { id: r.get(0)?, idx: r.get(1)?, title: r.get(2)? }))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// All passages of a book in reading order, with a short preview and a done flag.
pub fn list_passages(conn: &Connection, book_id: i64) -> Result<Vec<PassageMeta>, AppError> {
    let mut stmt = conn.prepare(
        "SELECT p.id, p.chapter_id, p.idx, substr(p.text, 1, ?2), p.char_count,
                EXISTS (SELECT 1 FROM sessions s WHERE s.passage_id = p.id AND s.completed = 1)
         FROM passages p JOIN chapters c ON c.id = p.chapter_id
         WHERE c.book_id = ?1
         ORDER BY c.idx, p.idx",
    )?;
    let rows = stmt.query_map(params![book_id, PREVIEW_CHARS], |r| {
        Ok(PassageMeta {
            id: r.get(0)?,
            chapter_id: r.get(1)?,
            idx: r.get(2)?,
            preview: r.get(3)?,
            char_count: r.get(4)?,
            done: r.get(5)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn get_passage(conn: &Connection, passage_id: i64) -> Result<PassageText, AppError> {
    conn.query_row(
        "SELECT p.id, c.book_id, c.title, p.text, p.char_count
         FROM passages p JOIN chapters c ON c.id = p.chapter_id WHERE p.id = ?1",
        [passage_id],
        |r| {
            Ok(PassageText {
                id: r.get(0)?,
                book_id: r.get(1)?,
                chapter_title: r.get(2)?,
                text: r.get(3)?,
                char_count: r.get(4)?,
            })
        },
    )
    .optional()?
    .ok_or_else(|| invalid(format!("unknown passage {passage_id}")))
}

/// Inserts a prepared book with chapters and passages in one transaction.
pub fn insert_book(
    conn: &mut Connection,
    book: &PreparedBook,
    source_type: &str,
    file_hash: Option<&str>,
    now_ms: i64,
) -> Result<i64, AppError> {
    let tx = conn.transaction()?;
    tx.execute(
        "INSERT INTO books (title, author, lang, source_type, file_hash, imported_at_ms)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![book.title, book.author, book.lang, source_type, file_hash, now_ms],
    )?;
    let book_id = tx.last_insert_rowid();
    {
        let mut ins_ch = tx.prepare("INSERT INTO chapters (book_id, idx, title) VALUES (?1, ?2, ?3)")?;
        let mut ins_p = tx.prepare(
            "INSERT INTO passages (chapter_id, idx, text, char_count) VALUES (?1, ?2, ?3, ?4)",
        )?;
        for (ci, ch) in book.chapters.iter().enumerate() {
            ins_ch.execute(params![book_id, ci as i64, ch.title])?;
            let chapter_id = tx.last_insert_rowid();
            for (pi, text) in ch.passages.iter().enumerate() {
                ins_p.execute(params![chapter_id, pi as i64, text, text.chars().count() as i64])?;
            }
        }
    }
    tx.commit()?;
    Ok(book_id)
}

/// Import report for a book that is already in the database, found by file hash.
pub fn book_report_by_hash(conn: &Connection, hash: &str) -> Result<Option<ImportReport>, AppError> {
    Ok(conn
        .query_row(
            "SELECT b.id, b.title, b.author,
                    (SELECT COUNT(*) FROM chapters c WHERE c.book_id = b.id),
                    (SELECT COUNT(*) FROM passages p JOIN chapters c ON c.id = p.chapter_id WHERE c.book_id = b.id),
                    (SELECT COALESCE(SUM(p.char_count), 0) FROM passages p JOIN chapters c ON c.id = p.chapter_id WHERE c.book_id = b.id)
             FROM books b WHERE b.file_hash = ?1",
            [hash],
            |r| {
                Ok(ImportReport {
                    book_id: r.get(0)?,
                    title: r.get(1)?,
                    author: r.get(2)?,
                    chapters: r.get::<_, i64>(3)? as usize,
                    passages: r.get::<_, i64>(4)? as usize,
                    chars: r.get::<_, i64>(5)? as usize,
                    removed_chars: 0,
                    already_imported: true,
                })
            },
        )
        .optional()?)
}

/// Moves the bookmark of a book to the start of a passage (D13).
pub fn set_progress(conn: &Connection, book_id: i64, passage_id: i64, now_ms: i64) -> Result<(), AppError> {
    let owner: Option<i64> = conn
        .query_row(
            "SELECT c.book_id FROM passages p JOIN chapters c ON c.id = p.chapter_id WHERE p.id = ?1",
            [passage_id],
            |r| r.get(0),
        )
        .optional()?;
    if owner != Some(book_id) {
        return Err(invalid(format!("passage {passage_id} is not in book {book_id}")));
    }
    upsert_progress(conn, book_id, passage_id, 0, now_ms)?;
    Ok(())
}

fn upsert_progress(conn: &Connection, book_id: i64, passage_id: i64, char_pos: i64, now_ms: i64) -> rusqlite::Result<usize> {
    conn.execute(
        "INSERT INTO progress (book_id, passage_id, char_pos, updated_at_ms) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (book_id) DO UPDATE SET passage_id = excluded.passage_id,
             char_pos = excluded.char_pos, updated_at_ms = excluded.updated_at_ms",
        params![book_id, passage_id, char_pos, now_ms],
    )
}

/// The bookmark after a saved session: the saved end, or the next passage of
/// the book when the passage was finished (the end of the book stays put).
/// A drill never moves a bookmark (design 8.4).
fn progress_after_save(conn: &Connection, s: &NewSession, ended_at_ms: i64) -> rusqlite::Result<()> {
    let (book_id, chapter_idx, idx, kind): (i64, i64, i64, String) = conn.query_row(
        "SELECT c.book_id, c.idx, p.idx, b.kind FROM passages p JOIN chapters c ON c.id = p.chapter_id
         JOIN books b ON b.id = c.book_id WHERE p.id = ?1",
        [s.passage_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    if kind == "drill" {
        return Ok(());
    }
    let next: Option<i64> = if s.completed {
        conn.query_row(
            "SELECT p.id FROM passages p JOIN chapters c ON c.id = p.chapter_id
             WHERE c.book_id = ?1 AND (c.idx > ?2 OR (c.idx = ?2 AND p.idx > ?3))
             ORDER BY c.idx, p.idx LIMIT 1",
            params![book_id, chapter_idx, idx],
            |r| r.get(0),
        )
        .optional()?
    } else {
        None
    };
    match next {
        Some(next_id) => upsert_progress(conn, book_id, next_id, 0, ended_at_ms)?,
        None => upsert_progress(conn, book_id, s.passage_id, s.end_pos, ended_at_ms)?,
    };
    Ok(())
}

fn invalid(msg: impl Into<String>) -> AppError {
    AppError::Invalid(msg.into())
}

fn is_single_char(s: &str) -> bool {
    let mut it = s.chars();
    it.next().is_some() && it.next().is_none()
}

/// Checks the payload against the passage length. Pure, so it is easy to test.
pub fn validate(s: &NewSession, char_count: i64) -> Result<(), AppError> {
    if s.keystrokes.is_empty() {
        return Err(invalid("no keystrokes"));
    }
    if !(0 <= s.start_pos && s.start_pos < s.end_pos && s.end_pos <= char_count) {
        return Err(invalid(format!(
            "range {}..{} is not inside passage length {char_count}",
            s.start_pos, s.end_pos
        )));
    }
    if s.completed && s.end_pos != char_count {
        return Err(invalid("completed session must end at the passage end"));
    }
    if s.duration_ms < 0 {
        return Err(invalid("negative duration"));
    }
    if !s.wpm.is_finite() || !s.accuracy.is_finite() || !(0.0..=1.0).contains(&s.accuracy) {
        return Err(invalid("wpm or accuracy out of range"));
    }
    for (i, k) in s.keystrokes.iter().enumerate() {
        if k.seq != i as i64 {
            return Err(invalid(format!("keystroke seq {} at index {i}", k.seq)));
        }
        if !is_single_char(&k.expected) || !is_single_char(&k.typed) {
            return Err(invalid(format!("keystroke {i} is not a single character")));
        }
        if k.pos < s.start_pos || k.pos >= s.end_pos || k.t_ms < 0 {
            return Err(invalid(format!("keystroke {i} position or time out of range")));
        }
    }
    Ok(())
}

/// Saves one session and its keystrokes in a single transaction.
/// `ended_at_ms` is passed in, so tests control the clock.
pub fn save_session(
    conn: &mut Connection,
    s: &NewSession,
    ended_at_ms: i64,
) -> Result<i64, AppError> {
    let tx = conn.transaction()?;

    let char_count: i64 = tx
        .query_row("SELECT char_count FROM passages WHERE id = ?1", [s.passage_id], |r| r.get(0))
        .optional()?
        .ok_or_else(|| invalid(format!("unknown passage {}", s.passage_id)))?;
    validate(s, char_count)?;

    let errors = s.keystrokes.iter().filter(|k| !k.correct).count() as i64;
    // A block that ended meanwhile never costs the typed text: save without it.
    let block_id = match s.block_id {
        Some(id) if blocks::is_open(&tx, id)? => Some(id),
        _ => None,
    };
    tx.execute(
        "INSERT INTO sessions (passage_id, start_pos, end_pos, completed, started_at_ms,
             ended_at_ms, tz_offset_min, duration_ms, wpm, accuracy, consistency, errors,
             keystroke_count, mode, block_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
        params![
            s.passage_id,
            s.start_pos,
            s.end_pos,
            s.completed,
            ended_at_ms - s.duration_ms,
            ended_at_ms,
            s.tz_offset_min,
            s.duration_ms,
            s.wpm,
            s.accuracy,
            s.consistency,
            errors,
            s.keystrokes.len() as i64,
            s.mode,
            block_id,
        ],
    )?;
    let session_id = tx.last_insert_rowid();

    {
        let mut stmt = tx.prepare(
            "INSERT INTO keystrokes (session_id, seq, t_ms, pos, expected, typed, correct)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )?;
        for k in &s.keystrokes {
            stmt.execute(params![session_id, k.seq, k.t_ms, k.pos, k.expected, k.typed, k.correct])?;
        }
    }

    progress_after_save(&tx, s, ended_at_ms)?;

    // Dropping `tx` without commit rolls back, so every `?` above is safe.
    tx.commit()?;
    Ok(session_id)
}

pub fn list_sessions(conn: &Connection, limit: i64) -> Result<Vec<SessionRow>, AppError> {
    let mut stmt = conn.prepare(
        "SELECT s.id, s.passage_id, b.title, c.title, s.start_pos, s.end_pos, s.completed,
                s.started_at_ms, s.tz_offset_min, s.duration_ms, s.wpm, s.accuracy,
                s.consistency, s.errors, s.keystroke_count
         FROM sessions s
         JOIN passages p ON p.id = s.passage_id
         JOIN chapters c ON c.id = p.chapter_id
         JOIN books b ON b.id = c.book_id
         ORDER BY s.started_at_ms DESC, s.id DESC
         LIMIT ?1",
    )?;
    let rows = stmt.query_map([limit], |r| {
        Ok(SessionRow {
            id: r.get(0)?,
            passage_id: r.get(1)?,
            book_title: r.get(2)?,
            chapter_title: r.get(3)?,
            start_pos: r.get(4)?,
            end_pos: r.get(5)?,
            completed: r.get(6)?,
            started_at_ms: r.get(7)?,
            tz_offset_min: r.get(8)?,
            duration_ms: r.get(9)?,
            wpm: r.get(10)?,
            accuracy: r.get(11)?,
            consistency: r.get(12)?,
            errors: r.get(13)?,
            keystroke_count: r.get(14)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_conn;

    fn builtin_id(conn: &Connection) -> i64 {
        list_books(conn).unwrap().iter().find(|b| b.source_type == "builtin").unwrap().id
    }

    fn nth_passage(conn: &Connection, n: usize) -> PassageText {
        let id = list_passages(conn, builtin_id(conn)).unwrap()[n].id;
        get_passage(conn, id).unwrap()
    }

    fn first_passage(conn: &Connection) -> PassageText {
        nth_passage(conn, 0)
    }

    fn progress(conn: &Connection, book_id: i64) -> Option<(i64, i64)> {
        conn.query_row(
            "SELECT passage_id, char_pos FROM progress WHERE book_id = ?1",
            [book_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .unwrap()
    }

    fn keys(start: i64, n: i64) -> Vec<NewKeystroke> {
        (0..n)
            .map(|i| NewKeystroke {
                seq: i,
                t_ms: i * 200,
                pos: start + i,
                expected: "a".into(),
                typed: "a".into(),
                correct: true,
            })
            .collect()
    }

    fn session(passage: &PassageText, start: i64, end: i64) -> NewSession {
        NewSession {
            passage_id: passage.id,
            start_pos: start,
            end_pos: end,
            completed: end == passage.char_count,
            tz_offset_min: 60,
            duration_ms: (end - start - 1) * 200,
            wpm: 60.0,
            accuracy: 1.0,
            consistency: None,
            mode: "blocking".into(),
            block_id: None,
            keystrokes: keys(start, end - start),
        }
    }

    fn count(conn: &Connection, table: &str) -> i64 {
        conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn builtin_book_and_passages_are_seeded() {
        let conn = test_conn();
        let books = list_books(&conn).unwrap();
        assert_eq!(books.len(), 1);
        assert_eq!(books[0].source_type, "builtin");
        assert_eq!((books[0].chapter_count, books[0].passage_count, books[0].done_count), (5, 5, 0));
        assert_eq!(books[0].progress_passage_id, None);

        let passages = list_passages(&conn, books[0].id).unwrap();
        assert_eq!(passages.len(), 5);
        assert_eq!(passages[0].preview.len(), PREVIEW_CHARS as usize);
        let p = get_passage(&conn, passages[0].id).unwrap();
        assert!(p.text.starts_with("It is a truth universally acknowledged"));
        assert!(p.text.starts_with(&passages[0].preview));
        assert_eq!(p.char_count, p.text.chars().count() as i64);
        assert_eq!(list_chapters(&conn, books[0].id).unwrap().len(), 5);
    }

    #[test]
    fn save_writes_session_and_keystrokes() {
        let mut conn = test_conn();
        let p = first_passage(&conn);
        let mut s = session(&p, 0, 10);
        s.keystrokes[3].correct = false;
        s.keystrokes[3].typed = "x".into();

        let id = save_session(&mut conn, &s, 1_000_000).unwrap();

        let (started, errors, kcount, completed): (i64, i64, i64, bool) = conn
            .query_row(
                "SELECT started_at_ms, errors, keystroke_count, completed FROM sessions WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(started, 1_000_000 - 1800);
        assert_eq!(errors, 1, "errors are derived from keystrokes");
        assert_eq!(kcount, 10);
        assert!(!completed);
        assert_eq!(count(&conn, "keystrokes"), 10);
    }

    #[test]
    fn failure_inside_transaction_rolls_back_everything() {
        let mut conn = test_conn();
        // Make the 6th keystroke insert fail after the session row is written.
        conn.execute_batch(
            "CREATE TRIGGER fail_on_seq5 BEFORE INSERT ON keystrokes
             WHEN NEW.seq = 5 BEGIN SELECT RAISE(ABORT, 'forced failure'); END;",
        )
        .unwrap();
        let p = first_passage(&conn);

        let result = save_session(&mut conn, &session(&p, 0, 10), 1_000_000);

        assert!(matches!(result, Err(AppError::Db(_))));
        assert_eq!(count(&conn, "sessions"), 0);
        assert_eq!(count(&conn, "keystrokes"), 0);
    }

    #[test]
    fn unknown_passage_is_rejected() {
        let mut conn = test_conn();
        let p = first_passage(&conn);
        let mut s = session(&p, 0, 5);
        s.passage_id = 9999;
        assert!(matches!(save_session(&mut conn, &s, 0), Err(AppError::Invalid(_))));
        assert_eq!(count(&conn, "sessions"), 0);
    }

    #[test]
    fn validation_rejects_bad_payloads() {
        let conn = test_conn();
        let p = first_passage(&conn);
        let n = p.char_count;
        let ok = || session(&p, 0, 5);
        assert!(validate(&ok(), n).is_ok());

        let mut cases: Vec<(&str, NewSession)> = Vec::new();
        let mut s = ok(); s.keystrokes.clear(); cases.push(("no keystrokes", s));
        let mut s = ok(); s.start_pos = 5; cases.push(("empty range", s));
        let mut s = ok(); s.end_pos = n + 1; cases.push(("past the end", s));
        let mut s = ok(); s.completed = true; cases.push(("completed but not at end", s));
        let mut s = ok(); s.keystrokes[2].seq = 7; cases.push(("seq gap", s));
        let mut s = ok(); s.keystrokes[1].typed = "ab".into(); cases.push(("multi char", s));
        let mut s = ok(); s.keystrokes[0].typed = String::new(); cases.push(("empty char", s));
        let mut s = ok(); s.keystrokes[4].pos = 5; cases.push(("pos outside range", s));
        let mut s = ok(); s.accuracy = 1.5; cases.push(("accuracy > 1", s));
        let mut s = ok(); s.wpm = f64::NAN; cases.push(("wpm NaN", s));
        let mut s = ok(); s.duration_ms = -1; cases.push(("negative duration", s));

        for (name, s) in cases {
            assert!(matches!(validate(&s, n), Err(AppError::Invalid(_))), "accepted: {name}");
        }
    }

    #[test]
    fn history_is_newest_first_with_titles() {
        let mut conn = test_conn();
        let p = first_passage(&conn);
        let old = save_session(&mut conn, &session(&p, 0, 5), 1_000_000).unwrap();
        let new = save_session(&mut conn, &session(&p, 5, 10), 2_000_000).unwrap();

        let rows = list_sessions(&conn, 10).unwrap();
        assert_eq!(rows.iter().map(|r| r.id).collect::<Vec<_>>(), vec![new, old]);
        assert_eq!(rows[0].book_title, "Sample passages");
        assert_eq!(rows[0].chapter_title.as_deref(), p.chapter_title.as_deref());
        assert_eq!(list_sessions(&conn, 1).unwrap().len(), 1);
    }

    #[test]
    fn completed_session_is_accepted_at_passage_end() {
        let mut conn = test_conn();
        let p = first_passage(&conn);
        let s = session(&p, p.char_count - 5, p.char_count);
        assert!(s.completed);
        save_session(&mut conn, &s, 5_000).unwrap();
        assert!(list_sessions(&conn, 1).unwrap()[0].completed);
    }

    #[test]
    fn partial_save_moves_bookmark_to_saved_end() {
        let mut conn = test_conn();
        let p = first_passage(&conn);
        save_session(&mut conn, &session(&p, 0, 40), 1_000).unwrap();
        assert_eq!(progress(&conn, p.book_id), Some((p.id, 40)));
        assert!(!list_passages(&conn, p.book_id).unwrap()[0].done);
    }

    #[test]
    fn finished_passage_moves_bookmark_to_next_passage_and_marks_done() {
        let mut conn = test_conn();
        let p = first_passage(&conn);
        let second = nth_passage(&conn, 1);
        save_session(&mut conn, &session(&p, 0, 40), 1_000).unwrap();
        save_session(&mut conn, &session(&p, 40, p.char_count), 2_000).unwrap();

        assert_eq!(progress(&conn, p.book_id), Some((second.id, 0)));
        let metas = list_passages(&conn, p.book_id).unwrap();
        assert_eq!(metas.iter().map(|m| m.done).collect::<Vec<_>>(), vec![true, false, false, false, false]);
        let book = &list_books(&conn).unwrap()[0];
        assert_eq!(book.done_count, 1);
        assert_eq!(book.progress_passage_id, Some(second.id));
    }

    #[test]
    fn finishing_the_last_passage_keeps_the_bookmark_at_its_end() {
        let mut conn = test_conn();
        let last = nth_passage(&conn, 4);
        save_session(&mut conn, &session(&last, 0, last.char_count), 1_000).unwrap();
        assert_eq!(progress(&conn, last.book_id), Some((last.id, last.char_count)));
    }

    #[test]
    fn set_progress_checks_the_book() {
        let conn = test_conn();
        let p = nth_passage(&conn, 2);
        set_progress(&conn, p.book_id, p.id, 5).unwrap();
        assert_eq!(progress(&conn, p.book_id), Some((p.id, 0)));
        assert!(matches!(set_progress(&conn, p.book_id + 1, p.id, 5), Err(AppError::Invalid(_))));
    }

    #[test]
    fn recently_read_books_come_first() {
        let mut conn = test_conn();
        let book = crate::import::PreparedBook {
            title: "Other".into(),
            author: None,
            lang: "en".into(),
            chapters: vec![crate::import::PreparedChapter { title: "C".into(), passages: vec!["Text.".into()] }],
            removed_chars: 0,
        };
        let other = insert_book(&mut conn, &book, "epub", Some("hash"), 0).unwrap();
        let other_passage = list_passages(&conn, other).unwrap()[0].id;
        set_progress(&conn, other, other_passage, 10).unwrap();
        let ids: Vec<i64> = list_books(&conn).unwrap().iter().map(|b| b.id).collect();
        assert_eq!(ids[0], other);
        assert_eq!(get_passage(&conn, other_passage).unwrap().text, "Text.");
    }
}
