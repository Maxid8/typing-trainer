// Turns engine state into a saved session (decision D10). Pure, no IO.

import { accuracy, consistency, wpm } from "./metrics";
import { rewindTo, saveEnd, type EngineState, type Keystroke } from "./typingEngine";

export interface SessionPayload {
  startPos: number;
  endPos: number;
  completed: boolean;
  durationMs: number;
  wpm: number;
  accuracy: number;
  consistency: number | null;
  keystrokes: Keystroke[];
}

/**
 * Builds the payload for the range startPos..saveEnd(state).
 * Keystrokes after the save end are dropped. Times are rounded to whole ms.
 * Returns null when there is nothing to save.
 */
export function buildSessionPayload(state: EngineState): SessionPayload | null {
  const end = saveEnd(state);
  if (end === null || end <= state.startPos) return null;

  // Positions never decrease in blocking mode, so this is a prefix.
  const keystrokes = state.keystrokes
    .filter((k) => k.pos < end)
    .map((k) => ({ ...k, tMs: Math.round(k.tMs) }));
  if (keystrokes.length === 0) return null;

  const durationMs = keystrokes[keystrokes.length - 1].tMs;
  return {
    startPos: state.startPos,
    endPos: end,
    completed: end === state.text.length,
    durationMs,
    wpm: wpm(end - state.startPos, durationMs),
    accuracy: accuracy(keystrokes),
    consistency: consistency(keystrokes, durationMs),
    keystrokes,
  };
}

/**
 * Closes an unfinished session (Esc, idle, leaving the view).
 * Returns what to save, and the state rewound to the saved end,
 * or to the session start if nothing could be saved.
 */
export function closeSession(state: EngineState): { payload: SessionPayload | null; next: EngineState } {
  const payload = buildSessionPayload(state);
  return { payload, next: rewindTo(state, payload ? payload.endPos : state.startPos) };
}
