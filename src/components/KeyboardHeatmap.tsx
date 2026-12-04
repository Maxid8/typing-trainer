// SVG keyboard heatmap (design 7.5). US QWERTY, same geometry as db/keyboard.rs.

import { useMemo, useState } from "react";
import type { StatsReport } from "../api";

/** (x of the first key's left edge, unshifted keys, shifted keys), in key widths. */
const ROWS: [number, string, string][] = [
  [0, "`1234567890-=", "~!@#$%^&*()_+"],
  [1.5, "qwertyuiop[]\\", "QWERTYUIOP{}|"],
  [1.75, "asdfghjkl;'", "ASDFGHJKL:\""],
  [2.25, "zxcvbnm,./", "ZXCVBNM<>?"],
];
const SPACE = { x: 4.25, w: 5 };

/** Sequential blue, low to high on the dark surface (dataviz palette, validated). */
const RAMP = ["#1757ac", "#2370cd", "#338ced", "#6aabf1", "#9dc8f7", "#cce3fd"];
/** From this step on, a fill is light enough for dark key labels. */
const DARK_LABEL_FROM = 3;

const U = 42; // one key width in px
const GAP = 4;

const BASE: Map<string, string> = (() => {
  const m = new Map<string, string>([[" ", " "]]);
  for (const [, plain, shifted] of ROWS) {
    [...plain].forEach((b, i) => {
      m.set(b, b);
      m.set(shifted[i], b);
    });
  }
  return m;
})();

export type HeatMetric = "errors" | "speed";

interface KeyAgg {
  n: number;
  errors: number;
  cleanN: number;
  msSum: number;
}

export interface KeyRow {
  key: string;
  n: number;
  errorRate: number;
  meanMs: number | null;
}

/** Folds characters onto physical keys: 'A' and 'a' are the same key. */
export function aggregateKeys(keys: StatsReport["keys"]): KeyRow[] {
  const agg = new Map<string, KeyAgg>();
  for (const k of keys) {
    const base = BASE.get(k.key);
    if (!base) continue;
    const a = agg.get(base) ?? { n: 0, errors: 0, cleanN: 0, msSum: 0 };
    a.n += k.n;
    a.errors += k.errors;
    if (k.meanMs !== null) {
      a.cleanN += k.cleanN;
      a.msSum += k.meanMs * k.cleanN;
    }
    agg.set(base, a);
  }
  return [...agg.entries()].map(([key, a]) => ({
    key,
    n: a.n,
    errorRate: a.errors / a.n,
    meanMs: a.cleanN > 0 ? a.msSum / a.cleanN : null,
  }));
}

function valueOf(r: KeyRow, metric: HeatMetric): number | null {
  return metric === "errors" ? r.errorRate : r.meanMs;
}

function describe(r: KeyRow | undefined, key: string, minN: number): string {
  const name = key === " " ? "Space" : key;
  if (!r) return `${name}: no data`;
  const err = `${(r.errorRate * 100).toFixed(1)}% errors`;
  const ms = r.meanMs !== null ? `, ${Math.round(r.meanMs)} ms mean interval` : "";
  const low = r.n < minN ? ` (fewer than ${minN} presses, not coloured)` : "";
  return `${name}: ${r.n} presses, ${err}${ms}${low}`;
}

export function KeyboardHeatmap({ rows, metric, minN }: { rows: KeyRow[]; metric: HeatMetric; minN: number }) {
  const [hover, setHover] = useState<string | null>(null);
  const byKey = useMemo(() => new Map(rows.map((r) => [r.key, r])), [rows]);

  // Equal-width bins between the smallest and largest coloured value.
  const { lo, hi } = useMemo(() => {
    const vals = rows.filter((r) => r.n >= minN).map((r) => valueOf(r, metric)).filter((v): v is number => v !== null);
    return { lo: Math.min(...vals), hi: Math.max(...vals) };
  }, [rows, metric, minN]);
  const hasScale = Number.isFinite(lo) && Number.isFinite(hi);

  const step = (v: number) => {
    if (!hasScale || hi === lo) return RAMP.length - 1;
    return Math.min(RAMP.length - 1, Math.floor(((v - lo) / (hi - lo)) * RAMP.length));
  };

  const keyRect = (key: string, x: number, y: number, w: number, label: string) => {
    const r = byKey.get(key);
    const v = r && r.n >= minN ? valueOf(r, metric) : null;
    const s = v !== null ? step(v) : null;
    return (
      <g
        key={key}
        onMouseEnter={() => setHover(key)}
        onMouseLeave={() => setHover((h) => (h === key ? null : h))}
      >
        <title>{describe(r, key, minN)}</title>
        <rect
          x={x * U + GAP / 2}
          y={y * U + GAP / 2}
          width={w * U - GAP}
          height={U - GAP}
          rx={5}
          className={s === null ? "hk-empty" : undefined}
          fill={s === null ? "transparent" : RAMP[s]}
          stroke={hover === key ? "#efefef" : s === null ? "#353a45" : "none"}
          strokeWidth={hover === key ? 2 : 1}
        />
        <text
          x={(x + w / 2) * U}
          y={(y + 0.5) * U + 1}
          textAnchor="middle"
          dominantBaseline="middle"
          className="hk-label"
          fill={s === null ? "#5a6170" : s >= DARK_LABEL_FROM ? "#0b0b0b" : "#ffffff"}
        >
          {label}
        </text>
      </g>
    );
  };

  const fmt = (v: number) => (metric === "errors" ? `${(v * 100).toFixed(1)}%` : `${Math.round(v)} ms`);
  const width = 15 * U;

  return (
    <div className="heatmap">
      <svg viewBox={`0 0 ${width} ${5 * U}`} width="100%" role="img" aria-label={`Keyboard heatmap of ${metric === "errors" ? "error rate" : "mean interval"} per key`}>
        {ROWS.map(([x0, plain], row) => [...plain].map((k, i) => keyRect(k, x0 + i, row, 1, k)))}
        {keyRect(" ", SPACE.x, 4, SPACE.w, "space")}
      </svg>
      <div className="heat-legend">
        {hasScale ? (
          <>
            <span>{fmt(lo)}</span>
            {RAMP.map((c) => (
              <i key={c} style={{ background: c }} />
            ))}
            <span>{fmt(hi)}</span>
            <span className="heat-note">
              {metric === "errors" ? "higher = more errors" : "higher = slower"} · outlined keys have fewer than {minN} presses
            </span>
          </>
        ) : (
          <span className="heat-note">Not enough presses on any key yet (at least {minN} each).</span>
        )}
      </div>
      <p className="heat-caption">{hover !== null ? describe(byKey.get(hover), hover, minN) : "Hover a key for details."}</p>
    </div>
  );
}
