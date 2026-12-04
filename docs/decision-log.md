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

Consequences: `sessions` gets `start_pos`, `end_pos` and `completed`. One passage can span several sessions. Metrics cover only the saved range. Closing the window loses at most the current sentence.
