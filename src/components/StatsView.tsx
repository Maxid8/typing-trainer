// Stats tab (design 7.5). One `get_stats` call per filter change; every
// number here is an aggregate of v_keystroke_facts or sessions.

import { useEffect, useMemo, useState, type ReactNode } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { exportCsv, getStats, listBooks, whenSavesSettled, type Book, type ExportReport, type Kpi, type StatsReport } from "../api";
import { baseOption, EChart, VIZ, type ChartOption } from "./EChart";
import { aggregateKeys, KeyboardHeatmap, type HeatMetric } from "./KeyboardHeatmap";

const PERIODS: { days: number | null; label: string }[] = [
  { days: 7, label: "7 days" },
  { days: 30, label: "30 days" },
  { days: null, label: "All time" },
];

const ERROR_LABELS: Record<string, string> = {
  shift: "Shift slip",
  adjacent: "Neighbouring key",
  ahead: "Skipped ahead",
  repeat: "Repeated previous",
  other: "Other",
};

const GOOD = "#53c556";
const BAD = "#eb6263";

const dateTime = new Intl.DateTimeFormat("en-GB", { day: "2-digit", month: "short", hour: "2-digit", minute: "2-digit" });

const showKey = (k: string) => (k === " " ? "␣" : k);

// ---- KPI tiles -------------------------------------------------------------

interface TileSpec {
  label: string;
  value: (k: Kpi) => number | null;
  format: (v: number) => string;
  /** Whether a rise is good (coloured) or just neutral information. */
  upIsGood: boolean | null;
  deltaFormat: (d: number) => string;
}

const TILES: TileSpec[] = [
  { label: "Speed", value: (k) => k.wpm, format: (v) => `${v.toFixed(1)} WPM`, upIsGood: true, deltaFormat: (d) => d.toFixed(1) },
  {
    label: "Accuracy",
    value: (k) => k.accuracy,
    format: (v) => `${(v * 100).toFixed(1)}%`,
    upIsGood: true,
    deltaFormat: (d) => `${(d * 100).toFixed(1)} pt`,
  },
  {
    label: "Practice time",
    value: (k) => k.minutes,
    format: (v) => (v >= 60 ? `${Math.floor(v / 60)} h ${Math.round(v % 60)} min` : `${Math.round(v)} min`),
    upIsGood: null,
    deltaFormat: (d) => `${Math.round(d)} min`,
  },
  { label: "Sessions", value: (k) => k.sessions, format: (v) => String(v), upIsGood: null, deltaFormat: (d) => String(d) },
];

function KpiTile({ spec, kpi, previous, periodLabel }: { spec: TileSpec; kpi: Kpi; previous: Kpi | null; periodLabel: string }) {
  const v = spec.value(kpi);
  const p = previous ? spec.value(previous) : null;
  let delta: ReactNode = null;
  if (v !== null && p !== null) {
    const d = v - p;
    const zero = Math.abs(d) < 1e-9;
    const arrow = zero ? "→" : d > 0 ? "▲" : "▼";
    const color = zero || spec.upIsGood === null ? undefined : d > 0 === spec.upIsGood ? GOOD : BAD;
    delta = (
      <span className="kpi-delta" style={{ color }}>
        {arrow} {d > 0 ? "+" : ""}
        {spec.deltaFormat(d)} <span className="kpi-vs">vs previous {periodLabel}</span>
      </span>
    );
  } else if (previous) {
    delta = <span className="kpi-delta kpi-vs">no data in previous {periodLabel}</span>;
  }
  return (
    <div className="kpi">
      <span className="kpi-label">{spec.label}</span>
      <span className="kpi-value">{v === null ? "–" : spec.format(v)}</span>
      {delta}
    </div>
  );
}

// ---- Chart options -----------------------------------------------------------

function lineSeries(data: (number | null)[] | [number, number][], area = false) {
  return {
    type: "line",
    data,
    showSymbol: data.length <= 40,
    symbolSize: 8,
    itemStyle: { color: VIZ.series, borderColor: VIZ.surface, borderWidth: 2 },
    lineStyle: { width: 2, color: VIZ.series, cap: "round", join: "round" },
    areaStyle: area ? { color: VIZ.series, opacity: 0.1 } : undefined,
    connectNulls: false,
  };
}

