// The decoder dialog: one modal dialog for a decoder's ports and settings, adding and editing.
// "+ Row" and "Add decoder…" open it on a list filtered as the reader types over the hidden
// channels, the wire decoders, the decoders that read an analysis here and the presets; a channel
// picked gets its row back, and any other pick shows its form in the same dialog. A track's name
// opens it on that analysis's form, which also says what the analysis is, where its result comes
// from, what it has decoded or why nothing, and where each alias of its items stands. The form gives
// each port a channel dropdown with its edges and each setting one control with its default beside
// it, then Remove, Reset, Cancel and Save, which makes the change at once. Every word of decoding
// comes from the decode worker's answers, which also say why a change was refused, except why an
// analysis may decode nothing: that names channels as the view shows them, so the dialog words it
// (why-none.ts), as it does its own controls'.

import type { Analysis } from "../annotations.ts";
import type { Aliases, Analyses, AnalysisInfo, Change, Progress, Ranked, SettingInfo } from "../decode/protocol.ts";
import { el } from "./dom.ts";
import { covering, lacking } from "./lines.ts";
import { passLine } from "./pass-line.ts";
import { whyNone } from "./why-none.ts";

/** What the dialog asks of the view it opens over. */
export interface DecodersHost {
  /** The analyses as bound, the aliases, and each pass's progress, as last told. */
  decoding(): { readonly analyses: Analyses | null; readonly aliases: Aliases | null; readonly progress: readonly Progress[] };
  /** Makes a change: answered once it is made, or refused with why in the analyses' `refused`. */
  change(change: Change): Promise<void>;
  /** `choices` ranked against `typed`, as every filtered list ranks them. */
  rank(typed: string, choices: readonly string[]): Promise<Ranked>;
  /** Loads the decoders of a WASM module for the page's recordings: their names, once this one's
   * analyses have them, or a rejection with why it gives none. */
  load(module: File): Promise<readonly string[]>;
  /** The name each channel shows under, by its recorded name, where the view's `names` gives one. */
  names(): ReadonlyMap<string, string>;
  /** The channels that have no row now, by their recorded names, and giving one its row back. */
  hidden(): readonly string[];
  show(channel: string): void;
}

// Its top fixed, so nothing in it moves as what it holds grows or shrinks. Narrower than 320 px
// inside, as on a phone of 320, a label has too little room beside its control and goes over it.
export const DIALOG_CSS = `
.decoder-dialog { box-sizing: border-box; width: min(34em, calc(100vw - 32px)); max-width: calc(100vw - 32px); container-type: inline-size;
  max-height: calc(100vh - max(16px, 8vh) - 16px); overflow: auto; overscroll-behavior: contain;
  margin: max(16px, 8vh) auto auto; padding: 12px 16px;
  border: 1px solid var(--hair, GrayText); border-radius: 8px; background: var(--raised, var(--page, Canvas));
  color: var(--ink, CanvasText); font: 13px/18px var(--font-text, system-ui, sans-serif); }
/* Not ink, which would brighten a dark page. */
.decoder-dialog::backdrop { background: rgba(0, 0, 0, 0.3); }
.decoder-dialog .title { font-weight: 600; margin-bottom: 4px; }
.decoder-dialog .quiet { color: var(--ink-2, GrayText); }
.decoder-dialog .line { overflow-wrap: anywhere; }
.decoder-dialog .line.cut { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.decoder-dialog .section { font-weight: 600; padding-top: 6px; }
/* A long label wraps before it takes a dropdown's room. */
.decoder-dialog .grid { display: grid; grid-template-columns: fit-content(max(9em, 36%)) minmax(0, 1fr); gap: 4px 12px; align-items: baseline;
  margin: 6px 0; }
@container (width < 320px) { .decoder-dialog .grid { grid-template-columns: minmax(0, 1fr); } }
.decoder-dialog select, .decoder-dialog input { font: inherit; max-width: 100%; box-sizing: border-box; }
.decoder-dialog input[type=text] { font-family: var(--font-figures, ui-monospace, monospace); font-variant-numeric: tabular-nums;
  padding: 2px 4px; border: 1px solid var(--rule, GrayText); border-radius: 4px; background: var(--page, Canvas); color: inherit; }
.decoder-dialog input.find { width: 100%; font-family: inherit; padding: 3px 6px; }
.decoder-dialog input[aria-invalid=true] { outline: 1px solid var(--attention-ink, CanvasText); }
.decoder-dialog :focus-visible { outline: var(--focus-width, 2px) solid var(--ink, CanvasText); outline-offset: 1px; }
.decoder-dialog .setting { display: flex; flex-wrap: wrap; align-items: baseline; gap: 2px 8px; }
.decoder-dialog .default { color: var(--ink-2, GrayText); }
.decoder-dialog label.differs { color: var(--ink, CanvasText); }
.decoder-dialog .about { flex-basis: 100%; color: var(--ink-2, GrayText); font-size: 12px; line-height: 16px; }
.decoder-dialog .rows-of { display: grid; gap: 2px; }
.decoder-dialog .rows-of .typed { display: flex; gap: 4px; align-items: baseline; }
.decoder-dialog .rows-of button { min-height: 22px; padding: 0 7px; }
.decoder-dialog .options { display: grid; margin: 6px 0; max-height: 18em; overflow-y: auto; overscroll-behavior: contain; }
.decoder-dialog [role=option] { display: flex; justify-content: space-between; align-items: baseline; gap: 18px; padding: 3px 8px;
  border-radius: 4px; cursor: pointer; }
.decoder-dialog [role=option].lit { background: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); }
.decoder-dialog [role=option] .matched { font-weight: 600; }
.decoder-dialog [role=option] .aside { color: var(--ink-2, GrayText); }
.decoder-dialog .none { padding: 3px 8px; color: var(--ink-2, GrayText); }
/* One line whatever it says, so a refusal moves nothing. */
.decoder-dialog .status { min-height: 18px; color: var(--ink-2, GrayText); overflow-wrap: anywhere; }
.decoder-dialog .buttons .module, .decoder-dialog .buttons .remove { margin-right: auto; }
.decoder-dialog .buttons + .status { min-height: 0; }
.decoder-dialog .buttons + .status:not(:empty) { padding-top: 6px; }
.decoder-dialog .buttons { display: flex; gap: 6px; justify-content: flex-end; padding-top: 6px; }
`;

