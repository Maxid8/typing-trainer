import { useCallback, useEffect, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { TypingView } from "./components/TypingView";
import { HistoryView } from "./components/HistoryView";
import { StatsView } from "./components/StatsView";
import { LibraryView } from "./components/LibraryView";
import { ChapterPanel } from "./components/ChapterPanel";
import { DrillView } from "./components/DrillView";
import { BlockBar, BreakView, usePracticeBlocks } from "./components/Blocks";
import {
  getPassage,
  listBooks,
  listChapters,
  listPassages,
  setProgress,
  whenSavesSettled,
  type Book,
  type Chapter,
  type PassageMeta,
  type PassageText,
} from "./api";
import type { SessionPayload } from "./engine/session";
import { flushOpenSession } from "./sessionFlush";
import "./App.css";

type View = "library" | "practice" | "history" | "stats";

const VIEWS: { id: View; label: string }[] = [
  { id: "library", label: "Library" },
  { id: "practice", label: "Practice" },
  { id: "history", label: "History" },
  { id: "stats", label: "Stats" },
];

const CLOSE_SAVE_TIMEOUT_MS = 3000;

interface Cursor {
  index: number;
  startPos: number;
  /** Changes on every jump, so jumping to the same passage restarts it. */
  nonce: number;
  /** Set when the user chose the position, so the bookmark must follow. */
  jumped: boolean;
}

function App() {
  const [view, setView] = useState<View>("practice");
  const [book, setBook] = useState<Book | null>(null);
  const [chapters, setChapters] = useState<Chapter[]>([]);
  const [passages, setPassages] = useState<PassageMeta[]>([]);
  const [cursor, setCursor] = useState<Cursor>({ index: 0, startPos: 0, nonce: 0, jumped: false });
  const [passage, setPassage] = useState<PassageText | null>(null);
  const [panelOpen, setPanelOpen] = useState(true);
  const [error, setError] = useState<string | null>(null);
  /** F5a: a drill replaces the book text until it ends. */
  const [drilling, setDrilling] = useState(false);
  const nonce = useRef(0);

  const openBook = useCallback(async (b: Book) => {
    try {
      await whenSavesSettled();
      const [chs, ps] = await Promise.all([listChapters(b.id), listPassages(b.id)]);
      const at = ps.findIndex((p) => p.id === b.progressPassageId);
      setBook(b);
      setChapters(chs);
      setPassages(ps);
      setPassage(null);
      setCursor({
        index: Math.max(0, at),
        startPos: at >= 0 ? (b.progressCharPos ?? 0) : 0,
        nonce: ++nonce.current,
        jumped: false,
      });
      setError(null);
    } catch (e) {
      setError(String(e));
    }
  }, []);

  // Start with the most recently read book (list_books sorts it first).
  useEffect(() => {
    listBooks()
      .then((books) => {
        if (books.length === 0) throw new Error("no books in the database");
        return openBook(books[0]);
      })
      .catch((e) => setError(String(e)));
  }, [openBook]);

  const current = passages[cursor.index] ?? null;
  const currentIdRef = useRef<number | null>(null);
  currentIdRef.current = current?.id ?? null;

  // Load the text of the current passage.
  useEffect(() => {
    if (!current) return;
    let cancelled = false;
    getPassage(current.id)
      .then((p) => !cancelled && setPassage(p))
      .catch((e) => !cancelled && setError(String(e)));
    return () => {
      cancelled = true;
    };
  }, [current?.id, cursor.nonce]); // eslint-disable-line react-hooks/exhaustive-deps

  // A jump moves the bookmark, after the old session's save has finished (D13).
  useEffect(() => {
    if (!cursor.jumped || !book || !current) return;
    whenSavesSettled()
      .then(() => setProgress(book.id, current.id))
      .catch((e) => setError(String(e)));
  }, [cursor.nonce]); // eslint-disable-line react-hooks/exhaustive-deps

  const jump = useCallback(
    (passageId: number) => {
      const index = passages.findIndex((p) => p.id === passageId);
      if (index < 0) return;
      setPassage(null);
      setCursor({ index, startPos: 0, nonce: ++nonce.current, jumped: true });
      setView("practice");
    },
    [passages],
  );

  const next = useCallback(() => {
    setCursor((c) =>
      c.index + 1 < passages.length
        ? { index: c.index + 1, startPos: 0, nonce: ++nonce.current, jumped: false }
        : c,
    );
  }, [passages.length]);

  const onSaved = useCallback((passageId: number, payload: SessionPayload) => {
    if (payload.completed) {
      setPassages((ps) => ps.map((p) => (p.id === passageId ? { ...p, done: true } : p)));
    } else if (passageId === currentIdRef.current) {
      // Remember the saved end, so the view resumes there when it is shown again
      // (after another tab or a drill). The nonce stays, so nothing remounts now.
      setCursor((c) => ({ ...c, startPos: payload.endPos }));
    }
  }, []);

  // Leaving a drill reopens the book at its bookmark.
  const exitDrill = useCallback(async () => {
    setDrilling(false);
    if (!book) return;
    try {
      await whenSavesSettled();
      const fresh = (await listBooks()).find((b) => b.id === book.id);
      if (fresh) await openBook(fresh);
    } catch (e) {
      setError(String(e));
    }
  }, [book, openBook]);

  // F5b: a block ending during a drill also ends the drill; after the break the book continues.
  const onBlockEnded = useCallback(() => {
    if (drilling) exitDrill();
  }, [drilling, exitDrill]);
  const blocks = usePracticeBlocks(onBlockEnded);
  const blockProp =
    blocks.phase.kind === "running"
      ? { remainingMs: blocks.phase.block.plannedMs - blocks.phase.savedMs, onEnd: blocks.complete }
      : undefined;

  // Starting a block opens the practice view.
  useEffect(() => {
    if (blocks.phase.kind === "running") setView("practice");
  }, [blocks.phase.kind]);

  const changeView = useCallback(
    (v: View) => {
      if (v !== "practice" && drilling) exitDrill();
      setView(v);
    },
    [drilling, exitDrill],
  );

  // Closing the window: save the open session first, but never block closing
  // for more than CLOSE_SAVE_TIMEOUT_MS.
  useEffect(() => {
    const unlisten = getCurrentWindow().onCloseRequested(async () => {
      flushOpenSession();
      await Promise.race([
        whenSavesSettled(),
        new Promise((resolve) => setTimeout(resolve, CLOSE_SAVE_TIMEOUT_MS)),
      ]);
    });
    return () => {
      unlisten.then((stop) => stop());
    };
  }, []);

  // Ctrl+B toggles the chapter panel. Ctrl keys never reach the typing engine.
  useEffect(() => {
    function onKeyDown(e: KeyboardEvent) {
      if (e.ctrlKey && !e.altKey && e.key.toLowerCase() === "b") {
        e.preventDefault();
        setPanelOpen((o) => !o);
      }
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  const chapterTitle = passage?.chapterTitle ?? "";
  const isLast = cursor.index + 1 >= passages.length;

  return (
    <main className="app">
      <nav className="topbar">
        <div className="topbar-left">
          {view === "practice" && !drilling ? (
            <button
              className="icon-button"
              title="Chapters (Ctrl+B)"
              aria-pressed={panelOpen}
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => setPanelOpen((o) => !o)}
            >
              {"☰"}
            </button>
          ) : null}
          <h1 className="brand">
            typing<span>trainer</span>
          </h1>
          {view === "practice" && book ? (
            <button
              className="secondary drill-button"
              title={drilling ? "Back to the book" : "Practise your weak letter pairs and keys on sentences from this book"}
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => (drilling ? exitDrill() : setDrilling(true))}
            >
              {drilling ? "Exit drill" : "Drill"}
            </button>
          ) : null}
          <BlockBar blocks={blocks} />
        </div>
        <div className="tabs" role="tablist">
          {VIEWS.map((v) => (
            <button
              key={v.id}
              role="tab"
              aria-selected={view === v.id}
              className={view === v.id ? "tab active" : "tab"}
              // Keep keyboard focus off the button, so Space never "clicks" it while typing.
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => changeView(v.id)}
            >
              {v.label}
            </button>
          ))}
        </div>
      </nav>

      {error ? <p className="notice error">{error}</p> : null}
      {blocks.error ? <p className="notice error">Practice block: {blocks.error}</p> : null}

      {view === "library" ? (
        <LibraryView
          currentBookId={book?.id ?? null}
          onOpen={(b) => {
            openBook(b);
            setView("practice");
          }}
        />
      ) : view === "history" ? (
        <HistoryView />
      ) : view === "stats" ? (
        <StatsView />
      ) : blocks.phase.kind === "break" || blocks.phase.kind === "breakOver" ? (
        <div className="practice">
          <BreakView blocks={blocks} />
        </div>
      ) : drilling && book ? (
        <div className="practice">
          <DrillView bookId={book.id} onExit={exitDrill} block={blockProp} />
        </div>
      ) : (
        <div className="practice">
          {panelOpen && book ? (
            <ChapterPanel
              chapters={chapters}
              passages={passages}
              currentPassageId={current?.id ?? null}
              onJump={jump}
            />
          ) : null}
          {passage && current && passage.id === current.id && book ? (
            // The key remounts the view, so each passage (or jump) starts clean.
            <TypingView
              key={`${passage.id}-${cursor.nonce}`}
              passageId={passage.id}
              text={passage.text}
              startPos={cursor.startPos}
              title={book.sourceType === "builtin" ? chapterTitle : `${book.title} · ${chapterTitle}`}
              position={`${cursor.index + 1} / ${passages.length}${isLast ? " (last)" : ""}`}
              onNext={next}
              onSaved={onSaved}
              block={blockProp}
            />
          ) : (
            <p className="notice">Loading...</p>
          )}
        </div>
      )}
    </main>
  );
}

export default App;
