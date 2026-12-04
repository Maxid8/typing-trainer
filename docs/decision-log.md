# Decision Log

Format: context, options, decision, consequences. Status: proposed, accepted or superseded.

## D1. Application framework

Status: accepted (2026-12-04)

Context: Windows desktop app. The core is a typing UI that colors each character. Small install size is preferred.

Options:
- Tauri 2. Uses the system WebView2. Small installer. Rust backend.
- Electron. Mature, but it ships a full Chromium. Large installer and memory use.
- PySide6 (Qt). Python friendly. Per-character styling and smooth animation need more manual work.

Decision: Tauri 2. The scaffold (create-tauri-app 4.7.5, 2026-12-04) resolved tauri 2.13.0 and @tauri-apps/cli 2.13.0. The crates.io index already lists 3.0 alphas. We stay on stable 2.x.

Consequences: Rust toolchain and MSVC build tools are required. WebView2 is preinstalled on Windows 11.

## D2. Frontend library

Status: accepted (2026-12-04)

Options:
- React. Most widely known. Large ecosystem.
- Svelte. Less boilerplate. Fine-grained updates.

Decision: React with TypeScript and Vite. Only one passage of about 600 spans is rendered at a time, so re-render cost is low. React is easier for portfolio readers to follow.

## D3. Where database access lives

Status: accepted (2026-12-04)

Options:
- Frontend SQL through `tauri-plugin-sql`.
- Rust commands with `rusqlite`.

Decision: Rust commands with `rusqlite`. Import, migrations and aggregations stay in one place and are unit tested with `cargo test`.

Consequences: each new query needs a command. Analysis logic lives in SQL views to keep commands thin.

## D4. EPUB parser and licensing

Status: accepted (2026-12-04)

Context: the repository is public and MIT licensed.

Options:
- `epub` crate (epub-rs). GPL-3.0. Would impose GPL terms on the app.
- `rbook` (Apache-2.0) or `lib-epub` (MIT). Permissive.
- Own parser on `zip`, `quick-xml` and `scraper`. Only the OPF spine and XHTML paragraphs are needed.

Decision: evaluate `rbook` first in F3. Fall back to the own parser if it does not give clean paragraphs. Do not use GPL crates.

Consequences: run a license check of all dependencies before each release (for example `cargo deny`).

Update (2026-12-04, F3 design): `rbook` 0.7.13 (Apache-2.0) for container, OPF and table of contents. `scraper` 0.29 (ISC) for XHTML paragraphs. If `rbook` does not fit, own OPF and NCX parsing on `zip` (MIT) and `quick-xml` (MIT). The final choice is recorded here after implementation.

Result (F3a): `rbook` fits. It reads metadata, spine (with `linear`), and a flattened table of contents with manifest links. Its writer builds the synthetic test EPUBs, so no `zip` dependency is needed. The own parser fallback was not needed.

## D5. Error handling mode while typing

Status: accepted (2026-12-04)

Options:
- Free mode. Errors stay, the cursor moves on, Backspace corrects.
- Blocking mode. The wrong key is flagged, the cursor waits for the correct key.

Decision: blocking mode only, for the first release.

Consequences: WPM counts only correct characters. Accuracy is computed from all keystrokes. Free mode can be added later as a `mode` value in `sessions`.

## D6. Scope of the first release

Status: accepted (2026-12-04)

Decision: English text and EPUB only. PDF moves to F6. Hungarian text and layout move to F7.

Consequences: the normalizer targets ASCII first. The `BookSource` interface is kept stable so PDF can be added without changes to the rest of the pipeline.

## D7. SQLite library

Status: accepted (2026-12-04)

Options:
- `rusqlite` with the `bundled` feature. Synchronous, small, widely used. Compiles SQLite into the binary.
- `sqlx`. Async, compile-time checked queries. Heavier, and async adds little for one local user.
- `tauri-plugin-sql`. Rejected in D3.

Decision: `rusqlite` with `bundled`. Same SQLite version on every machine. The MSVC toolchain from F0 builds the C code.

## D8. Migration approach

Status: accepted (2026-12-04)

Options:
- `rusqlite_migration` crate.
- Own runner on `PRAGMA user_version`, about 30 lines.

Decision: own runner. Few migrations are expected, the logic is easy to test, and it adds no dependency. Revisit if migrations need down steps.

## D9. Time storage

Status: accepted (2026-12-04)

Options:
- ISO 8601 text in local time.
- Unix milliseconds in UTC, plus the local offset.

Decision: Unix milliseconds (INTEGER) and `tz_offset_min`. Integers sort and subtract simply in SQL, DuckDB and pandas. The offset keeps local time of day correct across daylight saving changes.