function sessionChart(r: StatsReport): ChartOption {
  const b = baseOption();
  const pts = r.sessions;
  return {
    ...b,
    grid: { ...(b.grid as object), bottom: pts.length > 60 ? 64 : 36 },
    tooltip: {
      ...(b.tooltip as object),
      trigger: "axis",
      axisPointer: { type: "line", lineStyle: { color: VIZ.axis } },
      formatter: (items: { dataIndex: number }[]) => {
        const s = pts[items[0].dataIndex];
        return `Session ${items[0].dataIndex + 1} · ${dateTime.format(new Date(s.startedAtMs))}<br/>` +
          `<b>${s.wpm.toFixed(1)} WPM</b> · ${(s.accuracy * 100).toFixed(1)}% · ${s.chars} chars`;
      },
    },
    xAxis: { ...(b.xAxis as object), type: "category", data: pts.map((_, i) => i + 1), name: "Session", nameLocation: "middle", nameGap: 24 },
    yAxis: { ...(b.yAxis as object), type: "value", name: "WPM", min: 0 },
    dataZoom: pts.length > 60 ? [{ type: "inside" }, { type: "slider", height: 16, bottom: 8, borderColor: VIZ.grid, textStyle: { color: VIZ.muted } }] : [],
    series: [lineSeries(pts.map((s) => s.wpm))],
  };
}

function dailyChart(r: StatsReport): ChartOption {
  const b = baseOption();
  return {
    ...b,
    tooltip: {
      ...(b.tooltip as object),
      trigger: "axis",
      axisPointer: { type: "line", lineStyle: { color: VIZ.axis } },
      formatter: (items: { dataIndex: number }[]) => {
        const d = r.daily[items[0].dataIndex];
        return `${d.day}<br/><b>${d.wpm?.toFixed(1) ?? "–"} WPM</b> · ${d.accuracy !== null ? (d.accuracy * 100).toFixed(1) + "%" : "–"}<br/>` +
          `${d.sessions} sessions · ${Math.round(d.minutes)} min`;
      },
    },
    xAxis: { ...(b.xAxis as object), type: "category", data: r.daily.map((d) => d.day.slice(5)) },
    yAxis: { ...(b.yAxis as object), type: "value", name: "WPM", min: 0 },
    series: [lineSeries(r.daily.map((d) => d.wpm), true)],
  };
}

function fatigueChart(r: StatsReport): ChartOption {
  const b = baseOption();
  return {
    ...b,
    tooltip: {
      ...(b.tooltip as object),
      trigger: "axis",
      axisPointer: { type: "line", lineStyle: { color: VIZ.axis } },
      formatter: (items: { dataIndex: number }[]) => {
        const f = r.fatigue[items[0].dataIndex];
        return `Minute ${f.minute + 1} of a sitting<br/><b>${f.speedWpm.toFixed(1)} WPM</b> · ${f.sittings} sittings`;
      },
    },
    xAxis: { ...(b.xAxis as object), type: "category", data: r.fatigue.map((f) => f.minute + 1), name: "Minute of sitting", nameLocation: "middle", nameGap: 24 },
    yAxis: { ...(b.yAxis as object), type: "value", name: "WPM", min: 0 },
    series: [lineSeries(r.fatigue.map((f) => f.speedWpm))],
  };
}

function barSeries(data: number[], horizontal: boolean) {
  return {
    type: "bar",
    data,
    barMaxWidth: 24,
    itemStyle: { color: VIZ.series, borderRadius: horizontal ? [0, 4, 4, 0] : [4, 4, 0, 0] },
    label: { show: true, position: horizontal ? "right" : "top", color: VIZ.text, fontSize: 11 },
  };
}

function hoursChart(r: StatsReport): ChartOption {
  const b = baseOption();
  const shown = r.hours.filter((h) => h.sessions >= r.minSamples.hourSessions && h.wpm !== null);
  return {
    ...b,
    tooltip: {
      ...(b.tooltip as object),
      trigger: "item",
      formatter: (p: { dataIndex: number }) => {
        const h = shown[p.dataIndex];
        return `${String(h.hour).padStart(2, "0")}:00–${String(h.hour).padStart(2, "0")}:59<br/><b>${h.wpm!.toFixed(1)} WPM</b> · ${h.sessions} sessions`;
      },
    },
    xAxis: { ...(b.xAxis as object), type: "category", data: shown.map((h) => `${String(h.hour).padStart(2, "0")}h`) },
    yAxis: { ...(b.yAxis as object), type: "value", name: "WPM", min: 0 },
    series: [{ ...barSeries(shown.map((h) => Number(h.wpm!.toFixed(1))), false), label: { show: false } }],
  };
}

