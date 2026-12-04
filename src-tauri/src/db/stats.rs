//! Statistics for the Stats tab (design 7.2 to 7.5). All keystroke level
//! metrics read `v_keystroke_facts`; session level metrics read `sessions`.

use rusqlite::{params, Connection};
use serde::Serialize;

use super::AppError;

pub const MIN_KEY_SAMPLE: i64 = 20;
pub const MIN_BIGRAM_SAMPLE: i64 = 10;
pub const MIN_HOUR_SESSIONS: i64 = 3;
pub const MIN_FATIGUE_SITTINGS: i64 = 3;
pub const TOP_BIGRAMS: i64 = 15;
/// The session chart shows at most this many recent sessions.
pub const MAX_SESSION_POINTS: i64 = 2000;

const DAY_MS: i64 = 24 * 60 * 60 * 1000;

#[derive(Debug, Clone, Copy)]
pub struct Filter {
    pub from_ms: i64,
    pub to_ms: i64,
    pub book_id: Option<i64>,
    /// Drill sessions only (D20). Otherwise book sessions only.
    pub drills: bool,
}

impl Filter {
    fn kind(&self) -> &'static str {
        if self.drills { "drill" } else { "book" }
    }
}

/// Session ids in the filter, as a subquery with params ?1 (from), ?2 (to), ?3 (book), ?4 (book kind).
const FILTERED_SESSIONS: &str = "SELECT s.id FROM sessions s
    JOIN passages p ON p.id = s.passage_id
    JOIN chapters c ON c.id = p.chapter_id
    JOIN books b ON b.id = c.book_id
    WHERE s.started_at_ms >= ?1 AND s.started_at_ms < ?2 AND (?3 IS NULL OR c.book_id = ?3) AND b.kind = ?4";

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Kpi {
    pub sessions: i64,
    pub minutes: f64,
    pub chars: i64,
    /// Weighted: all saved characters over all session time (design 7.2).
    pub wpm: Option<f64>,
    pub accuracy: Option<f64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionPoint {
    pub id: i64,
    pub started_at_ms: i64,
    pub chars: i64,
    pub wpm: f64,
    pub accuracy: f64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DayPoint {
    pub day: String,
    pub sessions: i64,
    pub minutes: f64,
    pub wpm: Option<f64>,
    pub accuracy: Option<f64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyStat {
    pub key: String,
    pub n: i64,
    pub errors: i64,
    pub clean_n: i64,
    pub mean_ms: Option<f64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BigramStat {
    pub first: String,
    pub second: String,
    pub n: i64,
    pub mean_ms: f64,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CountStat {
    pub name: String,
    pub n: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MinutePoint {
    pub minute: i64,
    pub sittings: i64,
    /// Speed over clean intervals only, so pauses between sessions do not count.
    pub speed_wpm: f64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HourPoint {
    pub hour: i64,
    pub sessions: i64,
    pub wpm: Option<f64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MinSamples {
    pub key: i64,
    pub bigram: i64,
    pub hour_sessions: i64,
    pub fatigue_sittings: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatsReport {
    pub kpi: Kpi,
    /// The previous period of the same length; None for "all time".
    pub previous: Option<Kpi>,
    pub sessions: Vec<SessionPoint>,
    pub daily: Vec<DayPoint>,
    pub keys: Vec<KeyStat>,
    pub bigrams: Vec<BigramStat>,
    pub error_types: Vec<CountStat>,
    pub fatigue: Vec<MinutePoint>,
    pub hours: Vec<HourPoint>,
    pub min_samples: MinSamples,
}

fn wpm(chars: f64, ms: f64) -> Option<f64> {
    (ms > 0.0).then(|| chars / 5.0 / (ms / 60_000.0))
}

fn ratio(part: f64, whole: f64) -> Option<f64> {
    (whole > 0.0).then(|| part / whole)
}

fn fp(f: &Filter) -> (i64, i64, Option<i64>, &'static str) {
    (f.from_ms, f.to_ms, f.book_id, f.kind())
}

pub fn kpi(conn: &Connection, f: &Filter) -> Result<Kpi, AppError> {
    let (sessions, ms, chars, ks, errors): (i64, i64, i64, i64, i64) = conn.query_row(
        &format!(
            "SELECT COUNT(*), COALESCE(SUM(duration_ms), 0), COALESCE(SUM(end_pos - start_pos), 0),
                    COALESCE(SUM(keystroke_count), 0), COALESCE(SUM(errors), 0)
             FROM sessions WHERE id IN ({FILTERED_SESSIONS})"
        ),
        params![f.from_ms, f.to_ms, f.book_id, f.kind()],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
    )?;
    Ok(Kpi {
        sessions,
        minutes: ms as f64 / 60_000.0,
        chars,
        wpm: wpm(chars as f64, ms as f64),
        accuracy: ratio((ks - errors) as f64, ks as f64),
    })
}

fn session_points(conn: &Connection, f: &Filter) -> Result<Vec<SessionPoint>, AppError> {
    let mut stmt = conn.prepare(&format!(
        "SELECT * FROM (
             SELECT id, started_at_ms, end_pos - start_pos, wpm, accuracy FROM sessions
             WHERE id IN ({FILTERED_SESSIONS}) ORDER BY started_at_ms DESC, id DESC LIMIT ?5
         ) ORDER BY started_at_ms, id"
    ))?;
    let (a, b, c, d) = fp(f);
    let rows = stmt.query_map(params![a, b, c, d, MAX_SESSION_POINTS], |r| {
        Ok(SessionPoint {
            id: r.get(0)?,
            started_at_ms: r.get(1)?,
            chars: r.get(2)?,
            wpm: r.get(3)?,
            accuracy: r.get(4)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn daily(conn: &Connection, f: &Filter) -> Result<Vec<DayPoint>, AppError> {
    let mut stmt = conn.prepare(&format!(
        "SELECT date(started_at_ms / 1000, 'unixepoch', tz_offset_min || ' minutes') AS day,
                COUNT(*), SUM(duration_ms), SUM(end_pos - start_pos), SUM(keystroke_count), SUM(errors)
         FROM sessions WHERE id IN ({FILTERED_SESSIONS})
         GROUP BY day ORDER BY day"
    ))?;
    let rows = stmt.query_map(params![f.from_ms, f.to_ms, f.book_id, f.kind()], |r| {
        let (ms, chars, ks, err): (i64, i64, i64, i64) = (r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?);
        Ok(DayPoint {
            day: r.get(0)?,
            sessions: r.get(1)?,
            minutes: ms as f64 / 60_000.0,
            wpm: wpm(chars as f64, ms as f64),
            accuracy: ratio((ks - err) as f64, ks as f64),
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn keys(conn: &Connection, f: &Filter) -> Result<Vec<KeyStat>, AppError> {
    let mut stmt = conn.prepare(&format!(
        "SELECT expected, COUNT(*), SUM(correct = 0), SUM(clean),
                AVG(CASE WHEN clean = 1 THEN interval_ms END)
         FROM v_keystroke_facts WHERE session_id IN ({FILTERED_SESSIONS})
         GROUP BY expected ORDER BY expected"
    ))?;
    let rows = stmt.query_map(params![f.from_ms, f.to_ms, f.book_id, f.kind()], |r| {
        Ok(KeyStat { key: r.get(0)?, n: r.get(1)?, errors: r.get(2)?, clean_n: r.get(3)?, mean_ms: r.get(4)? })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn bigrams(conn: &Connection, f: &Filter) -> Result<Vec<BigramStat>, AppError> {
    let mut stmt = conn.prepare(&format!(
        "SELECT prev_expected, expected, COUNT(*) AS n, AVG(interval_ms) AS mean_ms
         FROM v_keystroke_facts
         WHERE clean = 1 AND prev_expected IS NOT NULL AND session_id IN ({FILTERED_SESSIONS})
         GROUP BY prev_expected, expected
         HAVING n >= ?5
         ORDER BY mean_ms DESC LIMIT ?6"
    ))?;
    let (a, b, c, d) = fp(f);
    let rows = stmt.query_map(params![a, b, c, d, MIN_BIGRAM_SAMPLE, TOP_BIGRAMS], |r| {
        Ok(BigramStat { first: r.get(0)?, second: r.get(1)?, n: r.get(2)?, mean_ms: r.get(3)? })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn error_types(conn: &Connection, f: &Filter) -> Result<Vec<CountStat>, AppError> {
    let mut stmt = conn.prepare(&format!(
        "SELECT error_type, COUNT(*) FROM v_keystroke_facts
         WHERE error_type IS NOT NULL AND session_id IN ({FILTERED_SESSIONS})
         GROUP BY error_type ORDER BY COUNT(*) DESC, error_type"
    ))?;
    let rows = stmt.query_map(params![f.from_ms, f.to_ms, f.book_id, f.kind()], |r| {
        Ok(CountStat { name: r.get(0)?, n: r.get(1)? })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn fatigue(conn: &Connection, f: &Filter) -> Result<Vec<MinutePoint>, AppError> {
    let mut stmt = conn.prepare(&format!(
        "WITH starts AS (
             SELECT sitting_id, MIN(started_at_ms) AS start_ms FROM v_session_sittings GROUP BY sitting_id
         ),
         x AS (
             SELECT ss.sitting_id, (fa.at_ms - st.start_ms) / 60000 AS minute, fa.clean, fa.interval_ms
             FROM v_keystroke_facts fa
             JOIN v_session_sittings ss ON ss.id = fa.session_id
             JOIN starts st ON st.sitting_id = ss.sitting_id
             WHERE fa.session_id IN ({FILTERED_SESSIONS})
         )
         SELECT minute, COUNT(DISTINCT sitting_id) AS sittings,
                SUM(clean), SUM(CASE WHEN clean = 1 THEN interval_ms ELSE 0 END)
         FROM x GROUP BY minute HAVING sittings >= ?5 ORDER BY minute"
    ))?;
    let (a, b, c, d) = fp(f);
    let rows = stmt.query_map(params![a, b, c, d, MIN_FATIGUE_SITTINGS], |r| {
        let (chars, ms): (i64, i64) = (r.get(2)?, r.get(3)?);
        Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, chars, ms))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (minute, sittings, chars, ms) = row?;
        if let Some(speed_wpm) = wpm(chars as f64, ms as f64) {
            out.push(MinutePoint { minute, sittings, speed_wpm });
        }
    }
    Ok(out)
}

fn hours(conn: &Connection, f: &Filter) -> Result<Vec<HourPoint>, AppError> {
    let mut stmt = conn.prepare(&format!(
        "SELECT CAST(strftime('%H', started_at_ms / 1000, 'unixepoch', tz_offset_min || ' minutes') AS INTEGER) AS hour,
                COUNT(*), SUM(duration_ms), SUM(end_pos - start_pos)
         FROM sessions WHERE id IN ({FILTERED_SESSIONS})
         GROUP BY hour ORDER BY hour"
    ))?;
    let rows = stmt.query_map(params![f.from_ms, f.to_ms, f.book_id, f.kind()], |r| {
        let (ms, chars): (i64, i64) = (r.get(2)?, r.get(3)?);
        Ok(HourPoint { hour: r.get(0)?, sessions: r.get(1)?, wpm: wpm(chars as f64, ms as f64) })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// `days`: 7, 30, or None for all time.
pub fn report(
    conn: &Connection,
    days: Option<i64>,
    book_id: Option<i64>,
    drills: bool,
    now_ms: i64,
) -> Result<StatsReport, AppError> {
    let (f, previous) = match days {
        Some(d) if d > 0 => {
            let from = now_ms - d * DAY_MS;
            let f = Filter { from_ms: from, to_ms: i64::MAX, book_id, drills };
            let prev = Filter { from_ms: from - d * DAY_MS, to_ms: from, book_id, drills };
            (f, Some(prev))
        }
        _ => (Filter { from_ms: 0, to_ms: i64::MAX, book_id, drills }, None),
    };
    Ok(StatsReport {
        kpi: kpi(conn, &f)?,
        previous: previous.map(|p| kpi(conn, &p)).transpose()?,
        sessions: session_points(conn, &f)?,
        daily: daily(conn, &f)?,
        keys: keys(conn, &f)?,
        bigrams: bigrams(conn, &f)?,
        error_types: error_types(conn, &f)?,
        fatigue: fatigue(conn, &f)?,
        hours: hours(conn, &f)?,
        min_samples: MinSamples {
            key: MIN_KEY_SAMPLE,
            bigram: MIN_BIGRAM_SAMPLE,
            hour_sessions: MIN_HOUR_SESSIONS,
            fatigue_sittings: MIN_FATIGUE_SITTINGS,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::analytics::CLEAN_MAX_MS;
    use crate::db::repo::{self, NewKeystroke, NewSession};
    use crate::db::test_conn;
    use crate::import::{PreparedBook, PreparedChapter};

    const TEXT: &str = "The cat sat.";

    fn book_with(conn: &mut Connection, text: &str) -> (i64, i64) {
        let book = PreparedBook {
            title: "Stats".into(),
            author: None,
            lang: "en".into(),
            chapters: vec![PreparedChapter { title: "C".into(), passages: vec![text.into()] }],
            removed_chars: 0,
        };
        let book_id = repo::insert_book(conn, &book, "epub", None, 0).unwrap();
        let passage_id = repo::list_passages(conn, book_id).unwrap()[0].id;
        (book_id, passage_id)
    }

    /// Keystrokes as (t_ms, typed) over `text`, starting at `start`. A wrong
    /// key stays at the same position (blocking mode).
    fn keystrokes(text: &str, start: usize, keys: &[(i64, char)]) -> (Vec<NewKeystroke>, i64) {
        let chars: Vec<char> = text.chars().collect();
        let mut pos = start;
        let mut out = Vec::new();
        for (i, &(t, typed)) in keys.iter().enumerate() {
            let expected = chars[pos];
            let correct = typed == expected;
            out.push(NewKeystroke {
                seq: i as i64,
                t_ms: t,
                pos: pos as i64,
                expected: expected.to_string(),
                typed: typed.to_string(),
                correct,
            });
            if correct {
                pos += 1;
            }
        }
        (out, pos as i64)
    }

    fn save(
        conn: &mut Connection,
        passage_id: i64,
        text: &str,
        start: usize,
        keys: &[(i64, char)],
        ended_at_ms: i64,
        tz: i64,
    ) -> i64 {
        let (ks, end) = keystrokes(text, start, keys);
        let duration = ks.last().unwrap().t_ms;
        let correct = ks.iter().filter(|k| k.correct).count() as f64;
        let s = NewSession {
            passage_id,
            start_pos: start as i64,
            end_pos: end,
            completed: end as usize == text.len(),
            tz_offset_min: tz,
            duration_ms: duration,
            wpm: (end as f64 - start as f64) / 5.0 / (duration.max(1) as f64 / 60_000.0),
            accuracy: correct / ks.len() as f64,
            consistency: None,
            mode: "blocking".into(),
            block_id: None,
            keystrokes: ks,
        };
        repo::save_session(conn, &s, ended_at_ms).unwrap()
    }

    /// Every key correct, `step` ms apart.
    fn even(text: &str, start: usize, end: usize, step: i64) -> Vec<(i64, char)> {
        text[start..end].chars().enumerate().map(|(i, c)| (i as i64 * step, c)).collect()
    }

    fn all(book_id: Option<i64>) -> Filter {
        Filter { from_ms: 0, to_ms: i64::MAX, book_id, drills: false }
    }

    #[test]
    fn error_types_follow_the_precedence() {
        let mut conn = test_conn();
        let (book, pid) = book_with(&mut conn, TEXT);
        // "The cat sat."  positions: T0 h1 e2 ' '3 c4 a5 t6
        let keys = [
            (0, 't'),    // shift: 't' for 'T'
            (100, 'T'),
            (200, 'h'),
            (300, 'r'),  // adjacent: 'r' next to 'e'
            (400, 'e'),
            (500, ' '),
            (600, 'a'),  // ahead: next character after 'c' is 'a'
            (700, 'c'),
            (800, 'c'),  // repeat: previous character
            (900, 'a'),
            (1000, 'p'), // other: 'p' is far from 't'
            (1100, 't'),
            (1200, ' '),
            (1300, 's'),
            (1400, 'a'),
            (1500, 't'),
            (1600, '.'),
        ];
        save(&mut conn, pid, TEXT, 0, &keys, 10_000, 0);
        let got = error_types(&conn, &all(Some(book))).unwrap();
        let mut names: Vec<(String, i64)> = got.into_iter().map(|c| (c.name, c.n)).collect();
        names.sort();
        let expected: Vec<(String, i64)> =
            ["adjacent", "ahead", "other", "repeat", "shift"].iter().map(|s| (s.to_string(), 1)).collect();
        assert_eq!(names, expected);
    }

    #[test]
    fn clean_intervals_exclude_errors_first_keys_and_pauses() {
        let mut conn = test_conn();
        let (book, pid) = book_with(&mut conn, TEXT);
        // T h e ' ' with a wrong key before 'e' and a 3001 ms pause before ' '.
        let keys = [(0, 'T'), (150, 'h'), (300, 'x'), (500, 'e'), (3501, ' '), (3601, 'c'), (3701, 'a')];
        save(&mut conn, pid, TEXT, 0, &keys, 10_000, 0);
        let ks = keys_by(&conn, book);
        // 'T': first key, no interval. 'e': previous key was wrong. ' ': pause.
        assert_eq!(ks("T"), (1, 0, None));
        assert_eq!(ks("h"), (1, 1, Some(150.0)));
        assert_eq!(ks("e"), (2, 0, None));
        assert_eq!(ks(" "), (1, 0, None));
        assert_eq!(ks("c"), (1, 1, Some(100.0)));
    }

    fn keys_by(conn: &Connection, book: i64) -> impl Fn(&str) -> (i64, i64, Option<f64>) {
        let stats = keys(conn, &all(Some(book))).unwrap();
        move |k: &str| {
            let s = stats.iter().find(|s| s.key == k).unwrap_or_else(|| panic!("no key {k:?}"));
            (s.n, s.clean_n, s.mean_ms)
        }
    }

    #[test]
    fn exactly_the_limit_is_still_clean() {
        let mut conn = test_conn();
        let (book, pid) = book_with(&mut conn, TEXT);
        save(&mut conn, pid, TEXT, 0, &[(0, 'T'), (CLEAN_MAX_MS, 'h')], 10_000, 0);
        assert_eq!(keys_by(&conn, book)("h"), (1, 1, Some(CLEAN_MAX_MS as f64)));
    }

    #[test]
    fn kpi_is_weighted_by_time_not_a_mean_of_sessions() {
        let mut conn = test_conn();
        let (book, pid) = book_with(&mut conn, TEXT);
        // 6 chars in 1000 ms and 6 chars in 5000 ms.
        save(&mut conn, pid, TEXT, 0, &even(TEXT, 0, 6, 200), 100_000, 0);
        save(&mut conn, pid, TEXT, 6, &even(TEXT, 6, 12, 1000), 200_000, 0);
        let k = kpi(&conn, &all(Some(book))).unwrap();
        assert_eq!((k.sessions, k.chars), (2, 12));
        // 12 / 5 / (6000 ms / 60000) = 24, while the mean of 72 and 14.4 would be 43.2.
        assert!((k.wpm.unwrap() - 24.0).abs() < 1e-9, "{:?}", k.wpm);
        assert_eq!(k.accuracy, Some(1.0));
    }

    #[test]
    fn local_day_uses_the_stored_offset() {
        let mut conn = test_conn();
        let (book, pid) = book_with(&mut conn, TEXT);
        // 2026-01-01 23:30 UTC; with +60 minutes it is 2026-01-02 locally.
        let ended = 1_767_310_200_000; // 2026-01-01T23:30:00Z
        save(&mut conn, pid, TEXT, 0, &even(TEXT, 0, 3, 100), ended, 60);
        let d = daily(&conn, &all(Some(book))).unwrap();
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].day, "2026-01-02");
        assert_eq!(hours(&conn, &all(Some(book))).unwrap()[0].hour, 0);
    }

    #[test]
    fn sittings_split_after_five_minutes() {
        let mut conn = test_conn();
        let (_, pid) = book_with(&mut conn, TEXT);
        let base = 1_000_000_000;
        // Sessions of 1000 ms. Gaps: 60 s (same sitting), then 6 min (new sitting).
        save(&mut conn, pid, TEXT, 0, &even(TEXT, 0, 6, 200), base + 1000, 0);
        save(&mut conn, pid, TEXT, 6, &even(TEXT, 6, 12, 200), base + 1000 + 61_000, 0);
        save(&mut conn, pid, TEXT, 0, &even(TEXT, 0, 6, 200), base + 1000 + 61_000 + 361_000, 0);
        let mut stmt = conn.prepare("SELECT sitting_id FROM v_session_sittings ORDER BY started_at_ms").unwrap();
        let ids: Vec<i64> = stmt.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        assert_eq!(ids, vec![1, 1, 2]);
    }

    #[test]
    fn fatigue_needs_enough_sittings_and_uses_clean_intervals() {
        let mut conn = test_conn();
        let (book, pid) = book_with(&mut conn, TEXT);
        let day = DAY_MS;
        // One session per sitting, 6 keys 200 ms apart: 5 clean intervals in 1000 ms.
        save(&mut conn, pid, TEXT, 0, &even(TEXT, 0, 6, 200), day, 0);
        save(&mut conn, pid, TEXT, 0, &even(TEXT, 0, 6, 200), 2 * day, 0);
        assert!(fatigue(&conn, &all(Some(book))).unwrap().is_empty());

        save(&mut conn, pid, TEXT, 0, &even(TEXT, 0, 6, 200), 3 * day, 0);
        let f = fatigue(&conn, &all(Some(book))).unwrap();
        assert_eq!(f.len(), 1);
        assert_eq!((f[0].minute, f[0].sittings), (0, 3));
        // 5 chars / 5 / (1000 ms / 60000) = 60.
        assert!((f[0].speed_wpm - 60.0).abs() < 1e-9, "{}", f[0].speed_wpm);
    }

    #[test]
    fn bigrams_need_the_minimum_sample_and_sort_slowest_first() {
        let mut conn = test_conn();
        let text = "abababababababababababab."; // 25 chars
        let (book, pid) = book_with(&mut conn, text);
        // a->b takes 300 ms, b->a 100 ms. The single, slow b->. stays below the minimum.
        let mut t = 0;
        let keys: Vec<(i64, char)> = text
            .chars()
            .enumerate()
            .map(|(i, c)| {
                if i > 0 {
                    t += match c { 'b' => 300, '.' => 2000, _ => 100 };
                }
                (t, c)
            })
            .collect();
        save(&mut conn, pid, text, 0, &keys, 100_000, 0);
        let b = bigrams(&conn, &all(Some(book))).unwrap();
        let got: Vec<(String, String, i64)> =
            b.iter().map(|x| (x.first.clone(), x.second.clone(), x.mean_ms as i64)).collect();
        assert_eq!(got, vec![("a".into(), "b".into(), 300), ("b".into(), "a".into(), 100)]);
        assert!(b.iter().all(|x| x.n >= MIN_BIGRAM_SAMPLE));
    }

    #[test]
    fn report_compares_with_the_previous_period_and_filters_by_book() {
        let mut conn = test_conn();
        let (book, pid) = book_with(&mut conn, TEXT);
        let now = 100 * DAY_MS;
        save(&mut conn, pid, TEXT, 0, &even(TEXT, 0, 6, 200), now - DAY_MS, 0); // this week
        save(&mut conn, pid, TEXT, 0, &even(TEXT, 0, 6, 400), now - 10 * DAY_MS, 0); // last week
        // Another book, in both periods: it must not leak into either.
        let (_, other_pid) = book_with(&mut conn, TEXT);
        save(&mut conn, other_pid, TEXT, 0, &even(TEXT, 0, 6, 100), now - 2 * DAY_MS, 0);
        save(&mut conn, other_pid, TEXT, 0, &even(TEXT, 0, 6, 100), now - 9 * DAY_MS, 0);
        let r = report(&conn, Some(7), Some(book), false, now).unwrap();
        assert_eq!(r.kpi.sessions, 1);
        assert_eq!(r.previous.as_ref().unwrap().sessions, 1);
        assert!(r.kpi.wpm.unwrap() > r.previous.unwrap().wpm.unwrap());
        assert_eq!(r.sessions.len(), 1);

        let all_time = report(&conn, None, Some(book), false, now).unwrap();
        assert_eq!(all_time.kpi.sessions, 2);
        assert!(all_time.previous.is_none());

        let every_book = report(&conn, Some(7), None, false, now).unwrap();
        assert_eq!((every_book.kpi.sessions, every_book.previous.unwrap().sessions), (2, 2));

        let other_book = report(&conn, None, Some(book + 100), false, now).unwrap();
        assert_eq!(other_book.kpi.sessions, 0);
        assert_eq!(other_book.kpi.wpm, None);
    }
}

/// Runs the report on a copy of a real database: `TT_DB=<copy> cargo test --lib real_db -- --ignored --nocapture`.
/// Prints only aggregates. Never point it at the live file: it applies migrations.
#[cfg(test)]
mod real_db {
    #[test]
    #[ignore]
    fn report_on_a_database_copy() {
        let Ok(path) = std::env::var("TT_DB") else { return };
        let conn = crate::db::open(std::path::Path::new(&path)).unwrap();
        let t = std::time::Instant::now();
        let r = super::report(&conn, None, None, false, i64::MAX / 4).unwrap();
        println!("report in {:?}", t.elapsed());
        println!("kpi {:?}", r.kpi);
        println!("sessions {} daily {} keys {} bigrams {} fatigue {} hours {}",
            r.sessions.len(), r.daily.len(), r.keys.len(), r.bigrams.len(), r.fatigue.len(), r.hours.len());
        println!("error types {:?}", r.error_types);
        for b in r.bigrams.iter().take(5) {
            println!("bigram {:?}{:?} n={} {:.0} ms", b.first, b.second, b.n, b.mean_ms);
        }
        for d in &r.daily {
            println!("day {} sessions {} wpm {:?}", d.day, d.sessions, d.wpm.map(|w| (w * 10.0).round() / 10.0));
        }
    }
}
