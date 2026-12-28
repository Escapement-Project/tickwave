// The item or the note selected, in full, in the shelf over a view's foot: its fields, parts and
// links, and its neighbours of the same kind. The words come from the decode worker's answer.

import type { ItemAt, Selected } from "../decode/protocol.ts";
import { CUT_WORDS } from "./ends.ts";
import { el, held } from "./dom.ts";
import { icon, iconButton, type IconName } from "./icons.ts";
import { Menu } from "./menu.ts";

/** An annotation as the details show it: its label, or its id where it has none, its time and text. */
export interface NoteShown {
  readonly id: string;
  readonly heading: string;
  readonly when: string;
  readonly text: string | null;
}

/** What the details ask of the view they stand in. */
export interface DetailsHost {
  /** What their menu stays inside: the view. */
  boundary(): Element | null;
  /** The mark and the name of analysis `analysis`. */
  analysis(analysis: number): { readonly icon: IconName; readonly name: string };
  /** Selects the item, bringing it into view where the window doesn't show it whole. */
  go(at: ItemAt): void;
  /** Selects the item a citation names, wherever it lies, bringing it into view. */
  follow(citation: string): void;
  /** Zooms the plot to the selected item, so its label shows. */
  frame(): void;
  /** Gives the focus back to the plot. */
  back(): void;
  copy(text: string): void;
  /** Shows the item's or the note's neighbour of the same kind, and whether it can. */
  step(which: "previous" | "next"): void;
  canStep(which: "previous" | "next"): boolean;
  /** Shuts the details. */
  shut(): void;
  /** Goes back to the list they were opened from. */
  toList(): void;
}

export const DETAILS_CSS = `
.details { display: flex; flex-direction: column; min-width: 0; min-height: 0; font-size: 13px; line-height: 18px; }
.details > .head { flex: none; display: flex; align-items: center; gap: 6px; height: 32px; padding: 0 10px 0 14px; }
.details > .head .what { display: flex; align-items: center; gap: 7px; min-width: 0; flex: 1 1 auto; white-space: nowrap; overflow: hidden; }
.details > .head .what b { font-size: 15px; font-weight: 600; }
.details > .head .what span { color: var(--ink-2, GrayText); overflow: hidden; text-overflow: ellipsis; }
.details .body { flex: 1 1 auto; min-height: 0; overflow-y: auto; scrollbar-width: thin; padding: 0 10px 8px 14px; }
.details .quiet, .details .note { color: var(--ink-2, GrayText); }
.details button.link { border: 0; padding: 0 2px; min-height: 0; background: none; font: inherit; color: inherit; cursor: pointer;
  text-decoration: underline; text-underline-offset: .2em; }
/* A link in a grid reads from its column's start, as the values beside it do, not from its middle. */
.details .grid > button.link { justify-self: start; text-align: start; }
/* A reader's link runs across the grid: its words name its role. */
.details .grid > button.link.whole { grid-column: 1 / -1; }
.details .heading { font-weight: 600; }
.details .words { margin: 6px 0; white-space: pre-line; overflow-wrap: anywhere; }
/* Why the track marks it, in the ink it marks it with. */
.details .marked { color: var(--attention-ink, CanvasText); }
.details .cite { display: flex; flex-wrap: wrap; gap: 2px 10px; align-items: center; }
.details .cite .citation { flex: 0 1 auto; min-width: 0; overflow-wrap: anywhere; }
.details .cite .menu-button { min-height: 22px; padding: 0 7px; }
.details dl, .details .grid { display: grid; grid-template-columns: max-content 1fr; gap: 0 12px; margin: 4px 0; }
.details dt { color: var(--ink-2, GrayText); }
.details dd { margin: 0; }
.details .elements { display: grid; grid-template-columns: max-content max-content 1fr; gap: 0 12px; }
.details details > summary { cursor: pointer; }
.details details > :not(summary) { margin-left: 14px; }
`;

interface Section {
  readonly key: string;
  readonly from: string;
  readonly el: HTMLElement;
}

