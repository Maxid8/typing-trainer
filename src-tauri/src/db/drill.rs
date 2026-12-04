//! Adaptive drills (design 8.1 to 8.4, decisions D20 and D21).
//!
//! A drill is a passage of a hidden book (`books.kind = 'drill'`) made of real
//! sentences from the user's books, chosen for their density of weak units.

use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::Serialize;

use super::repo::{self, PassageText};
use super::AppError;
use crate::import::chunk::is_sentence_end;

/// D21: weight of the overall value in the shrunk estimate.
pub const PRIOR_K: f64 = 20.0;
/// Weak units are computed over this window.
pub const WINDOW_MS: i64 = 30 * 24 * 60 * 60 * 1000;
/// Below this many clean keystrokes in the window there is no drill.
pub const MIN_CLEAN: i64 = 2000;
pub const MIN_BIGRAM_N: i64 = 10;
pub const MIN_KEY_N: i64 = 20;
pub const MIN_WEAKNESS: f64 = 1.1;
pub const MAX_BIGRAMS: usize = 5;
pub const MAX_KEYS: usize = 3;
pub const SENTENCE_MIN: usize = 40;
pub const SENTENCE_MAX: usize = 300;
pub const DRILL_CHARS: usize = 600;
/// Fewer candidates than this in the current book: use all books.
pub const MIN_CANDIDATES: usize = 3;
/// Sentences used in a drill this recently are skipped.
pub const REUSE_AFTER_MS: i64 = 7 * 24 * 60 * 60 * 1000;

const DRILL_BOOK_KEY: &str = "drill:book";

pub(super) fn m005_drills(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        "ALTER TABLE books ADD COLUMN kind TEXT NOT NULL DEFAULT 'book' CHECK (kind IN ('book', 'drill'));

         CREATE TABLE drills (
             passage_id      INTEGER PRIMARY KEY REFERENCES passages(id) ON DELETE CASCADE,
             created_at_ms   INTEGER NOT NULL,
             tz_offset_min   INTEGER NOT NULL,
             source_book_id  INTEGER REFERENCES books(id) ON DELETE SET NULL
         );

         -- value and overall: mean clean interval in ms (bigram) or error rate (key).
         CREATE TABLE drill_targets (
             passage_id  INTEGER NOT NULL REFERENCES drills(passage_id) ON DELETE CASCADE,
             kind        TEXT    NOT NULL CHECK (kind IN ('bigram', 'key')),
             unit        TEXT    NOT NULL,
             n           INTEGER NOT NULL,
             value       REAL    NOT NULL,
             overall     REAL    NOT NULL,
             weakness    REAL    NOT NULL,
             PRIMARY KEY (passage_id, kind, unit)
         ) WITHOUT ROWID;

         -- Character range [start, end) of a source passage, in drill order.
         CREATE TABLE drill_sources (
             passage_id         INTEGER NOT NULL REFERENCES drills(passage_id) ON DELETE CASCADE,
             seq                INTEGER NOT NULL,
             source_passage_id  INTEGER NOT NULL REFERENCES passages(id) ON DELETE CASCADE,
             start              INTEGER NOT NULL,
             end                INTEGER NOT NULL,
             PRIMARY KEY (passage_id, seq)
         ) WITHOUT ROWID;

         CREATE INDEX ix_drill_sources_source ON drill_sources (source_passage_id);",
    )
}

// ---- Weak units (8.1) -------------------------------------------------------

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    /// "bigram" or "key".
    pub kind: String,
    pub unit: String,
    pub n: i64,
    /// Mean clean interval in ms (bigram) or error rate (key), unshrunk.
    pub value: f64,
    pub overall: f64,
    pub weakness: f64,
}

/// D21: the unit's value pulled towards the overall value, as a ratio to it.
pub fn weakness(n: i64, value: f64, overall: f64) -> f64 {
    let shrunk = (n as f64 * value + PRIOR_K * overall) / (n as f64 + PRIOR_K);
    shrunk / overall
}

#[derive(Debug)]
pub struct WeakUnits {
    pub clean_keystrokes: i64,
    pub targets: Vec<Target>,
}

