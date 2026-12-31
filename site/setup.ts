// What a capture on the Open page takes from a recording saved before, as the native viewer takes it
// (crates/viewer/src/setup.rs; testdata/view/setup.json): its channels' names, units and order,
// those it opens without, and its decoders, hidden or not. A channel is the capture's where the instrument has one
// name for both.

import type { Analysis } from "../web/src/annotations.ts";
import { tr, trN } from "../web/src/tr.ts";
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

/** What `capture` takes of `setup`, or why it takes nothing. */
export function takeSetup(setup: Setup, capture: readonly Channel[]): Taken | { refused: string } {
  const shown = (name: string) => setup.shown?.includes(name) ?? true;
  const first = (setup.shown ?? []).flatMap((name) => setup.channels.filter((c) => c.name === name));
  const matched: { at: Channel; as: Setup["channels"][number] }[] = [];
  for (const as of new Set([...first, ...setup.channels])) {
    const at = capture.find((c) => c.source === as.sourceName && c.analog === (as.unit !== null));
    if (at && !matched.some((m) => m.at === at)) matched.push({ at, as });
  }
  if (matched.length === 0) return { refused: tr("{file} has none of this capture's channels, so nothing changed.", { file: setup.file }) };
  const rest = capture.filter((c) => !matched.some((m) => m.at === c));
  // A name one of the rest has already stays with it.
  const free = (name: string) => rest.every((c) => c.name !== name);
  const on = decoders(setup.decoders, (name) => matched.find((m) => m.as.name === name)?.at.source);
  const hidden = matched.filter((m) => !shown(m.as.name)).length;
  const all = setup.decoders.length;
  const with_ = all === 0 ? "" : on.length === all ? trN(all, ", with {n} decoder", ", with {n} decoders", { n: all }) : trN(all, ", with {n} of its {all} decoder", ", with {n} of its {all} decoders", { n: on.length, all });
  const away = on.map((d) => d.id).filter((id) => setup.hidden.includes(id));
  const hidden_ = away.length === 0 ? "" : on.length === 1 ? tr(", hidden") : trN(away.length, ", {n} of them hidden", { n: away.length });
  const n = rest.length;
  const out = n === 0 ? "" : all === 0 ? trN(n, ", the other one left out", ", the other {n} left out", { n }) : trN(n, ", and the other channel left out", ", and the other {n} channels left out", { n });
  const setUp = trN(capture.length, "{matched} of {of} channel set up as in {file}{with}{away}{out}.", "{matched} of {of} channels set up as in {file}{with}{away}{out}.", { matched: matched.length, of: capture.length, file: setup.file, with: with_, away: hidden_, out });
  let hides = "";
  if (hidden > 0 && hidden < matched.length) {
    const given = { n: hidden, matched: matched.length };
    const says = n === 0 ? trN(hidden, "The file Save writes hides {n} of them.", { n: hidden }) : trN(hidden, "The file Save writes hides {n} of the {matched}.", given);
    hides = ` ${says}`;
  }
  return {
    rows: [
      ...matched.map(({ at, as }) => ({ source: at.source, given: { name: free(as.name) ? as.name : at.source, unit: as.unit, hidden: !shown(as.name) } })),
      ...rest.map((c) => ({ source: c.source, given: null })),
    ],
    decoders: on,
    hidden: away,
    said: `${setUp}${hides}`,
  };
}
