import { useEffect, useState } from "react";
import { listSessions, whenSavesSettled, type SessionRow } from "../api";

const HISTORY_LIMIT = 100;

const dateFormat = new Intl.DateTimeFormat("en-GB", {
  year: "numeric",
  month: "short",
  day: "2-digit",
  hour: "2-digit",
  minute: "2-digit",
});

function formatDuration(ms: number): string {
  const total = Math.round(ms / 1000);
  return `${Math.floor(total / 60)}:${String(total % 60).padStart(2, "0")}`;
}

export function HistoryView() {
  const [rows, setRows] = useState<SessionRow[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    // A session saved while leaving the Practice view may still be in flight.
    whenSavesSettled()
      .then(() => listSessions(HISTORY_LIMIT))
      .then((r) => !cancelled && setRows(r))
      .catch((e) => !cancelled && setError(String(e)));
    return () => {
      cancelled = true;
    };
  }, []);

  if (error) return <p className="notice error">Could not load history: {error}</p>;
  if (rows === null) return <p className="notice">Loading...</p>;
  if (rows.length === 0) {
    return <p className="notice">No sessions yet. Finish a sentence in Practice to see it here.</p>;
  }

  return (
    <section className="history">
      <table>
        <thead>
          <tr>
            <th>When</th>
            <th>Text</th>
            <th className="num">Chars</th>
            <th className="num">WPM</th>
            <th className="num">Accuracy</th>
            <th className="num">Errors</th>
            <th className="num">Time</th>
          </tr>
        </thead>
        <tbody>
          {rows.map((r) => (
            <tr key={r.id}>
              <td>{dateFormat.format(new Date(r.startedAtMs))}</td>
              <td className="text-cell">
                {r.chapterTitle ? `${r.bookTitle} · ${r.chapterTitle}` : r.bookTitle}
                {r.completed ? <span className="badge" title="Passage finished">done</span> : null}
              </td>
              <td className="num">{r.endPos - r.startPos}</td>
              <td className="num strong">{r.wpm.toFixed(1)}</td>
              <td className="num">{(r.accuracy * 100).toFixed(1)}%</td>
              <td className="num">{r.errors}</td>
              <td className="num">{formatDuration(r.durationMs)}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </section>
  );
}
