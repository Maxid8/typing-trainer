// Practice blocks, the pomodoro module (design 8.5, D22).

import { useCallback, useEffect, useRef, useState } from "react";
import { getCurrentWindow, UserAttentionType } from "@tauri-apps/api/window";
import { isPermissionGranted, requestPermission, sendNotification } from "@tauri-apps/plugin-notification";
import {
  blockStatus,
  finishBlock,
  recordBreak,
  setActiveBlock,
  setBlockSettings,
  startBlock,
  whenSavesSettled,
  type Block,
  type BlockSettings,
  type BlockStatus,
} from "../api";

export type BlockPhase =
  | { kind: "idle" }
  /** savedMs: time of the block's saved sessions; the open session adds its own. */
  | { kind: "running"; block: Block; savedMs: number }
  | { kind: "break"; blockId: number; endsAt: number }
  | { kind: "breakOver" };

export function formatClock(ms: number): string {
  const total = Math.max(0, Math.ceil(ms / 1000));
  return `${Math.floor(total / 60)}:${String(total % 60).padStart(2, "0")}`;
}

/**
 * Tells the user that the break is over when the window is not in front.
 * Windows shows toasts reliably only for installed apps (Tauri notification
 * plugin docs), so the taskbar button also flashes.
 */
async function notifyBreakOver(): Promise<void> {
  try {
    const win = getCurrentWindow();
    if (await win.isFocused()) return;
    await win.requestUserAttention(UserAttentionType.Informational);
    let granted = await isPermissionGranted();
    if (!granted) granted = (await requestPermission()) === "granted";
    if (granted) sendNotification({ title: "Break over", body: "Ready for the next practice block?" });
  } catch {
    // A notification is a convenience: never let it break the break screen.
  }
}

export function usePracticeBlocks(onBlockEnded: () => void) {
  const [status, setStatus] = useState<BlockStatus | null>(null);
  const [phase, setPhase] = useState<BlockPhase>({ kind: "idle" });
  const [error, setError] = useState<string | null>(null);
  const [now, setNow] = useState(() => Date.now());
  const ending = useRef(false);

  const refresh = useCallback(() => {
    blockStatus()
      .then(setStatus)
      .catch((e) => setError(String(e)));
  }, []);

  // The backend ends blocks left open by the last run at start-up.
  useEffect(refresh, [refresh]);

  const start = useCallback(async () => {
    try {
      const block = await startBlock();
      setActiveBlock({
        id: block.id,
        onSaved: (durationMs) =>
          setPhase((p) =>
            p.kind === "running" && p.block.id === block.id ? { ...p, savedMs: p.savedMs + durationMs } : p,
          ),
      });
      ending.current = false;
      setPhase({ kind: "running", block, savedMs: 0 });
      setError(null);
    } catch (e) {
      setError(String(e));
    }
  }, []);

  /** Ends the running block: completed (time reached) or stopped early. */
  const finish = useCallback(
    async (completed: boolean) => {
      if (phase.kind !== "running" || ending.current) return;
      ending.current = true;
      const id = phase.block.id;
      setActiveBlock(null);
      try {
        // The last session of the block must be stored before the block closes.
        await whenSavesSettled();
        await finishBlock(id, completed);
        if (completed && status) {
          setPhase({ kind: "break", blockId: id, endsAt: Date.now() + status.settings.breakMin * 60_000 });
          onBlockEnded();
        } else {
          setPhase({ kind: "idle" });
        }
      } catch (e) {
        setError(String(e));
        setPhase({ kind: "idle" });
      }
      refresh();
    },
    [phase, status, refresh, onBlockEnded],
  );

  const skipBreak = useCallback(() => {
    if (phase.kind !== "break") return;
    recordBreak(phase.blockId, true).catch((e) => setError(String(e)));
    setPhase({ kind: "idle" });
  }, [phase]);

  // Break clock; at the end, record it and tell the user.
  useEffect(() => {
    if (phase.kind !== "break") return;
    const tick = () => {
      const t = Date.now();
      setNow(t);
      if (t >= phase.endsAt) {
        recordBreak(phase.blockId, false).catch((e) => setError(String(e)));
        setPhase({ kind: "breakOver" });
        notifyBreakOver();
      }
    };
    tick();
    const id = window.setInterval(tick, 500);
    return () => window.clearInterval(id);
  }, [phase]);

  const saveSettings = useCallback(
    async (s: BlockSettings) => {
      await setBlockSettings(s);
      refresh();
    },
    [refresh],
  );

  return {
    status,
    phase,
    error,
    now,
    start,
    stop: () => finish(false),
    complete: () => finish(true),
    skipBreak,
    dismiss: () => setPhase({ kind: "idle" }),
    saveSettings,
  };
}

