// Where a row stands among the others, and the entries of its sheet that say otherwise.

import type { MenuItem } from "./menu.ts";
import type { Entry } from "./sheet.ts";
import { tr } from "../tr.ts";

export interface RowPlace {
  /** Whether it has anywhere to go up or down, among those of its own standing. */
  readonly up: boolean;
  readonly down: boolean;
  /** Whether it stays in sight while the others scroll; null where rows can't be kept so. */
  readonly kept: boolean | null;
  move(by: -1 | 1): void;
  keep(on: boolean): void;
}

/** What takes a row away, `hide`; null for the only one. */
export const hides = (hide: (() => void) | null): MenuItem => ({ label: tr("Hide it"), title: tr("+ Row brings it back"), disabled: hide === null, why: tr("the only row"), run: () => hide?.() });

/** `after` is told once one has moved it. */
export function placeEntries(place: RowPlace | null, after: () => void): readonly Entry[] {
  if (!place) return [];
  const { up, down, kept } = place;
  const does = (what: () => void) => () => {
    what();
    after();
  };
  return [
    { id: "row-up", icon: "up", label: tr("Move up"), disabled: !up, run: does(() => place.move(-1)) },
    { id: "row-down", icon: "lower", label: tr("Move down"), disabled: !down, run: does(() => place.move(1)) },
    ...(kept === null ? [] : [{ id: "row-keep", icon: "pin", label: kept ? tr("Let it scroll with the rest") : tr("Keep it at the top"), run: does(() => place.keep(!kept)) } as const]),
  ];
}
