import { useCallback, useEffect, useState } from "react";
import { TypingView } from "./components/TypingView";
import { HistoryView } from "./components/HistoryView";
import { listBooks, listPassages, type Passage } from "./api";
import "./App.css";

type View = "practice" | "history";

function App() {
  const [view, setView] = useState<View>("practice");
  const [passages, setPassages] = useState<Passage[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [index, setIndex] = useState(0);

  // F2 uses the built-in sample book. EPUB books arrive in F3.
  useEffect(() => {
    listBooks()
      .then((books) => {
        const builtin = books.find((b) => b.sourceType === "builtin");
        if (!builtin) throw new Error("built-in sample book is missing");
        return listPassages(builtin.id);
      })
      .then(setPassages)
      .catch((e) => setError(String(e)));
  }, []);

  const next = useCallback(() => {
    setIndex((i) => (passages ? (i + 1) % passages.length : 0));
  }, [passages]);

  const passage = passages?.[index];

  return (
    <main className="app">
      <nav className="topbar">
        <h1 className="brand">
          typing<span>trainer</span>
        </h1>
        <div className="tabs" role="tablist">
          {(["practice", "history"] as const).map((v) => (
            <button
              key={v}
              role="tab"
              aria-selected={view === v}
              className={view === v ? "tab active" : "tab"}
              // Keep keyboard focus off the button, so Space never "clicks" it while typing.
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => setView(v)}
            >
              {v === "practice" ? "Practice" : "History"}
            </button>
          ))}
        </div>
      </nav>

      {error ? (
        <p className="notice error">Could not load passages: {error}</p>
      ) : view === "history" ? (
        <HistoryView />
      ) : passage ? (
        // The key remounts the view, so each passage starts from a clean state.
        <TypingView
          key={passage.id}
          passageId={passage.id}
          text={passage.text}
          source={passage.chapterTitle ?? ""}
          onNext={next}
        />
      ) : (
        <p className="notice">Loading...</p>
      )}
    </main>
  );
}

export default App;
