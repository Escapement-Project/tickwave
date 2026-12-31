// The Open page's address with a recording in it: what the page's own address and Send's link name,
// and the native viewer's Open in the browser, held to the same rows of testdata/view/link.json.

/** What an address of the Open page names, each by its name there. */
export interface Linked {
  /** The recording's address, and its sidecar's. */
  readonly src: string;
  readonly annotations?: string | null;
  /** The annotation it opens at, by its id, or the decoded item, by its citation. */
  readonly annotation?: string | null;
  readonly window?: string | null;
  readonly cursors?: string | null;
  /** Where Save puts the sidecar, the page served by `tickwave open`. */
  readonly save?: string | null;
  readonly persistence?: string | null;
  /** The modules of decoders the page loads, those that `tickwave open` serves. */
  readonly modules?: readonly string[];
}

/** `linked` as the query of the Open page's address: what it has none of is left out. */
export function linkQuery(linked: Linked): URLSearchParams {
  const named = (["src", "annotations", "annotation", "window", "cursors", "save", "persistence"] as const).flatMap((name) => {
    const value = linked[name];
    return value ? [[name, value]] : [];
  });
  return new URLSearchParams([...named, ...(linked.modules ?? []).map((module) => ["module", module])]);
}

/** A stretch as an address's `window` names it: its ends in whole ticks. */
export function stretch({ start, end }: { start: number; end: number }): string {
  return `${Math.round(start)} ${Math.round(end)}`;
}

/** Cursors A and B as an address's `cursors` names them, in whole ticks; null where neither is
 * placed. One alone is A there. */
export function cursorsText({ a, b }: { a: number | null; b: number | null }): string | null {
  return [a, b].filter((t) => t !== null).map(Math.round).join(" ") || null;
}
