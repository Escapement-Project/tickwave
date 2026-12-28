// The menu of a decoded item, which a right click, the menu's key and a long press open on its box
// on the plot, on its row in a list and on its card's heading: copying it as a value, a citation, as
// text or for a page, zooming to it, and on an error, whether the reader expects it.

import type { ErrorOf, GroupKey, ItemAt, Selected } from "../decode/protocol.ts";
import { escapeHtml } from "../escape.ts";
import { ContextMenu, type MenuItem, type Point } from "./menu.ts";

/** What a menu copies of an item, and where the item is. */
export interface ItemOf {
  readonly at: ItemAt;
  readonly heading: string;
  readonly citation: string;
  readonly text: string;
  readonly error: ErrorOf | null;
}

/** An error's entry: which errors it has the reader expect, or count again. */
const expecting = (e: ErrorOf, expect: ItemMenuHost["expect"]): MenuItem => ({
  label: e.expected ? "Count these as errors again" : "Expect these",
  gesture: e.says,
  title: e.expected ? "They are errors again, in the list, on the plot and at the foot." : "They are no errors any more: no list has them, and nothing marks them.",
  run: () => expect(e.of, !e.expected),
});

export const itemOf = (s: Selected): ItemOf => ({
  at: { analysis: s.analysis, key: s.key, start: s.start, end: s.end, frameEnd: s.frameEnd },
  heading: s.heading,
  citation: s.citation,
  text: s.text,
  error: s.error,
});

export interface ItemMenuHost {
  boundary(): Element | null;
  copy(text: string): void;
  /** Zooms the plot to the item. */
  frame(at: ItemAt): void;
  expect(of: GroupKey, expects: boolean): void;
  /** The recording as another page names it, and its sidecar where that isn't in the recording. */
  files(): { readonly src: string; readonly annotations: string | null };
  /** Whether the sidecar has analysis `id`: one that the reader added isn't in it yet. */
  inSidecar(id: string): boolean;
}

/** `words` as a phrase of a page that shows the item `citation` names. */
export function forPage(files: ReturnType<ItemMenuHost["files"]>, citation: string, words: string): string {
  const attr = (name: string, value: string) => ` ${name}="${escapeHtml(value)}"`;
  const annotations = files.annotations === null ? "" : attr("annotations", files.annotations);
  return `<tickwave-ref${attr("src", files.src)}${annotations}${attr("annotation", citation)}>${escapeHtml(words)}</tickwave-ref>`;
}

export class ItemMenu {
  readonly #host: ItemMenuHost;
  readonly #menu: ContextMenu;

  constructor(host: ItemMenuHost) {
    this.#host = host;
    this.#menu = new ContextMenu("Item", () => host.boundary());
  }

  get list(): HTMLElement {
    return this.#menu.list;
  }

  /** Opens over `of` at a point on screen, `back` giving the focus back. */
  open(of: ItemOf, at: Point, back: () => void): void {
    const h = this.#host;
    const saved = h.inSidecar(of.citation.split("/")[0]);
    const { error } = of;
    this.#menu.openAt(at, of.heading, [
      { label: "Copy its value", run: () => h.copy(of.heading) },
      { label: "Copy the citation", run: () => h.copy(of.citation) },
      { label: "Copy as text", run: () => h.copy(of.text) },
      {
        label: "Copy for a page",
        title: "As a phrase that shows the item beside a page's text",
        disabled: !saved,
        why: "Save the decoders first",
        run: () => h.copy(forPage(h.files(), of.citation, of.heading)),
      },
      { label: "Zoom to it", gesture: "double-click", run: () => h.frame(of.at) },
      ...(error ? [expecting(error, (group, expects) => h.expect(group, expects))] : []),
    ], back);
  }
}