fn ranked(mut v: Vec<Target>, max: usize) -> Vec<Target> {
    v.retain(|t| t.weakness > MIN_WEAKNESS);
    v.sort_by(|a, b| b.weakness.total_cmp(&a.weakness).then_with(|| a.unit.cmp(&b.unit)));
    v.truncate(max);
    v
}

pub fn weak_units(conn: &Connection, now_ms: i64) -> Result<WeakUnits, AppError> {
    let from = now_ms - WINDOW_MS;
    let (clean, overall_ms): (i64, Option<f64>) = conn.query_row(
        "SELECT COUNT(*), AVG(interval_ms) FROM v_keystroke_facts WHERE clean = 1 AND at_ms >= ?1",
        [from],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let overall_err: Option<f64> = conn.query_row(
        "SELECT AVG(1.0 - correct) FROM v_keystroke_facts WHERE at_ms >= ?1",
        [from],
        |r| r.get(0),
    )?;
    let mut out = WeakUnits { clean_keystrokes: clean, targets: Vec::new() };
    if clean < MIN_CLEAN {
        return Ok(out);
    }

    if let Some(overall) = overall_ms.filter(|v| *v > 0.0) {
        let mut stmt = conn.prepare(
            "SELECT prev_expected || expected, COUNT(*), AVG(interval_ms) FROM v_keystroke_facts
             WHERE clean = 1 AND prev_expected IS NOT NULL AND at_ms >= ?1
             GROUP BY prev_expected, expected HAVING COUNT(*) >= ?2",
        )?;
        let rows = stmt.query_map(params![from, MIN_BIGRAM_N], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, f64>(2)?))
        })?;
        let mut v = Vec::new();
        for row in rows {
            let (unit, n, value) = row?;
            v.push(Target { kind: "bigram".into(), weakness: weakness(n, value, overall), unit, n, value, overall });
        }
        out.targets.extend(ranked(v, MAX_BIGRAMS));
    }

    if let Some(overall) = overall_err.filter(|v| *v > 0.0) {
        let mut stmt = conn.prepare(
            "SELECT expected, COUNT(*), AVG(1.0 - correct) FROM v_keystroke_facts
             WHERE at_ms >= ?1 GROUP BY expected HAVING COUNT(*) >= ?2",
        )?;
        let rows = stmt.query_map(params![from, MIN_KEY_N], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, f64>(2)?))
        })?;
        let mut v = Vec::new();
        for row in rows {
            let (unit, n, value) = row?;
            // Keys: letters and digits only (design 8.1).
            if !unit.chars().all(|c| c.is_ascii_alphanumeric()) {
                continue;
            }
            v.push(Target { kind: "key".into(), weakness: weakness(n, value, overall), unit, n, value, overall });
        }
        out.targets.extend(ranked(v, MAX_KEYS));
    }
    Ok(out)
}

// ---- Sentences (8.2) --------------------------------------------------------

/// Sentences of a passage as byte ranges, by the engine's sentence rule.
/// Passage text is ASCII after normalization (4.2), so bytes are characters.
pub fn sentences(text: &str) -> Vec<(usize, usize)> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut start = 0;
    for end in 1..=b.len() {
        if is_sentence_end(b, end) {
            let s = start + b[start..end].iter().take_while(|c| **c == b' ').count();
            if s < end {
                out.push((s, end));
            }
            start = end;
        }
    }
    out
}

fn count_occurrences(hay: &str, needle: &str) -> usize {
    // Overlapping, so "aaa" holds "aa" twice, as typing it does.
    (0..hay.len().saturating_sub(needle.len() - 1)).filter(|&i| hay[i..].starts_with(needle)).count()
}

/// Weak units per character of the sentence (design 8.2).
pub fn score(sentence: &str, targets: &[Target]) -> f64 {
    let sum: f64 = targets
        .iter()
        .map(|t| count_occurrences(sentence, &t.unit) as f64 * (t.weakness - 1.0))
        .sum();
    sum / sentence.len() as f64
}

#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub passage_id: i64,
    /// Reading order: (book id, chapter idx, passage idx).
    pub order: (i64, i64, i64),
    pub start: usize,
    pub end: usize,
    pub text: String,
    pub score: f64,
}

