// A recording cut off before its end, finished here as `tickwave repair` finishes it: the reader gets
// a copy, and the file stays as it is.

import type { RecordingInfo } from "tickwave";
import type { Repaired } from "../web/src/convert/protocol.ts";
import { formatInterval } from "../web/src/readouts.ts";
import { readingStep } from "../web/src/source.ts";
import { RECORDING } from "./files.ts";

/** A copy of a recording cut off, finished, and what it lacks or carries, a line each. */
export interface Mended {
  readonly copy: File;
  readonly said: readonly string[];
}

/** What the copy of the recording `name` is called, without .tickwave. */
export const copyOf = (name: string) => `${name.replace(RECORDING, "")}-repaired`;

/** The copy of `file` that `repaired` makes. */
export const mended = (file: File, { keep, tail, said }: Repaired): Mended => ({ copy: new File([file.slice(0, keep), tail], `${copyOf(file.name)}.tickwave`), said });

/** How far what is left of a recording goes. */
export const upTo = (info: RecordingInfo) => formatInterval(info.length, info.timebase, readingStep(info));
