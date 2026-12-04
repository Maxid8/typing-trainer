import { describe, expect, it } from "vitest";
import { accuracy, consistency, elapsedMs, summarize, wpm } from "./metrics";
import { createEngine, pressKey, type Keystroke } from "./typingEngine";

function ks(tMs: number, correct = true): Keystroke {
  return { seq: 0, tMs, pos: 0, expected: "a", typed: correct ? "a" : "x", correct };
}

describe("wpm", () => {
  it("uses five characters per word", () => {
    expect(wpm(50, 60_000)).toBe(10);
    expect(wpm(250, 30_000)).toBe(100);
  });

  it("returns 0 when no time has passed", () => {
    expect(wpm(10, 0)).toBe(0);
  });
});

describe("accuracy", () => {
  it("is correct keystrokes over all keystrokes", () => {
    expect(accuracy([ks(0), ks(1), ks(2), ks(3, false)])).toBe(0.75);
  });

  it("is 1 before any keystroke", () => {
    expect(accuracy([])).toBe(1);
  });
});

describe("consistency", () => {
  it("is 0 for a perfectly even pace", () => {
    // 10 correct keys in each of two 5 s windows.
    const keys = Array.from({ length: 20 }, (_, i) => ks(i * 500));
    expect(consistency(keys, 10_000)).toBe(0);
  });

  it("is the standard deviation of window WPM", () => {
    // Window 1: 10 keys (24 WPM). Window 2: 30 keys (72 WPM). SD = 24.
    const w1 = Array.from({ length: 10 }, (_, i) => ks(i * 400));
    const w2 = Array.from({ length: 30 }, (_, i) => ks(5000 + i * 150));
    expect(consistency([...w1, ...w2], 10_000)).toBeCloseTo(24, 9);
  });

  it("ignores wrong keys and the partial last window", () => {
    const keys = [
      ...Array.from({ length: 10 }, (_, i) => ks(i * 400)),
      ...Array.from({ length: 10 }, (_, i) => ks(5000 + i * 400)),
      ks(2000, false),
      ks(10_500), // partial third window
    ];
    expect(consistency(keys, 10_900)).toBe(0);
  });

  it("returns null with fewer than two full windows", () => {
    expect(consistency([ks(0)], 9_999)).toBeNull();
  });
});

describe("elapsedMs and summarize", () => {
  it("measures from the first key to the finish", () => {
    let s = createEngine("abcde");
    s = pressKey(s, "a", 10_000);
    s = pressKey(s, "x", 11_000);
    for (const [k, t] of [["b", 12_000], ["c", 13_000], ["d", 14_000], ["e", 16_000]] as const) {
      s = pressKey(s, k, t);
    }
    expect(elapsedMs(s, 99_999)).toBe(6000);

    const sum = summarize(s, 99_999);
    expect(sum.wpm).toBe(10); // 5 chars = 1 word in 0.1 min
    expect(sum.accuracy).toBeCloseTo(5 / 6, 12);
    expect(sum.errors).toBe(1);
    expect(sum.keystrokes).toBe(6);
    expect(sum.consistency).toBeNull();
  });

  it("is 0 before the first key", () => {
    expect(elapsedMs(createEngine("a"), 5000)).toBe(0);
  });
});
