//! Queries and the session save transaction (design doc 6.5 and 6.6).

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::AppError;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Book {
    pub id: i64,
    pub title: String,
    pub author: Option<String>,
    pub source_type: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Passage {
    pub id: i64,
    pub chapter_idx: i64,
    pub chapter_title: Option<String>,
    pub idx: i64,
    pub text: String,
    pub char_count: i64,
}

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

pub fn list_books(conn: &Connection) -> Result<Vec<Book>, AppError> {
    let mut stmt =
        conn.prepare("SELECT id, title, author, source_type FROM books ORDER BY id")?;
    let rows = stmt.query_map([], |r| {
        Ok(Book { id: r.get(0)?, title: r.get(1)?, author: r.get(2)?, source_type: r.get(3)? })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn list_passages(conn: &Connection, book_id: i64) -> Result<Vec<Passage>, AppError> {
    let mut stmt = conn.prepare(
        "SELECT p.id, c.idx, c.title, p.idx, p.text, p.char_count
         FROM passages p JOIN chapters c ON c.id = p.chapter_id
         WHERE c.book_id = ?1
         ORDER BY c.idx, p.idx",
    )?;
    let rows = stmt.query_map([book_id], |r| {
        Ok(Passage {
            id: r.get(0)?,
            chapter_idx: r.get(1)?,
            chapter_title: r.get(2)?,
            idx: r.get(3)?,
            text: r.get(4)?,
            char_count: r.get(5)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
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
    tx.execute(
        "INSERT INTO sessions (passage_id, start_pos, end_pos, completed, started_at_ms,
             ended_at_ms, tz_offset_min, duration_ms, wpm, accuracy, consistency, errors,
             keystroke_count, mode)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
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

    fn first_passage(conn: &Connection) -> Passage {
        let book = &list_books(conn).unwrap()[0];
        list_passages(conn, book.id).unwrap().remove(0)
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

    fn session(passage: &Passage, start: i64, end: i64) -> NewSession {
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
        let passages = list_passages(&conn, books[0].id).unwrap();
        assert_eq!(passages.len(), 5);
        assert!(passages[0].text.starts_with("It is a truth universally acknowledged"));
        assert_eq!(passages[0].char_count, passages[0].text.chars().count() as i64);
        let idxs: Vec<i64> = passages.iter().map(|p| p.chapter_idx).collect();
        assert_eq!(idxs, vec![0, 1, 2, 3, 4]);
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
}
