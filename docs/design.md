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
- Statistics view and data export (CSV from the app, Parquet in the analysis notebook).

Later phases:
- F3b: five bundled public domain books (D14).
- F5: adaptive drills, Project Gutenberg browser, practice blocks (pomodoro: block and break length, daily goal, break notification, per-block analysis).
- F6: PDF import.
- F7: Hungarian text and keyboard layout, release pipeline, installer.

Backlog (ideas, not scheduled):
- Dictation mode with text-to-speech: the app reads ahead the words to type, with a male or a female voice. Best as a separate mode where the text ahead is hidden or blurred, so the user types by ear. Candidate engine: the Web Speech API in WebView2 with the installed Windows voices (to verify).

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

## 4. Import pipeline (F3)

```
file -> BookSource::extract() -> RawBook { title, author, lang, chapters: [ { title, paragraphs } ] }
     -> normalizer -> chunker -> books / chapters / passages (one transaction)
```

- `EpubSource` (F3). `PdfSource` (F6) returns the same `RawBook`, so the rest of the pipeline does not change.
- A SHA-256 hash of the file bytes is stored in `books.file_hash`. Importing the same file again returns the existing book.
- Import runs in one transaction. A failed import leaves nothing behind.

### 4.1 EPUB reading (D4)

Reference case: a Calibre-converted EPUB 2 novel. It has 29 XHTML files, an NCX table of contents, front matter (title page, contents, cast list) and back matter (timeline).

- Container, OPF metadata, spine and table of contents: `rbook` (Apache-2.0). It reads EPUB 2 (NCX) and EPUB 3 (nav). Fallback if it does not fit: own OPF and NCX parsing on `zip` and `quick-xml`.
- XHTML to paragraphs: `scraper` (ISC, html5ever based). It tolerates the invalid HTML that real books contain.
- Spine order is reading order. Spine items that are not linear (`linear="no"`) are skipped.
- Chapters come from the table of contents:
  - A spine document with a TOC entry starts a new chapter, titled from the TOC.
  - A spine document without a TOC entry is added to the current chapter (converters split long chapters into several files).
  - Documents before the first TOC entry form a chapter named "Front matter".
  - Nested TOC entries (parts and chapters) are flattened in reading order. A part heading with no text of its own produces no chapter.
- Paragraphs: the text of block elements (`p`, `div` without block children, `h1` to `h6`, `li`, `blockquote`, `pre`). `br` becomes a space. Inline elements are joined. `script`, `style` and images are ignored.
- The first paragraph is dropped when it equals the chapter title (ignoring case and spaces), so the user does not type "ONE" as text.
- Front and back matter are kept as chapters. The user chooses where to start in the Library.

### 4.2 Normalizer (D11)

Rules, in order:

1. Unicode NFKC. This expands ligatures (fi, fl) and compatibility forms.
2. Fixed map: `‘ ’ ‚ ′` to `'`; `“ ” „ ″` to `"`; `…` to `...`; en dash and minus to `-`; em dash and horizontal bar to `--`; non-breaking and other spaces to a normal space; soft hyphen and zero-width characters removed.
3. Latin letters with diacritics lose the mark (é to e), using NFD and removing combining marks.
4. Whitespace collapsed to single spaces, trimmed. Empty paragraphs dropped.
5. Any character still outside printable ASCII is removed and counted. The import report shows the count.

Keeping the original punctuation is possible later. It needs a layout-aware check of which characters are typable, which belongs to F7 (Hungarian layout).

### 4.3 Chunker

- Target passage length: at most 600 characters. Whole paragraphs are joined with a space while they fit.
- A paragraph longer than 600 characters is split at sentence ends (the same rule as the typing engine). A sentence longer than 600 characters is split at the last space before the limit.
- Passages never cross a chapter boundary. A passage never splits a word.
- `char_count` is the character count after normalization, so it matches the JavaScript string length (all ASCII).

### 4.4 Bundled books (F3b, D14, D15)

Five public domain books ship with the app.

| Book | Author (died) | Gutenberg no. |
|---|---|---|
| The Adventures of Sherlock Holmes | Arthur Conan Doyle (1930) | 1661 |
| Pride and Prejudice | Jane Austen (1817) | 1342 |
| Dracula | Bram Stoker (1912) | 345 |
| The War of the Worlds | H. G. Wells (1946) | 36 |
| Treasure Island | Robert Louis Stevenson (1894) | 120 |

