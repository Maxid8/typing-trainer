import { describe, expect, it } from "vitest";
import { buildSessionPayload, closeSession } from "./session";
import {
  createEngine,
  isSentenceEnd,
  lastSentenceEnd,
  pressKey,
  rewindTo,
  saveEnd,
  type EngineState,
} from "./typingEngine";

// Sentence ends at 9, 19 and 24 (the text end).
const T = "Hi there. Go 'now!' Done";

/** Types `keys` one by one, `stepMs` apart, starting at `t0`. */
function type(state: EngineState, keys: string, t0 = 1000, stepMs = 100): EngineState {
  return [...keys].reduce((s, k, i) => pressKey(s, k, t0 + i * stepMs), state);
}

describe("isSentenceEnd and lastSentenceEnd", () => {
  it("finds ends after . ! ? with closing quotes, and at the text end", () => {
    const ends = [...Array(T.length + 1).keys()].filter((b) => isSentenceEnd(T, b));
    expect(ends).toEqual([9, 19, 24]);
  });

  it("does not treat a comma before a quote as an end", () => {
    expect(isSentenceEnd("book,' thought", 6)).toBe(false);
  });

  it("needs a following space (no end inside 3.14)", () => {
    expect(isSentenceEnd("3.14 x", 2)).toBe(false);
  });

  it("returns the last end inside (from, to]", () => {
    expect(lastSentenceEnd(T, 0, 18)).toBe(9);
    expect(lastSentenceEnd(T, 0, 19)).toBe(19);
    expect(lastSentenceEnd(T, 9, 18)).toBeNull();
    expect(lastSentenceEnd(T, 0, 8)).toBeNull();
  });
});

describe("rewindTo", () => {
  it("starts a new session and keeps earlier error marks", () => {
    let s = type(createEngine(T), "Hi");
    s = pressKey(s, "x", 2000);
    s = type(s, " there. Go", 2100);
    s = pressKey(s, "q", 4000); // wrong at position 12
    const r = rewindTo(s, 9);
    expect(r.pos).toBe(9);
    expect(r.startPos).toBe(9);
    expect(r.keystrokes).toEqual([]);
    expect(r.startedAt).toBeNull();
    expect(r.lastWrong).toBeNull();
    expect(r.errorsAtPos[2]).toBe(1);
    expect(r.errorsAtPos[12]).toBe(0);
  });
});

describe("saveEnd", () => {
  it("is null without keystrokes or without a finished sentence", () => {
    expect(saveEnd(createEngine(T))).toBeNull();
    expect(saveEnd(type(createEngine(T), "Hi the"))).toBeNull();
  });

  it("is the last sentence end, or the text end when finished", () => {
    expect(saveEnd(type(createEngine(T), "Hi there. Go 'n"))).toBe(9);
    expect(saveEnd(type(createEngine(T), T))).toBe(T.length);
  });
});

describe("buildSessionPayload", () => {
  it("cuts keystrokes at the sentence end and measures that range only", () => {
    // "Hi there." is 9 keys, 100 ms apart: last kept key at 800 ms.
    let s = type(createEngine(T), "Hi there.", 1000);
    s = pressKey(s, "z", 1900); // wrong key on the space at pos 9: dropped
    s = type(s, " Go", 2000);

    const p = buildSessionPayload(s)!;
    expect(p.startPos).toBe(0);
    expect(p.endPos).toBe(9);
    expect(p.completed).toBe(false);
    expect(p.keystrokes).toHaveLength(9);
    expect(p.keystrokes.every((k) => k.pos < 9)).toBe(true);
    expect(p.durationMs).toBe(800);
    expect(p.wpm).toBeCloseTo(9 / 5 / (800 / 60000), 9);
    expect(p.accuracy).toBe(1);
  });

  it("rounds keystroke times to whole milliseconds", () => {
    let s = pressKey(createEngine("Ok."), "O", 10.2);
    s = pressKey(s, "k", 110.7);
    s = pressKey(s, ".", 210.4);
    expect(buildSessionPayload(s)!.keystrokes.map((k) => k.tMs)).toEqual([0, 101, 200]);
  });

  it("marks a finished passage as completed", () => {
    const p = buildSessionPayload(type(createEngine(T), T))!;
    expect(p.completed).toBe(true);
    expect(p.endPos).toBe(T.length);
  });

  it("counts characters from startPos after a rewind", () => {
    let s = rewindTo(type(createEngine(T), "Hi there."), 9);
    s = type(s, " Go 'now!'", 5000, 100); // 10 keys, last at 900 ms
    const p = buildSessionPayload(s)!;
    expect(p.startPos).toBe(9);
    expect(p.endPos).toBe(19);
    expect(p.keystrokes[0].seq).toBe(0);
    expect(p.keystrokes[0].pos).toBe(9);
    expect(p.wpm).toBeCloseTo(10 / 5 / (900 / 60000), 9);
  });
});

describe("closeSession", () => {
  it("returns the payload and rewinds to the saved end", () => {
    const s = type(createEngine(T), "Hi there. Go 'n");
    const { payload, next } = closeSession(s);
    expect(payload!.endPos).toBe(9);
    expect(next.pos).toBe(9);
    expect(next.startPos).toBe(9);
  });

  it("rewinds to the session start when no sentence was finished", () => {
    const start = rewindTo(type(createEngine(T), "Hi there."), 9);
    const { payload, next } = closeSession(type(start, " Go 'n", 5000));
    expect(payload).toBeNull();
    expect(next.pos).toBe(9);
    expect(next.keystrokes).toEqual([]);
  });
});
