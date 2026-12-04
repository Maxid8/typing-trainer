// Pure typing engine. No DOM, no IO. Every function returns a new state.
// Blocking mode (decision D5): a wrong key is recorded and the cursor waits
// for the correct key.

export interface Keystroke {
  seq: number;
  /** Milliseconds since the first keystroke of the session. */
  tMs: number;
  pos: number;
  expected: string;
  typed: string;
  correct: boolean;
}

export interface EngineState {
  text: string;
  /** Where the current session started. Earlier text was typed in a previous session. */
  startPos: number;
  pos: number;
  /** Number of wrong keystrokes at each text position. */
  errorsAtPos: number[];
  keystrokes: Keystroke[];
  /** Absolute clock value (ms) of the first keystroke, or null before it. */
  startedAt: number | null;
  /** Absolute clock value (ms) of the keystroke that completed the text. */
  finishedAt: number | null;
  /** The wrong character typed at the current position, if the last key was wrong. */
  lastWrong: string | null;
}

export type CharStatus = "pending" | "current" | "correct" | "corrected";

export function createEngine(text: string): EngineState {
  if (text.length === 0) {
    throw new Error("Text must not be empty");
  }
  return {
    text,
    startPos: 0,
    pos: 0,
    errorsAtPos: new Array<number>(text.length).fill(0),
    keystrokes: [],
    startedAt: null,
    finishedAt: null,
    lastWrong: null,
  };
}

export function isFinished(state: EngineState): boolean {
  return state.pos >= state.text.length;
}

/**
 * Applies one typed character at absolute clock time `nowMs`.
 * `typed` must be a single character. Use `keyFromEvent` to map key events.
 */
export function pressKey(state: EngineState, typed: string, nowMs: number): EngineState {
  if (isFinished(state)) {
    return state;
  }
  if ([...typed].length !== 1) {
    throw new Error(`Expected a single character, got "${typed}"`);
  }

  const startedAt = state.startedAt ?? nowMs;
  const expected = state.text[state.pos];
  const correct = typed === expected;
  const keystroke: Keystroke = {
    seq: state.keystrokes.length,
    tMs: nowMs - startedAt,
    pos: state.pos,
    expected,
    typed,
    correct,
  };
  const keystrokes = [...state.keystrokes, keystroke];

  if (!correct) {
    const errorsAtPos = state.errorsAtPos.slice();
    errorsAtPos[state.pos] += 1;
    return { ...state, startedAt, keystrokes, errorsAtPos, lastWrong: typed };
  }

  const pos = state.pos + 1;
  const finishedAt = pos >= state.text.length ? nowMs : null;
  return { ...state, startedAt, keystrokes, pos, finishedAt, lastWrong: null };
}

export function charStatus(state: EngineState, index: number): CharStatus {
  if (index < state.pos) {
    return state.errorsAtPos[index] > 0 ? "corrected" : "correct";
  }
  return index === state.pos ? "current" : "pending";
}

export interface KeyEventLike {
  key: string;
  ctrlKey: boolean;
  altKey: boolean;
  metaKey: boolean;
  repeat: boolean;
}

/**
 * Maps a keyboard event to a typed character, or null if the event is not typing.
 * Ignored: modifier-only keys, dead keys, auto-repeat, Ctrl or Meta shortcuts.
 * Ctrl+Alt together is AltGr on European layouts, so it is kept.
 */
export function keyFromEvent(e: KeyEventLike): string | null {
  if (e.repeat) return null;
  if (e.metaKey) return null;
  if (e.ctrlKey && !e.altKey) return null;
  if ([...e.key].length !== 1) return null; // "Shift", "Dead", "Enter", "Backspace", ...
  return e.key;
}

// ---------------------------------------------------------------------------
// Sessions and sentence boundaries (decision D10)

/**
 * True if `b` is a sentence end: the position right after ".", "!" or "?"
 * (and any closing quotes or brackets), followed by a space or the text end.
 */
export function isSentenceEnd(text: string, b: number): boolean {
  if (b <= 0 || b > text.length) return false;
  if (b === text.length) return true;
  if (text[b] !== " ") return false;
  let i = b - 1;
  while (i >= 0 && (text[i] === "'" || text[i] === '"' || text[i] === ")")) i--;
  return i >= 0 && (text[i] === "." || text[i] === "!" || text[i] === "?");
}

/** The last sentence end in (from, to], or null if there is none. */
export function lastSentenceEnd(text: string, from: number, to: number): number | null {
  for (let b = to; b > from; b--) {
    if (isSentenceEnd(text, b)) return b;
  }
  return null;
}

/** A new session at `pos`. Error marks before `pos` stay, for display. */
export function rewindTo(state: EngineState, pos: number): EngineState {
  return {
    ...state,
    startPos: pos,
    pos,
    errorsAtPos: state.errorsAtPos.map((e, i) => (i < pos ? e : 0)),
    keystrokes: [],
    startedAt: null,
    finishedAt: null,
    lastWrong: null,
  };
}

/** The end position to save: the text end if finished, else the last sentence end. */
export function saveEnd(state: EngineState): number | null {
  if (state.keystrokes.length === 0) return null;
  if (isFinished(state)) return state.text.length;
  return lastSentenceEnd(state.text, state.startPos, state.pos);
}
