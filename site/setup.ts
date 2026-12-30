// What a capture on the Open page takes from a recording saved before, as the native viewer takes it
// (crates/viewer/src/setup.rs; testdata/view/setup.json): its channels' names, units and order,
// those it opens without, and its decoders, hidden or not. A channel is the capture's where the instrument has one
// name for both.

import type { Analysis } from "../web/src/annotations.ts";
import { decoders } from "./carry.ts";

/** The setup a recording holds. */
export interface Setup {
  /** The recording, as words name it. */
  readonly file: string;
  /** Its channels: the instrument's name for each, and an analog one's unit, null for a digital one. */
  readonly channels: readonly { readonly name: string; readonly sourceName: string; readonly unit: string | null }[];
  /** The channels it opens with, in their order; null for every one. */
  readonly shown: readonly string[] | null;
  readonly decoders: readonly Analysis[];
  /** The decoders it opens without a row, by their ids. */
  readonly hidden: readonly string[];
}

/** A channel of the capture that takes one: its own name, and the one its list gives it now. */
export interface Channel {
  readonly source: string;
  readonly name: string;
  readonly analog: boolean;
}

/** What a capture takes of a setup: every channel of it by its own name, in order, null given to one
 * the setup doesn't know, which is left out, the decoders reading them by those names, the ids of those hidden, and what
 * that comes to in words. */
export interface Taken {
  rows: { source: string; given: { name: string; unit: string | null; hidden: boolean } | null }[];
  decoders: Analysis[];
  hidden: string[];
  said: string;
}

const s = (n: number) => (n === 1 ? "" : "s");

/** What `capture` takes of `setup`, or why it takes nothing. */
export function takeSetup(setup: Setup, capture: readonly Channel[]): Taken | { refused: string } {
  const shown = (name: string) => setup.shown?.includes(name) ?? true;
  const first = (setup.shown ?? []).flatMap((name) => setup.channels.filter((c) => c.name === name));
  const matched: { at: Channel; as: Setup["channels"][number] }[] = [];
  for (const as of new Set([...first, ...setup.channels])) {
    const at = capture.find((c) => c.source === as.sourceName && c.analog === (as.unit !== null));
    if (at && !matched.some((m) => m.at === at)) matched.push({ at, as });
  }
  if (matched.length === 0) return { refused: `${setup.file} has none of this capture's channels, so nothing changed.` };
  const rest = capture.filter((c) => !matched.some((m) => m.at === c));
  // A name one of the rest has already stays with it.
  const free = (name: string) => rest.every((c) => c.name !== name);
  const on = decoders(setup.decoders, (name) => matched.find((m) => m.as.name === name)?.at.source);
  const hidden = matched.filter((m) => !shown(m.as.name)).length;
  const all = setup.decoders.length;
  const with_ = all === 0 ? "" : on.length === all ? `, with ${all} decoder${s(all)}` : `, with ${on.length} of its ${all} decoder${s(all)}`;
  const away = on.map((d) => d.id).filter((id) => setup.hidden.includes(id));
  const hidden_ = away.length === 0 ? "" : on.length === 1 ? ", hidden" : `, ${away.length} of them hidden`;
  const n = rest.length;
  const out = n === 0 ? "" : all === 0 ? `, the other ${n === 1 ? "one" : n} left out` : `, and the other ${n === 1 ? "channel" : `${n} channels`} left out`;
  const hides = hidden === 0 || hidden === matched.length ? "" : ` The file Save writes hides ${hidden} of ${n === 0 ? "them" : `the ${matched.length}`}.`;
  return {
    rows: [
      ...matched.map(({ at, as }) => ({ source: at.source, given: { name: free(as.name) ? as.name : at.source, unit: as.unit, hidden: !shown(as.name) } })),
      ...rest.map((c) => ({ source: c.source, given: null })),
    ],
    decoders: on,
    hidden: away,
    said: `${matched.length} of ${capture.length} channel${s(capture.length)} set up as in ${setup.file}${with_}${hidden_}${out}.${hides}`,
  };
}
