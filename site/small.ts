// A recording in small, wherever the page names one to open: its traces from end to end, and its
// length and channels. Read once it comes into sight, or close to it.

import { recordingInfo, TickwaveView, type RecordingInfo } from "tickwave";
import { SMALL } from "../web/src/elements/small-recording.ts";
import { formatBrief } from "../web/src/readouts.ts";
import { readingStep } from "../web/src/source.ts";
import { trN } from "../web/src/tr.ts";

/** What `smallRecording` gives. */
export const draw = (TickwaveView as unknown as { [SMALL](src: string, width: number, height: number): Promise<string | null> })[SMALL];

/** How far out of sight a recording is read, CSS px. */
const NEAR = "200px";

const near = new WeakMap<Element, () => void>();
const seen = new IntersectionObserver((entries) => {
  for (const { target, isIntersecting } of entries) {
    if (!isIntersecting) continue;
    seen.unobserve(target);
    near.get(target)?.();
  }
}, { rootMargin: NEAR });

/** How long a recording is and how many channels it has. */
export interface Brief {
  readonly length: string;
  readonly channels: number;
}

export const briefOf = (info: RecordingInfo): Brief => ({ length: formatBrief(info.length, info.timebase, readingStep(info)), channels: info.channels.length });

export const saidOf = ({ length, channels: n }: Brief): string => trN(n, "{length}, {n} channel", "{length}, {n} channels", { length, n });

/** A recording's length and channels. */
export const brief = (info: RecordingInfo): string => saidOf(briefOf(info));

/** Puts `png`, black on nothing, in `box`, in the page's ink. */
export function ink(box: HTMLElement, png: string): void {
  box.style.setProperty("--drawn", `url("${png}")`);
  box.classList.add("drawn");
}

/** Draws the recording at `src` in `box`, whose styles size it, once it is close to being seen.
 * `told` hears what it is, or what kept it from being read. */
export function sketch(box: HTMLElement, src: string, told: (info: RecordingInfo | null, error?: unknown) => void): void {
  near.set(box, () => {
    recordingInfo(src).then(async (info) => {
      told(info);
      const png = await draw(src, box.clientWidth, box.clientHeight).catch(() => null);
      if (png) ink(box, png);
    }, (e) => told(null, e));
  });
  seen.observe(box);
}
