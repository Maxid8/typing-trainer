//! Practice blocks, the pomodoro module (design 8.5, decision D22).
//!
//! Only active typing counts: a block's time is the sum of its session
//! durations. The frontend adds the open session's time to show the clock.

use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};

use super::AppError;

const MIN: i64 = 60_000;

pub(super) fn m006_blocks(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        "CREATE TABLE settings (
             key    TEXT PRIMARY KEY,
             value  TEXT NOT NULL
         ) WITHOUT ROWID;

         -- break_skipped: NULL until the break ends (or if the app closed during it).
         CREATE TABLE practice_blocks (
             id             INTEGER PRIMARY KEY,
             started_at_ms  INTEGER NOT NULL,
             ended_at_ms    INTEGER,
             tz_offset_min  INTEGER NOT NULL,
             planned_ms     INTEGER NOT NULL CHECK (planned_ms > 0),
             active_ms      INTEGER NOT NULL DEFAULT 0,
             completed      INTEGER NOT NULL DEFAULT 0 CHECK (completed IN (0, 1)),
             break_skipped  INTEGER CHECK (break_skipped IN (0, 1))
         );

         ALTER TABLE sessions ADD COLUMN block_id INTEGER REFERENCES practice_blocks(id) ON DELETE SET NULL;
         CREATE INDEX ix_sessions_block ON sessions (block_id);",
    )
}

// ---- Settings ------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BlockSettings {
    pub block_min: i64,
    pub break_min: i64,
    pub daily_goal: i64,
}

impl Default for BlockSettings {
    /// D22 defaults.
    fn default() -> Self {
        BlockSettings { block_min: 25, break_min: 5, daily_goal: 4 }
    }
}

const KEYS: [&str; 3] = ["block_min", "break_min", "daily_goal"];
const LIMITS: [(i64, i64); 3] = [(5, 90), (1, 30), (1, 20)];

pub fn get_settings(conn: &Connection) -> Result<BlockSettings, AppError> {
    let mut v = [0i64; 3];
    let d = BlockSettings::default();
    let defaults = [d.block_min, d.break_min, d.daily_goal];
    for (i, key) in KEYS.iter().enumerate() {
        let stored: Option<String> =
            conn.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0)).optional()?;
        // A missing or unreadable value falls back to the default.
        v[i] = stored.and_then(|s| s.parse().ok()).filter(|x| (LIMITS[i].0..=LIMITS[i].1).contains(x)).unwrap_or(defaults[i]);
    }
    Ok(BlockSettings { block_min: v[0], break_min: v[1], daily_goal: v[2] })
}

pub fn set_settings(conn: &Connection, s: &BlockSettings) -> Result<(), AppError> {
    let v = [s.block_min, s.break_min, s.daily_goal];
    for (i, key) in KEYS.iter().enumerate() {
        let (lo, hi) = LIMITS[i];
        if !(lo..=hi).contains(&v[i]) {
            return Err(AppError::Invalid(format!("{key} must be between {lo} and {hi}")));
        }
    }
    for (i, key) in KEYS.iter().enumerate() {
        conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            params![key, v[i].to_string()],
        )?;
    }
    Ok(())
}

