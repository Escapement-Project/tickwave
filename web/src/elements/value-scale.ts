// An analog row's value scale, over the row's labels: the gestures and keys a view's overlaid row
// and a persistence view's analog row both take, on the row's traces' ranges (render/overlay.ts).

import { browserKey } from "../keys.ts";
import { moveEach, zoomEach } from "../render/overlay.ts";
import type { ScaleLimits, ValueRange } from "../render/scale.ts";
import { tr } from "../tr.ts";

/** How a change of the ranges came: during a drag or a pinch, which `ended` closes; from a wheel
 * or key step; or at once, a fit or the whole range. */
export type ScaleStep = "gesture" | "step" | "now";

/** What a scale needs of the row it sits over. */
export interface ScaleRow {
  /** The row's top and height in the box the scale sits in, CSS px; null before it is laid out. */
  place(): { readonly top: number; readonly height: number } | null;
  /** How far inside the row's top and bottom its values run, CSS px. */
  readonly inset: number;
  /** The row's traces' ranges and their limits, in one order; null before it has them. */
  traces(): { readonly ranges: ValueRange[]; readonly limits: ScaleLimits[] } | null;
  /** The box's top on the page. */
  boxTop(): number;
  /** What a press does where that is all it takes, and a drag that begins there is the plot's; else null. */
  tapped?(): (() => void) | null;
  /** Whether the wheel zooms without Ctrl or Cmd: a press in the plot came first. */
  wheelZooms(): boolean;
  /** Whether the scale takes no gesture or key: the values follow the data. */
  frozen(): boolean;
  /** A press on the scale: the plot's reading goes. */
  pressed(): void;
  /** Gives the traces `ranges`, in the order `traces` gives them, or with null their whole ranges. */
  set(ranges: readonly ValueRange[] | null, step: ScaleStep): void;
  /** A drag or a pinch that moved the values ended. */
  ended(): void;
  /** Fits the traces to the values they show. */
  fit(): void;
  /** A press that moved nothing, or Enter, where they do more than leave the scale or fit it. */
  press?(): void;
}

/** Two fingers one over the other at `ys` on a row's values, `ranges`: how each trace's stand once the two
 * have gone elsewhere, zoomed about the value that was between them, which goes where their middle
 * goes. The row's `top` and `height` and the fingers are in one box's pixels. */
export function valuePinch({ top, height }: { readonly top: number; readonly height: number }, inset: number, ys: readonly [number, number], ranges: readonly ValueRange[]): (to: readonly [number, number], limits: readonly ScaleLimits[]) => ValueRange[] {
  /** 0 at the values' foot, 1 at their top. */
  const between = ([a, b]: readonly [number, number]) => (top + height - inset - (a + b) / 2) / (height - 2 * inset);
  const apart = ([a, b]: readonly [number, number]) => Math.abs(a - b) || 1;
  return (to, limits) => moveEach(zoomEach(ranges, limits, between(ys), apart(ys) / apart(to)), limits, between(ys) - between(to));
}

/**
 * The scale over `row`'s labels. Ctrl or Cmd with the wheel zooms its values about the pointer, a
 * drag moves them, two fingers zoom them, and a double click fits them. Up and down move them,
 * plus and minus zoom, Enter fits, or does what a press does, and Home shows the whole range.
 */