## D10. Which sessions are saved

Status: accepted (2026-12-04)

Context: the user may leave the keyboard at any moment, often without pressing Esc.

Options:
- Save only finished passages. Simple, but an interrupted passage leaves no data.
- Save everything. Half typed sentences and idle time distort the metrics.
- Save up to the last finished sentence. Rewind the cursor to that point.

Decision: save up to the last finished sentence. A session closes when the passage is finished, on Esc, after 10 s without a keystroke, or when the user leaves the Practice view. The part after the last sentence end is discarded, and the cursor rewinds there. The next keystroke starts a new session from that position.

Sentence end: the position after `.`, `!` or `?` (and any closing quotes), when the next character is a space or the text ends. Lines on screen are not used, because they depend on the window width. Abbreviations such as "Mr." create extra boundaries. This only makes saving more frequent.

Consequences: `sessions` gets `start_pos`, `end_pos` and `completed`. One passage can span several sessions. Metrics cover only the saved range. Closing the window loses at most the current sentence. A crash or power loss loses the open session.

Fix (F3a test, 2026-12-04): closing the window first discarded the whole open session, because React cleanup does not run when the window is destroyed. The app now saves in the Tauri `onCloseRequested` handler (needs `core:window:allow-destroy`).

## D11. Text normalization

Status: accepted (2026-12-04)

Context: the reference book uses curly single quotes for dialogue (8016), ellipses (171), em dashes (82), en dashes (62) and a few accented letters. None of these is on a US keyboard.

Options for the em dash:
- `-`. Short, but it looks like a hyphen and changes meaning ("well-known" vs. an interruption).
- ` - ` with spaces. Needs rules for spacing next to quotes and punctuation.
- `--`. The common plain-text convention. No spacing rules.

Decision: the rule list in design 4.2. The em dash becomes `--`. Accents are removed. Anything left outside printable ASCII is removed and counted.

Consequences: the typed text differs slightly from the book. The original punctuation option waits for F7.

## D12. Test fixtures for import

Status: accepted (2026-12-04)

Options:
- Public domain EPUBs from Project Gutenberg in the repository.
- Synthetic EPUB files built by the tests.
- The user's own books.

Decision: synthetic EPUBs for unit tests. They are small, cover exact edge cases, and carry no license text. Real books are checked by an ignored test that reads a local path from `TT_EPUB`. The user's books are never committed.

## D13. Where reading progress is updated

Status: accepted (2026-12-04)

Options:
- The frontend calls a separate `set_progress` after each save.
- `save_session` updates `progress` in its transaction.

Decision: inside `save_session`. The bookmark can never point past what was saved, and there is one call less. Choosing a chapter in the Library uses a small `set_progress` command.

## D14. Bundled public domain books (F3b)

Status: accepted (2026-12-04)

Context: the app should ship with five well-known books in different genres. Project Gutenberg texts are public domain in the United States. In Hungary and the EU, copyright lasts 70 years after the author's death.

Decision: only authors who died before 1955, and no translations. Selection: The Adventures of Sherlock Holmes (Doyle), Pride and Prejudice (Austen), Dracula (Stoker), The War of the Worlds (Wells), Treasure Island (Stevenson). A tool script downloads them once, removes the Project Gutenberg header, license and every reference to Project Gutenberg, and runs them through the import pipeline. The app ships the result and loads it on first start.

Consequences: the installer grows by a few MB. The tool script and the selection rule are documented, so the result is reproducible.

## D15. Format and loading of the bundled books

Status: accepted (2026-12-04)

Options for the format:
- The original EPUB files. Contain the Gutenberg license, which D14 removes. Would need a modified EPUB writer step.
- The final passages (normalized and chunked). Smallest work at startup, but frozen: normalizer fixes would not reach them.
- The stripped `RawBook` as gzip JSON. Small, readable, and runs through the same `prepare` step as user imports.

Options for loading:
- A SQL migration with the data. Migrations are immutable, and a few MB of SQL is hard to review.
- A startup step keyed by `bundled:pg<no>`, insert if missing.

Decision: gzip JSON of the stripped `RawBook` (`flate2`, MIT or Apache-2.0), embedded in the binary. A startup step inserts missing books. The bundled flag is derived from the key prefix, so no schema change is needed (the `source_type` CHECK constraint stays as it is).

Consequences: the first start takes a little longer. A future app version with changed texts will not replace books that are already loaded. That is intended, because sessions point to their passages.

## D16. Export format and analysis layer

Status: accepted (2026-12-04)

