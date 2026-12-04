import { describe, expect, it } from "vitest";
import { aggregateKeys } from "./KeyboardHeatmap";

describe("aggregateKeys", () => {
  it("folds shifted characters onto their key and weights the mean by clean presses", () => {
    const rows = aggregateKeys([
      { key: "a", n: 30, errors: 3, cleanN: 20, meanMs: 100 },
      { key: "A", n: 10, errors: 1, cleanN: 5, meanMs: 200 },
      { key: "!", n: 4, errors: 2, cleanN: 0, meanMs: null },
    ]);
    const a = rows.find((r) => r.key === "a")!;
    expect(a.n).toBe(40);
    expect(a.errorRate).toBeCloseTo(0.1);
    // (20 * 100 + 5 * 200) / 25 = 120, not the plain mean 150.
    expect(a.meanMs).toBeCloseTo(120);
    const one = rows.find((r) => r.key === "1")!;
    expect(one).toEqual({ key: "1", n: 4, errorRate: 0.5, meanMs: null });
    expect(rows.find((r) => r.key === "A")).toBeUndefined();
  });

  it("ignores characters that are not on the layout", () => {
    expect(aggregateKeys([{ key: "é", n: 5, errors: 0, cleanN: 5, meanMs: 90 }])).toEqual([]);
  });
});