export function valueScale(row: ScaleRow): HTMLElement {
  const s = Object.assign(document.createElement("div"), { className: "scale", tabIndex: 0 });
  s.setAttribute("role", "group");
  s.setAttribute("aria-roledescription", tr("scale"));
  /** Where `y`, in the box's pixels, sits in the row's values: 0 at its foot, 1 at its top. */
  const placeAt = (r: { top: number; height: number }, y: number) => (r.top + r.height - row.inset - y) / (r.height - 2 * row.inset);
  const pointers = new Map<number, number>();
  let drag: { y: number; ranges: ValueRange[] } | null = null;
  let pinch: ReturnType<typeof valuePinch> | null = null;
  let moved = false;
  const inBox = (): [number, number] => {
    const [a, b] = pointers.values();
    return [a - row.boxTop(), b - row.boxTop()];
  };
  // The plot's own handlers pan, select and place cursors: none of that from the scale.
  s.addEventListener("click", () => {
    if (!row.frozen()) row.tapped?.()?.();
  });
  s.addEventListener("pointerdown", (e) => {
    if (row.tapped?.()) return;
    e.stopPropagation();
    const r = row.place();
    const t = row.traces();
    if (e.button !== 0 || !r || !t) return;
    s.setPointerCapture(e.pointerId);
    pointers.set(e.pointerId, e.clientY);
    row.pressed();
    if (pointers.size === 2) {
      pinch = valuePinch(r, row.inset, inBox(), t.ranges);
      drag = null;
    } else if (pointers.size === 1) {
      drag = { y: e.clientY, ranges: t.ranges };
      s.classList.add("dragging");
    }
  });
  s.addEventListener("pointermove", (e) => {
    // A pointer passing over lights the row, through the plot's handlers.
    if (!pointers.has(e.pointerId)) return;
    e.stopPropagation();
    pointers.set(e.pointerId, e.clientY);
    const r = row.place();
    const t = row.traces();
    if (!r || !t) return;
    if (pinch && pointers.size === 2) {
      row.set(pinch(inBox(), t.limits), "gesture");
      moved = true;
    } else if (drag) {
      row.set(moveEach(drag.ranges, t.limits, (e.clientY - drag.y) / (r.height - 2 * row.inset)), "gesture");
      moved = true;
    }
  });
  const end = (e: PointerEvent) => {
    if (!pointers.delete(e.pointerId)) return;
    e.stopPropagation();
    // The finger left down after two moves nothing.
    if (pinch) drag = null;
    if (pointers.size < 2) pinch = null;
    if (pointers.size > 0) return;
    s.classList.remove("dragging");
    if (moved) row.ended();
    else if (e.type === "pointerup") row.press?.();
    moved = false;
  };
  s.addEventListener("pointerup", end);
  s.addEventListener("pointercancel", end);
  s.addEventListener("dblclick", (e) => {
    e.stopPropagation();
    row.fit();
  });
  s.addEventListener(
    "wheel",
    (e) => {
      // Without Ctrl or Cmd, before a press in the plot, the plot's handler moves along the
      // capture or says how to zoom.
      if (!(e.ctrlKey || e.metaKey || (row.wheelZooms() && !e.shiftKey))) return;
      const r = row.place();
      const t = row.traces();
      if (!r || !t) return;
      e.preventDefault();
      e.stopPropagation();
      const unit = e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? r.height : 1;
      row.set(zoomEach(t.ranges, t.limits, placeAt(r, e.clientY - row.boxTop()), Math.exp(e.deltaY * unit * 0.004)), "step");
    },
    { passive: false },
  );
  s.addEventListener("keydown", (e) => {
    // A frozen scale, which is no Tab stop, takes no key from a script that gave it the focus, the
    // plot's keys included.
    if (row.frozen()) {
      e.stopPropagation();
      return;
    }
    const t = row.traces();
    if (!t || browserKey(e)) return;
    // Up moves the trace up, as a drag up does: the values shown move down.
    if (e.key === "ArrowUp") row.set(moveEach(t.ranges, t.limits, e.shiftKey ? -0.5 : -0.125), "step");
    else if (e.key === "ArrowDown") row.set(moveEach(t.ranges, t.limits, e.shiftKey ? 0.5 : 0.125), "step");
    else if (e.key === "+" || e.key === "=") row.set(zoomEach(t.ranges, t.limits, 0.5, 1 / 1.6), "step");
    else if (e.key === "-" || e.key === "_" || e.key === "−") row.set(zoomEach(t.ranges, t.limits, 0.5, 1.6), "step");
    else if (e.key === "Enter") (row.press ?? row.fit).call(row);
    else if (e.key === "Home") row.set(null, "now");
    else return;
    e.preventDefault();
    e.stopPropagation();
  });
  return s;
}
