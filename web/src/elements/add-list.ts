// What `+ Row` drops down: a list, filtered as the reader types, of what is hidden and of the decoders
// and presets, those first that the recording's channels are named for; and under it the
// rows that come from elsewhere: those the page makes, and a decoder from a module.

import type { Analysis } from "../annotations.ts";
import type { Analyses, AnalysisInfo, Ranked, SettingInfo } from "../decode/protocol.ts";
import type { Names } from "../render/names.ts";
import { el, keep } from "./dom.ts";
import { decoderIcon, icon, type IconName } from "./icons.ts";
import { putEntries, type Entry } from "./sheet.ts";
import { tr, trN } from "../tr.ts";

export interface AddListHost {
  analyses(): Analyses | null;
  /** Why no decoder can be added, in place of the decoders. */
  cannot(): string | null;
  /** `choices` ranked against `typed`, as every filtered list ranks them. */
  rank(typed: string, choices: readonly string[]): Promise<Ranked>;
  /** Loads the decoders of a WASM module for the page's recordings: their names, once this one's
   * analyses have them, or a rejection with why it gives none. */
  load(module: File): Promise<readonly string[]>;
  /** What each channel is called, by its recorded name. */
  readonly names: Names;
  /** The channels that have no row now, by their recorded names, and giving one its row back. */
  hidden(): readonly string[];
  show(...channels: readonly string[]): void;
  /** The decoders that have none, and giving one its row back. */
  hiddenDecoders(): readonly AnalysisInfo[];
  showDecoder(id: string): void;
  /** The rows the page can add. */
  more(): readonly Entry[];
}

/** What can be added, as the list offers it: its words, and what picking it opens. */
export interface Addable {
  /** Stays the same while what it adds does, so a recent pick is found again. */
  readonly id: string;
  readonly icon: IconName;
  readonly label: string;
  /** The whole of a channel's name that `label` shortens: it finds the choice too. */
  readonly whole?: string;
  readonly hint?: string;
  readonly tables: readonly Analysis[];
  readonly settings: readonly (readonly SettingInfo[])[];
  /** Brings back what is hidden, in place of a form. */
  readonly back?: () => void;
}

/** A choice in the list: what it adds, and the characters of its words the filter matched. */
interface Shown {
  readonly add: Addable;
  readonly matched: readonly number[];
}

/** The picks made on this page, the latest first: first among the decoders while nothing is typed. */
const recent: string[] = [];
const RECENT_AT_MOST = 3;

export const ADD_LIST_CSS = `
.decoder-dialog .adding { display: flex; flex-direction: column; gap: 12px; }
.decoder-dialog .adding > * { flex: none; }
.decoder-dialog .options { display: grid; align-content: start; flex: 0 1 auto; margin: 0 -8px; max-height: 20em; overflow-y: auto; overscroll-behavior: contain; scrollbar-width: thin; }
.decoder-dialog .options.waiting { height: 20em; }
.decoder-dialog [role=option] { display: flex; align-items: center; gap: 9px; min-height: 28px; padding: 2px 8px; border-radius: 6px; cursor: pointer; }
.decoder-dialog [role=option].lit, .decoder-dialog .entries .lit { background: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); }
.decoder-dialog [role=option] .ic { color: var(--ink-2, GrayText); }
.decoder-dialog [role=option] .matched { text-decoration: underline; text-underline-offset: .2em; }
.decoder-dialog [role=option] .aside { margin-left: auto; padding-left: 12px; text-align: right; color: var(--ink-2, GrayText); }
.decoder-dialog .options .none { padding: 3px 8px; color: var(--ink-2, GrayText); }
@media (max-width: 640px) { .decoder-dialog [role=option] { min-height: 42px; } }
`;

export class AddList {
  readonly el = el("div", "adding");
  readonly field = el("input", "find");
  readonly #host: AddListHost;
  readonly #pick: (add: Addable) => void;
  readonly #shut: () => void;
  readonly #options = el("div", "options");
  readonly #others = el("div", "entries");
  readonly #status = el("div", "status");
  readonly #modules: HTMLInputElement;
  #shown: readonly Shown[] = [];
  #lit = 0;
  /** The best match among the ways under the list, where nothing in the list is one: Enter takes it. */
  #way: Entry | null = null;
  #asked = 0;
  /** Settles once the list shows the choices for what is typed. */
  #filtering: Promise<void> = Promise.resolve();
  /** The analyses the choices were made from. */
  #offered: Analyses | null = null;