function errorTypeChart(r: StatsReport): ChartOption {
  const b = baseOption();
  const rows = [...r.errorTypes].reverse(); // largest on top
  return {
    ...b,
    grid: { left: 130, right: 48, top: 8, bottom: 8 },
    tooltip: { ...(b.tooltip as object), trigger: "item", formatter: (p: { name: string; value: number }) => `${p.name}: <b>${p.value}</b> errors` },
    xAxis: { type: "value", show: false },
    yAxis: { ...(b.yAxis as object), type: "category", data: rows.map((e) => ERROR_LABELS[e.name] ?? e.name), splitLine: { show: false }, axisLabel: { color: VIZ.text, fontSize: 12 } },
    series: [barSeries(rows.map((e) => e.n), true)],
  };
}

// ---- Export ---------------------------------------------------------------------

type ExportState = { kind: "idle" } | { kind: "busy" } | { kind: "done"; report: ExportReport } | { kind: "error"; message: string };

function ExportButton() {
  const [state, setState] = useState<ExportState>({ kind: "idle" });

  async function onExport() {
    const dir = await open({ directory: true, multiple: false, title: "Choose a folder for the export" });
    if (typeof dir !== "string") return; // cancelled
    setState({ kind: "busy" });
    try {
      await whenSavesSettled();
      setState({ kind: "done", report: await exportCsv(dir) });
    } catch (e) {
      setState({ kind: "error", message: String(e) });
    }
  }

  return (
    <div className="export">
      {state.kind === "done" ? (
        <span className="import-result ok" title={state.report.dir}>
          Exported {state.report.files.find((f) => f.name === "keystrokes.csv")?.rows ?? 0} keystrokes to{" "}
          {state.report.dir.split(/[\\/]/).pop()}
        </span>
      ) : state.kind === "error" ? (
        <span className="import-result error">Export failed: {state.message}</span>
      ) : null}
      <button className="secondary" onMouseDown={(e) => e.preventDefault()} onClick={onExport} disabled={state.kind === "busy"}>
        {state.kind === "busy" ? "Exporting..." : "Export CSV"}
      </button>
    </div>
  );
}

// ---- View ---------------------------------------------------------------------

