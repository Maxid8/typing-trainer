// Lets the app close the open typing session from outside the view,
// for example when the window is closing (decision D10).

type Flush = () => void;

let current: Flush | null = null;

/** Registers the flush function of the mounted typing view. Returns an unregister function. */
export function registerFlush(fn: Flush): () => void {
  current = fn;
  return () => {
    if (current === fn) current = null;
  };
}

/** Saves the open session up to its last full sentence, if there is one. */
export function flushOpenSession(): void {
  current?.();
}
