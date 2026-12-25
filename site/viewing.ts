// The Open page's end of `tickwave viewing`: over a WebSocket to the `tickwave open` that serves it,
// the page says what it shows each time it's asked, and nothing otherwise.

import type { TickwaveView } from "tickwave";
import type { Analysis } from "../web/src/annotations.ts";
import { SHOWING, type Showing, type Shows } from "../web/src/elements/showing.ts";
import type { Editor } from "./editor.ts";

/** What the page tells the server, which finds the recording's path and writes the times. */
export type Told =
  | { readonly nothing: string }
  | {
      readonly shows: Omit<Showing, "timebase" | "step" | "sidecar"> & {
        readonly timebase: readonly [number, number];
        readonly step: readonly [number, number];
        /** The sidecar's `[[decode]]` tables as last saved. */
        readonly saved: readonly Analysis[];
        readonly unsaved_notes: number;
        readonly removed_notes: number;
        /** When the reader last did something in the page, in ms since 1970; null before. */
        readonly used: number | null;
      };
    };

type Note = Readonly<Record<string, unknown>>;

/** How many of `now` aren't among `saved` as they are, and how many of `saved` have no note of
 * their id in `now`. */
export function notesChanged(saved: readonly Note[], now: readonly Note[]): { unsaved: number; removed: number } {
  // By its keys' names: an edit can leave them in another order.
  const said = (n: Note) => JSON.stringify(Object.entries(n).sort(([a], [b]) => (a < b ? -1 : 1)));
  const left = new Map<string, number>();
  for (const n of saved) left.set(said(n), (left.get(said(n)) ?? 0) + 1);
  let unsaved = 0;
  for (const n of now) {
    const same = left.get(said(n)) ?? 0;
    if (same > 0) left.set(said(n), same - 1);
    else unsaved++;
  }
  const here = new Set(now.map((n) => n.id));
  return { unsaved, removed: saved.filter((n) => !here.has(n.id)).length };
}

/** What the page tells of `view`, whose sidecar `editor` edits: null where there's no view. */
export function told(view: (TickwaveView & Shows) | null, editor: Editor | null, used: number | null): Told {
  if (!view) return { nothing: "Its recording didn't open" };
  const showing = view[SHOWING]?.() ?? null;
  if (!showing) return { nothing: "It hasn't read its recording yet" };
  const { timebase, step, sidecar, ...rest } = showing;
  const standing = editor?.standing ?? null;
  const { unsaved, removed } = standing ? notesChanged(standing.saved.notes, standing.notes) : { unsaved: 0, removed: 0 };
  return {
    shows: {
      ...rest,
      timebase: [timebase.num, timebase.den],
      step: [step.num, step.den],
      // Until the editor has read the sidecar, the view has it as it was saved.
      saved: standing ? standing.saved.tables : sidecar,
      unsaved_notes: unsaved,
      removed_notes: removed,
      used,
    },
  };
}

/** How long the page waits before it dials again, ms: the first time, and at most. A server that
 * has stopped never comes back at its address, so after as many tries it gives up until the reader
 * comes back to the page. */
const AGAIN = 500;
const AGAIN_AT_MOST = 8_000;
const TRIES = 6;

/** Answers at `address` with what `tell` gives, each time the server asks; `read` is called after
 * each answer. */
export function answerAt(address: URL, tell: (used: number | null) => Told, read: () => void): void {
  let socket: WebSocket | null = null;
  let tried = 0;
  let waiting: ReturnType<typeof setTimeout> | undefined;
  let used: number | null = null;
  const dial = () => {
    clearTimeout(waiting);
    if (socket) return;
    const s = new WebSocket(address);
    socket = s;
    s.addEventListener("open", () => (tried = 0));
    // A question is its number, which the answer starts with.
    s.addEventListener("message", (e: MessageEvent<unknown>) => {
      if (typeof e.data !== "string") return;
      s.send(`${e.data} ${JSON.stringify(tell(used))}`);
      read();
    });
    s.addEventListener("close", () => {
      socket = null;
      if (tried < TRIES) waiting = setTimeout(dial, Math.min(AGAIN * 2 ** tried++, AGAIN_AT_MOST));
    });
  };
  const back = () => {
    if (document.visibilityState !== "visible" || socket) return;
    tried = 0;
    dial();
  };
  document.addEventListener("visibilitychange", back);
  window.addEventListener("pageshow", back);
  const now = () => (used = Date.now());
  for (const act of ["pointerdown", "keydown", "wheel"]) window.addEventListener(act, now, { capture: true, passive: true });
  // The window's own: the page moves the focus among its controls itself.
  window.addEventListener("focus", (e) => e.target === window && now());
  dial();
}
