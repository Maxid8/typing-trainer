// Adaptive drill (design 8.4): targets, then typing, then the result.

import { useCallback, useEffect, useState } from "react";
import {
  createDrill,
  drillResult,
  whenSavesSettled,
  type DrillPlan,
  type DrillTarget,
  type DrillTargetResult,
} from "../api";
import { TypingView } from "./TypingView";

type Phase =
  | { kind: "loading" }
  | { kind: "error"; message: string }
  | { kind: "plan"; plan: Exclude<DrillPlan, { status: "ready" }> }
  | { kind: "intro"; plan: Extract<DrillPlan, { status: "ready" }> }
  | { kind: "typing"; plan: Extract<DrillPlan, { status: "ready" }> }
  | { kind: "result"; plan: Extract<DrillPlan, { status: "ready" }>; results: DrillTargetResult[] | null };

/** A space is shown as ␣, so " t" reads as a word start. */
export const showUnit = (u: string) => u.replace(/ /g, "␣");

const formatValue = (kind: DrillTarget["kind"], v: number) =>
  kind === "bigram" ? `${Math.round(v)} ms` : `${(v * 100).toFixed(1)}%`;

function Targets({ targets }: { targets: DrillTarget[] }) {
  const pairs = targets.filter((t) => t.kind === "bigram");
  const keys = targets.filter((t) => t.kind === "key");
  return (
    <div className="drill-targets">
      {pairs.length > 0 ? (
        <p>
          <span className="drill-label">Slow pairs</span>
          {pairs.map((t) => (
            <kbd key={t.unit} title={`${formatValue("bigram", t.value)} vs ${formatValue("bigram", t.overall)} on average`}>
              {showUnit(t.unit)}
            </kbd>
          ))}
        </p>
      ) : null}
      {keys.length > 0 ? (
        <p>
          <span className="drill-label">Error keys</span>
          {keys.map((t) => (
            <kbd key={t.unit} title={`${formatValue("key", t.value)} errors vs ${formatValue("key", t.overall)} on average`}>
              {t.unit}
            </kbd>
          ))}
        </p>
      ) : null}
    </div>
  );
}

function planMessage(plan: Exclude<DrillPlan, { status: "ready" }>): string {
  switch (plan.status) {
    case "notEnoughData":
      return `Not enough data for a drill yet: ${plan.cleanKeystrokes} of ${plan.needed} clean keystrokes in the last 30 days. Keep practising on your book.`;
    case "noWeakUnits":
      return "No letter pair or key is clearly weaker than your average right now. Nothing to drill.";
    case "noSentences":
      return "No unused sentence holds your weak spots. Sentences used in a drill come back after 7 days.";
  }
}

interface Props {
  bookId: number;
  onExit: () => void;
  /** A running practice block, passed on to the typing view. */
  block?: { remainingMs: number; onEnd: () => void };
}

export function DrillView({ bookId, onExit, block }: Props) {
  const [phase, setPhase] = useState<Phase>({ kind: "loading" });

  const plan = useCallback(() => {
    setPhase({ kind: "loading" });
    // The last book session must be saved first, so its keystrokes count.
    whenSavesSettled()
      .then(() => createDrill(bookId))
      .then((p) => setPhase(p.status === "ready" ? { kind: "intro", plan: p } : { kind: "plan", plan: p }))
      .catch((e) => setPhase({ kind: "error", message: String(e) }));
  }, [bookId]);

  useEffect(plan, [plan]);

  const showResult = useCallback(() => {
    if (phase.kind !== "typing") return;
    const p = phase.plan;
    setPhase({ kind: "result", plan: p, results: null });
    whenSavesSettled()
      .then(() => drillResult(p.passage.id))
      .then((results) => setPhase({ kind: "result", plan: p, results }))
      .catch((e) => setPhase({ kind: "error", message: String(e) }));
  }, [phase]);

  // Enter starts the drill from the intro and leaves it from the result.
  useEffect(() => {
    if (phase.kind !== "intro" && phase.kind !== "result") return;
    function onKeyDown(e: KeyboardEvent) {
      if (e.key !== "Enter") return;
      e.preventDefault();
      if (phase.kind === "intro") setPhase({ kind: "typing", plan: phase.plan });
      else onExit();
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [phase, onExit]);

  const noFocus = (e: { preventDefault(): void }) => e.preventDefault();

  if (phase.kind === "loading") return <p className="notice">Choosing sentences for your weak spots...</p>;
  if (phase.kind === "error") return <p className="notice error">Drill failed: {phase.message}</p>;
  if (phase.kind === "plan") {
    return (
      <section className="drill-card">
        <h2>Drill</h2>
        <p>{planMessage(phase.plan)}</p>
        <button className="primary" onMouseDown={noFocus} onClick={onExit}>
          Back to the book
        </button>
      </section>
    );
  }

  const { passage, targets, allBooks } = phase.plan;

  if (phase.kind === "intro") {
    return (
      <section className="drill-card">
        <h2>Drill</h2>
        <p className="drill-sub">
          {passage.charCount} characters of real sentences from {allBooks ? "all your books" : "this book"}, chosen
          for these weak spots (last 30 days):
        </p>
        <Targets targets={targets} />
        <p className="drill-sub">The drill does not move your bookmark.</p>
        <div className="drill-actions">
          <button className="primary" onMouseDown={noFocus} onClick={() => setPhase({ kind: "typing", plan: phase.plan })}>
            Start (Enter)
          </button>
          <button className="secondary" onMouseDown={noFocus} onClick={onExit}>
            Back to the book
          </button>
        </div>
      </section>
    );
  }

  if (phase.kind === "typing") {
    return (
      <TypingView
        passageId={passage.id}
        text={passage.text}
        startPos={0}
        title={`Drill · ${targets.map((t) => showUnit(t.unit)).join(" ")}`}
        position=""
        onNext={showResult}
        nextLabel="drill result"
        block={block}
      />
    );
  }

  return (
    <section className="drill-card">
      <h2>Drill result</h2>
      <p className="drill-sub">
        Your 30-day value next to this drill. One drill is a small sample: read it as a hint, the trend is in Stats.
      </p>
      {phase.results === null ? (
        <p className="notice">Loading...</p>
      ) : (
        <table className="mini drill-result">
          <thead>
            <tr>
              <th>Target</th>
              <th className="num">30 days</th>
              <th className="num">This drill</th>
              <th className="num">Count</th>
            </tr>
          </thead>
          <tbody>
            {phase.results.map((r) => (
              <tr key={r.kind + r.unit}>
                <td>
                  <kbd>{showUnit(r.unit)}</kbd> {r.kind === "bigram" ? "pair, mean interval" : "key, error rate"}
                </td>
                <td className="num">{formatValue(r.kind, r.before)}</td>
                <td className="num">{r.inDrill === null ? "–" : formatValue(r.kind, r.inDrill)}</td>
                <td className="num">{r.nInDrill}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      <div className="drill-actions">
        <button className="primary" onMouseDown={noFocus} onClick={onExit}>
          Back to the book (Enter)
        </button>
        <button className="secondary" onMouseDown={noFocus} onClick={plan}>
          New drill
        </button>
      </div>
    </section>
  );
}
