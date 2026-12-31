// The menu of a decoded item or a note, which a right click, the menu's key and a long press open
// where it is on the plot, on its row in a list and on its card's heading: copying it as a value, a
// citation, as text or for a page, zooming to it, a note on it, and on an error, whether the reader expects it.

import type { ErrorOf, GroupKey, ItemAt, Selected } from "../decode/protocol.ts";
import { channelsText } from "../attributes.ts";
import { escapeHtml } from "../escape.ts";
import { ContextMenu, type MenuItem, type Point } from "./menu.ts";
import { tr } from "../tr.ts";

/** What a menu copies of an item, and where the item is. */
export interface ItemOf {
  readonly at: ItemAt;
  readonly heading: string;
  readonly citation: string;
  readonly text: string;
  readonly error: ErrorOf | null;
}

/** An error's entry: which errors it has the reader expect, or count again. */
const expecting = (e: ErrorOf, expect: (of: GroupKey, expects: boolean) => void): MenuItem => ({
  label: e.expected ? tr("Count these as errors again") : tr("Expect these"),
  gesture: e.says,
  title: e.expected ? tr("They are errors again, in the list, on the plot and at the foot.") : tr("They are no errors any more: no list has them, and nothing marks them."),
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
  /** Begins a note about the item; null where the reader can't write one. */
  write(): ((at: ItemAt) => void) | null;
  /** What has errors expected or counted again; null where the view is for reading. */
  expect(): ((of: GroupKey, expects: boolean) => void) | null;
  /** The recording as another page names it, and its sidecar where that isn't in the recording. */
  files(): { readonly src: string; readonly annotations: string | null };
  /** What lays every item of its kind over the others; null for nothing. */
  lay(at: ItemAt): MenuItem | null;
  /** Whether the sidecar has analysis `id`: one that the reader added isn't in it yet. */
  inSidecar(id: string): boolean;
}

type Files = ReturnType<ItemMenuHost["files"]>;

const attr = (name: string, value: string) => ` ${name}="${escapeHtml(value)}"`;
const attributes = (files: Files) => attr("src", files.src) + (files.annotations === null ? "" : attr("annotations", files.annotations));

/** `words` as a phrase of a page that shows the item `citation` names. */
export function forPage(files: Files, citation: string, words: string): string {
  return `<tickwave-ref${attributes(files)}${attr("annotation", citation)}>${escapeHtml(words)}</tickwave-ref>`;
}

/** A view of the recording that opens on `window`, in ticks, with the rows of `channels`. */
export function viewForPage(files: Files, [start, end]: readonly [number, number], channels: readonly string[]): string {
  return `<tickwave-view${attributes(files)}${attr("window", `${start} ${end}`)}${attr("channels", channelsText(channels))}></tickwave-view>`;
}

/** A file's name as an address of one beside the page: "#", "?" and "%" are characters of it. */
export function addressOf(name: string): string {
  return encodeURIComponent(name).replace(/[!'()*]/g, (c) => `%${c.charCodeAt(0).toString(16).toUpperCase()}`);
}

export class ItemMenu {
  readonly #host: ItemMenuHost;
  readonly #menu: ContextMenu;

  constructor(host: ItemMenuHost) {
    this.#host = host;
    this.#menu = new ContextMenu(tr("Item"), () => host.boundary());
  }

  set onShut(told: () => void) {
    this.#menu.onShut = told;
  }

  get list(): HTMLElement {
    return this.#menu.list;
  }

  /** Opens over `of` at a point on screen, `back` giving the focus back. */
  open(of: ItemOf, at: Point, back: () => void): void {
    const h = this.#host;
    const [id] = of.citation.split("/");
    const saved = h.inSidecar(id);
    const lay = h.lay(of.at);
    const { error } = of;
    const [write, expect] = [h.write(), h.expect()];
    this.#menu.openAt(at, of.heading, [
      { label: tr("Copy its value"), run: () => h.copy(of.heading) },
      { label: tr("Copy the citation"), run: () => h.copy(of.citation) },
      { label: tr("Copy as text"), run: () => h.copy(of.text) },
      {
        label: tr("Copy for a page"),
        title: tr("As a phrase that shows the item beside a page's text"),
        disabled: !saved,
        why: tr("Save the decoders first"),
        run: () => h.copy(forPage(h.files(), of.citation, of.heading)),
      },
      { label: tr("Zoom to it"), gesture: tr("double-click"), run: () => h.frame(of.at) },
      ...(write ? [{ label: tr("Note this…"), run: () => write(of.at) }] : []),
      ...(lay ? [lay] : []),
      ...(error && expect ? [expecting(error, expect)] : []),
    ], back);
  }
}
