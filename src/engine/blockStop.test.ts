import { describe, expect, it } from "vitest";
import { createEngine, pressKey, type EngineState } from "./typingEngine";
import { blockStop } from "./blockStop";

const TEXT = "Hi. Go now.";

/** Types `keys` one per 100 ms from t = 1000; returns every state. */
function typeAll(keys: string): EngineState[] {
  const states = [createEngine(TEXT)];
  [...keys].forEach((k, i) => states.push(pressKey(states[states.length - 1], k, 1000 + i * 100)));
  return states;
}

/** blockStop for the i-th keystroke, at its own time. */
function at(states: EngineState[], i: number, remainingMs: number) {
  return blockStop(TEXT, remainingMs, states[i], states[i + 1], 1000 + i * 100);
}

describe("blockStop", () => {
  const s = typeAll("Hi. Go now.");

  it("keeps going while time is left, even at a sentence end", () => {
    // "Hi." ends at keystroke 2, 200 ms after the first key.
    expect(at(s, 2, 201)).toBe("none");
  });

  it("stops at the first sentence end once the time is up", () => {
    expect(at(s, 1, 0)).toBe("none"); // mid-sentence
    expect(at(s, 2, 200)).toBe("sentence"); // exactly used up
    expect(at(s, 3, 0)).toBe("none"); // the space after the sentence is not an end
  });

  it("ends with the passage", () => {
    expect(at(s, 10, 0)).toBe("finished");
  });

  it("a wrong key never ends a block, even right after a sentence end", () => {
    const w = typeAll("Hi.");
    const wrong = pressKey(w[3], "x", 1300); // the cursor stays at 3, a sentence end
    expect(wrong.pos).toBe(3);
    expect(blockStop(TEXT, 0, w[3], wrong, 1300)).toBe("none");
  });
});
