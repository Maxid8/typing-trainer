import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { charStatus, createEngine, isFinished, keyFromEvent, pressKey } from "../engine/typingEngine";
import { elapsedMs, summarize, wpm, accuracy } from "../engine/metrics";

interface Props {
  text: string;
  source: string;
  onNext: () => void;
}

const TICK_MS = 200;

function formatTime(ms: number): string {
  const total = Math.floor(ms / 1000);
  return `${Math.floor(total / 60)}:${String(total % 60).padStart(2, "0")}`;
}

function pct(x: number): string {
  return `${Math.round(x * 100)}%`;
}

export function TypingView({ text, source, onNext }: Props) {
  const [state, setState] = useState(() => createEngine(text));
  const [now, setNow] = useState(() => performance.now());
  const [offset, setOffset] = useState(0);
  const caretRef = useRef<HTMLSpanElement>(null);

  const finished = isFinished(state);
  const started = state.startedAt !== null;

  const restart = useCallback(() => {
    setState(createEngine(text));
    setOffset(0);
  }, [text]);

  // Keyboard input. Event timestamps share the performance.now() time base.
  useEffect(() => {
    function onKeyDown(e: KeyboardEvent) {
      if (e.key === "Escape") {
        e.preventDefault();
        restart();
        return;
      }
      if (e.key === "Tab") {
        e.preventDefault();
        return;
      }
      if (finished) {
        if (e.key === "Enter") {
          e.preventDefault();
          onNext();
        }
        return;
      }
      const ch = keyFromEvent(e);
      if (ch === null) return;
      e.preventDefault();
      const t = e.timeStamp;
      setState((s) => pressKey(s, ch, t));
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [finished, onNext, restart]);

  // Live clock while typing.
  useEffect(() => {
    if (!started || finished) return;
    const id = window.setInterval(() => setNow(performance.now()), TICK_MS);
    return () => window.clearInterval(id);
  }, [started, finished]);

  // Keep the caret on the second visible line.
  useLayoutEffect(() => {
    const caret = caretRef.current;
    const box = caret?.offsetParent as HTMLElement | null;
    if (!caret || !box) return;
    const lineHeight = parseFloat(getComputedStyle(box).lineHeight);
    const line = Math.floor(caret.offsetTop / lineHeight);
    setOffset(Math.max(0, (line - 1) * lineHeight));
  }, [state.pos]);

  const ms = elapsedMs(state, now);
  const liveWpm = wpm(state.pos, ms);
  const liveAcc = accuracy(state.keystrokes);
  const summary = finished ? summarize(state, now) : null;

  return (
    <section className="typing">
      <header className="typing-bar">
        <span className="source">{source}</span>
        <span className="stats">
          <Stat label="wpm" value={started ? Math.round(liveWpm).toString() : "-"} />
          <Stat label="acc" value={started ? pct(liveAcc) : "-"} />
          <Stat label="time" value={formatTime(ms)} />
          <Stat label="done" value={pct(state.pos / text.length)} />
        </span>
      </header>

      <div className="typing-viewport" aria-label="Text to type">
        <div className="typing-text" style={{ transform: `translateY(${-offset}px)` }}>
          {[...text].map((c, i) => {
            const status = charStatus(state, i);
            const isCurrent = status === "current";
            const errs = state.errorsAtPos[i];
            const classes = ["ch", status];
            if (c === " ") classes.push("space");
            if (isCurrent && state.lastWrong !== null) classes.push("wrong");
            if (status === "corrected" && c === " ") classes.push("space-error");
            return (
              <span
                // A new key on each error restarts the shake animation.
                key={isCurrent ? `${i}-${errs}` : i}
                ref={isCurrent ? caretRef : undefined}
                className={classes.join(" ")}
                data-typed={isCurrent && state.lastWrong !== null ? state.lastWrong : undefined}
              >
                {c}
              </span>
            );
          })}
        </div>
      </div>

      {summary ? (
        <div className="summary">
          <Stat big label="wpm" value={summary.wpm.toFixed(1)} />
          <Stat big label="accuracy" value={pct(summary.accuracy)} />
          <Stat
            big
            label="consistency (sd)"
            value={summary.consistency === null ? "n/a" : `±${summary.consistency.toFixed(1)}`}
          />
          <Stat big label="errors" value={summary.errors.toString()} />
          <Stat big label="time" value={formatTime(summary.elapsedMs)} />
        </div>
      ) : null}

      <footer className="typing-help">
        {finished ? (
          <>
            <kbd>Enter</kbd> next passage <span className="sep" /> <kbd>Esc</kbd> retry
          </>
        ) : started ? (
          <>
            <kbd>Esc</kbd> restart
          </>
        ) : (
          <>Start typing to begin. A wrong key is marked, and the cursor waits for the right one.</>
        )}
      </footer>
    </section>
  );
}

function Stat({ label, value, big = false }: { label: string; value: string; big?: boolean }) {
  return (
    <span className={big ? "stat big" : "stat"}>
      <span className="stat-value">{value}</span>
      <span className="stat-label">{label}</span>
    </span>
  );
}