Build steps (run by hand, results committed):

1. `tools/fetch-gutenberg.ps1` downloads the EPUBs from `https://www.gutenberg.org/cache/epub/<no>/pg<no>.epub` into `tools/gutenberg-cache/`. The folder is git-ignored, because the raw files contain the Project Gutenberg license.
2. `cargo run --bin bundle-books -- ../tools/gutenberg-cache` reads each file with `EpubSource`, strips the boilerplate, checks the result and writes `src-tauri/bundled/books.json.gz`.

Stripping rules:

- Remove every paragraph up to and including the one that contains `*** START OF THE PROJECT GUTENBERG EBOOK`.
- Remove the paragraph that contains `*** END OF THE PROJECT GUTENBERG EBOOK` and everything after it.
- Remove chapters whose title contains "Gutenberg".
- Then check: if any title, author, chapter title or paragraph still contains "gutenberg" (any case), the tool stops and names the place. Nothing is deleted silently; the rules are extended by hand.

Data format: the stripped `RawBook` (not normalized, not chunked) as gzip-compressed JSON, embedded in the binary with `include_bytes!`. Normalization and chunking run when the books are loaded, so later normalizer changes apply to them too.

Loading: at startup, after migrations. Each book has the key `bundled:pg<no>` in `books.file_hash`. A missing book is inserted in its own transaction. Existing bundled books are never updated or deleted, so typing history stays intact.

The Library shows a "Bundled" label for these books.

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

Display (F3c): a running text with 7 visible lines. The line being typed always sits on the third line, on a faint band. Finished lines slide up (160 ms) and fade towards the top; the next lines show below and fade slightly. At the start the two lines above are empty. Blinking caret. A missed space is marked with an underline.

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
  - the user leaves the Practice view or jumps to another passage;
  - the window is closing. The close handler saves first and waits at most 3 s, so a stuck save never blocks closing.
- In all cases except the first, the session is cut at the last sentence end. Later keystrokes are dropped. The cursor rewinds to that sentence end, and the view shows a short "paused" note after idle.
- Nothing is saved if no sentence was finished since `start_pos`.
- Esc at a sentence end with no new keystrokes restarts the passage from the beginning.
- The engine builds the payload: keystrokes with `pos < end_pos`, duration up to the last of them, and metrics for that range only.
- Command `save_session(...)`. One transaction: insert the session row, then all keystrokes with a prepared statement. Any error rolls back everything.
- Validation before writing: at least one keystroke, `seq` values are 0..n-1, every `typed` and `expected` is one character, `start_pos < end_pos <= char_count`.
- `mode` is `blocking` for now.

### 6.6 Commands (F2, F3)

| Command | Purpose |
|---|---|
| `list_books()` | All books, with chapter and passage counts, reading progress (F3) and a `bundled` flag (F3b). |
| `list_passages(book_id)` | Passages of a book in reading order: id, chapter, a 60 character preview, length and a done flag. No full text, because a novel has over 1000 passages. |
| `get_passage(passage_id)` | F3. Full text of one passage, with its book and chapter title. |
| `import_epub(path)` | F3. Runs the import pipeline. Returns an import report: book id, title, author, chapters, passages, characters, removed characters, and whether the book already existed. |
| `list_chapters(book_id)` | F3. Chapter ids and titles in order. |
| `set_progress(book_id, passage_id)` | F3. Moves the bookmark to the start of a passage (chapter choice in the Library). |
| `save_session(...)` | See 6.5. Returns the new session id. |
| `list_sessions(limit)` | Newest first, joined with the book title, for the history view. |

### 6.7 UI (F2)

- Two views: Practice and History. A simple tab bar at the top.
- Sessions are saved automatically (6.5). A small status line shows "saved" or the error.
- History: date and time, passage source, WPM, accuracy, errors, duration. Newest first, last 100.

### 6.8 Reading progress (F3, D13)

- `progress` keeps one row per book: the passage and character position to continue from.
- `save_session` updates it in the same transaction. After a finished passage it points to the start of the next passage in the book. After a partial session it points to the saved end.
- Choosing a chapter in the Library also moves the bookmark there.

### 6.9 UI (F3)