export function StatsView() {
  const [days, setDays] = useState<number | null>(30);
  /** "" all books, "drills" drill sessions, or a book id. */
  const [scope, setScope] = useState<string>("");
  const [books, setBooks] = useState<Book[]>([]);
  const [report, setReport] = useState<StatsReport | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [metric, setMetric] = useState<HeatMetric>("errors");

  useEffect(() => {
    listBooks().then(setBooks).catch(() => setBooks([]));
  }, []);

  useEffect(() => {
    let cancelled = false;
    whenSavesSettled()
      .then(() => (scope === "drills" ? getStats(days, null, true) : getStats(days, scope === "" ? null : Number(scope))))
      .then((r) => {
        if (!cancelled) {
          setReport(r);
          setError(null);
        }
      })
      .catch((e) => !cancelled && setError(String(e)));
    return () => {
      cancelled = true;
    };
  }, [days, scope]);

  const keyRows = useMemo(() => (report ? aggregateKeys(report.keys) : []), [report]);
  const weakest = useMemo(
    () =>
      keyRows
        .filter((k) => report && k.n >= report.minSamples.key && k.errorRate > 0)
        .sort((a, b) => b.errorRate - a.errorRate)
        .slice(0, 15),
    [keyRows, report],
  );
  const options = useMemo(
    () =>
      report && {
        sessions: sessionChart(report),
        daily: dailyChart(report),
        fatigue: fatigueChart(report),
        hours: hoursChart(report),
        errors: errorTypeChart(report),
      },
    [report],
  );

  const periodLabel = PERIODS.find((p) => p.days === days)?.label ?? "";
  const hourCount = report?.hours.filter((h) => h.sessions >= report.minSamples.hourSessions).length ?? 0;

  return (
    <section className="stats">
      <div className="stats-filters">
        <div className="segmented" role="radiogroup" aria-label="Period">
          {PERIODS.map((p) => (
            <button
              key={p.label}
              role="radio"
              aria-checked={days === p.days}
              className={days === p.days ? "seg active" : "seg"}
              onClick={() => setDays(p.days)}
            >
              {p.label}
            </button>
          ))}
        </div>
        <select
          className="book-filter"
          value={scope}
          onChange={(e) => setScope(e.target.value)}
          aria-label="Book"
        >
          <option value="">All books</option>
          <option value="drills">Drills</option>
          {books.map((b) => (
            <option key={b.id} value={b.id}>
              {b.title}
            </option>
          ))}
        </select>
        <ExportButton />
      </div>

      {error ? <p className="notice error">Could not load statistics: {error}</p> : null}
      {!report || !options ? (
        !error && <p className="notice">Loading...</p>
      ) : report.kpi.sessions === 0 ? (
        <p className="notice">No sessions in this period. Finish a sentence in Practice to see statistics here.</p>
      ) : (
        <>
          <div className="kpis">
            {TILES.map((t) => (
              <KpiTile key={t.label} spec={t} kpi={report.kpi} previous={report.previous} periodLabel={periodLabel} />
            ))}
          </div>

          <div className="card wide">
            <h2>Speed per session</h2>
            <p className="card-sub">Each saved session in time order. Hover for date and accuracy.</p>
            <EChart option={options.sessions} height={240} label="Line chart of WPM per session" />
          </div>

          <div className="card wide">
            <h2>Speed per day</h2>
            <p className="card-sub">All characters over all practice time that day (local time).</p>
            <EChart option={options.daily} label="Line chart of WPM per day" />
          </div>

          <div className="card wide">
            <div className="card-head">
              <div>
                <h2>Keyboard</h2>
                <p className="card-sub">
                  {metric === "errors" ? "Share of presses on each key that were wrong." : "Mean interval before a correct press, clean intervals only."}
                </p>
              </div>
              <div className="segmented small" role="radiogroup" aria-label="Heatmap metric">
                {(["errors", "speed"] as HeatMetric[]).map((m) => (
                  <button key={m} role="radio" aria-checked={metric === m} className={metric === m ? "seg active" : "seg"} onClick={() => setMetric(m)}>
                    {m === "errors" ? "Error rate" : "Interval"}
                  </button>
                ))}
              </div>
            </div>
            <KeyboardHeatmap rows={keyRows} metric={metric} minN={report.minSamples.key} />
          </div>

          <div className="card">
            <h2>Most error-prone keys</h2>
            <p className="card-sub">At least {report.minSamples.key} presses.</p>
            {weakest.length === 0 ? (
              <p className="card-empty">No key has enough presses with errors yet.</p>
            ) : (
              <table className="mini">
                <thead>
                  <tr><th>Key</th><th className="num">Presses</th><th className="num">Errors</th></tr>
                </thead>
                <tbody>
                  {weakest.map((k) => (
                    <tr key={k.key}>
                      <td><kbd>{showKey(k.key)}</kbd></td>
                      <td className="num">{k.n}</td>
                      <td className="num">{(k.errorRate * 100).toFixed(1)}%</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </div>

          <div className="card">
            <h2>Slowest letter pairs</h2>
            <p className="card-sub">Mean clean interval, at least {report.minSamples.bigram} occurrences.</p>
            {report.bigrams.length === 0 ? (
              <p className="card-empty">No pair has {report.minSamples.bigram} clean occurrences yet.</p>
            ) : (
              <table className="mini">
                <thead>
                  <tr><th>Pair</th><th className="num">Count</th><th className="num">Mean</th></tr>
                </thead>
                <tbody>
                  {report.bigrams.map((b) => (
                    <tr key={b.first + b.second}>
                      <td><kbd>{showKey(b.first)}</kbd> <kbd>{showKey(b.second)}</kbd></td>
                      <td className="num">{b.n}</td>
                      <td className="num">{Math.round(b.meanMs)} ms</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </div>

          <div className="card">
            <h2>Error types</h2>
            <p className="card-sub">Each wrong press, classified on a US QWERTY layout.</p>
            {report.errorTypes.length === 0 ? (
              <p className="card-empty">No errors in this period.</p>
            ) : (
              <EChart option={options.errors} height={Math.max(120, report.errorTypes.length * 36 + 16)} label="Bar chart of error types" />
            )}
          </div>

          <div className="card">
            <h2>Speed by time of day</h2>
            <p className="card-sub">Hours with at least {report.minSamples.hourSessions} sessions.</p>
            {hourCount === 0 ? (
              <p className="card-empty">No hour has {report.minSamples.hourSessions} sessions yet.</p>
            ) : (
              <EChart option={options.hours} height={200} label="Bar chart of WPM by hour of day" />
            )}
          </div>

          <div className="card wide">
            <h2>Fatigue curve</h2>
            <p className="card-sub">
              Speed by minute since the start of a sitting (sessions less than 5 minutes apart), clean intervals only.
              Minutes reached by at least {report.minSamples.fatigueSittings} sittings.
            </p>
            {report.fatigue.length === 0 ? (
              <p className="card-empty">Not enough sittings yet (at least {report.minSamples.fatigueSittings}).</p>
            ) : (
              <EChart option={options.fatigue} label="Line chart of WPM by minute of sitting" />
            )}
          </div>
        </>
      )}
    </section>
  );
}