export type PracticeBlocks = ReturnType<typeof usePracticeBlocks>;

function SettingsPanel({ blocks, onClose }: { blocks: PracticeBlocks; onClose: () => void }) {
  const s = blocks.status?.settings ?? { blockMin: 25, breakMin: 5, dailyGoal: 4 };
  const [form, setForm] = useState(s);
  const [error, setError] = useState<string | null>(null);
  const field = (key: keyof BlockSettings, label: string, min: number, max: number) => (
    <label>
      {label}
      <input
        type="number"
        min={min}
        max={max}
        value={form[key]}
        onChange={(e) => setForm({ ...form, [key]: Number(e.target.value) })}
      />
    </label>
  );
  return (
    <div className="block-settings" role="dialog" aria-label="Practice block settings">
      {field("blockMin", "Block (min)", 5, 90)}
      {field("breakMin", "Break (min)", 1, 30)}
      {field("dailyGoal", "Daily goal (blocks)", 1, 20)}
      {error ? <p className="import-result error">{error}</p> : null}
      <div className="drill-actions">
        <button
          className="primary"
          onClick={() =>
            blocks
              .saveSettings(form)
              .then(onClose)
              .catch((e) => setError(String(e)))
          }
        >
          Save
        </button>
        <button className="secondary" onClick={onClose}>
          Cancel
        </button>
      </div>
    </div>
  );
}

/** Top bar: daily goal, start and stop, the block clock and settings. */
export function BlockBar({ blocks }: { blocks: PracticeBlocks }) {
  const [settingsOpen, setSettingsOpen] = useState(false);
  const { status, phase } = blocks;
  if (!status) return null;
  const noFocus = (e: { preventDefault(): void }) => e.preventDefault();
  const goal = `${status.doneToday}/${status.settings.dailyGoal} today`;

  return (
    <div className="block-bar">
      <span className={status.doneToday >= status.settings.dailyGoal ? "block-goal met" : "block-goal"} title="Completed practice blocks today">
        {status.doneToday >= status.settings.dailyGoal ? "✓ " : ""}
        {goal}
      </span>
      {phase.kind === "running" ? (
        <>
          <span className="block-clock" title="The time left is shown above the text. Only active typing counts.">
            Block running
          </span>
          <button className="secondary" onMouseDown={noFocus} onClick={blocks.stop}>
            Stop
          </button>
        </>
      ) : phase.kind === "break" ? (
        <span className="block-clock">Break {formatClock(phase.endsAt - blocks.now)}</span>
      ) : (
        <>
          <button className="secondary" onMouseDown={noFocus} onClick={blocks.start} title={`${status.settings.blockMin} minutes of active typing`}>
            Start block
          </button>
          <button className="icon-button" onMouseDown={noFocus} onClick={() => setSettingsOpen((o) => !o)} title="Block settings">
            {"⚙"}
          </button>
        </>
      )}
      {settingsOpen && phase.kind !== "running" ? <SettingsPanel blocks={blocks} onClose={() => setSettingsOpen(false)} /> : null}
    </div>
  );
}

/** Replaces the practice area during and right after a break. */
export function BreakView({ blocks }: { blocks: PracticeBlocks }) {
  const { phase, status } = blocks;
  const noFocus = (e: { preventDefault(): void }) => e.preventDefault();
  const goalMet = status !== null && status.doneToday >= status.settings.dailyGoal;
  if (phase.kind === "break") {
    return (
      <section className="drill-card break-card">
        <h2>Break</h2>
        <p className="break-clock">{formatClock(phase.endsAt - blocks.now)}</p>
        <p className="drill-sub">
          {goalMet ? "Daily goal reached. " : ""}Stand up, look away from the screen. Typing is paused until the break
          ends.
        </p>
        <div className="drill-actions">
          <button className="secondary" onMouseDown={noFocus} onClick={blocks.skipBreak}>
            Skip break
          </button>
        </div>
      </section>
    );
  }
  return (
    <section className="drill-card break-card">
      <h2>Break over</h2>
      <p className="drill-sub">{goalMet ? "Daily goal reached. Another block is a bonus." : "Ready for the next block?"}</p>
      <div className="drill-actions">
        <button className="primary" onMouseDown={noFocus} onClick={blocks.start}>
          Start next block
        </button>
        <button className="secondary" onMouseDown={noFocus} onClick={blocks.dismiss}>
          Free practice
        </button>
      </div>
    </section>
  );
}
