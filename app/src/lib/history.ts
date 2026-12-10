// Undo/redo for edits. Every edit produces a new immutable state; history
// keeps the past and future states. Grouped edits (like a drag) commit once.
import { useCallback, useReducer } from "react";

export interface History<T> {
  past: T[];
  present: T;
  future: T[];
}

export const LIMIT = 200;

export type Action<T> =
  | { type: "set"; value: T; commit: boolean }
  | { type: "commit" }
  | { type: "undo" }
  | { type: "redo" }
  | { type: "reset"; value: T };

/** `set` with commit=false updates the present without a new undo step
 * (used while dragging); a later `commit` records the step. */
export function reducer<T>(h: History<T> & { pending?: T }, a: Action<T>): History<T> & { pending?: T } {
  switch (a.type) {
    case "set":
      if (a.value === h.present) return h;
      if (!a.commit) {
        return { ...h, present: a.value, pending: h.pending ?? h.present };
      }
      return { past: [...h.past, h.pending ?? h.present].slice(-LIMIT), present: a.value, future: [] };
    case "commit":
      if (h.pending === undefined) return h;
      return { past: [...h.past, h.pending].slice(-LIMIT), present: h.present, future: [] };
    case "undo": {
      if (h.past.length === 0) return h;
      const prev = h.past[h.past.length - 1];
      return { past: h.past.slice(0, -1), present: prev, future: [h.present, ...h.future] };
    }
    case "redo": {
      if (h.future.length === 0) return h;
      const [next, ...rest] = h.future;
      return { past: [...h.past, h.present], present: next, future: rest };
    }
    case "reset":
      return { past: [], present: a.value, future: [] };
  }
}

export function useHistory<T>(initial: T) {
  const [h, dispatch] = useReducer(reducer<T>, { past: [], present: initial, future: [] });
  const set = useCallback((value: T, commit = true) => dispatch({ type: "set", value, commit }), []);
  return {
    state: h.present,
    set,
    commit: useCallback(() => dispatch({ type: "commit" }), []),
    undo: useCallback(() => dispatch({ type: "undo" }), []),
    redo: useCallback(() => dispatch({ type: "redo" }), []),
    reset: useCallback((v: T) => dispatch({ type: "reset", value: v }), []),
    canUndo: h.past.length > 0,
    canRedo: h.future.length > 0,
  };
}