Options:
- Parquet written by the app. Needs the `arrow` and `parquet` crates, which add a lot of build time and binary size.
- CSV from the app, Parquet and analysis in DuckDB.
- No export: the notebook reads the SQLite file directly (DuckDB `sqlite` extension).

Decision: CSV from the app, everything else in DuckDB. The notebook runs on Windows (user choice), not in WSL2. The app stays small. The notebook shows a real pipeline step (CSV to partitioned Parquet). Reading the live database directly is possible, but an export is a clean, versionable boundary and works with a copy.

## D17. Error taxonomy

Status: accepted (2026-12-04)

Decision: five types with a fixed precedence (design 7.3). Shift comes first: "a" typed for "A" is the same key, so it is neither adjacent nor other. US QWERTY geometry for now.

Consequences: precedence decides ambiguous cases, for example a key that is both adjacent and the next character counts as adjacent. The rule is documented and tested.

## D18. Clean intervals and sittings

Status: accepted (2026-12-04)

Decision: speed metrics use only intervals where both keystrokes are correct and the gap is at most 3000 ms (the user chose 3 s instead of the proposed 2 s). A sitting ends after 5 minutes without a session.

Consequences: thinking pauses and error recovery do not distort key and bigram speed. The thresholds are constants in one place, so they can be tuned once data exists.

## D19. Chart library

Status: accepted (2026-12-04)

Options:
- ECharts (Apache-2.0). Line, bar and heatmap charts, tooltips, canvas or SVG.
- Recharts. React friendly, fewer chart types.
- Hand-written SVG. Full control, more code.

Decision: ECharts for charts. The keyboard heatmap is hand-written SVG, because it is a keyboard, not a chart grid. User request: a line chart of WPM per session, with the sessions in time order on the x axis.

## D20. Drill source and storage

Status: accepted (2026-12-04)

Context: F5a drills target the user's weak bigrams and keys (design 8.1). The text should stay the user's own book, not word lists.

Options for the source:
- Sentences of the current book, all books as a fallback.
- Sentences of all books.
- Generated word lists from a dictionary.

Options for storage:
- A drill as a passage of a hidden "drill" book. Sessions, the facts view, the Stats tab and the export keep working.
- A new `drills` table, and sessions pointing to either a passage or a drill. Every query and view needs a second branch, and `sessions.passage_id` must become nullable (a table rebuild in SQLite).

Decision: current book first, all books as a fallback; a hidden drill book for storage (`books.kind = 'drill'`), plus `drills`, `drill_targets` and `drill_sources`. A new `kind` column instead of a new `source_type` value, because `source_type` has a CHECK constraint that SQLite can only change by rebuilding the table.

Consequences: drill sessions are left out of the default "All books" statistics, because drill text is denser in weak units and would pull the main numbers down. They have their own "Drills" filter.

## D21. Weakness score

Status: accepted (2026-12-04)

Options:
- Raw mean interval or error rate. Small samples rank by luck.
- Lower bound of a confidence interval. Correct, but harder to explain in the app.
- Shrinkage towards the user's overall value with a fixed prior weight K.

Decision: shrinkage with K = 20, weakness as a ratio to the overall value (design 8.1). Simple, explainable in one sentence, and testable with fixed numbers.

Consequences: a unit needs many slow occurrences to rank high. K and the thresholds are constants in one place, tuned once there is data.

## D22. Practice blocks

Status: accepted (2026-12-04)

Context: the user asked for a pomodoro module (2026-12-04). Practice already stops after 10 s idle (D10).

Options for the clock:
- Wall clock from block start. A phone call in the middle uses up the block.
- Active typing time only (sum of session durations).

Options for the end of a block:
- Hard stop when the time is up.
- Stop at the next sentence end.

Decision: active time, stop at the next sentence end, defaults 25/5 minutes and 4 blocks a day, all configurable. Break end notification with the official Tauri notification plugin.

Consequences: a block can run a few seconds over. Blocks are optional, so free practice does not change.

## D23. Gutenberg catalogue and download

Status: proposed (2026-12-04), blocked on a policy check

Options for the catalogue:
- Gutendex, a community JSON API over the Project Gutenberg catalogue (MIT-licensed code, [repository](https://github.com/garethbjohnson/gutendex)). A third-party service the app would depend on.
- Project Gutenberg's own offline catalogue files, downloaded once and searched locally. No third party, works offline after the first download. Format and size to check.

Download: one EPUB per user click from gutenberg.org, with a plain app User-Agent.

Open: the Project Gutenberg robot access and terms pages were unavailable on 2026-12-04 (maintenance), and Gutendex refused automated requests. The choice waits until both are read. F3b (bundled books) waits on the same site.
