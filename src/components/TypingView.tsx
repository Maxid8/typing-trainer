import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  charStatus,
  createEngine,
  isFinished,
  keyFromEvent,
  pressKey,
  rewindTo,
  type EngineState,
} from "../engine/typingEngine";
import { elapsedMs, summarize, wpm, accuracy } from "../engine/metrics";
import { blockStop } from "../engine/blockStop";
import { buildSessionPayload, closeSession, type SessionPayload } from "../engine/session";
import { saveSession } from "../api";
import { registerFlush } from "../sessionFlush";

interface Props {
  passageId: number;
  text: string;
  /** Resume position inside the passage (bookmark). */
  startPos: number;
  title: string;
  /** For example "12 / 1344". */
  position: string;
  onNext: () => void;
  /** Called after a successful save. */
  onSaved?: (passageId: number, payload: SessionPayload) => void;
  /** What Enter does after the end, for the help line. */
  nextLabel?: string;
  /**
   * A running practice block (design 8.5): its time left before this session.
   * When it runs out, the session ends at the next sentence end and `onEnd` is called.
   */
  block?: { remainingMs: number; onEnd: () => void };
}

const TICK_MS = 200;
/** F3c: 7 visible lines; the line being typed stays on the third one (index 2). Keep in sync with App.css. */
const CARET_ROW = 2;
/** Decision D10: a session closes after this long without a keystroke. */
const IDLE_MS = 10_000;

type SaveStatus = { kind: "none" } | { kind: "ok"; text: string } | { kind: "error"; text: string };

function formatTime(ms: number): string {
  const total = Math.floor(ms / 1000);
  return `${Math.floor(total / 60)}:${String(total % 60).padStart(2, "0")}`;
}

function pct(x: number): string {
  return `${Math.round(x * 100)}%`;
}

function initialState(text: string, startPos: number): EngineState {
  const fresh = createEngine(text);
  return startPos > 0 && startPos < text.length ? rewindTo(fresh, startPos) : fresh;
}

