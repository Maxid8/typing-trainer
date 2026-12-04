//! Migration 4: keyboard tables and analysis views (design 7.1 to 7.4).
//! Every statistic is an aggregate of `v_keystroke_facts`, so the app, the
//! export and the notebook share one definition.

use rusqlite::{params, Transaction};

use super::keyboard;

/// D18: an interval counts for speed only up to this gap.
pub const CLEAN_MAX_MS: i64 = 3000;
/// D18: a sitting ends after this long without a session.
pub const SITTING_GAP_MS: i64 = 5 * 60 * 1000;

pub(super) fn m004_analysis_views(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        "CREATE TABLE key_base (
             ch    TEXT PRIMARY KEY,
             base  TEXT NOT NULL
         ) WITHOUT ROWID;
         CREATE TABLE key_adjacent (
             a  TEXT NOT NULL,
             b  TEXT NOT NULL,
             PRIMARY KEY (a, b)
         ) WITHOUT ROWID;",
    )?;
    {
        let mut ins = tx.prepare("INSERT INTO key_base (ch, base) VALUES (?1, ?2)")?;
        for (ch, base) in keyboard::base_map() {
            ins.execute(params![ch.to_string(), base.to_string()])?;
        }
        let mut ins = tx.prepare("INSERT INTO key_adjacent (a, b) VALUES (?1, ?2)")?;
        for (a, b) in keyboard::adjacent_pairs() {
            ins.execute(params![a.to_string(), b.to_string()])?;
        }
    }

    tx.execute_batch(&format!(
        "
        -- One row per keystroke with context (design 7.1).
        CREATE VIEW v_keystroke_facts AS
        WITH k AS (
            SELECT k.session_id, k.seq, k.t_ms, k.pos, k.expected, k.typed, k.correct,
                   s.passage_id, c.book_id, s.started_at_ms, s.tz_offset_min, p.text,
                   k.t_ms - LAG(k.t_ms) OVER w AS interval_ms,
                   LAG(k.correct) OVER w AS prev_correct
            FROM keystrokes k
            JOIN sessions s ON s.id = k.session_id
            JOIN passages p ON p.id = s.passage_id
            JOIN chapters c ON c.id = p.chapter_id
            WINDOW w AS (PARTITION BY k.session_id ORDER BY k.seq)
        ),
        f AS (
            SELECT k.*,
                   k.started_at_ms + k.t_ms AS at_ms,
                   CASE WHEN k.pos > 0 THEN substr(k.text, k.pos, 1) END AS prev_expected,
                   CASE WHEN k.pos + 1 < length(k.text) THEN substr(k.text, k.pos + 2, 1) END AS next_expected
            FROM k
        )
        SELECT f.session_id, f.seq, f.passage_id, f.book_id, f.at_ms, f.t_ms, f.pos,
               f.expected, f.typed, f.correct,
               date(f.at_ms / 1000, 'unixepoch', f.tz_offset_min || ' minutes') AS local_day,
               CAST(strftime('%H', f.at_ms / 1000, 'unixepoch', f.tz_offset_min || ' minutes') AS INTEGER)
                   AS local_hour,
               f.prev_expected, f.next_expected, f.interval_ms,
               COALESCE(f.correct = 1 AND f.prev_correct = 1 AND f.interval_ms <= {clean}, 0) AS clean,
               CASE
                   WHEN f.correct = 1 THEN NULL
                   WHEN kt.base = ke.base THEN 'shift'
                   WHEN EXISTS (SELECT 1 FROM key_adjacent a WHERE a.a = ke.base AND a.b = kt.base)
                       THEN 'adjacent'
                   WHEN f.typed = f.next_expected THEN 'ahead'
                   WHEN f.typed = f.prev_expected THEN 'repeat'
                   ELSE 'other'
               END AS error_type
        FROM f
        LEFT JOIN key_base ke ON ke.ch = f.expected
        LEFT JOIN key_base kt ON kt.ch = f.typed;

        -- Sessions with their sitting (design 7.4): gaps and islands.
        CREATE VIEW v_session_sittings AS
        WITH s AS (
            SELECT s.*, c.book_id,
                   CASE WHEN s.started_at_ms - LAG(s.ended_at_ms) OVER o < {gap} THEN 0 ELSE 1 END
                       AS new_sitting
            FROM sessions s
            JOIN passages p ON p.id = s.passage_id
            JOIN chapters c ON c.id = p.chapter_id
            WINDOW o AS (ORDER BY s.started_at_ms, s.id)
        )
        SELECT s.*,
               SUM(new_sitting) OVER (ORDER BY started_at_ms, id ROWS UNBOUNDED PRECEDING) AS sitting_id
        FROM s;
        ",
        clean = CLEAN_MAX_MS,
        gap = SITTING_GAP_MS,
    ))
}
