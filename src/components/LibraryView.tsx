import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { importEpub, listBooks, whenSavesSettled, type Book, type ImportReport } from "../api";

interface Props {
  currentBookId: number | null;
  onOpen: (book: Book) => void;
}

type ImportState =
  | { kind: "idle" }
  | { kind: "busy" }
  | { kind: "done"; report: ImportReport }
  | { kind: "error"; message: string };

export function LibraryView({ currentBookId, onOpen }: Props) {
  const [books, setBooks] = useState<Book[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [importState, setImportState] = useState<ImportState>({ kind: "idle" });

  function refresh() {
    whenSavesSettled()
      .then(() => listBooks())
      .then(setBooks)
      .catch((e) => setError(String(e)));
  }

  useEffect(refresh, []);

  async function onImport() {
    const path = await open({
      multiple: false,
      directory: false,
      filters: [{ name: "EPUB", extensions: ["epub"] }],
    });
    if (typeof path !== "string") return; // cancelled
    setImportState({ kind: "busy" });
    try {
      const report = await importEpub(path);
      setImportState({ kind: "done", report });
      refresh();
    } catch (e) {
      setImportState({ kind: "error", message: String(e) });
    }
  }

  return (
    <section className="library">
      <div className="library-actions">
        <button
          className="primary"
          onMouseDown={(e) => e.preventDefault()}
          onClick={onImport}
          disabled={importState.kind === "busy"}
        >
          {importState.kind === "busy" ? "Importing..." : "Import EPUB"}
        </button>
        <ImportResult state={importState} />
      </div>

      {error ? <p className="notice error">Could not load books: {error}</p> : null}
      {books === null && !error ? <p className="notice">Loading...</p> : null}

      <ul className="book-list">
        {books?.map((b) => {
          const pct = b.passageCount > 0 ? b.doneCount / b.passageCount : 0;
          return (
            <li key={b.id} className={b.id === currentBookId ? "book current" : "book"}>
              <div className="book-main">
                <div className="book-title">
                  {b.title}
                  {b.bundled ? <span className="badge">Bundled</span> : null}
                </div>
                <div className="book-meta">
                  {b.author ?? (b.sourceType === "builtin" ? "Built-in samples" : "Unknown author")}
                  {" · "}
                  {b.chapterCount} chapters {" · "} {b.passageCount} passages
                </div>
                <div className="progress" title={`${b.doneCount} of ${b.passageCount} passages done`}>
                  <div className="progress-fill" style={{ width: `${pct * 100}%` }} />
                </div>
              </div>
              <div className="book-side">
                <span className="book-pct">{Math.round(pct * 100)}%</span>
                <button onMouseDown={(e) => e.preventDefault()} onClick={() => onOpen(b)}>
                  {b.progressPassageId !== null ? "Continue" : "Start"}
                </button>
              </div>
            </li>
          );
        })}
      </ul>
    </section>
  );
}

function ImportResult({ state }: { state: ImportState }) {
  if (state.kind === "error") return <span className="import-result error">{state.message}</span>;
  if (state.kind !== "done") return null;
  const r = state.report;
  if (r.alreadyImported) {
    return <span className="import-result">"{r.title}" is already in the library.</span>;
  }
  return (
    <span className="import-result ok">
      Imported "{r.title}": {r.chapters} chapters, {r.passages} passages,{" "}
      {r.chars.toLocaleString("en-GB")} characters
      {r.removedChars > 0 ? `, ${r.removedChars} untypable characters removed` : ""}.
    </span>
  );
}
