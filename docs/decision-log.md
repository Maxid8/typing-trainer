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