const button = (word: string, key: string, click: (e: MouseEvent) => void): HTMLButtonElement => {
  const b = el("button", null, word);
  b.type = "button";
  b.dataset.key = key;
  b.addEventListener("click", click);
  return b;
};

/** Puts what an analysis has decoded in `e`, as the decode says its pass, or why it may decode
 * nothing while it has none. Where its decoder stopped, that line says why too: it stays as high as
 * it was, and the whole of it is its title, so it moves nothing in a form that is open. */
function showPass(e: HTMLElement, p: Progress | undefined, whyNone: string | null): void {
  const { text, stopped } = passLine(p, whyNone);
  if (stopped !== e.classList.contains("cut")) {
    e.style.minHeight = stopped && e.offsetHeight > 0 ? `${e.offsetHeight}px` : "";
    e.classList.toggle("cut", stopped);
  }
  if (e.textContent !== text) e.textContent = text;
  e.title = stopped ? text : "";
}

/** A port's choices: each channel by the name it shows under, its value its recorded name, with its
 * edges in all where they are known. */
const channelOptions = (a: Analyses, names: ReadonlyMap<string, string>): HTMLOptionElement[] =>
  a.channels.map((c, k) => {
    const n = a.edges[k];
    const shown = names.get(c) ?? c;
    return new Option(n === null || n === undefined ? shown : `${shown} (${n.toLocaleString("en-US")} ${n === 1 ? "edge" : "edges"})`, c);
  });

/** A setting's value or default as the form says it: a flag on or off, a list's rows by commas. */
function words(v: unknown): string {
  if (typeof v === "boolean") return v ? "on" : "off";
  if (Array.isArray(v)) return v.length === 0 ? "none" : v.map(String).join(", ");
  return v === null || v === undefined ? "" : String(v);
}

const find = (root: ParentNode, key: string) => [...root.querySelectorAll<HTMLElement>("[data-key]")].find((e) => e.dataset.key === key) ?? null;

/** The analysis a citation names, by its id: the citation's first segment. */
const citedId = (citation: string) => citation.split("/")[0];

/** What can be added, as the list offers it: its words, and what picking it opens. */
interface Addable {
  /** Stays the same while what it adds does, so a recent pick is found again. */
  readonly id: string;
  readonly label: string;
  readonly hint?: string;
  readonly title: string;
  readonly tables: readonly Analysis[];
  readonly settings: readonly (readonly SettingInfo[])[];
  /** The hidden channel it brings back, in place of a form. */
  readonly channel?: string;
}

/** A choice in the list: what it adds, and the characters of its words the filter matched. */
interface Shown {
  readonly add: Addable;
  readonly matched: readonly number[];
}

/** The picks made on this page, the latest first: listed first while nothing is typed. */
const recent: string[] = [];
/** How many recent picks lead the list. */
const RECENT_AT_MOST = 3;

/** The form: adding `tables`, or editing analysis `analysis`. Each table's ports as chosen, and
 * each setting as the reader gave it, by name, until saved. */
interface Form {
  readonly key: string;
  readonly title: string;
  readonly analysis: number | null;
  readonly tables: Analysis[];
  readonly settings: readonly (readonly SettingInfo[])[];
  /** By table, each setting the reader gave: a flag, a name, or text as typed. */
  readonly given: Record<string, unknown>[];
  /** How many of a run of lines the form shows, by its table and name: at first as many as take in the
   * channels given, then as many as the reader chooses, so that taking a channel away hides no row. */
  readonly lines: Record<string, number>;
  /** Where editing, the ports as bound, to tell the ones moved. */
  readonly bound: Readonly<Record<string, string | null>>;
}

