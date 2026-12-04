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
- F5: adaptive drills, Project Gutenberg browser.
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

Display: blinking caret, smooth line scrolling, typed lines fade. A missed space is marked with an underline.

## 6. Data model (SQLite)

| Table | Columns |
|---|---|
| books | id, title, author, lang, source_type, file_hash, imported_at |
| chapters | id, book_id, idx, title |
| passages | id, chapter_id, idx, text, char_count |
| sessions | id, passage_id, started_at, ended_at, wpm, accuracy, mode |
| keystrokes | session_id, seq, t_ms, pos, expected, typed, correct |
| progress | book_id, passage_id, char_pos |

Raw keystrokes are the source of truth. Session metrics are stored for fast lists, and can always be recomputed.

Analysis views (F4): `v_key_error_rate`, `v_bigram_latency`, `v_daily_trend`, `v_session_fatigue`.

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
- Database: migrations on an empty database. Rollback of `save_session` on error.
- Manual end-to-end: import, type with errors, check stats, restart, check the bookmark.

## 9. Privacy

All data is local. No network calls, except the optional Gutenberg browser (F5). No telemetry.

## 10. Known limitations

- An unsigned installer triggers a Windows SmartScreen warning. Code signing is optional and deferred.
- Text extracted from a PDF is never perfect. F6 adds an import preview so the user can exclude pages.
