// Typed wrappers around the Tauri commands (design doc 6.6).

import { invoke } from "@tauri-apps/api/core";
import type { SessionPayload } from "./engine/session";

export interface Book {
  id: number;
  title: string;
  author: string | null;
  sourceType: string;
  bundled: boolean;
  chapterCount: number;
  passageCount: number;
  doneCount: number;
  progressPassageId: number | null;
  progressCharPos: number | null;
  progressUpdatedAtMs: number | null;
}

export interface Chapter {
  id: number;
  idx: number;
  title: string | null;
}

export interface PassageMeta {
  id: number;
  chapterId: number;
  idx: number;
  preview: string;
  charCount: number;
  done: boolean;
}

export interface PassageText {
  id: number;
  bookId: number;
  chapterTitle: string | null;
  text: string;
  charCount: number;
}

export interface ImportReport {
  bookId: number;
  title: string;
  author: string | null;
  chapters: number;
  passages: number;
  chars: number;
  removedChars: number;
  alreadyImported: boolean;
}

export interface SessionRow {
  id: number;
  passageId: number;
  bookTitle: string;
  chapterTitle: string | null;
  startPos: number;
  endPos: number;
  completed: boolean;
  startedAtMs: number;
  tzOffsetMin: number;
  durationMs: number;
  wpm: number;
  accuracy: number;
  consistency: number | null;
  errors: number;
  keystrokeCount: number;
}

export const listBooks = () => invoke<Book[]>("list_books");

export const listPassages = (bookId: number) => invoke<PassageMeta[]>("list_passages", { bookId });

export const listChapters = (bookId: number) => invoke<Chapter[]>("list_chapters", { bookId });

export const getPassage = (passageId: number) => invoke<PassageText>("get_passage", { passageId });

export const setProgress = (bookId: number, passageId: number) =>
  invoke<void>("set_progress", { bookId, passageId });

export const importEpub = (path: string) => invoke<ImportReport>("import_epub", { path });

export const listSessions = (limit: number) => invoke<SessionRow[]>("list_sessions", { limit });

let pending: Promise<unknown> = Promise.resolve();

/** Saves a session. The local UTC offset is added here (decision D9). */
/** The open practice block (design 8.5): every save goes into it, and reports its time back. */
let activeBlock: { id: number; onSaved: (durationMs: number) => void } | null = null;

export function setActiveBlock(block: typeof activeBlock): void {
  activeBlock = block;
}

export function saveSession(passageId: number, payload: SessionPayload): Promise<number> {
  const block = activeBlock;
  const session = {
    ...payload,
    passageId,
    tzOffsetMin: -new Date().getTimezoneOffset(),
    mode: "blocking",
    blockId: block?.id ?? null,
  };
  const result = invoke<number>("save_session", { session });
  pending = Promise.all([pending, result.catch(() => undefined)]);
  return result.then((id) => {
    block?.onSaved(payload.durationMs);
    return id;
  });
}

/** Resolves when every save started so far has finished (success or failure). */
export function whenSavesSettled(): Promise<unknown> {
  return pending;
}

// Stats tab (design 7.5). Mirrors db::stats::StatsReport.

export interface Kpi {
  sessions: number;
  minutes: number;
  chars: number;
  wpm: number | null;
  accuracy: number | null;
}

export interface StatsReport {
  kpi: Kpi;
  previous: Kpi | null;
  sessions: { id: number; startedAtMs: number; chars: number; wpm: number; accuracy: number }[];
  daily: { day: string; sessions: number; minutes: number; wpm: number | null; accuracy: number | null }[];
  keys: { key: string; n: number; errors: number; cleanN: number; meanMs: number | null }[];
  bigrams: { first: string; second: string; n: number; meanMs: number }[];
  errorTypes: { name: string; n: number }[];
  fatigue: { minute: number; sittings: number; speedWpm: number }[];
  hours: { hour: number; sessions: number; wpm: number | null }[];
  minSamples: { key: number; bigram: number; hourSessions: number; fatigueSittings: number };
}

/** `days`: 7, 30 or null for all time. `drills`: drill sessions only, otherwise book sessions only. */
export const getStats = (days: number | null, bookId: number | null, drills = false) =>
  invoke<StatsReport>("get_stats", { days, bookId, drills });

export interface ExportReport {
  dir: string;
  files: { name: string; rows: number }[];
}

/** Writes the CSV export into a new folder inside `dir` (design 7.6). */
export const exportCsv = (dir: string) => invoke<ExportReport>("export_csv", { dir });

// Drills (design 8.1 to 8.4). Mirrors db::drill.

export interface DrillTarget {
  kind: "bigram" | "key";
  unit: string;
  n: number;
  /** Mean clean interval in ms (bigram) or error rate (key) over 30 days. */
  value: number;
  overall: number;
  weakness: number;
}

export type DrillPlan =
  | { status: "notEnoughData"; cleanKeystrokes: number; needed: number }
  | { status: "noWeakUnits" }
  | { status: "noSentences" }
  | { status: "ready"; passage: PassageText; targets: DrillTarget[]; allBooks: boolean };

export interface DrillTargetResult {
  kind: "bigram" | "key";
  unit: string;
  before: number;
  inDrill: number | null;
  nInDrill: number;
}

export const createDrill = (bookId: number) =>
  invoke<DrillPlan>("create_drill", { bookId, tzOffsetMin: -new Date().getTimezoneOffset() });

export const drillResult = (passageId: number) => invoke<DrillTargetResult[]>("drill_result", { passageId });

// Practice blocks (design 8.5). Mirrors db::blocks.

export interface BlockSettings {
  blockMin: number;
  breakMin: number;
  dailyGoal: number;
}

export interface Block {
  id: number;
  startedAtMs: number;
  plannedMs: number;
  activeMs: number;
}

export interface BlockStatus {
  settings: BlockSettings;
  open: Block | null;
  doneToday: number;
}

const tz = () => -new Date().getTimezoneOffset();

export const blockStatus = () => invoke<BlockStatus>("block_status", { tzOffsetMin: tz() });
export const startBlock = () => invoke<Block>("start_block", { tzOffsetMin: tz() });
export const finishBlock = (blockId: number, completed: boolean) => invoke<void>("finish_block", { blockId, completed });
export const recordBreak = (blockId: number, skipped: boolean) => invoke<void>("record_break", { blockId, skipped });
export const setBlockSettings = (settings: BlockSettings) => invoke<void>("set_block_settings", { settings });