export class DecoderDialog {
  readonly el: HTMLDialogElement;
  readonly #host: DecodersHost;
  /** What opened it, which takes the focus back once it closes. */
  #opener: () => HTMLElement | null = () => null;
  /** Adding: the list, until a pick opens its form. */
  #adding = false;
  #form: Form | null = null;
  #typed = "";
  /** What came of the module loaded last, while the list is open. */
  #loaded = "";
  readonly #modules: HTMLInputElement;
  #shown: readonly Shown[] = [];
  #lit = 0;
  #asked = 0;
  /** Settles once the list shows the choices for what is typed. */
  #filtering: Promise<void> = Promise.resolve();
  /** The analyses the list's choices were made from. */
  #offered: Analyses | null = null;
  /** Why the change it sent last, while open, was refused: none once it opens or closes, so it
   * shows no refusal of another's change, or of one before. */
  #refused: string | null = null;
  /** The form's control whose value was refused last. */
  #refusedKey: string | null = null;
  /** The control the next drawing focuses, by its key. */
  #focus: string | null = null;
  /** What the dialog was last drawn from, the passes' progress aside; and the add page's, its list
   * aside. */
  #drawn = "";
  #page = "";
  /** The add list's field and its options, kept as the reader types, so no keystroke is lost to a
   * field drawn again under it. */
  readonly #find: HTMLInputElement;
  readonly #options: HTMLElement;

  constructor(host: DecodersHost) {
    this.#host = host;
    this.el = el("dialog", "decoder-dialog");
    this.el.setAttribute("part", "decoder-dialog");
    this.#find = this.#findField();
    this.#modules = this.#moduleField();
    this.#options = el("div", "options");
    this.#options.id = "decoder-dialog-options";
    this.#options.setAttribute("role", "listbox");
    this.#options.setAttribute("aria-label", "What can be added");
    this.#options.setAttribute("part", "decoder-dialog-options");
    // Escape closes the dialog. A dropdown's open list takes its own Escape: the page never sees it.
    this.el.addEventListener("keydown", (e) => {
      if (e.key !== "Escape" || e.defaultPrevented) return;
      e.preventDefault();
      this.close();
    });
    this.el.addEventListener("cancel", (e) => {
      e.preventDefault();
      this.close();
    });
  }

  get open(): boolean {
    return this.el.open;
  }

  /** Opened on the list of what can be added, its field focused. */
  openAdd(opener: () => HTMLElement | null): void {
    this.#opener = opener;
    this.#adding = true;
    this.#form = null;
    this.#typed = "";
    this.#loaded = "";
    this.#lit = 0;
    this.#refused = null;
    this.#refusedKey = null;
    this.#focus = "find";
    this.#show();
    this.#filter();
  }

  /** Opened on analysis `k`'s form, as its ports and settings are bound, its first control focused. */
  openEdit(k: number, opener: () => HTMLElement | null): void {
    const a = this.#host.decoding().analyses;
    const info = a?.analyses[k];
    if (!a || !info) return;
    this.#opener = opener;
    this.#adding = false;
    const inputs = Object.fromEntries(info.inputs.map(([p, c]) => [p, c]));
    const table: Analysis = { id: info.id, decoder: info.decoder, version: info.version, label: info.label, inputs, settings: {} };
    const bound = Object.fromEntries(info.inputs.flatMap(([p, c]) => (typeof c === "string" ? [[p, c] as const] : [])));
    const decoder = a.decoders.find((d) => d.name === info.decoder && d.version === info.version);
    for (const p of decoder?.ports ?? []) if (!(p.name in bound)) (bound as Record<string, string | null>)[p.name] = null;
    this.#form = { key: `edit ${info.id}`, title: info.label, analysis: k, tables: [table], settings: [info.settings], given: [{}], lines: {}, bound };
    this.#refused = null;
    this.#refusedKey = null;
    this.#focus = "form first";
    this.#show();
  }

  /** Put away, the focus back on what opened it, scrolled into sight where it has scrolled away. */
  close(): void {
    if (!this.el.open) return;
    this.el.close();
    this.#adding = false;
    this.#form = null;
    this.#refused = null;
    this.#refusedKey = null;
    this.#drawn = "";
    this.#page = "";
    const back = this.#opener();
    if (back?.isConnected) {
      back.focus({ preventScroll: true });
      back.scrollIntoView({ block: "nearest" });
    }
  }

  /** What the decode holds changed: drawn again where open, the passes' progress in place. */
  refresh(): void {
    if (!this.el.open) return;
    // An analysis the dialog edits that is gone: nothing left to edit.
    const a = this.#host.decoding().analyses;
    const form = this.#form;
    if (form && form.analysis !== null && a?.analyses[form.analysis]?.id !== form.tables[0].id) {
      this.close();
      return;
    }
    if (this.#adding && a !== this.#offered) this.#filter(this.#shown[this.#lit]?.add.id);
    this.#render();
    const progress = this.#host.decoding().progress;
    for (const e of this.el.querySelectorAll<HTMLElement>("[data-pass]")) {
      showPass(e, progress[Number(e.dataset.pass)], e.dataset.whyNone ?? null);
    }
  }

  #show(): void {
    const key = this.#focus;
    this.#drawn = "";
    this.#render();
    // Showing it focuses its first control of its own; the one asked for takes it after.
    if (!this.el.open) this.el.showModal();
    this.#focus = key;
    this.#refocus();
  }

