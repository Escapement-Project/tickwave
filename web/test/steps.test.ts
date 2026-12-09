// The stepper's rules, from testdata/view/steps.json, which the native viewer's are held to too.

import { indexAnnotations, namedIndex, ofKind, stepCount, stepFrom, stepKinds, type Annotation } from "../src/annotations.ts";
import { runTable } from "./tables.ts";

interface Row {
  id: string;
  start: number;
  end: number | null;
  kind: string | null;
  ref?: string;
  source?: string;
}

/** A row's annotation, every field the stepper doesn't read empty. */
const annotation = (r: Row): Annotation => ({
  id: r.id,
  source: r.source ?? null,
  start: r.start,
  end: r.end,
  channels: null,
  label: null,
  kind: r.kind,
  text: null,
  measure: null,
  paint: null,
  values: null,
  ref: r.ref ?? null,
});

const ofKindIn = (list: readonly Row[], kind: string) => ofKind(indexAnnotations(list.map(annotation)), kind);
const placeOrNull = (i: number) => (i < 0 ? null : i);

runTable("steps", {
  kinds: (a) => stepKinds((a.list as Row[]).map(annotation), a.item),
  of_kind: (a) => ofKindIn(a.list, a.kind).map((x) => x.id),
  step: (a) => placeOrNull(stepFrom(ofKindIn(a.list, a.kind), a.at ?? -1, { start: a.view[0], end: a.view[1] }, a.by)),
  named: (a) => placeOrNull(namedIndex(ofKindIn(a.list, a.kind), a.item)),
  count: (a) => stepCount(a.at ?? -1, a.total),
});
