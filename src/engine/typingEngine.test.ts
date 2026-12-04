import { describe, expect, it } from "vitest";
import {
  charStatus,
  createEngine,
  isFinished,
  keyFromEvent,
  pressKey,
  type EngineState,
} from "./typingEngine";

/** Types each character of `keys` at the given absolute times. */
function typeAll(state: EngineState, keys: string, times: number[]): EngineState {
  return [...keys].reduce((s, k, i) => pressKey(s, k, times[i]), state);
}

describe("createEngine", () => {
  it("starts at position 0 with no errors and no clock", () => {
    const s = createEngine("abc");
    expect(s.pos).toBe(0);
    expect(s.errorsAtPos).toEqual([0, 0, 0]);
    expect(s.startedAt).toBeNull();
    expect(s.keystrokes).toEqual([]);
  });

  it("rejects empty text", () => {
    expect(() => createEngine("")).toThrow();
  });
});

describe("pressKey", () => {
  it("advances on a correct key and starts the clock at the first key", () => {
    const s = pressKey(createEngine("ab"), "a", 1000);
    expect(s.pos).toBe(1);
    expect(s.startedAt).toBe(1000);
    expect(s.keystrokes[0]).toEqual({
      seq: 0, tMs: 0, pos: 0, expected: "a", typed: "a", correct: true,
    });
  });

  it("blocks on a wrong key: position stays, error is counted", () => {
    const s = pressKey(createEngine("ab"), "x", 1000);
    expect(s.pos).toBe(0);
    expect(s.errorsAtPos[0]).toBe(1);
    expect(s.lastWrong).toBe("x");
    expect(s.keystrokes[0].correct).toBe(false);
  });

  it("counts repeated wrong keys at the same position", () => {
    let s = createEngine("ab");
    s = pressKey(s, "x", 1000);
    s = pressKey(s, "y", 1100);
    s = pressKey(s, "a", 1200);
    expect(s.errorsAtPos).toEqual([2, 0]);
    expect(s.pos).toBe(1);
    expect(s.lastWrong).toBeNull();
    expect(s.keystrokes.map((k) => k.tMs)).toEqual([0, 100, 200]);
  });

  it("does not change the previous state (immutability)", () => {
    const before = createEngine("ab");
    pressKey(before, "x", 1000);
    expect(before.errorsAtPos).toEqual([0, 0]);
    expect(before.keystrokes).toEqual([]);
  });

  it("is case sensitive", () => {
    const s = pressKey(createEngine("A"), "a", 0);
    expect(s.pos).toBe(0);
  });

  it("finishes on the last correct key and ignores keys after it", () => {
    let s = typeAll(createEngine("ab"), "ab", [1000, 1300]);
    expect(isFinished(s)).toBe(true);
    expect(s.finishedAt).toBe(1300);
    const after = pressKey(s, "c", 2000);
    expect(after).toBe(s);
  });

  it("rejects multi-character input", () => {
    expect(() => pressKey(createEngine("ab"), "ab", 0)).toThrow();
  });
});

describe("charStatus", () => {
  it("marks typed, corrected, current and pending characters", () => {
    let s = createEngine("abcd");
    s = pressKey(s, "a", 0);
    s = pressKey(s, "x", 10);
    s = pressKey(s, "b", 20);
    expect(charStatus(s, 0)).toBe("correct");
    expect(charStatus(s, 1)).toBe("corrected");
    expect(charStatus(s, 2)).toBe("current");
    expect(charStatus(s, 3)).toBe("pending");
  });
});

describe("keyFromEvent", () => {
  const base = { key: "a", ctrlKey: false, altKey: false, metaKey: false, repeat: false };

  it("returns printable characters, including space and Shift-ed ones", () => {
    expect(keyFromEvent(base)).toBe("a");
    expect(keyFromEvent({ ...base, key: " " })).toBe(" ");
    expect(keyFromEvent({ ...base, key: "A" })).toBe("A");
  });

  it("ignores named keys, dead keys and auto-repeat", () => {
    for (const key of ["Shift", "Dead", "Enter", "Backspace", "Tab", "Escape"]) {
      expect(keyFromEvent({ ...base, key })).toBeNull();
    }
    expect(keyFromEvent({ ...base, repeat: true })).toBeNull();
  });

  it("ignores Ctrl and Meta shortcuts but keeps AltGr (Ctrl+Alt)", () => {
    expect(keyFromEvent({ ...base, ctrlKey: true })).toBeNull();
    expect(keyFromEvent({ ...base, metaKey: true })).toBeNull();
    expect(keyFromEvent({ ...base, key: "@", ctrlKey: true, altKey: true })).toBe("@");
  });
});