- Three tabs: Library, Practice, History.
- Library: an "Import EPUB" button (Tauri dialog plugin), the import report, and the books with author, counts, a progress bar and a Continue or Start button. The book read most recently is listed first.
- Practice has a collapsible chapter panel on the left (button or Ctrl+B):
  - Chapters are numbered, because titles repeat across parts ("ONE" in each part). Each shows done and total passages, or a check mark when complete.
  - A chapter opens to its passages, each with a 60 character preview and a check mark when done. The current chapter opens automatically.
  - A click jumps to that passage. Jumping during a session works like Esc: it saves up to the last full sentence first. The bookmark then moves to the new passage.
- Reading is continuous by default. Enter after a finished passage goes to the next one, across chapters.
- A passage is done when it has a finished session (`completed = 1`). This also covers passages typed in several sessions, because the last session reaches the end.
- The Practice header shows book, chapter and "passage n of N".
- On start the app opens the book with the most recent progress, or the built-in samples.

### 6.10 Migration 3 (F3)

Index `sessions (passage_id, completed)` for the done flags.

## 7. Statistics and analysis (F4)

Two parts:
- F4a: analysis views in SQLite, Rust commands, and a Stats tab.
- F4b: CSV export and an `analysis/` folder with a DuckDB notebook (D16).

### 7.1 Base view: one row per keystroke

`v_keystroke_facts` (migration 4) joins keystrokes with sessions, passages and books, and adds:

| Column | Definition |
|---|---|
| local_day, local_hour | From `started_at_ms + t_ms` and `tz_offset_min` (D9). |
| prev_expected, next_expected | Text characters before and after `pos`, from the passage text. |
| interval_ms | Time since the previous keystroke of the same session (`LAG` over `seq`). NULL for the first one. |
| clean | 1 if this keystroke and the previous one are both correct and `interval_ms <= 3000`. Pauses and error recovery are excluded from speed metrics (D18). |
| error_type | For wrong keystrokes only, see 7.3. |

All other metrics are aggregates of this view, so the app, the export and the notebook share one definition.

### 7.2 Metrics

| Metric | Definition | Minimum sample |
|---|---|---|
| WPM (period) | Sum of saved characters / 5 / sum of session minutes. Weighted, not a mean of session WPM. | 1 session |
| Accuracy (period) | Correct keystrokes / all keystrokes. | 1 session |
| Key error rate | Wrong keystrokes / all keystrokes where `expected` is the key. SQL groups by character; the UI folds shifted characters onto their key (A onto a). | 20 keystrokes |
| Key latency | Mean `interval_ms` of clean keystrokes where `expected` is the key, weighted by clean keystrokes when characters are folded. | 20 |
| Bigram latency | Mean `interval_ms` of clean keystrokes, grouped by (`prev_expected`, `expected`). | 10 |
| Daily trend | WPM and accuracy per local day, plus minutes typed. | 1 session |
| Time of day | WPM per local hour. | 3 sessions |
| Fatigue curve | Clean keystrokes / 5 / minutes of clean intervals, by minute since the start of a sitting (7.4). Clean intervals only, so the gaps between sessions do not count. | 3 sittings per minute |

Below the minimum sample a key is drawn outlined, without colour. Bigrams, hours and fatigue minutes below the minimum are left out, and the card states the minimum. A card with nothing above it says "not enough data".

### 7.3 Error types (D17)

Each wrong keystroke gets the first matching type, in this order:

1. `shift`: same key, wrong Shift state (a and A, 1 and !).
2. `adjacent`: the typed key touches the expected key on a US QWERTY keyboard.
3. `ahead`: the typed character is `next_expected` (the user skipped a character or swapped two).
4. `repeat`: the typed character is `prev_expected` (a double press).
5. `other`.

The keyboard geometry is a table of key rows and columns in the migration. A Hungarian layout comes with F7.

### 7.4 Sittings (D18)

Sessions are short (one passage at most), so fatigue is measured over a sitting: consecutive sessions with less than 5 minutes between the end of one and the start of the next. Sittings are found with a gaps-and-islands query (`LAG` and a running sum).

### 7.5 Stats tab

- Filters: period (7 days, 30 days, all) and book (all or one).
- KPI row: WPM, accuracy, minutes typed and sessions for the period, each with the change against the previous period of the same length.
- Daily trend: WPM per day, with accuracy, sessions and minutes in the tooltip (one y axis per chart).
- Session line chart: WPM of each session in time order (x axis: sessions), with date and accuracy in the tooltip. At most the 2000 most recent sessions; zoom over 60.
- Keyboard heatmap: SVG US layout, switch between error rate and latency.
- Lists: slowest bigrams and most error-prone keys, top 15.
- Error types: share of each type.
- Fatigue curve and time of day.
- Charts: ECharts (D19), SVG renderer. The app has a dark theme only, so the charts use the dark steps of one validated palette: one blue series per chart and a blue sequential ramp for the heatmap. Numbers stay readable without colour (tooltips, tables, the heatmap caption).
- "All time" has no previous period, so the KPI row then shows no change.

