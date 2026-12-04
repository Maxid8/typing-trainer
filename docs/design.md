# Typing Trainer: Design

Status: draft for review (F0). Working name. Decisions are recorded in [decision-log.md](decision-log.md).

## 1. Goal

A Windows desktop app for touch-typing practice on the user's own books.
It records every keystroke and turns this data into useful statistics.

Two audiences:
- The user. Daily practice on interesting text.
- Portfolio readers. The data capture and analysis layer is the showcase.

## 2. Scope

In scope for the first release (F1 to F4):
- English books in EPUB format.
- Blocking error mode. A wrong key is flagged. The cursor waits for the correct key.
- Local SQLite storage of books, sessions and raw keystrokes.
- Statistics view and data export (CSV, Parquet).

Later phases:
- F5: adaptive drills, Project Gutenberg browser, practice blocks (pomodoro: block and break length, daily goal, break notification, per-block analysis).
- F6: PDF import.
- F7: Hungarian text and keyboard layout, release pipeline, installer.

Out of scope:
- Scanned PDFs (they need OCR).
- Cloud sync, accounts, telemetry. All data stays on the machine.
- macOS and Linux builds.

## 3. Architecture

```
React + TypeScript (Vite)            Rust (Tauri core)
-------------------------            ---------------------------------
TypingView  <- typing engine (pure TS state machine, no UI deps)
StatsView   <- charts + SVG keyboard heatmap
LibraryView --invoke--> import_book(path) -> BookSource -> normalizer -> chunker
            --invoke--> save_session(session, keystrokes) (one transaction)
            --invoke--> stats_* queries (SQL views)
                                     SQLite (rusqlite, migrations) in %APPDATA%
```

Principles:
- The typing engine has no UI or IO code. It is unit tested in isolation.
- The Rust side owns the database. The frontend only calls commands.
- Import is a pipeline with a stable interface. A new format adds one `BookSource`.

## 4. Import pipeline

```
file -> BookSource::extract() -> Vec<Chapter{title, paragraphs}>
     -> normalizer -> chunker -> books / chapters / passages
```

- `EpubSource` (F3). Reads the OPF spine. Extracts paragraphs from each XHTML document.
- `PdfSource` (F6). Same output type. Adds header, footer and hyphenation cleanup.
- A file hash (SHA-256) prevents duplicate imports.

### Normalizer

- Typographic characters to ASCII: curly quotes, en and em dash, ellipsis, non-breaking space.
- Ligatures expanded (fi, fl).
- Whitespace collapsed. Empty paragraphs dropped.
- Characters that cannot be typed on the layout are replaced or removed.
- A setting keeps the original punctuation for users who want it.

### Chunker

- Passages of about 300 to 600 characters.
- Cut at paragraph boundaries first, then at sentence boundaries.
- A passage never splits a word.

## 5. Typing engine

State: `text`, `pos`, `errorsAtPos`, `keystrokes[]`, `startedAt`.

Input: `keydown` events, using `event.key`. Ignored: modifier-only keys, dead keys, auto-repeat, Ctrl and Meta shortcuts (AltGr is kept). Time comes from `event.timeStamp`, which shares the `performance.now()` time base.

Rules:
- Correct key: `pos` advances. The character is shown as correct, or as corrected if it had errors.
- Wrong key: `pos` stays. The expected character flashes red. The typed character is shown faintly. The error is recorded.
- The session timer starts at the first keystroke.

Keystroke record: `{seq, t_ms, pos, expected, typed, correct}`.

Metrics:
- WPM = (correct characters / 5) / minutes. The clock starts at the first keystroke, so the first character takes no time.
- Accuracy = correct keystrokes / all keystrokes.
- Consistency = standard deviation of WPM over full 5 second windows. A partial last window is dropped. Shorter sessions show n/a.

Idle: after 10 s without a keystroke the session closes (see 6.5). The clock does not run while idle.

Display: blinking caret, smooth line scrolling, typed lines fade. A missed space is marked with an underline.

## 6. Data model (SQLite)

### 6.1 Location and access

- One file: `typing-trainer.db` in the Tauri app data folder. On Windows this is under `%APPDATA%`, in a folder named after the app identifier (`io.github.maxid8.typingtrainer`). The exact path is logged at startup.
- `rusqlite` with the `bundled` feature. SQLite is compiled into the app, so there is no system dependency (D7).
- One connection behind a `Mutex` in Tauri managed state. One user and one window, so no pool is needed.
- Pragmas at open: `foreign_keys = ON`, `journal_mode = WAL`.

### 6.2 Schema (migration 1)

All tables are created in F2, so later phases only add data, not structure.

