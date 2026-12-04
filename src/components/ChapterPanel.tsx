import { useEffect, useMemo, useRef, useState } from "react";
import type { Chapter, PassageMeta } from "../api";

interface Props {
  chapters: Chapter[];
  passages: PassageMeta[];
  currentPassageId: number | null;
  onJump: (passageId: number) => void;
}

/** Collapsible chapter and passage list with done marks (design 6.9). */
export function ChapterPanel({ chapters, passages, currentPassageId, onJump }: Props) {
  const byChapter = useMemo(() => {
    const map = new Map<number, PassageMeta[]>();
    for (const p of passages) {
      const list = map.get(p.chapterId);
      if (list) list.push(p);
      else map.set(p.chapterId, [p]);
    }
    return map;
  }, [passages]);

  const currentChapterId = passages.find((p) => p.id === currentPassageId)?.chapterId ?? null;
  const [expanded, setExpanded] = useState<Set<number>>(new Set());

  // Always show the chapter being typed.
  useEffect(() => {
    if (currentChapterId === null) return;
    setExpanded((prev) => (prev.has(currentChapterId) ? prev : new Set(prev).add(currentChapterId)));
  }, [currentChapterId]);

  const currentRef = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    currentRef.current?.scrollIntoView({ block: "nearest" });
  }, [currentPassageId, expanded]);

  function toggle(id: number) {
    setExpanded((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }

  return (
    <aside className="panel" aria-label="Chapters">
      {chapters.map((ch, i) => {
        const list = byChapter.get(ch.id) ?? [];
        const done = list.filter((p) => p.done).length;
        const complete = list.length > 0 && done === list.length;
        const open = expanded.has(ch.id);
        return (
          <div key={ch.id} className="panel-chapter">
            <button
              className={ch.id === currentChapterId ? "panel-row chapter current" : "panel-row chapter"}
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => toggle(ch.id)}
              aria-expanded={open}
            >
              <span className="caret">{open ? "▾" : "▸"}</span>
              <span className="label">
                {i + 1}. {ch.title ?? "Untitled"}
              </span>
              <span className={complete ? "count complete" : "count"}>
                {complete ? "✓" : `${done}/${list.length}`}
              </span>
            </button>
            {open ? (
              <ol className="panel-passages">
                {list.map((p, j) => {
                  const isCurrent = p.id === currentPassageId;
                  return (
                    <li key={p.id}>
                      <button
                        ref={isCurrent ? currentRef : undefined}
                        className={isCurrent ? "panel-row passage current" : "panel-row passage"}
                        onMouseDown={(e) => e.preventDefault()}
                        onClick={() => onJump(p.id)}
                        title={p.preview}
                      >
                        <span className={p.done ? "check done" : "check"}>{p.done ? "✓" : j + 1}</span>
                        <span className="label">{p.preview}</span>
                      </button>
                    </li>
                  );
                })}
              </ol>
            ) : null}
          </div>
        );
      })}
    </aside>
  );
}