export class Details {
  readonly el = el("section", "details");
  readonly #host: DetailsHost;
  readonly #what = el("div", "what");
  readonly #body = el("div", "body");
  readonly #list: HTMLButtonElement;
  readonly #steps: readonly [HTMLButtonElement, HTMLButtonElement];
  #selected: Selected | null = null;
  /** The note shown since an item was last selected, which stands in the item's place. */
  #note: NoteShown | null = null;
  /** Why nothing is selected, where a selection asked for found nothing: Rust's words. */
  #why: string | null = null;
  /** What they last showed, so an answer equal to it changes nothing the reader has open, and the
   * citation of the item they showed. */
  #shown = "";
  #shownCitation: string | null = null;
  /** The sections as last drawn, in order: each its key, what it was drawn from, and its element. */
  #sections: Section[] = [];
  readonly #menu: Menu;

  constructor(host: DetailsHost) {
    this.#host = host;
    this.el.setAttribute("part", "details");
    this.el.setAttribute("aria-label", "Selected");
    this.el.tabIndex = -1;
    this.#menu = new Menu(
      "selected",
      "More for the selected item",
      () => {
        const s = this.#selected;
        return [
          { label: "Copy the citation", disabled: !s, run: () => s && host.copy(s.citation) },
          { label: "Copy as text", disabled: !s, run: () => s && host.copy(s.text) },
          { label: "Zoom to it", gesture: "double-click", disabled: !s, run: () => host.frame() },
        ];
      },
      () => host.boundary(),
    );
    this.#menu.button.dataset.key = "menu";
    this.#list = iconButton("left", "Back to the list", "list", () => host.toList());
    this.#list.hidden = true;
    this.#steps = [iconButton("left", "Previous of its kind", "previous", () => host.step("previous")), iconButton("right", "Next of its kind", "next", () => host.step("next"))];
    const head = el("div", "head");
    head.append(this.#list, this.#what, ...this.#steps, iconButton("close", "Shut", "shut", () => host.shut()));
    this.el.append(head, this.#body, this.#menu.list);
  }

  /** Whether anything stands in them. */
  get full(): boolean {
    return this.#selected !== null || this.#note !== null || this.#why !== null;
  }

  /** The citation of the item selected, if any. */
  get citation(): string | null {
    return this.#selected?.citation ?? null;
  }

  /** Whether they show a note. */
  get noted(): boolean {
    return this.#note !== null;
  }

  shows(id: string): boolean {
    return this.#note?.id === id;
  }

  /** Where a list lies behind them, as on a phone, they say the way back to it. */
  set behind(list: boolean) {
    this.#list.hidden = !list;
  }

  setSelected(s: Selected | null, why: string | null): void {
    this.#selected = s;
    this.#why = s ? null : why;
    // Why an item asked for isn't there is said over a note, too.
    if (this.#why !== null) this.#note = null;
    if (JSON.stringify([s, this.#why]) !== this.#shown) this.render();
    this.steps();
  }

  /** The note shown on the plot, in the selected item's place, or none. */
  setNote(n: NoteShown | null): void {
    if (JSON.stringify(n) === JSON.stringify(this.#note)) return;
    this.#note = n;
    this.render();
  }

  /** The analyses as bound changed: the item's is at another place, or gone. */
  moved(place: (k: number) => number | null): void {
    this.#selected = this.#selected && moved(this.#selected, place);
    this.#shown = "";
    this.render();
  }

  empty(): void {
    this.#selected = this.#note = this.#why = null;
    this.#shown = "";
    this.render();
  }

  close(): void {
    this.#menu.close(false);
  }

  /** Previous and next as they can be pressed now. */
  steps(): void {
    const [previous, next] = this.#steps;
    const focused = (this.el.getRootNode() as ShadowRoot).activeElement;
    previous.disabled = !this.#host.canStep("previous");
    next.disabled = !this.#host.canStep("next");
    if (focused === previous && previous.disabled) (next.disabled ? this.el : next).focus({ preventScroll: true });
    else if (focused === next && next.disabled) (previous.disabled ? this.el : previous).focus({ preventScroll: true });
  }

  #head(): void {
    const [mark, name, kind]: [IconName, string, string] = this.#note ? ["notes", "Note", ""]
      : this.#selected ? [this.#host.analysis(this.#selected.analysis).icon, this.#host.analysis(this.#selected.analysis).name, this.#selected.kind]
      : ["find", "Not here", ""];
    const says = [mark, name, kind].join("\n");
    if (this.#what.dataset.says === says) return;
    this.#what.dataset.says = says;
    this.#what.replaceChildren(icon(mark), el("b", null, name), el("span", null, kind));
  }

  /** The control with the focus in the body, by its key, before the body is drawn again. */
  #focusedKey(): string | null {
    const active = (this.el.getRootNode() as ShadowRoot | Document).activeElement as HTMLElement | null;
    return active && this.#body.contains(active) ? (active.dataset.key ?? null) : null;
  }

  /** The focus back on the control of key `key`, drawn again; where it is gone, on the details,
   * rather than falling to the page. */
  #refocus(key: string | null): void {
    if (key === null) return;
    const again = [...this.#body.querySelectorAll<HTMLElement>("[data-key]")].find((e) => e.dataset.key === key);
    (again ?? this.el).focus({ preventScroll: true });
  }

  /** Drawn again. For the same item with the same sections, only those whose content changed are
   * drawn again, in place; otherwise all of it, afresh. The control the focus is on keeps it, by its
   * name, and for the same item, the sections the reader opened stay open, scrolled where they
   * were. */
  render(): void {
    const n = this.#note;
    const s = n ? null : this.#selected;
    this.#head();
    const same = s !== null && s.citation === this.#shownCitation;
    this.#shown = JSON.stringify([s, this.#why]);
    this.#shownCitation = s?.citation ?? null;
    const focused = this.#focusedKey();
    if (!s) {
      this.#sections = [];
      this.#menu.close(false);
      this.#body.replaceChildren(...(n ? noteBody(n) : this.#why === null ? [] : [el("p", "note", this.#why)]));
      this.#refocus(focused);
      return;
    }
    const sections = this.#sectionsOf(s);
    const was = this.#sections;
    if (same && was.length === sections.length && was.every((w, i) => w.key === sections[i].key && this.#body.contains(w.el))) {
      const active = (this.el.getRootNode() as ShadowRoot | Document).activeElement;
      let lost = false;
      this.#sections = sections.map((n, i) => {
        const w = was[i];
        if (n.from === w.from) return w;
        const e = n.draw();
        if (w.el instanceof HTMLDetailsElement && e instanceof HTMLDetailsElement) e.open = w.el.open;
        lost ||= active !== null && w.el.contains(active);
        w.el.replaceWith(e);
        return { key: n.key, from: n.from, el: e };
      });
      if (lost) this.#refocus(focused);
      return;
    }
    const opened = new Set(same ? [...this.#body.querySelectorAll<HTMLElement>("details[open] > summary")].map((e) => e.dataset.key) : []);
    const scrolled = same ? this.#body.scrollTop : 0;
    this.#sections = sections.map((n) => ({ key: n.key, from: n.from, el: n.draw() }));
    this.#body.replaceChildren(...this.#sections.map((n) => n.el));
    for (const summary of this.#body.querySelectorAll<HTMLElement>("details > summary")) {
      if (opened.has(summary.dataset.key)) (summary.parentElement as HTMLDetailsElement).open = true;
    }
    this.#body.scrollTop = scrolled;
    this.#refocus(focused);
  }

  /** The sections for `s`, in order: each its key, what it is drawn from, and how. */
  #sectionsOf(s: Selected): { readonly key: string; readonly from: string; readonly draw: () => HTMLElement }[] {
    const out: { key: string; from: string; draw: () => HTMLElement }[] = [
      { key: "heading", from: s.heading, draw: () => el("div", "heading", s.heading) },
      { key: "when", from: s.when, draw: () => el("div", "figures when", s.when) },
      { key: "status", from: s.status, draw: () => el("div", "status", s.status) },
    ];
    const { cut, marked, moreReaders: more } = s;
    if (cut) out.push({ key: "cut", from: cut, draw: () => held(CUT_WORDS[cut], Object.values(CUT_WORDS), "cut") });
    if (marked) out.push({ key: "marked", from: marked, draw: () => el("div", "marked", marked) });
    out.push({
      key: "cite",
      from: s.citation,
      draw: () => {
        const cite = el("div", "cite");
        cite.append(el("span", "quiet citation", s.citation), this.#menu.button);
        return cite;
      },
    });
    if (s.fields.length > 0) out.push({ key: "fields", from: JSON.stringify(s.fields), draw: () => fieldsOf(s.fields) });
    s.parts.forEach((p, i) => out.push({ key: `part ${i}`, from: JSON.stringify(p), draw: () => partOf(p) }));
    s.unknowns.forEach((u, i) => out.push({ key: `unknown ${i}`, from: u, draw: () => el("p", "quiet", u) }));
    if (s.links.length > 0 || s.readers.length > 0) out.push({ key: "links", from: JSON.stringify([s.links, s.readers]), draw: () => this.#links(s) });
    if (more) out.push({ key: "more", from: more, draw: () => el("p", "quiet", more) });
    // Last, so it moves nothing when it goes.
    if (s.reading) out.push({ key: "reading", from: "", draw: () => el("p", "note", "Still reading the decode: its neighbours and readers may be missing.") });
    return out;
  }

  #links(s: Selected): HTMLElement {
    const g = el("div", "grid links");
    for (const l of s.links) {
      g.append(el("span", "quiet", l.role));
      const target = l.target;
      // The item by name where the decode holds it, its citation on hover.
      const named = l.name === null ? el("span", "figures", l.citation) : el("span", null, l.name);
      named.title = l.citation;
      if (!target) {
        g.append(named);
        continue;
      }
      const b = el("button", "link");
      b.append(named);
      b.dataset.key = `link ${l.role} ${l.citation}`;
      b.type = "button";
      // One the window's decode doesn't hold says no start: looked for by its citation.
      b.addEventListener("click", () => (target.start === null ? this.#host.follow(l.citation) : this.#host.go(target)));
      g.append(b);
    }
    // Each item that reads it, by its title, which names how; selecting it shows its fields.
    for (const r of s.readers) {
      const b = el("button", "link whole", r.title);
      b.dataset.key = `reader ${r.title}`;
      b.type = "button";
      b.title = r.fields.map(([n, v]) => `${n}: ${v}`).join("\n");
      b.addEventListener("click", () => this.#host.go(r.at));
      g.append(b);
    }
    return g;
  }
}

function noteBody(n: NoteShown): HTMLElement[] {
  const out = [el("div", "heading", n.heading), el("div", "figures when", n.when)];
  if (n.text) out.push(el("p", "words", n.text));
  if (n.id !== n.heading) out.push(el("div", "quiet citation", n.id));
  return out;
}

function fieldsOf(fields: readonly (readonly [string, string])[]): HTMLElement {
  const dl = el("dl", null);
  for (const [name, value] of fields) dl.append(el("dt", null, name), el("dd", "figures", value));
  return dl;
}

function partOf(p: Selected["parts"][number]): HTMLElement {
  const d = el("details", "part");
  const summary = el("summary", "figures", p.title);
  summary.dataset.key = `part ${p.title}`;
  d.append(summary);
  if (p.when) d.append(el("div", "figures", p.when));
  if (p.driver) d.append(el("div", "quiet", `driven by ${p.driver}`));
  if (p.elements.length > 0) {
    const g = el("div", "elements");
    for (const [n, value, at] of p.elements) g.append(el("span", "quiet", String(n)), el("span", "figures", value), el("span", "quiet", at));
    d.append(g);
  }
  if (p.more > 0) d.append(el("div", "quiet", `and ${p.more} more`));
  return d;
}

/** `s` with each analysis it names at `place` of its place: none where its own is left out, and
 * no target where a link's is. */
function moved(s: Selected, place: (k: number) => number | null): Selected | null {
  const analysis = place(s.analysis);
  if (analysis === null) return null;
  const at = (a: ItemAt | null): ItemAt | null => {
    const k = a && place(a.analysis);
    return a && k !== null ? { ...a, analysis: k } : null;
  };
  return {
    ...s,
    analysis,
    links: s.links.map((l) => ({ ...l, target: at(l.target) })),
    readers: s.readers.flatMap((r) => {
      const to = at(r.at);
      return to ? [{ ...r, at: to }] : [];
    }),
    previous: at(s.previous),
    next: at(s.next),
  };
}