### 7.6 Export and notebook (F4b, D16)

- The Stats tab exports `books.csv`, `passages.csv` (ids, book, chapter, length; no text), `sessions.csv` (with `local_day` and `sitting_id`) and `keystrokes.csv` (the facts view) into a new folder `typing-trainer-export-<UTC time>Z` inside a folder the user chooses. An export never overwrites an older one.
- All files come from one read transaction. A failed export removes its folder.
- `manifest.json` holds the export format version, the schema version, the D18 thresholds, the row counts and the app's all-time KPIs.
- `analysis/` holds a DuckDB notebook that runs on Windows (Python 3.13, pinned `requirements.txt`, Jupyter). It loads the CSV files with explicit column types (a keystroke can be `1` or a space), writes Parquet partitioned by `local_day`, and reads the rest from Parquet.
- Checks in the notebook, as assertions: row counts match the manifest; WPM and accuracy match the app's values; accuracy from keystrokes matches the session totals; `interval_ms` and `clean` recomputed with a window function match the app's view.
- Beyond the Stats tab: rolling WPM trend, interval distribution, intervals before wrong and correct keystrokes (rushing or uncertainty), and a learning curve against cumulative practice time.
- Committed notebook outputs show aggregates only, never passage text, because user books can be copyrighted.

## 8. Adaptive practice and practice blocks (F5)

Three parts, in this order:
- F5a: adaptive drills from the user's own books (D20, D21).
- F5b: practice blocks, the pomodoro module (D22).
- F5c: Project Gutenberg browser (D23). It starts only after its access rules are checked.

### 8.1 Weak units (F5a)

The app picks what to practise from the facts view (7.1), over the last 30 days:

| Unit | Raw measure | Minimum |
|---|---|---|
| Bigram | Mean clean interval of (`prev_expected`, `expected`) | 10 clean occurrences |
| Key | Error rate of `expected` | 20 keystrokes |

Small samples are pulled towards the user's overall value, so a pair seen 10 times does not outrank a pair seen 200 times by luck:

`shrunk = (n * unit_mean + K * overall_mean) / (n + K)`, with K = 20 (D21).

A unit's weakness is `shrunk / overall_mean`: 1.0 is average, 1.5 means 50% slower (or 50% more errors). A drill targets the 5 weakest bigrams and the 3 weakest keys with weakness above 1.1. Units made only of spaces and punctuation are skipped for keys, but bigrams like `␣t` stay: the move from a word to the next is a real skill.

Without enough data (fewer than 2000 clean keystrokes in 30 days) the Drill view says so and offers normal practice.

### 8.2 Choosing sentences (F5a)

- Source: sentences of the current book (D20). Sentences come from passage text with the engine's sentence rule (5), so drill text is real prose, not word lists.
- Candidates: 40 to 300 characters. Sentences used in a drill in the last 7 days are skipped.
- Score of a sentence: sum over target occurrences of the target's weakness minus 1, divided by the sentence length. Dense sentences win.
- A drill takes the best sentences, at most one per passage so the text does not repeat one scene, until it reaches about 600 characters (the passage limit, 4.3). Sentences keep their book order, so the drill reads naturally.
- If the current book gives fewer than 3 candidates, all books are used.

### 8.3 Storage (F5a, D20)

- A drill is stored as a passage of a hidden book (`books.kind = 'drill'`, migration 5), one chapter per local day. Sessions, keystrokes, the facts view, the Stats tab and the export work unchanged.
- The hidden book is left out of the library, of reading progress and of the "All books" filter of the Stats tab. A "Drills" choice in the book filter shows drill sessions only. The manifest KPIs of the export are book sessions only, like "All books".
- The export (format 2) adds `books.kind`, `drills.csv`, `drill_targets.csv` and `drill_sources.csv` (ranges only, no text). The notebook compares each targeted pair before and after its first drill, in book sessions.
- `drills(passage_id, created_at_ms, tz_offset_min, source_book_id)` and `drill_targets(passage_id, kind, unit, n, value, overall, weakness)` (migration 5): what the drill aimed at and how weak it was at that time. This makes the effect measurable: the speed of a target pair in normal reading before and after its drills (notebook, F5a).
- Each drill sentence records its source (`drill_sources(passage_id, seq, source_passage_id, start, end)`), so recently used sentences can be skipped.