  /** `pick` is handed what opens a form; `shut` puts the list away. */
  constructor(host: AddListHost, pick: (add: Addable) => void, shut: () => void) {
    [this.#host, this.#pick, this.#shut] = [host, pick, shut];
    const { field } = this;
    Object.assign(field, { type: "text", spellcheck: false, autocomplete: "off", placeholder: tr("I2C, CAN, a hidden channel") });
    const said = { role: "combobox", "aria-label": tr("Find a decoder, a preset or a hidden channel"), "aria-autocomplete": "list", "aria-expanded": "true", "aria-controls": "decoder-dialog-options", part: "decoder-dialog-find" };
    for (const [name, value] of Object.entries(said)) field.setAttribute(name, value);
    field.addEventListener("input", () => this.#filter());
    field.addEventListener("keydown", (e) => this.#keys(e));
    const list = { id: "decoder-dialog-options", role: "listbox", "aria-label": tr("What can be added"), part: "decoder-dialog-options" };
    for (const [name, value] of Object.entries(list)) this.#options.setAttribute(name, value);
    this.#status.setAttribute("aria-live", "polite");
    this.#modules = this.#moduleField();
    this.el.append(field, this.#options, this.#status, this.#others);
  }

  /** As it opens: nothing typed. */
  begin(): void {
    this.field.value = "";
    this.#say("");
    [this.#shown, this.#way] = [[], null];
    this.#fill();
    this.#filter();
  }

  /** The decode holds others, which change what can be added. */
  refresh(): void {
    if (this.#host.analyses() !== this.#offered) this.#filter(this.#shown[this.#lit]?.add.id);
  }

  #addable(): Addable[] {
    const none = { tables: [], settings: [] };
    const channels = this.#host.hidden();
    const hidden = channels.map((c): Addable => {
      const { shown, whole } = this.#host.names.of(c);
      return { id: `channel ${c}`, icon: "wave", label: shown, whole, hint: tr("hidden now"), back: () => this.#host.show(c), ...none };
    });
    if (channels.length > 1) hidden.unshift({ id: "channels", icon: "wave", label: trN(channels.length, "All {n} hidden channels", { n: channels.length }), back: () => this.#host.show(...channels), ...none });
    hidden.push(...this.#host.hiddenDecoders().map((a): Addable => ({ id: `decoder ${a.id}`, icon: decoderIcon(a.decoder, a.reads !== null), label: a.label, hint: tr("hidden now"), back: () => this.#host.showDecoder(a.id), ...none })));
    const offers = (this.#offered?.add ?? []).map((o): Addable => {
      const reads = Object.values(o.tables[0].inputs).some((i) => typeof i !== "string");
      return { id: o.says, icon: o.tables.length > 1 ? "stack" : decoderIcon(o.tables[0].decoder, reads), label: o.says, hint: o.hint ?? undefined, tables: o.tables, settings: o.settings };
    });
    const first = recent.flatMap((id) => offers.filter((o) => o.id === id));
    return [...hidden, ...first, ...offers.filter((o) => !first.includes(o))];
  }

  /** The choices for what is typed: ranked as every filter ranks. Choice `lit` stays lit, where
   * given and still there, else the first. */
  #filter(lit?: string): void {
    this.#filtering = this.#ask(++this.#asked, lit);
  }

  async #ask(asked: number, lit?: string): Promise<void> {
    this.#offered = this.#host.analyses();
    const all = this.#addable();
    const ways = this.#ways().filter((w) => !w.disabled);
    let way: Entry | undefined;
    let shown: Shown[] = all.map((add) => ({ add, matched: [] }));
    const typed = this.field.value;
    if (typed.trim() !== "") {
      const [ranked, whole] = await Promise.all([
        this.#host.rank(typed, [...all, ...ways].map((x) => x.label)),
        this.#host.rank(typed, all.map((x) => x.whole ?? x.label)),
      ]);
      if (asked !== this.#asked) return;
      shown = ranked.order.flatMap((k, i) => (k < all.length ? [{ add: all[k], matched: ranked.matched[i] }] : []));
      // Those that their whole name alone finds come after.
      const found = new Set(ranked.order);
      shown.push(...whole.order.flatMap((k) => (found.has(k) ? [] : [{ add: all[k], matched: [] }])));
      if (shown.length === 0) way = ways[ranked.order[0] - all.length];
    }
    [this.#shown, this.#way] = [shown, way ?? null];
    this.#lit = Math.max(0, shown.findIndex((s) => s.add.id === lit));
    this.#fill();
  }

  /** The choices for what is typed, the one lit marked, and what stands under them. */
  #fill(): void {
    const cannot = this.#host.cannot();
    const row = (i: number) => {
      const { add, matched } = this.#shown[i];
      const o = el("div", null);
      o.setAttribute("role", "option");
      o.id = `decoder-dialog-option-${i}`;
      const label = el("span", "label");
      const hit = new Set(matched);
      [...add.label].forEach((ch, k) => label.append(hit.has(k) ? el("span", "matched", ch) : ch));
      o.append(icon(add.icon), label);
      if (add.hint) o.append(el("span", "aside", add.hint));
      if (add.whole && add.whole !== add.label) [o.title, o.ariaLabel] = [add.whole, `${add.whole}, ${add.hint}`];
      // The field keeps the focus.
      o.addEventListener("pointerdown", (e) => e.preventDefault());
      o.addEventListener("click", () => this.#take(i));
      o.addEventListener("pointermove", () => this.#light(i));
      return o;
    };
    const some = this.#shown.length > 0;
    const none = cannot !== null ? tr("Decoders: {why}", { why: cannot }) : some || this.#way ? null : this.field.value.trim() !== "" ? tr("Nothing matches") : this.#offered ? tr("Every row is here") : "…";
    this.#options.classList.toggle("waiting", this.#offered === null && cannot === null);
    const choices = this.#shown.map(({ add: { icon, label, whole, hint }, matched }) => [icon, label, whole, hint, matched]);
    // The decoders can come while one of them is held down.
    keep(this.#options, none === null ? choices : [...choices, none], (i) => (i < choices.length ? row(i) : el("div", "none", none!)));
    this.#light(this.#lit);
    const ways = this.#ways();
    putEntries(this.#others, [ways], () => {});
    for (const [i, b] of this.#others.querySelectorAll("button").entries()) b.classList.toggle("lit", ways[i].label === this.#way?.label);
  }

  /** The ways to a row that isn't in the list: those the page makes, and a decoder from a module. */
  #ways(): readonly Entry[] {
    const cannot = this.#host.cannot();
    return [
      ...this.#host.more().map((e) => ({ ...e, run: () => {
        this.#shut();
        e.run();
      } })),
      { id: "module", icon: "file", label: tr("A decoder from a module…"), title: tr("A WASM module of decoders, for this page until it closes"), disabled: cannot !== null, why: cannot ?? undefined, run: () => this.#modules.click() },
    ];
  }

  /** Choice `i` lit, and brought into the list's own sight. */
  #light(i: number): void {
    this.#lit = i;
    const rows = this.#options.querySelectorAll<HTMLElement>("[role=option]");
    for (const [k, r] of rows.entries()) r.classList.toggle("lit", k === i);
    if (rows[i]) this.field.setAttribute("aria-activedescendant", rows[i].id);
    else this.field.removeAttribute("aria-activedescendant");
    rows[i]?.scrollIntoView({ block: "nearest" });
  }

  #keys(e: KeyboardEvent): void {
    const n = this.#shown.length;
    if (e.key === "ArrowDown" && n > 0) this.#light((this.#lit + 1) % n);
    else if (e.key === "ArrowUp" && n > 0) this.#light((this.#lit + n - 1) % n);
    else if (e.key === "Enter" && !e.isComposing) void this.#enter();
    else return;
    e.preventDefault();
  }

  /** Takes the choice lit for what is typed, or the way, once the filter has answered for it. */
  async #enter(): Promise<void> {
    const asked = this.#asked;
    await this.#filtering;
    if (asked !== this.#asked) return;
    if (this.#way && this.el.isConnected) this.#way.run();
    else this.#take(this.#lit);
  }

  #take(i: number): void {
    const add = this.#shown[i]?.add;
    if (!add || !this.el.isConnected) return;
    if (add.back) {
      this.#shut();
      return add.back();
    }
    recent.splice(0, recent.length, add.id, ...recent.filter((id) => id !== add.id).slice(0, RECENT_AT_MOST - 1));
    this.#pick(add);
  }

  #moduleField(): HTMLInputElement {
    const field = el("input", null);
    Object.assign(field, { type: "file", accept: ".wasm,application/wasm" });
    field.addEventListener("change", () => {
      const file = field.files?.[0];
      // The same file built again is a change too.
      field.value = "";
      if (file) void this.#load(file);
    });
    return field;
  }

  /** Says `text` over the rows from elsewhere: the list gives the room, and the rest stays where it
   * was. */
  #say(text: string): void {
    const { height } = this.el.getBoundingClientRect();
    this.#status.textContent = text;
    this.el.style.height = text === "" ? "" : `${height}px`;
  }

  async #load(file: File): Promise<void> {
    this.#say(tr("Loading {file}…", { file: file.name }));
    try {
      const names = await this.#host.load(file);
      // A decoder of another's items is offered on each analysis here that it reads.
      const first = (this.#host.analyses()?.add ?? []).filter((o) => o.tables.some((t) => names.includes(t.decoder))).map((o) => o.says);
      const lacks = names.length === 1 ? tr("It reads an analysis that isn't here.") : tr("They read analyses that aren't here.");
      const loaded =
        names.length > 2
          ? trN(names.length, "Loaded {n} decoders from {file}", { n: names.length, file: file.name })
          : names.length === 2
            ? tr("Loaded {first} and {second} from {file}", { first: names[0], second: names[1], file: file.name })
            : tr("Loaded {name} from {file}", { name: names.join(""), file: file.name });
      this.#say(first.length === 0 ? `${loaded}. ${lacks}` : loaded);
      recent.splice(0, recent.length, ...[...first, ...recent.filter((id) => !first.includes(id))].slice(0, RECENT_AT_MOST));
      this.field.value = "";
      this.#filter(first[0]);
      if (this.el.isConnected) this.field.focus({ preventScroll: true });
    } catch (e) {
      this.#say(tr("Couldn't load {file}: {why}", { file: file.name, why: e instanceof Error ? e.message : String(e) }));
    }
  }
}
