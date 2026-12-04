// When a practice block ends (design 8.5, D22). Pure, so it is testable.

import { isFinished, isSentenceEnd, type EngineState } from "./typingEngine";
import { elapsedMs } from "./metrics";

/**
 * What a keystroke means for a running block whose time left before this
 * session is `remainingMs`:
 * - "none": keep typing.
 * - "finished": the passage ended after the time ran out; end the block.
 * - "sentence": a sentence ended after the time ran out; close the session
 *   there and end the block. A block never stops in the middle of a sentence.
 */
export function blockStop(
  text: string,
  remainingMs: number,
  prev: EngineState,
  next: EngineState,
  nowMs: number,
): "none" | "finished" | "sentence" {
  if (next.pos <= prev.pos) return "none"; // a wrong key ends nothing
  if (remainingMs - elapsedMs(next, nowMs) > 0) return "none";
  if (isFinished(next)) return "finished";
  return isSentenceEnd(text, next.pos) ? "sentence" : "none";
}
