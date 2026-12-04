import type { EngineState, Keystroke } from "./typingEngine";

/** Standard definition: one word is five characters. */
export const CHARS_PER_WORD = 5;

/** Window length for the consistency metric. */
export const CONSISTENCY_WINDOW_MS = 5000;

/** Elapsed ms from the first keystroke to `nowMs`, or to the finish if finished. */
export function elapsedMs(state: EngineState, nowMs: number): number {
  if (state.startedAt === null) return 0;
  const end = state.finishedAt ?? nowMs;
  return Math.max(0, end - state.startedAt);
}

/** WPM from correct characters. Returns 0 when no time has passed. */
export function wpm(correctChars: number, ms: number): number {
  if (ms <= 0) return 0;
  return correctChars / CHARS_PER_WORD / (ms / 60000);
}

/** Correct keystrokes divided by all keystrokes. Returns 1 before any keystroke. */
export function accuracy(keystrokes: Keystroke[]): number {
  if (keystrokes.length === 0) return 1;
  const correct = keystrokes.filter((k) => k.correct).length;
  return correct / keystrokes.length;
}

/**
 * Standard deviation of WPM over full windows of `windowMs`.
 * A partial last window is dropped because it would distort the result.
 * Returns null when there are fewer than two full windows.
 */
export function consistency(
  keystrokes: Keystroke[],
  totalMs: number,
  windowMs = CONSISTENCY_WINDOW_MS,
): number | null {
  const fullWindows = Math.floor(totalMs / windowMs);
  if (fullWindows < 2) return null;

  const counts = new Array<number>(fullWindows).fill(0);
  for (const k of keystrokes) {
    if (!k.correct) continue;
    const w = Math.floor(k.tMs / windowMs);
    if (w < fullWindows) counts[w] += 1;
  }
  const rates = counts.map((c) => wpm(c, windowMs));
  const mean = rates.reduce((a, b) => a + b, 0) / rates.length;
  const variance = rates.reduce((a, r) => a + (r - mean) ** 2, 0) / rates.length;
  return Math.sqrt(variance);
}

export interface SessionSummary {
  wpm: number;
  accuracy: number;
  consistency: number | null;
  errors: number;
  keystrokes: number;
  elapsedMs: number;
}

export function summarize(state: EngineState, nowMs: number): SessionSummary {
  const ms = elapsedMs(state, nowMs);
  return {
    wpm: wpm(state.pos - state.startPos, ms),
    accuracy: accuracy(state.keystrokes),
    consistency: consistency(state.keystrokes, ms),
    errors: state.keystrokes.filter((k) => !k.correct).length,
    keystrokes: state.keystrokes.length,
    elapsedMs: ms,
  };
}