| Table | Columns | Notes |
|---|---|---|
| books | id PK, title, author, lang, source_type, file_hash UNIQUE, imported_at_ms | `source_type`: `builtin`, `epub`, later `pdf` |
| chapters | id PK, book_id FK, idx, title | UNIQUE (book_id, idx) |
| passages | id PK, chapter_id FK, idx, text, char_count | UNIQUE (chapter_id, idx) |
| sessions | id PK, passage_id FK, start_pos, end_pos, completed, started_at_ms, ended_at_ms, tz_offset_min, duration_ms, wpm, accuracy, consistency NULL, errors, keystroke_count, mode | See 6.3 and 6.5 |
| keystrokes | session_id FK, seq, t_ms, pos, expected, typed, correct | PK (session_id, seq), `WITHOUT ROWID` |
| progress | book_id PK FK, passage_id FK, char_pos, updated_at_ms | Used from F3 |

Index: `sessions(started_at_ms)` for the history list.

Raw keystrokes are the source of truth. Session metrics are stored for fast lists, and can always be recomputed from keystrokes.

Analysis views (F4): `v_key_error_rate`, `v_bigram_latency`, `v_daily_trend`, `v_session_fatigue`.

### 6.3 Time values (D9)

- Wall clock times are Unix milliseconds (UTC, INTEGER). The Rust side stamps `ended_at_ms` at save time. `started_at_ms = ended_at_ms - duration_ms`.
- `tz_offset_min` stores the local UTC offset at save time, sent by the frontend. Time of day analysis (F4) needs local time, and the offset changes with daylight saving.
- Keystroke `t_ms` is relative to the first keystroke, rounded to whole milliseconds.

### 6.4 Migrations (D8)

- Own minimal runner based on `PRAGMA user_version`. Migrations are an ordered list of SQL scripts embedded in the binary.
- Each pending migration runs in its own transaction, together with the `user_version` update.
- Migration 2 seeds the built-in sample passages as one book (`source_type = builtin`). The passages move from the TypeScript file to the Rust seed, and the frontend loads them through a command. This is the same path that EPUB books will use in F3.

### 6.5 Saving a session (D10)

- A session is a continuous run of typing. It closes in four cases:
  - the passage is finished (`completed = 1`);
  - Esc is pressed;
  - no keystroke for 10 s (idle);
  - the user leaves the Practice view.
- In the last three cases, the session is cut at the last sentence end. Later keystrokes are dropped. The cursor rewinds to that sentence end, and the view shows a short "paused" note after idle.
- Nothing is saved if no sentence was finished since `start_pos`.
- Esc at a sentence end with no new keystrokes restarts the passage from the beginning.
- The engine builds the payload: keystrokes with `pos < end_pos`, duration up to the last of them, and metrics for that range only.
- Command `save_session(...)`. One transaction: insert the session row, then all keystrokes with a prepared statement. Any error rolls back everything.
- Validation before writing: at least one keystroke, `seq` values are 0..n-1, every `typed` and `expected` is one character, `start_pos < end_pos <= char_count`.
- `mode` is `blocking` for now.

### 6.6 Commands (F2)

| Command | Purpose |
|---|---|
| `list_books()` | All books. F2 uses the built-in one. |
| `list_passages(book_id)` | Passages of a book, in order, with the chapter title. |
| `save_session(...)` | See 6.5. Returns the new session id. |
| `list_sessions(limit)` | Newest first, joined with the book title, for the history view. |

### 6.7 UI (F2)

- Two views: Practice and History. A simple tab bar at the top.
- Sessions are saved automatically (6.5). A small status line shows "saved" or the error.
- History: date and time, passage source, WPM, accuracy, errors, duration. Newest first, last 100.

## 7. Statistics and analysis (F4)

- Trends: WPM and accuracy per day.
- Keyboard heatmap: error rate and mean latency per key.
- Slowest bigrams: mean time between two keys.
- Fatigue curve: WPM by minute within a session.
- Error taxonomy: adjacent key, transposition, missed Shift, double press.
- Export of raw keystrokes and sessions to CSV and Parquet.
- `analysis/` folder: a DuckDB notebook that reproduces the app metrics from the export.

## 8. Testing

- Typing engine: Vitest. Fixed timestamps. Tests are checked by breaking the code on purpose.
- Rust: `cargo test` for the parser, normalizer and chunker. Fixtures are public domain EPUBs from Project Gutenberg.
- Database: migrations on an in-memory database (fresh and re-run). Rollback of `save_session` on error. Validation rejects bad input. History order.
- Manual end-to-end: import, type with errors, check stats, restart, check the bookmark.

## 9. Privacy

All data is local. No network calls, except the optional Gutenberg browser (F5). No telemetry.

## 10. Known limitations

- An unsigned installer triggers a Windows SmartScreen warning. Code signing is optional and deferred.
- Text extracted from a PDF is never perfect. F6 adds an import preview so the user can exclude pages.