// ---- Blocks --------------------------------------------------------------------

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Block {
    pub id: i64,
    pub started_at_ms: i64,
    pub planned_ms: i64,
    /// Sum of the block's saved session durations.
    pub active_ms: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockStatus {
    pub settings: BlockSettings,
    pub open: Option<Block>,
    /// Completed blocks started on the local day of `now`.
    pub done_today: i64,
}

fn active_ms(conn: &Connection, id: i64) -> rusqlite::Result<i64> {
    conn.query_row("SELECT COALESCE(SUM(duration_ms), 0) FROM sessions WHERE block_id = ?1", [id], |r| r.get(0))
}

fn open_block(conn: &Connection) -> Result<Option<Block>, AppError> {
    let row: Option<(i64, i64, i64)> = conn
        .query_row(
            "SELECT id, started_at_ms, planned_ms FROM practice_blocks WHERE ended_at_ms IS NULL
             ORDER BY id DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    Ok(match row {
        Some((id, started_at_ms, planned_ms)) => {
            Some(Block { id, started_at_ms, planned_ms, active_ms: active_ms(conn, id)? })
        }
        None => None,
    })
}

pub fn status(conn: &Connection, now_ms: i64, tz_offset_min: i64) -> Result<BlockStatus, AppError> {
    let done_today: i64 = conn.query_row(
        "SELECT COUNT(*) FROM practice_blocks
         WHERE completed = 1
           AND date(started_at_ms / 1000, 'unixepoch', tz_offset_min || ' minutes')
             = date(?1 / 1000, 'unixepoch', ?2 || ' minutes')",
        params![now_ms, tz_offset_min],
        |r| r.get(0),
    )?;
    Ok(BlockStatus { settings: get_settings(conn)?, open: open_block(conn)?, done_today })
}

/// Ends blocks left open, for example by closing the app, as not completed.
pub fn close_open(conn: &Connection, now_ms: i64) -> Result<usize, AppError> {
    let ids: Vec<i64> = {
        let mut stmt = conn.prepare("SELECT id FROM practice_blocks WHERE ended_at_ms IS NULL")?;
        stmt.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?
    };
    for &id in &ids {
        finish(conn, id, false, now_ms)?;
    }
    Ok(ids.len())
}

pub fn start(conn: &Connection, now_ms: i64, tz_offset_min: i64) -> Result<Block, AppError> {
    close_open(conn, now_ms)?;
    let planned_ms = get_settings(conn)?.block_min * MIN;
    conn.execute(
        "INSERT INTO practice_blocks (started_at_ms, tz_offset_min, planned_ms) VALUES (?1, ?2, ?3)",
        params![now_ms, tz_offset_min, planned_ms],
    )?;
    Ok(Block { id: conn.last_insert_rowid(), started_at_ms: now_ms, planned_ms, active_ms: 0 })
}

/// Ends a block. `completed`: its time was reached (not stopped early).
pub fn finish(conn: &Connection, id: i64, completed: bool, now_ms: i64) -> Result<(), AppError> {
    let active = active_ms(conn, id)?;
    let n = conn.execute(
        "UPDATE practice_blocks SET ended_at_ms = ?2, active_ms = ?3, completed = ?4
         WHERE id = ?1 AND ended_at_ms IS NULL",
        params![id, now_ms, active, completed],
    )?;
    if n == 0 {
        return Err(AppError::Invalid(format!("block {id} is not open")));
    }
    Ok(())
}

/// Records how the break after a finished block ended.
pub fn record_break(conn: &Connection, id: i64, skipped: bool) -> Result<(), AppError> {
    let n = conn.execute(
        "UPDATE practice_blocks SET break_skipped = ?2 WHERE id = ?1 AND ended_at_ms IS NOT NULL",
        params![id, skipped],
    )?;
    if n == 0 {
        return Err(AppError::Invalid(format!("block {id} has not ended")));
    }
    Ok(())
}

/// Whether a block exists and is still open (used by `save_session`).
pub fn is_open(conn: &Connection, id: i64) -> rusqlite::Result<bool> {
    Ok(conn
        .query_row("SELECT ended_at_ms IS NULL FROM practice_blocks WHERE id = ?1", [id], |r| r.get(0))
        .optional()?
        .unwrap_or(false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::repo::{self, NewKeystroke, NewSession};
    use crate::db::test_conn;

    /// 2026-01-01 23:30 UTC.
    const T0: i64 = 1_767_310_200_000;

    fn save(conn: &mut Connection, block_id: Option<i64>, duration_ms: i64, ended_at_ms: i64) -> i64 {
        let pid = repo::list_passages(conn, repo::list_books(conn).unwrap()[0].id).unwrap()[0].id;
        let s = NewSession {
            passage_id: pid,
            start_pos: 0,
            end_pos: 1,
            completed: false,
            tz_offset_min: 0,
            duration_ms,
            wpm: 10.0,
            accuracy: 1.0,
            consistency: None,
            mode: "blocking".into(),
            block_id,
            keystrokes: vec![NewKeystroke {
                seq: 0,
                t_ms: 0,
                pos: 0,
                expected: "x".into(),
                typed: "x".into(),
                correct: true,
            }],
        };
        // The first character of the built-in passage is not "x", but the
        // stored keystroke content does not matter for blocks.
        repo::save_session(conn, &s, ended_at_ms).unwrap()
    }

    fn block_of(conn: &Connection, session: i64) -> Option<i64> {
        conn.query_row("SELECT block_id FROM sessions WHERE id = ?1", [session], |r| r.get(0)).unwrap()
    }

    #[test]
    fn settings_default_round_trip_and_limits() {
        let conn = test_conn();
        assert_eq!(get_settings(&conn).unwrap(), BlockSettings::default());
        let s = BlockSettings { block_min: 50, break_min: 10, daily_goal: 2 };
        set_settings(&conn, &s).unwrap();
        assert_eq!(get_settings(&conn).unwrap(), s);
        for bad in [
            BlockSettings { block_min: 4, ..s },
            BlockSettings { block_min: 91, ..s },
            BlockSettings { break_min: 0, ..s },
            BlockSettings { daily_goal: 21, ..s },
        ] {
            assert!(set_settings(&conn, &bad).is_err(), "{bad:?}");
        }
        assert_eq!(get_settings(&conn).unwrap(), s, "a rejected update changes nothing");
        conn.execute("UPDATE settings SET value = 'abc' WHERE key = 'break_min'", []).unwrap();
        assert_eq!(get_settings(&conn).unwrap().break_min, 5);
        conn.execute("UPDATE settings SET value = '500' WHERE key = 'block_min'", []).unwrap();
        assert_eq!(get_settings(&conn).unwrap().block_min, 25, "out of range falls back too");
    }

    #[test]
    fn active_time_is_the_sum_of_the_block_sessions() {
        let mut conn = test_conn();
        let b = start(&conn, T0, 60).unwrap();
        assert_eq!(b.planned_ms, 25 * MIN);
        save(&mut conn, Some(b.id), 40_000, T0 + 60_000);
        save(&mut conn, None, 99_000, T0 + 120_000); // free practice, not in the block
        save(&mut conn, Some(b.id), 2_000, T0 + 180_000);
        assert_eq!(status(&conn, T0, 60).unwrap().open.unwrap().active_ms, 42_000);

        finish(&conn, b.id, true, T0 + 200_000).unwrap();
        let (active, completed): (i64, bool) = conn
            .query_row("SELECT active_ms, completed FROM practice_blocks WHERE id = ?1", [b.id], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        assert_eq!((active, completed), (42_000, true));
        assert!(status(&conn, T0, 60).unwrap().open.is_none());
        assert!(finish(&conn, b.id, true, T0 + 300_000).is_err(), "twice");
    }

    #[test]
    fn a_session_for_an_ended_block_is_saved_without_it() {
        let mut conn = test_conn();
        let b = start(&conn, T0, 0).unwrap();
        let inside = save(&mut conn, Some(b.id), 1000, T0 + 10_000);
        finish(&conn, b.id, false, T0 + 20_000).unwrap();
        let late = save(&mut conn, Some(b.id), 1000, T0 + 30_000);
        let unknown = save(&mut conn, Some(9999), 1000, T0 + 40_000);
        assert_eq!((block_of(&conn, inside), block_of(&conn, late), block_of(&conn, unknown)), (Some(b.id), None, None));
    }

    #[test]
    fn done_today_counts_completed_blocks_of_the_local_day() {
        let conn = test_conn();
        // Started 23:30 UTC: 2026-01-02 at +60 minutes, 2026-01-01 in UTC.
        let a = start(&conn, T0, 60).unwrap();
        finish(&conn, a.id, true, T0 + 1).unwrap();
        let b = start(&conn, T0 + 2, 60).unwrap();
        finish(&conn, b.id, false, T0 + 3).unwrap(); // stopped early: not counted
        let next_morning = T0 + 10 * 60 * MIN; // 09:30 UTC, 10:30 local on 2026-01-02
        assert_eq!(status(&conn, next_morning, 60).unwrap().done_today, 1);
        assert_eq!(status(&conn, next_morning + 24 * 60 * MIN, 60).unwrap().done_today, 0);
    }

    #[test]
    fn starting_closes_a_block_left_open() {
        let conn = test_conn();
        let old = start(&conn, T0, 0).unwrap();
        let new = start(&conn, T0 + 5000, 0).unwrap();
        let (ended, completed): (Option<i64>, bool) = conn
            .query_row("SELECT ended_at_ms, completed FROM practice_blocks WHERE id = ?1", [old.id], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        assert_eq!((ended, completed), (Some(T0 + 5000), false));
        assert_eq!(status(&conn, T0, 0).unwrap().open.unwrap().id, new.id);
        assert_eq!(close_open(&conn, T0 + 9000).unwrap(), 1);
        assert!(status(&conn, T0, 0).unwrap().open.is_none());
    }

    #[test]
    fn a_break_is_recorded_only_after_the_block_ended() {
        let conn = test_conn();
        let b = start(&conn, T0, 0).unwrap();
        assert!(record_break(&conn, b.id, true).is_err());
        finish(&conn, b.id, true, T0 + 1).unwrap();
        record_break(&conn, b.id, true).unwrap();
        let skipped: Option<bool> =
            conn.query_row("SELECT break_skipped FROM practice_blocks WHERE id = ?1", [b.id], |r| r.get(0)).unwrap();
        assert_eq!(skipped, Some(true));
    }
}
