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
export function saveSession(passageId: number, payload: SessionPayload): Promise<number> {
  const session = {
    ...payload,
    passageId,
    tzOffsetMin: -new Date().getTimezoneOffset(),
    mode: "blocking",
  };
  const result = invoke<number>("save_session", { session });
  pending = Promise.all([pending, result.catch(() => undefined)]);
  return result;
}

/** Resolves when every save started so far has finished (success or failure). */
export function whenSavesSettled(): Promise<unknown> {
  return pending;
}