/// Best sentences, at most one per passage, up to `DRILL_CHARS`, in book order.
pub fn pick(mut cands: Vec<Candidate>) -> Vec<Candidate> {
    cands.retain(|c| c.score > 0.0);
    cands.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.order.cmp(&b.order)).then(a.start.cmp(&b.start)));
    let mut chosen: Vec<Candidate> = Vec::new();
    let mut len = 0;
    for c in cands {
        if chosen.iter().any(|x| x.passage_id == c.passage_id) {
            continue;
        }
        let add = c.text.len() + usize::from(!chosen.is_empty());
        if len + add > DRILL_CHARS {
            continue;
        }
        len += add;
        chosen.push(c);
    }
    chosen.sort_by(|a, b| a.order.cmp(&b.order).then(a.start.cmp(&b.start)));
    chosen
}

/// Candidate sentences from one book, or from every non-drill book if `book_id` is None.
fn candidates(conn: &Connection, book_id: Option<i64>, targets: &[Target], now_ms: i64) -> Result<Vec<Candidate>, AppError> {
    let mut used_stmt = conn.prepare(
        "SELECT ds.source_passage_id, ds.start, ds.end FROM drill_sources ds
         JOIN drills d ON d.passage_id = ds.passage_id WHERE d.created_at_ms >= ?1",
    )?;
    let used: Vec<(i64, i64, i64)> = used_stmt
        .query_map([now_ms - REUSE_AFTER_MS], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_, _>>()?;

    let mut stmt = conn.prepare(
        "SELECT p.id, b.id, c.idx, p.idx, p.text FROM passages p
         JOIN chapters c ON c.id = p.chapter_id JOIN books b ON b.id = c.book_id
         WHERE b.kind = 'book' AND (?1 IS NULL OR b.id = ?1)",
    )?;
    let mut rows = stmt.query([book_id])?;
    let mut out = Vec::new();
    while let Some(r) = rows.next()? {
        let (pid, bid, ci, pi, text): (i64, i64, i64, i64, String) = (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?);
        if !text.is_ascii() {
            continue;
        }
        for (s, e) in sentences(&text) {
            let len = e - s;
            if !(SENTENCE_MIN..=SENTENCE_MAX).contains(&len) {
                continue;
            }
            if used.iter().any(|&(up, us, ue)| up == pid && us == s as i64 && ue == e as i64) {
                continue;
            }
            let sentence = &text[s..e];
            out.push(Candidate {
                passage_id: pid,
                order: (bid, ci, pi),
                start: s,
                end: e,
                text: sentence.to_string(),
                score: score(sentence, targets),
            });
        }
    }
    Ok(out)
}

// ---- Creating a drill (8.3) -------------------------------------------------

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase", tag = "status")]
pub enum DrillPlan {
    /// Not enough clean keystrokes in the window yet.
    NotEnoughData { clean_keystrokes: i64, needed: i64 },
    /// Enough data, but nothing is clearly weaker than average.
    NoWeakUnits,
    /// No sentence holds a weak unit.
    NoSentences,
    Ready {
        passage: PassageText,
        targets: Vec<Target>,
        /// True when the current book had too few sentences and all books were used.
        all_books: bool,
    },
}

fn drill_book(tx: &Transaction, now_ms: i64) -> rusqlite::Result<i64> {
    if let Some(id) = tx
        .query_row("SELECT id FROM books WHERE file_hash = ?1", [DRILL_BOOK_KEY], |r| r.get(0))
        .optional()?
    {
        return Ok(id);
    }
    tx.execute(
        "INSERT INTO books (title, author, lang, source_type, file_hash, imported_at_ms, kind)
         VALUES ('Drills', NULL, 'en', 'builtin', ?1, ?2, 'drill')",
        params![DRILL_BOOK_KEY, now_ms],
    )?;
    Ok(tx.last_insert_rowid())
}

/// The chapter for the local day, created on first use.
fn day_chapter(tx: &Transaction, book_id: i64, now_ms: i64, tz_offset_min: i64) -> rusqlite::Result<i64> {
    let day: String = tx.query_row(
        "SELECT date(?1 / 1000, 'unixepoch', ?2 || ' minutes')",
        params![now_ms, tz_offset_min],
        |r| r.get(0),
    )?;
    if let Some(id) = tx
        .query_row("SELECT id FROM chapters WHERE book_id = ?1 AND title = ?2", params![book_id, day], |r| r.get(0))
        .optional()?
    {
        return Ok(id);
    }
    tx.execute(
        "INSERT INTO chapters (book_id, idx, title)
         VALUES (?1, (SELECT COALESCE(MAX(idx) + 1, 0) FROM chapters WHERE book_id = ?1), ?2)",
        params![book_id, day],
    )?;
    Ok(tx.last_insert_rowid())
}

fn store(
    conn: &mut Connection,
    chosen: &[Candidate],
    targets: &[Target],
    source_book_id: Option<i64>,
    now_ms: i64,
    tz_offset_min: i64,
) -> Result<i64, AppError> {
    let text = chosen.iter().map(|c| c.text.as_str()).collect::<Vec<_>>().join(" ");
    let tx = conn.transaction()?;
    let book = drill_book(&tx, now_ms)?;
    let chapter = day_chapter(&tx, book, now_ms, tz_offset_min)?;
    tx.execute(
        "INSERT INTO passages (chapter_id, idx, text, char_count)
         VALUES (?1, (SELECT COALESCE(MAX(idx) + 1, 0) FROM passages WHERE chapter_id = ?1), ?2, ?3)",
        params![chapter, text, text.chars().count() as i64],
    )?;
    let pid = tx.last_insert_rowid();
    tx.execute(
        "INSERT INTO drills (passage_id, created_at_ms, tz_offset_min, source_book_id) VALUES (?1, ?2, ?3, ?4)",
        params![pid, now_ms, tz_offset_min, source_book_id],
    )?;
    for t in targets {
        tx.execute(
            "INSERT INTO drill_targets (passage_id, kind, unit, n, value, overall, weakness)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![pid, t.kind, t.unit, t.n, t.value, t.overall, t.weakness],
        )?;
    }
    for (i, c) in chosen.iter().enumerate() {
        tx.execute(
            "INSERT INTO drill_sources (passage_id, seq, source_passage_id, start, end) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![pid, i as i64, c.passage_id, c.start as i64, c.end as i64],
        )?;
    }
    tx.commit()?;
    Ok(pid)
}

/// Plans and stores a drill from `book_id` (the current book), falling back to all books.
pub fn create_drill(conn: &mut Connection, book_id: i64, now_ms: i64, tz_offset_min: i64) -> Result<DrillPlan, AppError> {
    let weak = weak_units(conn, now_ms)?;
    if weak.clean_keystrokes < MIN_CLEAN {
        return Ok(DrillPlan::NotEnoughData { clean_keystrokes: weak.clean_keystrokes, needed: MIN_CLEAN });
    }
    if weak.targets.is_empty() {
        return Ok(DrillPlan::NoWeakUnits);
    }
    let mut source = Some(book_id);
    let mut cands = candidates(conn, source, &weak.targets, now_ms)?;
    if cands.iter().filter(|c| c.score > 0.0).count() < MIN_CANDIDATES {
        source = None;
        cands = candidates(conn, None, &weak.targets, now_ms)?;
    }
    let chosen = pick(cands);
    if chosen.is_empty() {
        return Ok(DrillPlan::NoSentences);
    }
    let pid = store(conn, &chosen, &weak.targets, source, now_ms, tz_offset_min)?;
    Ok(DrillPlan::Ready { passage: repo::get_passage(conn, pid)?, targets: weak.targets, all_books: source.is_none() })
}

// ---- Result (8.4) -----------------------------------------------------------

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TargetResult {
    pub kind: String,
    pub unit: String,
    /// The 30-day value stored when the drill was made.
    pub before: f64,
    /// The value in this drill's sessions; None if the unit did not occur cleanly.
    pub in_drill: Option<f64>,
    pub n_in_drill: i64,
}

pub fn drill_result(conn: &Connection, passage_id: i64) -> Result<Vec<TargetResult>, AppError> {
    // The view is computed once for this drill, not once per target.
    let mut stmt = conn.prepare(
        "WITH f AS MATERIALIZED (
             SELECT prev_expected || expected AS bigram, expected, clean, interval_ms, correct
             FROM v_keystroke_facts WHERE passage_id = ?1
         )
         SELECT t.kind, t.unit, t.value,
                CASE t.kind
                    WHEN 'bigram' THEN (SELECT AVG(interval_ms) FROM f WHERE clean = 1 AND bigram = t.unit)
                    ELSE (SELECT AVG(1.0 - correct) FROM f WHERE expected = t.unit)
                END,
                CASE t.kind
                    WHEN 'bigram' THEN (SELECT COUNT(*) FROM f WHERE clean = 1 AND bigram = t.unit)
                    ELSE (SELECT COUNT(*) FROM f WHERE expected = t.unit)
                END
         FROM drill_targets t WHERE t.passage_id = ?1
         ORDER BY t.kind, t.weakness DESC",
    )?;
    let rows = stmt.query_map([passage_id], |r| {
        Ok(TargetResult { kind: r.get(0)?, unit: r.get(1)?, before: r.get(2)?, in_drill: r.get(3)?, n_in_drill: r.get(4)? })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::repo::{NewKeystroke, NewSession};
    use crate::db::stats;
    use crate::db::test_conn;
    use crate::import::{PreparedBook, PreparedChapter};

    const NOW: i64 = 1_800_000_000_000;

    fn add_book(conn: &mut Connection, title: &str, passages: &[&str]) -> i64 {
        let book = PreparedBook {
            title: title.into(),
            author: None,
            lang: "en".into(),
            chapters: vec![PreparedChapter { title: "C".into(), passages: passages.iter().map(|p| p.to_string()).collect() }],
            removed_chars: 0,
        };
        repo::insert_book(conn, &book, "epub", None, 0).unwrap()
    }

    /// Types `text` from `start` to the end: 100 ms per key, `qu_ms` for "q" -> "u",
    /// and a wrong key before every "x" and every ".".
    fn type_all(conn: &mut Connection, passage_id: i64, text: &str, start: usize, qu_ms: i64, ended_at_ms: i64) -> i64 {
        let chars: Vec<char> = text.chars().collect();
        let mut ks = Vec::new();
        let mut t = 0;
        for pos in start..chars.len() {
            let c = chars[pos];
            if c == 'x' || c == '.' {
                t += 100;
                ks.push(NewKeystroke { seq: ks.len() as i64, t_ms: t, pos: pos as i64, expected: c.to_string(), typed: "c".into(), correct: false });
            }
            if !ks.is_empty() {
                t += if c == 'u' && pos > 0 && chars[pos - 1] == 'q' { qu_ms } else { 100 };
            }
            ks.push(NewKeystroke { seq: ks.len() as i64, t_ms: t, pos: pos as i64, expected: c.to_string(), typed: c.to_string(), correct: true });
        }
        let correct = ks.iter().filter(|k| k.correct).count() as f64;
        let s = NewSession {
            passage_id,
            start_pos: start as i64,
            end_pos: chars.len() as i64,
            completed: true,
            tz_offset_min: 0,
            duration_ms: t,
            wpm: 0.0,
            accuracy: correct / ks.len() as f64,
            consistency: None,
            mode: "blocking".into(),
            block_id: None,
            keystrokes: ks,
        };
        repo::save_session(conn, &s, ended_at_ms).unwrap()
    }

    /// About 2100 clean keystrokes with a slow "qu", an error-prone "x", and errors on "."
    /// (punctuation, so never a key target).
    fn trained() -> Connection {
        let mut conn = test_conn();
        let text = "quick brown fox jumps. ".repeat(100);
        let b = add_book(&mut conn, "Training", &[&text]);
        let pid = repo::list_passages(&conn, b).unwrap()[0].id;
        type_all(&mut conn, pid, &text, 0, 300, NOW - 60_000);
        conn
    }

    const WITH: [&str; 4] = [
        "The queen kept a small box of letters by the window all winter.",
        "A quiet guest brought an extra box of quinces to the house.",
        "They asked a quick question about the tax on wax and flax.",
        "Her quill moved across the page in the quiet room at night.",
    ];
    const WITHOUT: &str = "Nothing in this sentence holds the slow pair or the key.";

    fn source_book(conn: &mut Connection) -> i64 {
        let passages: Vec<String> = WITH.iter().map(|w| format!("{w} {WITHOUT}")).collect();
        let refs: Vec<&str> = passages.iter().map(String::as_str).collect();
        add_book(conn, "Source", &refs)
    }

    fn ready(plan: DrillPlan) -> (PassageText, Vec<Target>, bool) {
        match plan {
            DrillPlan::Ready { passage, targets, all_books } => (passage, targets, all_books),
            other => panic!("not ready: {other:?}"),
        }
    }

    #[test]
    fn weakness_shrinks_small_samples_towards_one() {
        assert_eq!(weakness(0, 500.0, 100.0), 1.0);
        // n = K: halfway between the unit (2.0) and the overall value (1.0).
        assert!((weakness(20, 200.0, 100.0) - 1.5).abs() < 1e-12);
        assert!(weakness(10_000, 200.0, 100.0) > 1.99);
    }

    #[test]
    fn sentences_follow_the_engine_rule() {
        let t = "He said \"Stop!\" and left. Then he came back?  Yes";
        let got: Vec<&str> = sentences(t).into_iter().map(|(s, e)| &t[s..e]).collect();
        assert_eq!(got, vec!["He said \"Stop!\"", "and left.", "Then he came back?", "Yes"]);
    }

    #[test]
    fn score_is_weight_per_character_and_counts_overlaps() {
        let t = |unit: &str, w: f64| Target { kind: "bigram".into(), unit: unit.into(), n: 50, value: 0.0, overall: 0.0, weakness: w };
        assert_eq!(count_occurrences("aaa", "aa"), 2);
        let s = score("qu qu", &[t("qu", 1.5)]);
        assert!((s - 2.0 * 0.5 / 5.0).abs() < 1e-12);
        assert_eq!(score("nothing", &[t("qu", 1.5)]), 0.0);
    }

    fn cand(pid: i64, order: i64, len: usize, score: f64) -> Candidate {
        Candidate { passage_id: pid, order: (1, 0, order), start: 0, end: len, text: "x".repeat(len), score }
    }

    #[test]
    fn pick_takes_one_per_passage_within_the_limit_in_book_order() {
        let got = pick(vec![
            cand(1, 1, 250, 0.9),
            cand(1, 1, 100, 0.8), // same passage: skipped
            cand(2, 2, 250, 0.7),
            cand(3, 0, 200, 0.6), // would pass 600 with the separators: skipped
            cand(4, 3, 90, 0.5),
            cand(5, 4, 50, 0.0), // no weak unit: never taken
        ]);
        let ids: Vec<i64> = got.iter().map(|c| c.passage_id).collect();
        assert_eq!(ids, vec![1, 2, 4]);
        let len: usize = got.iter().map(|c| c.text.len()).sum::<usize>() + got.len() - 1;
        assert!(len <= DRILL_CHARS);
    }

    #[test]
    fn no_drill_without_enough_data() {
        let mut conn = test_conn();
        let b = source_book(&mut conn);
        match create_drill(&mut conn, b, NOW, 0).unwrap() {
            DrillPlan::NotEnoughData { clean_keystrokes, needed } => assert_eq!((clean_keystrokes, needed), (0, MIN_CLEAN)),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn finds_the_slow_pair_and_the_error_key() {
        let conn = trained();
        let w = weak_units(&conn, NOW).unwrap();
        assert!(w.clean_keystrokes >= MIN_CLEAN, "{}", w.clean_keystrokes);
        let units: Vec<(&str, &str)> = w.targets.iter().map(|t| (t.kind.as_str(), t.unit.as_str())).collect();
        assert_eq!(units, vec![("bigram", "qu"), ("key", "x")]);
        let qu = &w.targets[0];
        assert_eq!((qu.n, qu.value), (100, 300.0));
    }

    #[test]
    fn old_keystrokes_are_outside_the_window() {
        let conn = trained();
        let w = weak_units(&conn, NOW + WINDOW_MS).unwrap();
        assert_eq!(w.clean_keystrokes, 0);
    }

    #[test]
    fn drill_uses_target_sentences_and_stays_hidden() {
        let mut conn = trained();
        let src = source_book(&mut conn);
        let (p, targets, all_books) = ready(create_drill(&mut conn, src, NOW, 60).unwrap());
        assert!(!all_books);
        assert_eq!(targets.len(), 2);
        for w in WITH {
            assert!(p.text.contains(w), "missing {w:?} in {:?}", p.text);
        }
        assert!(!p.text.contains(WITHOUT));
        assert_eq!(p.chapter_title.as_deref(), Some("2027-01-15"));

        // Hidden from the library, but the source book is still there.
        let titles: Vec<String> = repo::list_books(&conn).unwrap().into_iter().map(|b| b.title).collect();
        assert!(titles.contains(&"Source".to_string()) && !titles.contains(&"Drills".to_string()));

        // Typing the drill moves no bookmark and counts only under "Drills".
        let before: i64 = conn.query_row("SELECT COUNT(*) FROM progress", [], |r| r.get(0)).unwrap();
        type_all(&mut conn, p.id, &p.text, 0, 250, NOW + 60_000);
        let after: i64 = conn.query_row("SELECT COUNT(*) FROM progress", [], |r| r.get(0)).unwrap();
        assert_eq!(before, after);
        let books = stats::report(&conn, None, None, false, NOW + 120_000).unwrap();
        let drills = stats::report(&conn, None, None, true, NOW + 120_000).unwrap();
        assert_eq!((books.kpi.sessions, drills.kpi.sessions), (1, 1));

        let res = drill_result(&conn, p.id).unwrap();
        let qu = res.iter().find(|r| r.unit == "qu").unwrap();
        assert_eq!((qu.before, qu.in_drill), (300.0, Some(250.0)));
        assert!(qu.n_in_drill >= 6, "{}", qu.n_in_drill);
        let x = res.iter().find(|r| r.unit == "x").unwrap();
        assert_eq!(x.in_drill, Some(0.5));
    }

    #[test]
    fn falls_back_to_all_books_and_skips_recent_sentences() {
        let mut conn = trained();
        let src = source_book(&mut conn);
        let plain = add_book(&mut conn, "Plain", &[WITHOUT]);
        let (first, _, all_books) = ready(create_drill(&mut conn, plain, NOW, 0).unwrap());
        assert!(all_books);
        assert!(first.text.contains(WITH[0]));
        let src_drill: Option<i64> =
            conn.query_row("SELECT source_book_id FROM drills WHERE passage_id = ?1", [first.id], |r| r.get(0)).unwrap();
        assert_eq!(src_drill, None);

        // Every target sentence is now used: within 7 days there is nothing left.
        assert!(matches!(create_drill(&mut conn, src, NOW + 1000, 0).unwrap(), DrillPlan::NoSentences));
        // After 7 days they come back.
        let later = NOW + REUSE_AFTER_MS + 1;
        assert!(matches!(create_drill(&mut conn, src, later, 0).unwrap(), DrillPlan::Ready { .. }));
    }
}

/// Plans a drill on a copy of a real database: `TT_DB=<copy> cargo test --lib drill_copy -- --ignored --nocapture`.
/// Prints targets and sizes, not text. Never point it at the live file: it writes.
#[cfg(test)]
mod drill_copy {
    #[test]
    #[ignore]
    fn plan_on_a_database_copy() {
        let Ok(path) = std::env::var("TT_DB") else { return };
        let mut conn = crate::db::open(std::path::Path::new(&path)).unwrap();
        let book: i64 = conn
            .query_row("SELECT book_id FROM progress ORDER BY updated_at_ms DESC LIMIT 1", [], |r| r.get(0))
            .unwrap();
        let now = crate::commands::now_ms().unwrap();
        let t = std::time::Instant::now();
        let w = super::weak_units(&conn, now).unwrap();
        println!("weak units in {:?}: clean {}", t.elapsed(), w.clean_keystrokes);
        for x in &w.targets {
            println!("  {} {:?} n={} value={:.3} overall={:.3} weakness={:.2}", x.kind, x.unit, x.n, x.value, x.overall, x.weakness);
        }
        let t = std::time::Instant::now();
        match super::create_drill(&mut conn, book, now, 60).unwrap() {
            super::DrillPlan::Ready { passage, all_books, .. } => {
                let n: i64 = conn
                    .query_row("SELECT COUNT(*) FROM drill_sources WHERE passage_id = ?1", [passage.id], |r| r.get(0))
                    .unwrap();
                println!("drill in {:?}: {} chars, {n} sentences, all_books={all_books}", t.elapsed(), passage.char_count);
            }
            other => println!("drill in {:?}: {other:?}", t.elapsed()),
        }
    }
}