export function TypingView({ passageId, text, startPos, title, position, onNext, onSaved, nextLabel = "next passage", block }: Props) {
  // A ref, so the key handler sees the current block without re-subscribing.
  const blockRef = useRef(block);
  blockRef.current = block;
  // The ref is the source of truth, so fast key events never see a stale state.
  // React state mirrors it for rendering.
  const engineRef = useRef<EngineState>(initialState(text, startPos));
  const [state, setState] = useState(engineRef.current);
  const [now, setNow] = useState(() => performance.now());
  // Before the first measurement, assume a 26px font with line-height 1.7.
  const [offset, setOffset] = useState(-CARET_ROW * 26 * 1.7);
  const [paused, setPaused] = useState(false);
  const [saveStatus, setSaveStatus] = useState<SaveStatus>({ kind: "none" });
  const caretRef = useRef<HTMLSpanElement>(null);

  const finished = isFinished(state);
  const started = state.startedAt !== null;

  const update = useCallback((next: EngineState) => {
    engineRef.current = next;
    setState(next);
  }, []);

  const persist = useCallback(
    (payload: SessionPayload | null) => {
      if (!payload) return;
      const chars = payload.endPos - payload.startPos;
      saveSession(passageId, payload)
        .then(() => {
          setSaveStatus({ kind: "ok", text: `Saved ${chars} chars at ${Math.round(payload.wpm)} wpm` });
          onSaved?.(passageId, payload);
        })
        .catch((e) => setSaveStatus({ kind: "error", text: `Save failed: ${String(e)}` }));
    },
    [passageId, onSaved],
  );

  /** Esc, idle: save up to the last full sentence and rewind there. */
  const close = useCallback(() => {
    const { payload, next } = closeSession(engineRef.current);
    persist(payload);
    update(next);
  }, [persist, update]);

  // Keyboard input. Event timestamps share the performance.now() time base.
  useEffect(() => {
    function onKeyDown(e: KeyboardEvent) {
      const current = engineRef.current;
      if (e.key === "Escape") {
        e.preventDefault();
        setPaused(false);
        // Nothing typed in this session, or passage done: start over from the beginning.
        if (isFinished(current) || current.keystrokes.length === 0) update(createEngine(text));
        else close();
        return;
      }
      if (e.key === "Tab") {
        e.preventDefault();
        return;
      }
      if (isFinished(current)) {
        if (e.key === "Enter") {
          e.preventDefault();
          onNext();
        }
        return;
      }
      const ch = keyFromEvent(e);
      if (ch === null) return;
      e.preventDefault();
      setPaused(false);
      const next = pressKey(current, ch, e.timeStamp);
      update(next);
      if (isFinished(next)) persist(buildSessionPayload(next));
      // Block time is up: stop at this sentence end (or the passage end), never mid-sentence.
      const b = blockRef.current;
      const stop = b ? blockStop(text, b.remainingMs, current, next, e.timeStamp) : "none";
      if (stop === "sentence") close();
      if (stop !== "none") b?.onEnd();
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [close, onNext, persist, text, update]);

  // Idle detection: restarts on every keystroke.
  useEffect(() => {
    if (!started || finished) return;
    const id = window.setTimeout(() => {
      close();
      setPaused(true);
    }, IDLE_MS);
    return () => window.clearTimeout(id);
  }, [state.keystrokes.length, started, finished, close]);

  // The window close handler in App can close this session (D10).
  useEffect(
    () =>
      registerFlush(() => {
        const s = engineRef.current;
        if (!isFinished(s) && s.keystrokes.length > 0) close();
      }),
    [close],
  );

  // Leaving the view (or the app switching passage) closes the session.
  useEffect(() => {
    return () => {
      const s = engineRef.current;
      if (isFinished(s) || s.keystrokes.length === 0) return;
      const payload = closeSession(s).payload;
      if (payload) saveSession(passageId, payload).catch(() => undefined);
    };
  }, [passageId]);

  // Live clock while typing.
  useEffect(() => {
    if (!started || finished) return;
    const id = window.setInterval(() => setNow(performance.now()), TICK_MS);
    return () => window.clearInterval(id);
  }, [started, finished]);

  // Keep the line being typed on a fixed row (running text). The offset is
  // negative at the start, which leaves the rows above empty.
  useLayoutEffect(() => {
    const caret = caretRef.current;
    const box = caret?.offsetParent as HTMLElement | null;
    if (!caret || !box) return;
    const lineHeight = parseFloat(getComputedStyle(box).lineHeight);
    const line = Math.floor(caret.offsetTop / lineHeight);
    setOffset((line - CARET_ROW) * lineHeight);
  }, [state.pos]);

  const ms = elapsedMs(state, now);
  const liveWpm = wpm(state.pos - state.startPos, ms);
  const liveAcc = accuracy(state.keystrokes);
  const summary = finished ? summarize(state, now) : null;

  return (
    <section className="typing">
      <header className="typing-bar">
        <span className="source">
          {title} <span className="position">{position}</span>
        </span>
        <span className="stats">
          <Stat label="wpm" value={started ? Math.round(liveWpm).toString() : "-"} />
          <Stat label="acc" value={started ? pct(liveAcc) : "-"} />
          <Stat label="time" value={formatTime(ms)} />
          <Stat label="done" value={pct(state.pos / text.length)} />
          {block ? <Stat label="block" value={formatTime(Math.max(0, block.remainingMs - ms))} /> : null}
        </span>
      </header>

      <div className="typing-viewport" aria-label="Text to type">
        <div className="typing-band" aria-hidden="true" />
        <div className={paused ? "typing-text paused" : "typing-text"} style={{ transform: `translateY(${-offset}px)` }}>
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
        <span>
          {block && !finished && block.remainingMs - ms <= 0 ? (
            <>Block time is up: the block ends at the end of this sentence.</>
          ) : finished ? (
            <>
              <kbd>Enter</kbd> {nextLabel} <span className="sep" /> <kbd>Esc</kbd> retry
            </>
          ) : started ? (
            <>
              <kbd>Esc</kbd> save to last full sentence
            </>
          ) : paused ? (
            <>Paused. Saved up to the last full sentence. Type to continue.</>
          ) : state.startPos > 0 ? (
            <>
              Type to continue. <kbd>Esc</kbd> start the passage over
            </>
          ) : (
            <>Start typing to begin. A wrong key is marked, and the cursor waits for the right one.</>
          )}
        </span>
        {saveStatus.kind !== "none" ? (
          <span className={`save-status ${saveStatus.kind}`}>{saveStatus.text}</span>
        ) : null}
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
