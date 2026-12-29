// The errors a reader expects, as a sidecar's [view] table says them (ANNOTATIONS.md, "The stored
// view") and as a decode takes them.

import type { StoredView } from "./annotations.ts";
import type { Expected } from "./decode/protocol.ts";

/** Those that `view` says are expected. */
export const expectedIn = (view: StoredView | null | undefined): Expected => [
  ...(view?.expected ?? []).map((words) => ({ words })),
  ...(view?.expected_kinds ?? []).map(([analysis, kind]) => ({ kind: { analysis, kind } })),
];

/** The table's two lists for `all`. */
export const expectedAs = (all: Expected): { expected: string[]; expected_kinds: string[] } => ({
  expected: all.flatMap((e) => ("words" in e ? [e.words] : [])),
  expected_kinds: all.flatMap((e) => ("kind" in e ? [`${e.kind.analysis}/${e.kind.kind}`] : [])),
});

/** The same for the same errors, whatever order they are in. */
export const expectedKey = (all: Expected): string => {
  const { expected, expected_kinds } = expectedAs(all);
  return JSON.stringify([expected.sort(), expected_kinds.sort()]);
};