  /** The dialog drawn afresh. The control with the focus keeps it. */
  #render(): void {
    const { analyses: a, aliases } = this.#host.decoding();
    const active = (this.el.getRootNode() as ShadowRoot | Document).activeElement as HTMLElement | null;
    const focused = this.#focus ?? (active && this.el.contains(active) ? (active.dataset.key ?? null) : null);
    const caret = active instanceof HTMLInputElement && active.type === "text" ? ([active.selectionStart, active.selectionEnd] as const) : null;
    // Drawn from the same, it stays as it is: a control the pointer is pressing keeps its element.
    const drawn = JSON.stringify([a, aliases?.lines ?? [], this.#form, this.#refused, this.#refusedKey, this.#adding, this.#shown.map((s) => [s.add.id, s.matched]), this.#lit, [...this.#host.names()], this.#loaded]);
    if (drawn === this.#drawn) return;
    // The add list as typed: its options drawn again, the field left as it is.
    const page = JSON.stringify([a?.add, aliases?.lines ?? [], this.#adding, this.#form, this.#loaded]);
    if (this.#adding && !this.#form && this.el.contains(this.#find) && page === this.#page) {
      this.#drawn = drawn;
      this.#fillOptions();
      return;
    }
    this.#drawn = drawn;
    this.#page = page;
    const parts: HTMLElement[] = [];
    if (!a) parts.push(el("p", "quiet", "Nothing decoded."));
    else if (this.#form) parts.push(...this.#formOf(a, aliases, this.#form));
    else if (this.#adding) parts.push(...this.#addList(a, aliases));
    this.el.replaceChildren(...parts);
    this.el.setAttribute("aria-label", this.#form ? (this.#form.analysis === null ? this.#form.title : `${this.#form.title}: its ports and settings`) : "Add a row");
    if (focused !== null) {
      this.#focus = focused;
      this.#refocus(caret);
    }
  }

  /** The control `#focus` names focused, its caret kept: a list's setting by its first row. */
  #refocus(caret: readonly [number | null, number | null] | null = null): void {
    const key = this.#focus;
    this.#focus = null;
    if (key === null) return;
    const again = find(this.el, key) ?? find(this.el, `${key} 0`);
    if (!again || (again as HTMLButtonElement).disabled) return;
    again.focus({ preventScroll: true });
    if (caret && again instanceof HTMLInputElement) again.setSelectionRange(caret[0], caret[1]);
  }

  /** The decoder's words for the form's status line: why the change it sent was refused. */
  #status(): HTMLElement {
    const status = el("div", "status");
    status.setAttribute("aria-live", "polite");
    status.textContent = this.#refused === null ? "" : `Not done: ${this.#refused}`;
    return status;
  }

  // Adding ---------------------------------------------------------------------------------------

  /** What can be added: each hidden channel, each wire decoder, each decoder that reads an analysis
   * here, and each preset, with its tables on the recording's channels as a form starts them. */
  #addable(a: Analyses): Addable[] {
    const wire = a.add.wire.map((w) => ({ id: `wire ${a.decoders[w.decoder]?.name ?? w.label}`, label: w.label, title: `Add ${w.label}`, tables: w.tables, settings: w.settings }));
    const fits = a.add.fits.map((f) => {
      const decoder = a.decoders[f.decoder]?.label ?? f.table.decoder;
      const on = a.analyses[f.analysis];
      return { id: `fit ${f.table.decoder} ${on?.id ?? ""}`, label: `${decoder} on ${on?.label ?? ""}`, title: `Add ${decoder} on ${on?.label ?? ""}`, tables: [f.table], settings: [f.settings] };
    });
    const presets = a.add.presets.map((p) => ({ id: `preset ${p.name}`, label: p.name, hint: p.hint, title: `Add ${p.name}`, tables: p.tables, settings: p.settings }));
    const names = this.#host.names();
    const hidden = this.#host.hidden().map((c) => ({ id: `channel ${c}`, label: names.get(c) ?? c, hint: "hidden now", title: "", tables: [], settings: [], channel: c }));
    return [...hidden, ...wire, ...fits, ...presets];
  }

  /** The list's choices for what is typed: ranked as every filter ranks, or, with nothing typed,
   * the recent picks first. Choice `lit` stays lit, where given and still there, else the first. */
  #filter(lit?: string): void {
    this.#filtering = this.#ask(++this.#asked, lit);
  }

  async #ask(asked: number, lit?: string): Promise<void> {
    const a = (this.#offered = this.#host.decoding().analyses);
    const all = a ? this.#addable(a) : [];
    let shown: Shown[];
    if (this.#typed.trim() === "") {
      const first = recent.flatMap((id) => all.filter((x) => x.id === id));
      shown = [...first, ...all.filter((x) => !first.includes(x))].map((add) => ({ add, matched: [] }));
    } else {
      const ranked = await this.#host.rank(this.#typed, all.map((x) => x.label));
      if (asked !== this.#asked) return;
      shown = ranked.order.map((k, i) => ({ add: all[k], matched: ranked.matched[i] }));
    }
    if (asked !== this.#asked || !this.#adding) return;
    this.#shown = shown;
    this.#lit = Math.max(0, shown.findIndex((s) => s.add.id === lit));
    this.#render();
  }

  /** The add list's field, which filters it as the reader types; the arrows light a choice and
   * Enter takes it. */
  #findField(): HTMLInputElement {
    const field = el("input", "find");
    field.type = "text";
    field.dataset.key = "find";
    field.spellcheck = false;
    field.setAttribute("role", "combobox");
    field.placeholder = "Find a decoder, a preset or a hidden channel";
    field.setAttribute("aria-label", field.placeholder);
    field.setAttribute("aria-autocomplete", "list");
    field.setAttribute("aria-controls", "decoder-dialog-options");
    field.setAttribute("part", "decoder-dialog-find");
    field.addEventListener("input", () => {
      this.#typed = field.value;
      this.#filter();
    });
    field.addEventListener("keydown", (e) => {
      const n = this.#shown.length;
      if (e.key === "ArrowDown" && n > 0) this.#light((this.#lit + 1) % n);
      else if (e.key === "ArrowUp" && n > 0) this.#light((this.#lit + n - 1) % n);
      else if (e.key === "Enter") void this.#enter();
      else return;
      e.preventDefault();
    });
    return field;
  }

  /** Takes the choice lit for what is typed, once the filter has answered for it. */
  async #enter(): Promise<void> {
    const asked = this.#asked;
    await this.#filtering;
    if (asked === this.#asked) this.#pick(this.#lit);
  }

  /** The add list's options for what is typed, the one lit marked. */
  #fillOptions(): void {
    const field = this.#find;
    const rows = this.#shown.map((s, i) => {
      const o = el("div", null);
      o.setAttribute("role", "option");
      o.id = `decoder-dialog-option-${i}`;
      const label = el("span", "label");
      const hit = new Set(s.matched);
      [...s.add.label].forEach((ch, k) => label.append(hit.has(k) ? el("span", "matched", ch) : ch));
      o.append(label);
      if (s.add.hint) o.append(el("span", "aside", s.add.hint));
      // The field keeps the focus.
      o.addEventListener("pointerdown", (e) => e.preventDefault());
      o.addEventListener("click", () => this.#pick(i));
      o.addEventListener("pointermove", () => this.#light(i));
      return o;
    });
    this.#options.replaceChildren(...(rows.length > 0 ? rows : [el("div", "none", "Nothing matches")]));
    const lit = rows[this.#lit];
    lit?.classList.add("lit");
    if (lit) field.setAttribute("aria-activedescendant", lit.id);
    else field.removeAttribute("aria-activedescendant");
  }

  /** What picks a WASM module, whose decoders then lead the list. It stays out of the dialog, which
   * its `cancel` would close. */
  #moduleField(): HTMLInputElement {
    const field = el("input", null);
    field.type = "file";
    field.accept = ".wasm,application/wasm";
    field.addEventListener("change", () => {
      const file = field.files?.[0];
      // The same file built again is a change too.
      field.value = "";
      if (file) void this.#load(file);
    });
    return field;
  }

  async #load(file: File): Promise<void> {
    const says = (words: string) => {
      if (!this.#adding) return false;
      this.#loaded = words;
      return true;
    };
    says(`Loading ${file.name}…`);
    this.#render();
    try {
      const names = await this.#host.load(file);
      if (!says(`Loaded ${names.length > 2 ? `${names.length} decoders` : names.join(" and ")} from ${file.name}`)) return;
      // A decoder of another's items is offered on each analysis here that it reads.
      const all = this.#addable(this.#host.decoding().analyses!);
      const first = all.filter((x) => x.tables.some((t) => names.includes(t.decoder)));
      if (first.length === 0) this.#loaded += names.length === 1 ? ". It reads an analysis that isn't here." : ". They read analyses that aren't here.";
      recent.splice(0, recent.length, ...[...first.map((x) => x.id), ...recent.filter((id) => !first.some((x) => x.id === id))].slice(0, RECENT_AT_MOST));
      this.#typed = "";
      this.#focus = "find";
      this.#filter(first[0]?.id);
    } catch (e) {
      if (says(`Couldn't load ${file.name}: ${e instanceof Error ? e.message : String(e)}`)) this.#render();
    }
  }

  /** The add page: a field that filters the list, the list, the button that loads a module and
   * Cancel, then what came of the one loaded. The citations of analyses the tables lack say where they stand
   * here, where adding their decoder resolves them. It sends no change, so it has no refusal to
   * say. */
  #addList(a: Analyses, aliases: Aliases | null): HTMLElement[] {
    if (this.#find.value !== this.#typed) this.#find.value = this.#typed;
    this.#fillOptions();
    const out: HTMLElement[] = [el("div", "title", "Add a row"), this.#find, this.#options];
    // Citations of analyses the tables lack.
    const ids = new Set(a.analyses.map((x) => x.id));
    const orphans = (aliases?.lines ?? []).filter(([c]) => !ids.has(citedId(c)));
    if (orphans.length > 0) out.push(...this.#cited(orphans));
    // Last, so what it says moves nothing.
    const status = el("div", "status", this.#loaded);
    status.setAttribute("aria-live", "polite");
    const module = button("Load a module…", "module", () => this.#modules.click());
    module.className = "module";
    module.title = "A WASM module of decoders, for this page until it closes";
    const buttons = el("div", "buttons");
    buttons.append(module, button("Cancel", "cancel", () => this.close()));
    out.push(buttons, status);
    return out;
  }

  /** Choice `i` lit, and brought into the list's sight: the list's own scroll. */
  #light(i: number): void {
    this.#lit = i;
    const rows = [...this.el.querySelectorAll<HTMLElement>("[role=option]")];
    rows.forEach((r, k) => r.classList.toggle("lit", k === i));
    const lit = rows[i];
    const field = this.el.querySelector<HTMLInputElement>("input.find");
    if (lit) field?.setAttribute("aria-activedescendant", lit.id);
    lit?.scrollIntoView({ block: "nearest" });
  }

  /** A pick opens its form, in the same dialog, or brings its channel back. */
  #pick(i: number): void {
    const x = this.#shown[i]?.add;
    if (!x || !this.#adding) return;
    if (x.channel !== undefined) {
      this.close();
      this.#host.show(x.channel);
      return;
    }
    recent.splice(0, recent.length, x.id, ...recent.filter((id) => id !== x.id).slice(0, RECENT_AT_MOST - 1));
    this.#adding = false;
    this.#form = {
      key: x.id,
      title: x.title,
      analysis: null,
      tables: x.tables.map((t) => ({ ...t, inputs: { ...t.inputs }, settings: { ...t.settings } })),
      settings: x.settings,
      given: x.tables.map(() => ({})),
      lines: {},
      bound: {},
    };
    this.#refusedKey = null;
    this.#focus = "form first";
    this.#drawn = "";
    this.#render();
  }

  /** Each citation of `lines` and where it stands, a line each, whatever it says. */
  #cited(lines: readonly (readonly [string, string])[]): HTMLElement[] {
    const out = [el("div", "section", "Cited")];
    for (const [citation, state] of lines) out.push(el("div", "figures line", citation), el("div", "quiet line", state));
    return out;
  }

  // The form -------------------------------------------------------------------------------------

  /** The form: its title; editing, what the analysis is, where its result comes from and what it
   * has decoded; for each table its ports and its settings; editing, its citations; then why a
   * change was refused, and Remove where editing, Reset, Cancel and Save. */
  #formOf(a: Analyses, aliases: Aliases | null, form: Form): HTMLElement[] {
    const out: HTMLElement[] = [el("div", "title", form.title)];
    const info: AnalysisInfo | null = form.analysis === null ? null : (a.analyses[form.analysis] ?? null);
    if (info && form.analysis !== null) {
      const from = info.reads === null ? null : (a.analyses[info.reads]?.label ?? "an analysis");
      // The decoder and the record in plain words, the worker's on hover.
      const what = el("div", "quiet line", `${info.decoder} decoder, version ${info.version}${from === null ? "" : `, reading ${from}`}`);
      what.title = `${info.decoder} ${info.version}`;
      const record = el("div", "quiet line", info.recordSaid);
      record.title = `${info.recordSaid}\n${info.record}`;
      const progress = this.#host.decoding().progress[form.analysis];
      const why = whyNone(info.inputs, a.channels, a.edges, this.#host.names());
      const decoded = el("div", "quiet line figures");
      showPass(decoded, progress, why);
      decoded.dataset.pass = String(form.analysis);
      if (why !== null) decoded.dataset.whyNone = why;
      out.push(what, record, decoded);
    }
    let ready = true;
    let first = true;
    const keyed = (e: HTMLElement, key: string) => {
      e.dataset.key = first ? "form first" : key;
      first = false;
      return e;
    };
    for (const [t, table] of form.tables.entries()) {
      const decoder = a.decoders.find((d) => d.name === table.decoder && d.version === table.version);
      const name = table.label ?? decoder?.label ?? table.decoder;
      if (form.tables.length > 1) out.push(el("div", "section", name));
      const grid = el("div", "grid");
      const reads = Object.values(table.inputs).find((i) => typeof i !== "string");
      if (reads && typeof reads !== "string") {
        const up = form.tables.find((x) => x.id === reads.analysis)?.label ?? a.analyses.find((x) => x.id === reads.analysis)?.label ?? reads.analysis;
        grid.append(el("span", "quiet", "reads"), el("span", null, up));
      } else if (decoder?.wire) {
        const put = (inputs: Record<string, string | { readonly analysis: string }>, focus: string) => {
          form.tables[t] = { ...form.tables[t], inputs };
          this.#focus = focus;
          this.#render();
        };
        const has = (port: string) => typeof table.inputs[port] === "string";
        for (const [k, p] of decoder.ports.entries()) {
          const run = decoder.lines.find((l) => k >= l.first && k < l.first + Math.max(...l.counts));
          const ports = run ? decoder.ports.slice(run.first, run.first + Math.max(...run.counts)) : [];
          const count = run ? (form.lines[`${t} ${run.name}`] ??= covering(run, ports, has)) : 0;
          if (run && k === run.first && run.counts.length > 1) {
            const key = `form ${t} lines ${run.name}`;
            const label = el("label", "quiet", run.name);
            label.htmlFor = `form-${t}-lines-${run.name}`;
            const select = keyed(el("select", null), key) as HTMLSelectElement;
            select.id = label.htmlFor;
            select.append(...run.counts.map((n) => new Option(n === 0 ? "none" : String(n), String(n))));
            select.value = String(count);
            select.addEventListener("change", () => {
              const chosen = Number(select.value);
              form.lines[`${t} ${run.name}`] = chosen;
              // Those it no longer shows give up their channels.
              const past = new Set(ports.slice(chosen).map((x) => x.name));
              put(Object.fromEntries(Object.entries(table.inputs).filter(([n]) => !past.has(n))), key);
            });
            const cell = el("div", "setting");
            cell.append(select);
            grid.append(label, cell);
          }
          if (run && k - run.first >= count) continue;
          const port = el("span", "quiet", p.called);
          if (p.about) port.title = p.about;
          const chosen = table.inputs[p.name];
          const select = keyed(el("select", null), `form ${t} port ${p.name}`) as HTMLSelectElement;
          select.setAttribute("aria-label", `${name}: ${p.called}`);
          const none = new Option("none", "");
          none.disabled = !p.optional;
          select.append(none, ...channelOptions(a, this.#host.names()));
          select.value = typeof chosen === "string" ? chosen : "";
          select.addEventListener("change", () => {
            const inputs: Record<string, string | { readonly analysis: string }> = { ...table.inputs };
            if (select.value) inputs[p.name] = select.value;
            else delete inputs[p.name];
            put(inputs, select.dataset.key!);
          });
          ready &&= typeof chosen === "string" || p.optional;
          grid.append(port, select);
          // Under the last of them, what so many lack.
          const lacks = run && k - run.first === count - 1 ? lacking(run, ports, count, has) : null;
          if (lacks === null) continue;
          ready = false;
          grid.append(el("span", null), el("span", "about lacks", lacks));
        }
      }
      for (const s of form.settings[t] ?? []) {
        // Its label where its decoder gives one, its key on hover.
        const label = el("label", "quiet", s.label ?? s.name);
        label.title = s.name;
        const key = `form ${t} ${s.name}`;
        label.htmlFor = `form-${t}-${s.name}`;
        const cell = el("div", "setting");
        cell.append(...this.#setting(form, t, s, key, keyed));
        cell.append(el("span", "default", `default ${words(s.defaultText ?? s.default)}`));
        // Where the analysis as bound differs from the recording's tables, their value.
        if (s.recorded !== null && s.recorded !== undefined) cell.append(el("span", "default recorded", `recording's: ${s.recorded}`));
        if ((s.recorded ?? null) !== null || (s.byDefault ?? null) !== null) label.classList.add("differs");
        if (s.about) cell.append(el("span", "about", s.about));
        grid.append(label, cell);
      }
      out.push(grid);
    }
    if (info) {
      const lines = (aliases?.lines ?? []).filter(([c]) => citedId(c) === info.id);
      if (lines.length > 0) out.push(...this.#cited(lines));
    }
    out.push(this.#status());
    const buttons = el("div", "buttons");
    const reset = button("Reset", "form reset", () => {
      for (const [t, list] of form.settings.entries()) for (const s of list) form.given[t][s.name] = s.defaultText ?? s.default;
      this.#refusedKey = null;
      this.#focus = "form reset";
      this.#drawn = "";
      this.#render();
    });
    reset.title = "Every setting back to its default";
    const cancel = button("Cancel", "form cancel", () => this.close());
    const save = button("Save", "form save", () => void this.#save(form));
    save.disabled = !ready;
    if (info) {
      const remove = button("Remove", "form remove", () => void this.#remove(form));
      remove.className = "remove";
      remove.title = `Remove ${info.label}, and every decoder that reads it`;
      buttons.append(remove);
    }
    buttons.append(reset, cancel, save);
    out.push(buttons);
    return out;
  }

  /** Setting `s` of the form's table `t` as one control of its type, at what the reader gave,
   * else its value. */
  #setting(form: Form, t: number, s: SettingInfo, key: string, keyed: (e: HTMLElement, key: string) => HTMLElement): HTMLElement[] {
    const given = form.given[t];
    const has = s.name in given;
    const id = `form-${t}-${s.name}`;
    const named = s.label ?? s.name;
    const invalid = this.#refusedKey === key;
    const typed = (value: string, size: number, label: string, take: (v: string) => void, k = key) => {
      const input = keyed(el("input", null), k) as HTMLInputElement;
      input.type = "text";
      input.id = id;
      input.size = size;
      input.spellcheck = false;
      input.value = value;
      input.setAttribute("aria-label", label);
      input.setAttribute("aria-invalid", String(invalid));
      input.addEventListener("input", () => take(input.value));
      // Enter saves, as Save does.
      input.addEventListener("keydown", (e) => {
        if (e.key !== "Enter") return;
        e.preventDefault();
        void this.#save(form);
      });
      return input;
    };
    switch (s.type) {
      case "flag": {
        const box = keyed(el("input", null), key) as HTMLInputElement;
        box.type = "checkbox";
        box.id = id;
        box.checked = Boolean(has ? given[s.name] : s.value);
        box.addEventListener("change", () => (given[s.name] = box.checked));
        return [box];
      }
      case "choice": {
        const select = keyed(el("select", null), key) as HTMLSelectElement;
        select.id = id;
        select.append(...(s.names ?? []).map((n) => new Option(n, n)));
        select.value = String(has ? given[s.name] : s.value);
        select.addEventListener("change", () => (given[s.name] = select.value));
        return [select];
      }
      case "int":
      case "decimal": {
        const size = Math.max(4, ...(s.bounds ?? []).map((b) => b.length)) + 1;
        return [typed(String(has ? given[s.name] : (s.text ?? s.value ?? "")), size, named, (v) => (given[s.name] = v))];
      }
      case "time":
        return [typed(String(has ? given[s.name] : (s.text ?? "")), 12, named, (v) => (given[s.name] = v))];
      case "list": {
        const at = has ? given[s.name] : s.text;
        const rows = Array.isArray(at) ? at.map(String) : [];
        const entry = s.entries ?? "#";
        const size = Math.max(4, ...(s.bounds ?? []).map((b) => b.length)) + 1;
        const set = (list: string[]) => (given[s.name] = list);
        const box = el("div", "rows-of");
        // Each row, then one more to type a value into, while there is room.
        const n = rows.length + (rows.length < (s.atMost ?? Infinity) ? 1 : 0);
        for (let r = 0; r < n; r++) {
          const line = el("div", "typed");
          line.append(el("span", "quiet", `${entry} ${r}`));
          const input = typed(
            rows[r] ?? "",
            size,
            `${named}: ${entry} ${r}`,
            (v) => {
              const list = [...rows];
              list[r] = v;
              set(list.filter((x, i) => i < rows.length || x.trim() !== ""));
            },
            `${key} ${r}`,
          );
          if (r === 0) input.id = id;
          else input.removeAttribute("id");
          if (r >= rows.length) input.placeholder = "new";
          line.append(input);
          if (r < rows.length) {
            const remove = button("×", `${key} ${r} remove`, () => {
              set(rows.filter((_, i) => i !== r));
              this.#focus = `${key} ${Math.max(0, r - 1)}`;
              this.#drawn = "";
              this.#render();
            });
            remove.title = "Remove this row";
            remove.setAttribute("aria-label", `${named}: remove ${entry} ${r}`);
            line.append(remove);
          }
          box.append(line);
        }
        return [box];
      }
      default:
        return [el("span", "quiet", "not shown here")];
    }
  }

  /** The analysis the form edits removed. The dialog closes as the analyses that lack it come. */
  async #remove(form: Form): Promise<void> {
    if (this.#form !== form) return;
    await this.#host.change({ remove: form.tables[0].id });
    if (this.#form === form) this.#after("form remove");
  }

  /** Makes the form's change at once: its tables added, or the analysis's moved ports and the
   * settings the reader gave, as one change. Refused, the form stays open and says why. With
   * nothing to change, it sends nothing and closes. */
  async #save(form: Form): Promise<void> {
    if (this.#form !== form) return;
    let change: Change | null;
    if (form.analysis === null) {
      const tables = form.tables.map((t, k) => ({ ...t, settings: { ...t.settings, ...form.given[k] } }));
      change = { add: tables };
    } else {
      const now = form.tables[0].inputs;
      const inputs = Object.fromEntries(
        Object.entries(form.bound).flatMap(([port, was]) => {
          const c = now[port];
          const to = typeof c === "string" ? c : null;
          return to === was ? [] : [[port, to] as const];
        }),
      );
      const values = form.given[0];
      change = Object.keys(inputs).length === 0 && Object.keys(values).length === 0 ? null : { edit: { analysis: form.tables[0].id, inputs, values } };
    }
    if (!change) {
      this.close();
      return;
    }
    await this.#host.change(change);
    if (this.#form === form) this.#after("form save");
  }

  /** Put away once the change is made, or why it was refused, the focus on `pressed` where that
   * names no setting. */
  #after(pressed: string): void {
    const refused = this.#host.decoding().analyses?.refused ?? null;
    if (refused === null) {
      this.close();
      return;
    }
    this.#refused = refused;
    // The setting it refused a value of, where it was one, marked.
    const which = this.#host.decoding().analyses?.refusedSetting ?? null;
    this.#refusedKey = which ? `form ${which.table} ${which.name}` : null;
    this.#focus = this.#refusedKey ?? pressed;
    this.#drawn = "";
    this.#render();
  }
}
