// The menu that a right click, the menu's key and a long press open on the plot: of the item or the
// note there, else of A to B where the point lies between them, and with the full tools of the row
// under it.

import { noteText, type Annotation } from "../annotations.ts";
import type { ItemAt, Selected } from "../decode/protocol.ts";
import type { Picked } from "../render/decoded.ts";
import type { Plot } from "../render/plot.ts";
import { isAbort } from "../source.ts";
import { forPage, itemOf, ItemMenu, type ItemMenuHost } from "./item-menu.ts";
import { ContextMenu, placeAt, type MenuItem, type Point } from "./menu.ts";
import { tr } from "../tr.ts";

export interface PlotMenusHost extends ItemMenuHost {
  plot(): Plot;
  readonly plotBox: HTMLElement;
  readonly root: ShadowRoot;
  /** What the decode says of an item known by its place alone. */
  select(item: Pick<ItemAt, "analysis" | "key">): Promise<Selected | null>;
  /** The item or the note's id selected, which a key's menu is of. */
  picked(): Picked | string | null;
  note(id: string): Annotation | null;
  /** Opens note `a` to be changed, or where a program wrote it begins one about it; null where the
   * reader can't write any. */
  edit(a: Annotation): MenuItem | null;
  /** Whether note `id` is only in the page yet. */
  added(id: string): boolean;
  /** From A to B, how long that is, and what can be done with it; null where nothing takes it. */
  stretch(): { readonly start: number; readonly end: number; readonly lasts: string; items(): readonly MenuItem[] } | null;
  /** What row `row` has, under its name, asked for at the plot's `x`; nothing where the view is for
   * reading. */
  row(row: number, x: number): readonly MenuItem[];
  /** What the row of analysis `k` has, under its name; nothing where the view is for reading. */
  decoder(k: number): readonly MenuItem[];
  /** What lays every note of `kind` over the others; null for nothing. */
  layNotes(kind: string): MenuItem | null;
  /** The plot's own place of a point on screen: over what is kept in sight, of what that shows. */
  local(at: Point): Point;
  /** The menu opens under a finger, whose press is no other gesture. */
  taken(): void;
  /** It shut. */
  shut(): void;
  fail(e: unknown): void;
}

export class PlotMenus {
  readonly #host: PlotMenusHost;
  readonly item: ItemMenu;
  readonly #menu: ContextMenu;

  constructor(host: PlotMenusHost) {
    this.#host = host;
    this.item = new ItemMenu(host);
    this.#menu = new ContextMenu(tr("What is here"), () => host.boundary());
    this.item.onShut = this.#menu.onShut = () => host.shut();
    host.root.append(this.item.list, this.#menu.list);
  }

  /** Whether there is one at a point on screen, or for a key of what is selected: opened. */
  open(at: Point | null): boolean {
    const { plotBox } = this.#host;
    const plot = this.#host.plot();
    const from = plotBox.getBoundingClientRect();
    const on = at && this.#host.local(at);
    const hit = on && plot.layout ? plot.hit(on.x, on.y) : null;
    const picked = at ? (hit?.area === "track" ? hit.box : hit?.area === "lane" ? (hit.note?.id ?? null) : null) : this.#host.picked();
    const stretch = picked === null ? this.#stretchAt(on && on.x) : null;
    const row = hit?.area === "row" ? this.#host.row(hit.row, on!.x) : hit?.area === "track" && !hit.box ? this.#host.decoder(hit.analysis) : [];
    if (picked === null && !stretch && row.length === 0) return false;
    this.#host.taken();
    const back = () => plotBox.focus({ preventScroll: true });
    if (typeof picked === "string") this.ofNote(picked, at ?? placeAt(plotBox), back);
    else if (picked) {
      const drawn = at ? null : plot.boxOf(picked);
      void this.ofItem(picked, at ?? (drawn ? { x: from.left + Math.max(0, drawn.x0), y: from.top + drawn.y1 } : placeAt(plotBox)), back);
    } else if (stretch) this.#menu.openAt(at ?? placeAt(plotBox), tr("A to B, {length}", { length: stretch.lasts }), [...stretch.items(), ...row], back);
    else this.#ofRow(row, at!, back);
    return true;
  }

  /** That of a row alone, asked for at its name; false where it has none. */
  ofRow(items: readonly MenuItem[], at: Point, back: () => void): boolean {
    if (items.length === 0) return false;
    this.#host.taken();
    this.#ofRow(items, at, back);
    return true;
  }

  #ofRow([first, ...rest]: readonly MenuItem[], at: Point, back: () => void): void {
    const { of, ...item } = first;
    this.#menu.openAt(at, of!, [item, ...rest], back);
  }

  /** That of an item known by its place alone, once the decode has said what it is. */
  async ofItem(item: Pick<ItemAt, "analysis" | "key">, at: Point, back: () => void): Promise<void> {
    try {
      const s = await this.#host.select(item);
      if (s) this.item.open(itemOf(s), at, back);
    } catch (e) {
      if (!isAbort(e)) this.#host.fail(e);
    }
  }

  ofNote(id: string, at: Point, back: () => void): void {
    const h = this.#host;
    const note = h.note(id);
    if (!note) return;
    const edit = h.edit(note);
    const lay = note.kind === null ? null : h.layNotes(note.kind);
    const heading = noteText(note) || id;
    this.#menu.openAt(at, heading, [
      ...(edit ? [edit] : []),
      ...(lay ? [lay] : []),
      { label: tr("Copy its id"), run: () => h.copy(id) },
      {
        label: tr("Copy for a page"),
        title: tr("As a phrase that shows the note beside a page's text"),
        disabled: h.added(id),
        why: tr("Save the notes first"),
        run: () => h.copy(forPage(h.files(), id, heading)),
      },
    ], back);
  }

  /** A to B, where the plot's `x` lies between them, or for a key null. */
  #stretchAt(x: number | null): ReturnType<PlotMenusHost["stretch"]> {
    const plot = this.#host.plot();
    const s = plot.layout ? this.#host.stretch() : null;
    if (!s || x === null) return s;
    const { plotLeft, plotRight } = plot.layout!;
    return x >= plotLeft && x <= plotRight && x >= plot.xAt(s.start) && x <= plot.xAt(s.end) ? s : null;
  }
}