### 8.4 Drill view (F5a)

- A "Drill" button next to the practice text. The view first shows the targets ("Slow pairs: ␣t st ng · Error keys: y p") and a start hint, then the normal typing view with the drill text.
- After the drill: the drill's mean interval for each target pair and the error rate for each target key, next to their 30-day values. Short sample, so labelled "this drill", not as a trend.
- A drill never moves the reading bookmark.

### 8.5 Practice blocks (F5b, D22)

- Optional: "Start block" begins a block; without it, practice works as now.
- Settings (new `settings` key/value table, migration 6): block length (default 25 min), break length (5 min), daily goal (4 blocks).
- Only active typing counts: the block clock is the sum of the block's session durations plus the open session's time. A 10 s idle stop (D10) pauses the block too.
- When the block time is reached, the session ends at the next sentence end, then the break starts. Hard stops in the middle of a word would cost a sentence (D10).
- Break: a screen with a countdown. Typing is locked; "Skip break" ends it.
- At the end of the break, if the window is not in front, its taskbar button flashes and a Windows notification is sent (`tauri-plugin-notification` 2.x; npm 2.8.1 on 2026-12-04). The Tauri docs say Windows shows these notifications only for installed apps, and under the PowerShell name in development, so the flash is the dependable signal in `tauri dev`.
- The stop rule is a pure function (`blockStop`): after a correct key, when the time left is used up, the block ends at a sentence end or the passage end. A wrong key never ends it.
- A session that refers to a block that has ended (for example a late save) is stored without the block, never rejected. Blocks left open when the app closed are ended as not completed at the next start.
- Settings are checked on save (block 5 to 90 min, break 1 to 30, goal 1 to 20); an unreadable stored value falls back to the default.
- The top bar shows blocks done today against the goal.
- Data: `practice_blocks(id, started_at_ms, ended_at_ms, tz_offset_min, planned_ms, active_ms, completed, break_skipped)` and `sessions.block_id` (nullable, migration 6). The export gets `blocks.csv` and `sessions.block_id` (export format 3).
- Analysis (notebook section 11): speed by active minute within a block (clean intervals, at least 3 blocks per minute), and the last 5 active minutes of a completed block against the first 5 of the next block started within 30 minutes.

### 8.6 Project Gutenberg browser (F5c, D23)

- Search English books by title or author, see download counts, and import one with a click. The import reuses the bundled-book path: Gutenberg header and license removed (4.4), stored with the key `gutenberg:pg<id>`, so a book is never imported twice.
- Network access happens only in this view, only on a user action. It is the app's first network feature: the privacy section and the README say so.
- Requests go from Rust with the Windows certificate store (native TLS), so they also work behind TLS-inspecting proxies.
- Open before F5c starts: Project Gutenberg's robot access and terms of use pages, and the Gutendex service, could not be read on 2026-12-04 (site maintenance; Gutendex refused automated requests). D23 stays proposed until they are checked.

## 9. Testing

- Typing engine: Vitest. Fixed timestamps. Tests are checked by breaking the code on purpose.
- Rust: `cargo test` for the EPUB reader, normalizer and chunker (D12):
  - Small synthetic EPUB files built in the tests (EPUB 2 with NCX and split chapters, EPUB 3 with nav, broken files). No third-party text in the repository.
  - An ignored test runs the full pipeline on a local file named in `TT_EPUB`. It checks invariants (all ASCII, passage limits, no empty chapters) on real books without committing them.
- Database: migrations on an in-memory database (fresh and re-run). Rollback of `save_session` on error. Validation rejects bad input. History order.
- Manual end-to-end: import, type with errors, check stats, restart, check the bookmark.

## 10. Privacy

All data is local. No network calls, except the optional Gutenberg browser (F5c, 8.6), and only on a user action. No telemetry.

## 11. Known limitations

- An unsigned installer triggers a Windows SmartScreen warning. Code signing is optional and deferred.
- Text extracted from a PDF is never perfect. F6 adds an import preview so the user can exclude pages.
