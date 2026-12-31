// An annotation in words, as its card (card.ts) shows it.

import { isAgents, noteText, type Annotation } from "../annotations.ts";
import { formatInterval } from "../readouts.ts";
import { readingStep, type RecordingInfo } from "../source.ts";
import type { NoteShown } from "./card.ts";
import { tr } from "../tr.ts";

/** Note `a` of the recording `info`, which `measures` that; `removes` where the page can take it out
 * though a program wrote it. */
export function noteShown(a: Annotation, info: RecordingInfo, removes: boolean, measures: string | null): NoteShown {
  const time = (t: number) => formatInterval(t, info.timebase, readingStep(info));
  const heading = noteText(a) || a.id;
  const about = (
    [
      [tr("id"), a.id === heading ? null : a.id],
      [tr("kind"), a.kind],
      [tr("channels"), a.channels?.join(", ")],
      [tr("written by"), a.source],
    ] as const
  ).flatMap(([name, value]) => (value ? [[name, value] as const] : []));
  // Its `number` is in the heading (`noteText`).
  const figures = Object.entries(a.values ?? {}).filter(([name]) => name !== "number");
  return {
    id: a.id,
    own: a.source === null,
    removes: a.source === null || removes,
    again: a.source !== null && !isAgents(a.source),
    heading,
    when: [time(a.start), a.end !== null && a.end > a.start ? time(a.end - a.start) : null],
    span: { start: a.start, end: a.end ?? a.start, channels: a.channels ?? [] },
    text: a.text?.trim() || null,
    about: [...figures, ...about],
    measures,
  };
}
